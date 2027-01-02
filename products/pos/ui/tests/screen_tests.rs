use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::wire::command_key;
use erpx_client::{Context, Transport, TransportResponse};
use erpx_pos_product_ui::port::{
    CashMovement, CatalogEdit, CatalogItem, DayBlocker, DayClose, DayClosePage, DayReport,
    FlowView, InitialPage, InitialRecord,
    DayTotals, Fut, HttpPosPort, KitchenItem, KitchenPage, Line, OpsPage, PairCommandStatus,
    PairInboxSync, PairReceiptOutcome, PairStatus, PairStatusReceipt, Pay, PosError, PosPort,
    Refund, Register, RoomChargeSubmitReply,
    Sale, SalePage, ServicePolicy, SettingsPage, SettingsRegister, SettingsSave, Shift, ShiftPage,
    Ticket, SETTINGS_ACCOUNT_KEYS,
};
use erpx_pos_product_ui::screens::{
    DayReportRecord, FrontDeskRecord, InitialStockRecord, ReservationRecord, add_landed, add_line_ready, add_product_ok, blockers, reservation_record_ok,
    cash_amount_ok, cash_count_ok,
    create_locked, create_sale_ready, ctx_scope, front_desk_record_ok, day_branch_ok, day_can_confirm, day_can_prepare,
    day_close_for, day_conf_landed, day_date_ok, day_done_text, day_load_ready, day_prep_landed,
    catalog_landed, catalog_ready, day_recent_closes, day_state_label, due_minor, error_line,
    guests_from_text, history_rows, home_first_page, register_landed, seats_from_text, settings_done_text,
    settings_landed, settings_setup_ready, settings_view_texts, setup_form_shown,
    setup_save_ready, RegAct,
    settings_item_pick, settings_mode_ok, settings_register_ready, settings_register_pick,
    table_ready,
    history_sale_id,
    kitchen_action, kitchen_adv_landed, kitchen_can_act, kitchen_can_cancel, kitchen_cancel_landed,
    kitchen_done_text, kitchen_items, kitchen_reason_ok, kitchen_state_label, kitchen_stations,
    line_editable, lookup_ready, lookup_sale_id, minor_from_text, money, movement_approved,
    movement_can_approve, movement_landed, movement_recorded, open_landed, open_recorded,
    open_shifts, option_summary, port_scope, PosHome, refund_review_done_text, refund_review_landed, refund_reviewable,
    refresh_only, retryable, ret_uncertain, ret_reconciled, advance_refund_minor, advance_refund_ready, return_reason_ok, returnable_milli, revoked, same_ret_intent, valid_return_lines, RetAct, sale_currency_ok, sale_mode_label,
    sale_mode_ok, sale_rows, ShiftList, ticket_shown,
    same_create_intent, shift_act_landed, shift_can_close, shift_can_move, shift_can_open,
    shift_can_review, shift_done_text, shift_movements, shift_reason_ok, shift_rows,
    bps_from_text, ops_landed, ops_ready, policy_landed, policy_ready, same_profiles,
    schedules_landed, schedules_ok, schedules_ready,
    room_charge_done, room_charge_done_text, room_charge_held, room_charge_held_text,
    room_charge_ticket_ready,
    room_charge_sync_pending, room_charge_sync_text, room_charge_unknown,
    room_charge_unresolved, room_charge_waiting, room_status_consistent, room_submit_can_check,
    room_submit_can_send, room_submit_can_start_new, room_submit_request,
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
                register_id: "r1".to_owned(),
                register_name: "Counter 1".to_owned(),
                business_date: "2026-12-16".to_owned(),
                state: "open".to_owned(),
                opening_minor: 10_000,
                counted_minor: None,
                expected_minor: None,
                variance_minor: None,
                tender_totals: Vec::new(),
                cash_expected_minor: None,
                version: 1,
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
            registers: Vec::new(),
            movements: Vec::new(),
            can_sell: true,
            can_approve: true,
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
        registers: Vec::new(),
        movements: Vec::new(),
        can_sell: false,
        can_approve: false,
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

fn header_count(headers: &[(String, String)], name: &str) -> usize {
    headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .count()
}

#[test]
fn http_list_sales_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"items":[],"previousCursor":null,"nextCursor":null,"hasMore":false},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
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
        r#"{"data":{"sales":[{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"}],"salesPage":{"items":[{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"}],"previousCursor":null,"nextCursor":"cur2","hasMore":true},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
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
        r#"{"data":{"sale":{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"},"lines":[],"payments":[],"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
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
        r#"{"data":{"companyId":"co1","shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000,"expected_minor":null,"variance_minor":null,"cash_expected_minor":10000}],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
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
        r#"{"data":{"companyId":"co1","shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"closed","opening_minor":10000,"expected_minor":null,"variance_minor":null}],"cashMovements":[],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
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
        r#"{"data":{"companyId":"co1","shifts":[{"id":"sh/1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000}],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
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
        r#"{"data":{"companyId":"co1","shifts":[{"id":"sh2","register_name":"Counter 2","business_date":"2026-12-16","state":"open","opening_minor":10000}],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
    ));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("mismatched shift must fail"),
        PosError::Unavailable("missing shift".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"companyId":"co1","shifts":[],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("empty by-id rows must fail"),
        PosError::Unavailable("missing shift".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"companyId":"co1","shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000},{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000}],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
    ));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("duplicate shifts must fail"),
        PosError::Unavailable("duplicate shift".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("missing shifts must fail"),
        PosError::Unavailable("missing shifts list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"shifts":[{"register_name":"Counter 1"}],"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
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
fn http_port_emits_only_explicit_context_stamp_values() {
    let rec = Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"items":[],"nextCursor":null},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
    );
    let context = ctx()
        .with_module("pos-2")
        .with_destination("drawer-1")
        .with_proof("__Host-erpx-product=explicit-1");
    let port = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "cookie".to_owned(),
                "__Host-erpx-product=cookie-1".to_owned(),
            ),
            ("x-erpx-context-module".to_owned(), "forged".to_owned()),
            (
                "x-erpx-context-destination".to_owned(),
                "forged".to_owned(),
            ),
            ("x-erpx-context-proof".to_owned(), "forged".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(context);
    run(port.list_sales(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-module"),
        Some("pos-2")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-destination"),
        Some("drawer-1")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-proof"),
        Some("__Host-erpx-product=explicit-1")
    );
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-module"), 1);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-destination"), 1);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-proof"), 1);
}

#[test]
fn http_port_omits_stamp_when_context_has_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"items":[],"nextCursor":null},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
    );
    let port = http(rec.clone());
    run(port.list_sales(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-module"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-destination"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-proof"), None);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-module"), 0);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-destination"), 0);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-proof"), 0);
    let rec = Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"items":[],"nextCursor":null},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
    );
    let port = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-destination".to_owned(), "forged".to_owned()),
            ("x-erpx-context-proof".to_owned(), "forged".to_owned()),
            (
                "cookie".to_owned(),
                "__Host-erpx-product=tok-1".to_owned(),
            ),
        ],
        rec.clone(),
    )
    .with_context(ctx().with_module("pos"));
    run(port.list_sales(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-module"), Some("pos"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-destination"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-proof"), None);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-module"), 1);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-destination"), 0);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-proof"), 0);
}

#[test]
fn http_port_never_derives_proof_from_cookie_header() {
    for headers in [
        vec![(
            "cookie".to_owned(),
            "session=x; __Host-erpx-product=tok-1".to_owned(),
        )],
        vec![
            ("Cookie".to_owned(), "__Host-erpx-product=tok-2".to_owned()),
            ("x-erpx-context-proof".to_owned(), "forged".to_owned()),
        ],
    ] {
        let rec = Rec::new(
            200,
            r#"{"data":{"sales":[],"salesPage":{"items":[],"nextCursor":null},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
        );
        let port = HttpPosPort::new(
            "http://127.0.0.1:4100",
            "acme",
            headers,
            rec.clone(),
        )
        .with_context(ctx().with_module("pos").with_destination("pos"));
        run(port.list_sales(None)).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(header(&calls[0].2, "x-erpx-context-module"), Some("pos"));
        assert_eq!(
            header(&calls[0].2, "x-erpx-context-destination"),
            Some("pos")
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-proof"), None);
        assert_eq!(header_count(&calls[0].2, "x-erpx-context-proof"), 0);
    }
    let rec = Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"items":[],"nextCursor":null},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
    );
    let port = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            (
                "cookie".to_owned(),
                "__Host-erpx-product=tok-3".to_owned(),
            ),
            ("x-erpx-context-module".to_owned(), "forged".to_owned()),
            ("x-erpx-context-destination".to_owned(), "forged".to_owned()),
            ("x-erpx-context-proof".to_owned(), "forged".to_owned()),
        ],
        rec.clone(),
    );
    run(port.list_sales(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-module"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-destination"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-proof"), None);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-module"), 0);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-destination"), 0);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-proof"), 0);
}

#[test]
fn http_window_switch_scopes_request_and_rejects_other_company() {
    let rec = Rec::new(
        200,
        r#"{"data":{"companyId":"co1","sale":{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"},"lines":[],"payments":[],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
    );
    let first = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("user-1");
    let sale = run(first.get_sale("s1")).expect("first window sale");
    assert_eq!(sale.map(|sale| sale.id), Some("s1".to_owned()));

    let second_ctx = Context::new(
        "co2",
        "asg2",
        9,
        5,
        Some("chi".to_owned()),
        Some("ops".to_owned()),
    )
    .expect("second window context");
    let second = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![
            ("host".to_owned(), "northstar.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "co1".to_owned()),
            ("x-erpx-context-user".to_owned(), "user-1".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(second_ctx)
    .with_context_user("user-2");
    assert_eq!(
        run(second.get_sale("s1")).expect_err("other company reply must fail"),
        PosError::Unavailable("workspace company mismatch".to_owned())
    );

    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?sale=s1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pos/workspace?sale=s1"
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-assignment"), Some("asg2"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-revision"), Some("9"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment-version"),
        Some("5")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-workspace-branch"), Some("chi"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-workspace-department"),
        Some("ops")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("user-2"));
    for name in [
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
        "x-erpx-context-user",
    ] {
        assert_eq!(header_count(&calls[1].2, name), 1, "{name}");
    }
    assert!(!calls[1].2.iter().any(|(_, value)| matches!(
        value.as_str(),
        "co1" | "asg1" | "bkk" | "user-1"
    )));
    assert_eq!(
        Context::new(
            "co2",
            "asg2",
            9,
            0,
            Some("chi".to_owned()),
            Some("ops".to_owned())
        ),
        None
    );
    assert_eq!(
        Context::new("co2", "asg2", 9, 5, Some("Chi Mai".to_owned()), None),
        None
    );
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn stale_payment_completion_after_company_switch_is_rejected() {
    let stale_cash =
        r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","saleId":"s1","version":4},"context":{"companyId":"co1"}}"#;
    let first_rec = CmdRec::new(200, stale_cash);
    let first = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        first_rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("user-1");
    run(first.record_cash_payment("s1", 3, 10_000)).expect("co1 cash payment");
    assert_eq!(
        header(&first_rec.calls()[0].2, "x-erpx-context-company"),
        Some("co1")
    );
    let switch_ctx = || {
        Context::new(
            "co2",
            "asg2",
            9,
            5,
            Some("chi".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("switch context")
    };
    let stale_rec = CmdRec::new(200, stale_cash);
    let stale_port = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![
            ("host".to_owned(), "northstar.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "co1".to_owned()),
            ("x-erpx-context-user".to_owned(), "user-1".to_owned()),
        ],
        stale_rec.clone(),
    )
    .with_context(switch_ctx())
    .with_context_user("user-2");
    assert_eq!(
        run(stale_port.record_cash_payment("s1", 3, 10_000))
            .expect_err("stale co1 cash receipt must fail in co2"),
        PosError::Unavailable("payment receipt mismatch".to_owned())
    );
    let stale_calls = stale_rec.calls();
    assert_eq!(stale_calls.len(), 1);
    assert_eq!(
        stale_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pos/commands/payment.create"
    );
    assert_eq!(
        header(&stale_calls[0].2, "x-erpx-context-company"),
        Some("co2")
    );
    assert_eq!(
        header(&stale_calls[0].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(header(&stale_calls[0].2, "x-erpx-context-user"), Some("user-2"));
    assert_eq!(header_count(&stale_calls[0].2, "x-erpx-context-company"), 1);
    assert_eq!(header_count(&stale_calls[0].2, "x-erpx-context-user"), 1);
    assert!(!stale_calls[0].2.iter().any(|(_, value)| matches!(
        value.as_str(),
        "co1" | "asg1" | "user-1"
    )));
    let stale_complete_rec = CmdRec::new(
        200,
        r#"{"data":{"id":"s1","state":"completed","version":4,"companyId":"co1"},"context":{"companyId":"co1"}}"#,
    );
    let stale_complete = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        stale_complete_rec.clone(),
    )
    .with_context(switch_ctx())
    .with_context_user("user-2");
    assert_eq!(
        run(stale_complete.complete_sale("s1", 3))
            .expect_err("stale co1 completion receipt must fail in co2"),
        PosError::Unavailable("completion receipt mismatch".to_owned())
    );
    assert_eq!(
        stale_complete_rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pos/commands/sale.complete"
    );
    let cash_rec = CmdRec::new(
        200,
        r#"{"data":{"id":"11111111-1111-1111-1111-111111111111","saleId":"s1","version":4},"context":{"companyId":"co2"}}"#,
    );
    let cash_port = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        cash_rec,
    )
    .with_context(switch_ctx())
    .with_context_user("user-2");
    run(cash_port.record_cash_payment("s1", 3, 10_000)).expect("co2 cash payment");
    let complete_rec = CmdRec::new(
        200,
        r#"{"data":{"id":"s1","state":"completed","version":4,"companyId":"co2"},"context":{"companyId":"co2"}}"#,
    );
    let complete_port = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        complete_rec,
    )
    .with_context(switch_ctx())
    .with_context_user("user-2");
    run(complete_port.complete_sale("s1", 3)).expect("co2 sale completion");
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
    let port = http(Rec::new(200, r#"{"data":{"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#));
    assert_eq!(
        run(port.list_sales(None)).expect_err("missing sales must fail"),
        PosError::Unavailable("missing sales list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"sales":[],"salesPage":{"nextCursor":null},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
    ));
    assert_eq!(
        run(port.list_sales(None)).expect_err("missing page items must fail"),
        PosError::Unavailable("missing sales list".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#));
    assert_eq!(
        run(port.list_shifts()).expect_err("missing shifts must fail"),
        PosError::Unavailable("missing shifts list".to_owned())
    );
}

#[test]
fn http_lists_malformed_row_is_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"sales":[{"number":"S-1"}],"salesPage":{"items":[{"number":"S-1"}],"nextCursor":null},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
    ));
    assert_eq!(
        run(port.list_sales(None)).expect_err("id-less sale must fail"),
        PosError::Unavailable("malformed sale row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"companyId":"co1","shifts":[{"register_name":"Counter 1"}],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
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

const TICKET_WORKSPACE: &str = r#"{"data":{"sale":{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16","version":3},"lines":[{"id":"l1","fulfillment_state":"delivered","name":"Rice","quantity_milli":2000,"returned_milli":0,"price_minor":5000,"discount_minor":0,"subtotal_minor":10000}],"payments":[{"state":"succeeded","method":"cash","amount_minor":12345,"refunded_minor":0}],"shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true,"pos.approve":true},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#;

const TICKET_REFUNDS: &str = r#"{"data":{"refunds":[{"id":"r1","sale_id":"s1","state":"requested","amount_minor":1000,"currency":"THB","reason":"Cold food","created_at":1766000000000,"version":1,"lines_json":"[{\"lineId\":\"l1\",\"quantityMilli\":1000,\"restock\":true}]"}],"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#;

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
    assert!(!ticket.can_read);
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
                r#"{"data":{"sale":{"id":"s/1","number":"S-1","state":"open","total_minor":100,"currency":"THB","business_date":"2026-12-16","version":1},"lines":[],"payments":[],"shifts":[],"permissions":{},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
            )),
        ),
        (
            "/pos/front-workspace?sale=s%2F1",
            Ok((200, r#"{"data":{"refunds":[],"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#)),
        ),
    ]);
    let ticket = run(port.get_ticket("s/1"))
        .expect("ticket")
        .expect("some ticket");
    assert_eq!(ticket.sale.id, "s/1");
    assert!(!ticket.can_read);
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
        r#"{"data":{"companyId":"co1","shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000},{"id":"sh2","register_name":"Counter 2","business_date":"2026-12-16","state":"open","opening_minor":10000}],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
    ));
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("list response must fail"),
        PosError::Unavailable("duplicate shift".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"companyId":"co1","shifts":[{"id":"sh2","register_name":"Counter 2","business_date":"2026-12-16","state":"open","opening_minor":10000},{"id":"sh3","register_name":"Counter 3","business_date":"2026-12-16","state":"open","opening_minor":10000}],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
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
        r#"{"data":{"sales":[],"salesPage":{"items":[{"id":"s1","number":"S-1","state":"open","total_minor":100,"currency":"THB","business_date":"2026-12-16"}],"previousCursor":null,"nextCursor":null,"hasMore":false},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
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
        note: String::new(),
        modifiers: Vec::new(),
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
        can_read: can_sell,
        can_approve: false,
        room_charge_enabled: false,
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
                r#"{"data":{"sale":{"id":"s1","number":"S-1","state":"payment_pending","total_minor":10000,"currency":"THB","business_date":"2026-12-16","version":4},"lines":[],"payments":[{"state":"succeeded","method":"cash","amount_minor":10000,"refunded_minor":2500}],"shifts":[],"permissions":{"pos.sell":true},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
            )),
        ),
        ("/pos/front-workspace?sale=s1", Ok((200, r#"{"data":{"refunds":[],"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#))),
    ]);
    let ticket = run(port.get_ticket("s1"))
        .expect("ticket")
        .expect("some ticket");
    assert_eq!(ticket.payments.len(), 1);
    assert_eq!(ticket.payments[0].refunded_minor, 2500);
    assert_eq!(due_minor(&ticket), Some(2500));
}

#[test]
fn refunded_payment_reduces_paid_and_due() {
    let (mut ticket, _line) = make_ticket("payment_pending", "delivered", true, 2);
    ticket.payments = vec![Pay {
        state: "succeeded".to_owned(),
        method: "cash".to_owned(),
        amount_minor: 10000,
        refunded_minor: 2500,
        id: String::new(),
        version: 0,
        payer_email: String::new(),
        checkout_url: String::new(),
        qr_data: String::new(),
        provider_confirmed: false,
    }];
    assert_eq!(due_minor(&ticket), Some(2500));
    assert!(blockers(&ticket, false).contains(&"Payment is incomplete."));
    ticket.payments[0].refunded_minor = 0;
    assert_eq!(due_minor(&ticket), Some(0));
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

fn without_tests(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut lines = src.lines();
    while let Some(line) = lines.next() {
        if line == "#[cfg(test)]" {
            match lines.next() {
                Some(next) if next.starts_with("mod ") && next.trim_end().ends_with('{') => {
                    for inner in lines.by_ref() {
                        if inner == "}" {
                            break;
                        }
                    }
                    continue;
                }
                Some(next) => {
                    out.push_str(next);
                    out.push('\n');
                    continue;
                }
                None => break,
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[test]
fn screens_source_has_no_mock_rows() {
    let src = without_tests(include_str!("../src/screens.rs"));
    let port = without_tests(include_str!("../src/port.rs"));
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
        r#"{"data":{"kitchen":[{"id":"k1","state":"queued","station":"Grill","product_name":"Rice","sale_numbers":"S-1, S-2","note":"Less spicy","modifiers_json":"[]","quantity_milli":2000,"business_date":"2026-12-16","version":2},{"id":"k2","state":"draft","product_id":"p9","quantity_milli":1000,"version":1}],"permissions":{"pos.sell":true,"pos.kitchen":true,"pos.approve":false},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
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
    let port = http(Rec::new(200, r#"{"data":{"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#));
    assert_eq!(
        run(port.list_kitchen()).expect_err("missing kitchen must fail"),
        PosError::Unavailable("missing kitchen list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"kitchen":{},"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
    ));
    assert_eq!(
        run(port.list_kitchen()).expect_err("non-list kitchen must fail"),
        PosError::Unavailable("missing kitchen list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"kitchen":[{"state":"queued"}],"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
    ));
    assert_eq!(
        run(port.list_kitchen()).expect_err("id-less kitchen row must fail"),
        PosError::Unavailable("malformed kitchen row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"kitchen":[{"id":"k1"}],"companyId":"co1","userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#,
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
fn history_data_path_allows_own_tenant_and_rejects_foreign() {
    let allowed = r#"{"data":{"companyId":"co1","branchId":"bkk","salesPage":{"items":[{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"},{"id":"s2","number":"S-2","state":"open","total_minor":5000,"currency":"THB","business_date":"2026-12-16"}],"previousCursor":null,"nextCursor":null,"hasMore":false},"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#;
    let rec = Rec::new(200, allowed);
    let port = http(rec.clone());
    let page = run(port.list_sales(None)).expect("own tenant history");
    let rows = history_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "S-1");
    assert_eq!(rows[0].amount, "123.45 THB");
    assert_eq!(history_sale_id(&page, "S-1"), Some("s1".to_owned()));
    assert_eq!(history_sale_id(&page, "S-2"), None);
    assert_eq!(history_sale_id(&page, "gone"), None);
    let rec = Rec::new(200, allowed);
    let port = http(rec.clone());
    let found = run(port.search_sales("S-1")).expect("own tenant search");
    assert_eq!(history_sale_id(&found, "s-1"), Some("s1".to_owned()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.contains("tab=history&q=S-1"));
    let rec = Rec::new(
        200,
        r#"{"data":{"companyId":"co1","sale":{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"},"lines":[],"payments":[],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
    );
    let port = http(rec);
    let sale = run(port.get_sale("s1"))
        .expect("own tenant sale")
        .expect("some sale");
    assert_eq!(sale.id, "s1");
    assert_eq!(sale.state, "completed");
    let foreign = allowed.replacen(r#""co1""#, r#""co9""#, 1);
    let rec = Rec::new(200, &foreign);
    let port = http(rec.clone());
    assert_eq!(
        run(port.list_sales(None)).expect_err("foreign company history must fail"),
        PosError::Unavailable("workspace company mismatch".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(200, &foreign));
    assert_eq!(
        run(port.search_sales("S-1")).expect_err("foreign company search must fail"),
        PosError::Unavailable("workspace company mismatch".to_owned())
    );
    let wrong_branch = allowed.replace(r#""bkk""#, r#""chi""#);
    let port = http(Rec::new(200, &wrong_branch));
    assert_eq!(
        run(port.list_sales(None)).expect_err("foreign branch history must fail"),
        PosError::Unavailable("workspace branch mismatch".to_owned())
    );
    let port = http(Rec::new(200, &wrong_branch));
    assert_eq!(
        run(port.search_sales("S-1")).expect_err("foreign branch search must fail"),
        PosError::Unavailable("workspace branch mismatch".to_owned())
    );
}

#[test]
fn initial_stock_record_allows_own_tenant_and_rejects_foreign_and_wrong_id() {
    let key = "b".repeat(64);
    let allowed = format!(
        r#"{{"data":{{"companyId":"co1","available":true,"currency":"THB","documentCurrency":"THB","contextKey":"{key}","unavailableReason":null,"canPrepare":true,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{{"warehouseId":"wh-1","productId":"pr-1","countDate":"2026-12-18"}},"readiness":{{"schemaAvailable":true,"postingConfigured":true,"accountingApproved":false,"varianceAccountAvailable":true,"postingPeriodAvailable":true}},"warehouses":[{{"id":"wh-1","name":"Store","branchId":"br-1"}}],"branches":[],"products":[{{"id":"pr-1","sku":"SKU-1","name":"Rice","unit":"kg","trackingMode":"none"}}],"record":{{"sourceKind":"pos-initial-physical-stock-count","id":"cnt-1","number":"CNT-1","status":"draft","version":2,"countDate":"2026-12-18","reason":"Opening count","warehouseId":"wh-1","warehouseName":"Store","productId":"pr-1","sku":"SKU-1","productName":"Rice","unit":"kg","trackingMode":"none","countedQuantity":"10","countedValue":"500","unitCost":"50","lots":[],"journalId":null,"canSubmit":true,"canApprove":false,"canPost":false,"canReject":false,"canCancel":true,"decisions":[]}}}}}}"#
    );
    let rec = Rec::new(200, &allowed);
    let port = http(rec.clone());
    let page = run(port.get_initial_record("cnt-1")).expect("own tenant initial count");
    assert_eq!(page.company_id, "co1");
    assert_eq!(page.sel_warehouse, "wh-1");
    let record = page.record.expect("some record");
    assert_eq!(record.id, "cnt-1");
    assert_eq!(record.number, "CNT-1");
    assert_eq!(record.status, "draft");
    assert!(record.can_submit);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0]
        .1
        .contains("/api/v1/holdings/acme/pos/initial-physical-stock/cnt-1"));
    let foreign = allowed.replace(r#""co1""#, r#""co9""#);
    assert_ne!(foreign, allowed);
    let port = http(Rec::new(200, &foreign));
    assert_eq!(
        run(port.get_initial_record("cnt-1")).expect_err("foreign company initial count must fail"),
        PosError::Unavailable("workspace company mismatch".to_owned())
    );
    let port = http(Rec::new(200, &allowed));
    assert_eq!(
        run(port.get_initial_record("cnt-9")).expect_err("wrong count id must fail"),
        PosError::Unavailable("initial count mismatch".to_owned())
    );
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
    assert!(!refund_review_landed(&ticket, &held));
    ticket.refunds = Vec::new();
    assert!(!refund_review_landed(&ticket, &held));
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
fn return_retry_after_uncertain_failure_keeps_selection_and_nonce() {
    let (completed, _) = make_ticket("completed", "delivered", true, 4);
    let picked = vec![("l1".to_owned(), 1500, true)];
    let held: RetAct = (
        4,
        "Damaged packaging".to_owned(),
        picked.clone(),
        Some("sh1".to_owned()),
        "nonce-ret-123".to_owned(),
        0,
    );
    assert_eq!(returnable_milli(&completed.lines[0]), 2000);
    assert_eq!(valid_return_lines(&completed, &picked), picked);
    assert!(valid_return_lines(&completed, &[("l1".to_owned(), 2001, true)]).is_empty());
    assert!(ret_uncertain(&PosError::Unavailable(
        "connection lost".to_owned()
    )));
    assert!(same_ret_intent(
        &held,
        4,
        "Damaged packaging",
        &picked,
        &held.3,
        held.5
    ));
    assert!(!ret_uncertain(&PosError::Forbidden));
    assert!(revoked(&PosError::Forbidden));
    let mut denied = completed.clone();
    denied.can_sell = false;
    assert_eq!(valid_return_lines(&denied, &picked), picked);
    assert!(!same_ret_intent(
        &held,
        4,
        "Damaged packaging",
        &[("l1".to_owned(), 1000, true)],
        &held.3,
        held.5
    ));
    assert!(!same_ret_intent(
        &held,
        4,
        "Wrong item",
        &picked,
        &held.3,
        held.5
    ));
    assert!(!same_ret_intent(
        &held,
        5,
        "Damaged packaging",
        &picked,
        &held.3,
        held.5
    ));
    assert!(!same_ret_intent(
        &held,
        4,
        "Damaged packaging",
        &picked,
        &None::<String>,
        held.5
    ));
    let body = r#"{"data":{"id":"rf1","saleId":"s1","state":"requested"},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    run(port.request_return(
        "s1",
        held.0,
        "  Damaged packaging  ",
        &held.2,
        held.3.as_deref(),
        &held.4,
    ))
    .expect("return request");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/refund.request"
    );
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0].0.contains(r#""reason":"Damaged packaging""#));
    assert!(calls[0].0.contains(r#""lineId":"l1""#));
    assert!(calls[0].0.contains(r#""quantityMilli":1500"#));
    assert!(calls[0].0.contains(r#""restock":true"#));
    assert!(calls[0].0.contains(r#""payoutShiftId":"sh1""#));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("nonce-ret-123"));
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port.request_return(
        "s1",
        held.0,
        "Damaged packaging",
        &held.2,
        held.3.as_deref(),
        &held.4,
    ))
    .expect("retry return request");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some("nonce-ret-123")
    );
    let local_rec = CmdRec::new(200, body);
    let local_port = cmd_http(local_rec.clone());
    assert_eq!(
        run(local_port.request_return(
            "s1",
            held.0,
            "Damaged packaging",
            &held.2,
            held.3.as_deref(),
            "",
        )),
        Err(PosError::Invalid("Review the return reference.".to_owned()))
    );
    assert!(local_rec.calls().is_empty());
}

#[test]
fn advance_refund_ready_and_reconciled_bind_paid_amount() {
    let (mut ticket, _) = make_ticket("payment_pending", "draft", true, 2);
    ticket.payments = vec![Pay {
        state: "succeeded".to_owned(),
        method: "cash".to_owned(),
        amount_minor: 10000,
        refunded_minor: 2500,
        id: "pay1".to_owned(),
        version: 1,
        payer_email: String::new(),
        checkout_url: String::new(),
        qr_data: String::new(),
        provider_confirmed: false,
    }];
    assert_eq!(advance_refund_minor("75.00"), Some(7500));
    assert_eq!(advance_refund_minor("0"), None);
    assert_eq!(advance_refund_minor("-5.00"), None);
    assert_eq!(advance_refund_minor("abc"), None);
    assert!(advance_refund_ready(&ticket, Some(7500)));
    assert!(!advance_refund_ready(&ticket, Some(7501)));
    assert!(!advance_refund_ready(&ticket, Some(0)));
    assert!(!advance_refund_ready(&ticket, None));
    ticket.sale.state = "completed".to_owned();
    assert!(!advance_refund_ready(&ticket, Some(7500)));
    ticket.sale.state = "payment_pending".to_owned();
    let held: RetAct = (
        2,
        "Customer cancelled".to_owned(),
        Vec::new(),
        Some("sh1".to_owned()),
        "nonce-adv-123".to_owned(),
        7500,
    );
    let mut landed = make_refund("requested", 1);
    landed.lines = Vec::new();
    landed.amount_minor = 7500;
    ticket.refunds = vec![landed];
    assert!(ret_reconciled(&ticket, &held));
    ticket.refunds[0].amount_minor = 1000;
    assert!(!ret_reconciled(&ticket, &held));
    ticket.refunds[0].amount_minor = 7500;
    ticket.refunds_known = false;
    assert!(!ret_reconciled(&ticket, &held));
}

#[test]
fn http_advance_refund_request_sends_amount_without_lines() {
    let body = r#"{"data":{"id":"rf2","saleId":"s1","state":"requested"},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    run(port.request_advance_refund(
        "s1",
        2,
        "  Customer cancelled  ",
        7500,
        Some("sh1"),
        "nonce-adv-123",
    ))
    .expect("advance refund request");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/refund.request"
    );
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""reason":"Customer cancelled""#));
    assert!(calls[0].0.contains(r#""lines":[]"#));
    assert!(calls[0].0.contains(r#""amountMinor":7500"#));
    assert!(calls[0].0.contains(r#""payoutShiftId":"sh1""#));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("nonce-adv-123"));
    let local_rec = CmdRec::new(200, body);
    let local_port = cmd_http(local_rec.clone());
    assert_eq!(
        run(local_port.request_advance_refund("s1", 2, "Customer cancelled", 0, None, "nonce-adv-123")),
        Err(PosError::Invalid("Review the advance refund amount.".to_owned()))
    );
    assert_eq!(
        run(local_port.request_advance_refund("s1", 2, "Customer cancelled", 7500, None, "")),
        Err(PosError::Invalid("Review the return reference.".to_owned()))
    );
    assert!(local_rec.calls().is_empty());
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

#[test]
fn http_retry_and_cancel_payment_wire_and_receipt() {
    let body = r#"{"data":{"id":"pay1","version":3,"queued":true,"operation":"payment.retry"},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    run(port.retry_payment("pay1", 2, Some("  payer@example.com  "))).expect("retry payment");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/payment.retry"
    );
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""id":"pay1""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""payerEmail":"payer@example.com""#));
    let key = command_key("pos.payment.retry", &["pay1", "2", "payer@example.com"]);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let replay_rec = CmdRec::new(200, body);
    let replay_port = cmd_http(replay_rec.clone());
    run(replay_port.retry_payment("pay1", 2, Some("payer@example.com"))).expect("retry replay");
    assert_eq!(
        header(&replay_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    let bare_rec = CmdRec::new(200, body);
    let bare_port = cmd_http(bare_rec.clone());
    run(bare_port.retry_payment("pay1", 2, None)).expect("retry without email");
    let bare_calls = bare_rec.calls();
    assert_eq!(bare_calls.len(), 1);
    assert!(!bare_calls[0].0.contains("payerEmail"));
    let bare_key = command_key("pos.payment.retry", &["pay1", "2", ""]);
    assert_eq!(
        header(&bare_calls[0].2, "idempotency-key"),
        Some(bare_key.as_str())
    );
    let blank_rec = CmdRec::new(200, body);
    let blank_port = cmd_http(blank_rec.clone());
    run(blank_port.retry_payment("pay1", 2, Some("   "))).expect("retry with blank email");
    assert!(!blank_rec.calls()[0].0.contains("payerEmail"));
    assert_eq!(
        header(&blank_rec.calls()[0].2, "idempotency-key"),
        Some(bare_key.as_str())
    );
    let cancel_rec = CmdRec::new(
        200,
        r#"{"data":{"id":"pay1","version":3,"queued":true,"operation":"payment.cancel"},"context":{}}"#,
    );
    let cancel_port = cmd_http(cancel_rec.clone());
    run(cancel_port.cancel_payment("pay1", 2)).expect("cancel payment");
    let cancel_calls = cancel_rec.calls();
    assert_eq!(cancel_calls.len(), 1);
    assert_eq!(
        cancel_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/payment.cancel"
    );
    assert!(cancel_calls[0].0.contains(r#""id":"pay1""#));
    assert!(cancel_calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(!cancel_calls[0].0.contains("payerEmail"));
    let cancel_key = command_key("pos.payment.cancel", &["pay1", "2"]);
    assert_eq!(
        header(&cancel_calls[0].2, "idempotency-key"),
        Some(cancel_key.as_str())
    );
    let mismatch = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"pay2","version":3,"queued":true,"operation":"payment.retry"},"context":{}}"#,
    ));
    assert_eq!(
        run(mismatch.retry_payment("pay1", 2, None))
            .expect_err("mismatched retry receipt must fail"),
        PosError::Unavailable("payment receipt mismatch".to_owned())
    );
    assert_eq!(
        run(mismatch.cancel_payment("pay1", 2))
            .expect_err("mismatched cancel receipt must fail"),
        PosError::Unavailable("payment receipt mismatch".to_owned())
    );
    let local_rec = CmdRec::new(200, "{}");
    let local_port = cmd_http(local_rec.clone());
    assert_eq!(
        run(local_port.retry_payment("", 2, None)).expect_err("empty payment must fail"),
        PosError::Invalid("Review the payment.".to_owned())
    );
    assert_eq!(
        run(local_port.retry_payment("pay1", 0, None)).expect_err("zero version must fail"),
        PosError::Invalid("Review the payment.".to_owned())
    );
    assert_eq!(
        run(local_port.retry_payment("pay1", 2, Some("not-an-email")))
            .expect_err("invalid email must fail"),
        PosError::Invalid("Enter a valid payer email.".to_owned())
    );
    assert_eq!(
        run(local_port.retry_payment("pay1", 2, Some("payer@example")))
            .expect_err("dotless email domain must fail"),
        PosError::Invalid("Enter a valid payer email.".to_owned())
    );
    assert_eq!(
        run(local_port.cancel_payment("", 2)).expect_err("empty payment must fail"),
        PosError::Invalid("Review the payment.".to_owned())
    );
    assert_eq!(
        run(local_port.cancel_payment("pay1", 0)).expect_err("zero version must fail"),
        PosError::Invalid("Review the payment.".to_owned())
    );
    assert!(local_rec.calls().is_empty());
    let denied = cmd_http(CmdRec::new(
        409,
        r#"{"error":{"code":"POS_PAYMENT_STALE","message":"Payment changed; refresh and try again."}}"#,
    ));
    assert_eq!(
        run(denied.cancel_payment("pay1", 2)).expect_err("stale cancel must fail"),
        PosError::Conflict("Payment changed; refresh and try again.".to_owned())
    );
    let mock = Mock::sample();
    assert_eq!(
        run(mock.retry_payment("pay1", 2, None)).expect_err("default retry must fail"),
        PosError::Unavailable(
            "Retrying the payment is not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.cancel_payment("pay1", 2)).expect_err("default cancel must fail"),
        PosError::Unavailable(
            "Cancelling the payment is not available on this connection.".to_owned()
        )
    );
}

fn make_shift(state: &str, version: i64) -> Shift {
    Shift {
        id: "sh1".to_owned(),
        register_id: "r1".to_owned(),
        register_name: "Counter 1".to_owned(),
        business_date: "2026-12-16".to_owned(),
        state: state.to_owned(),
        opening_minor: 10_000,
        counted_minor: None,
        expected_minor: None,
        variance_minor: None,
        tender_totals: Vec::new(),
        cash_expected_minor: None,
        version,
    }
}

fn make_movement(approved: bool) -> CashMovement {
    CashMovement {
        id: "m1".to_owned(),
        shift_id: "sh1".to_owned(),
        amount_minor: -2_500,
        reason: "Supplier refund".to_owned(),
        approved,
        created_at: 1_700_000_000_000,
    }
}

fn make_shift_page() -> ShiftPage {
    ShiftPage {
        items: vec![make_shift("open", 2)],
        next_cursor: None,
        registers: vec![Register {
            id: "r1".to_owned(),
            name: "Counter 1".to_owned(),
            active: true,
        }],
        movements: vec![make_movement(false)],
        can_sell: true,
        can_approve: true,
    }
}

#[test]
fn http_list_shifts_parses_registers_movements_permissions() {
    let rec = Rec::new(
        200,
        r#"{"data":{"companyId":"co1","shifts":[{"id":"sh1","register_id":"r1","register_name":"Counter 1","business_date":"2026-12-16","state":"closed","opening_minor":10000,"counted_minor":9900,"expected_minor":10000,"variance_minor":-100,"version":3}],"registers":[{"id":"r1","name":"Counter 1","active":true},{"id":"r2","name":"Lantern","active":false},{"id":"r3"}],"cashMovements":[{"id":"m1","shift_id":"sh1","amount_minor":-2500,"reason":"Supplier refund","approved_by":null,"created_at":1700000000000},{"id":"m2","shiftId":"sh1","amountMinor":5000,"reason":"Float top-up","approvedBy":"mgr1","createdAt":1700000060000}],"permissions":{"pos.sell":true,"pos.approve":false},"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_shifts()).expect("shift page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].register_id, "r1");
    assert_eq!(page.items[0].version, 3);
    assert_eq!(page.items[0].counted_minor, Some(9_900));
    assert_eq!(page.registers.len(), 3);
    assert!(page.registers[0].active);
    assert!(!page.registers[1].active);
    assert!(!page.registers[2].active);
    assert_eq!(page.registers[2].name, "r3");
    assert_eq!(page.movements.len(), 2);
    assert!(!page.movements[0].approved);
    assert!(page.movements[1].approved);
    assert_eq!(page.movements[1].amount_minor, 5_000);
    assert!(page.can_sell);
    assert!(!page.can_approve);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?tab=shifts"
    );
}

#[test]
fn http_list_shifts_malformed_register_and_missing_lists() {
    let rec = Rec::new(
        200,
        r#"{"data":{"companyId":"co1","shifts":[],"registers":[{"name":"No id"}],"cashMovements":[],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.list_shifts()).expect_err("register without id must fail"),
        PosError::Unavailable("malformed register".to_owned())
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"companyId":"co1","shifts":[{"id":"sh1","state":"open","opening_minor":1,"version":1}],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_shifts()).expect("missing optional lists stay empty");
    assert!(page.registers.is_empty());
    assert!(page.movements.is_empty());
    assert!(!page.can_sell);
    assert!(!page.can_approve);
}

#[test]
fn http_list_tables_scoped_request_and_company_denial() {
    let matching = r#"{"data":{"companyId":"co1","registers":[{"id":"r1","name":"Counter 1"}],"tables":[{"id":"t1","name":"T01","register_id":"r1","seats":4}],"sales":[{"id":"s9","number":"S-9","table_id":"t1","state":"open"}],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchSlug":"bkk","userId":"user-1"}}"#;
    let rec = Rec::new(200, matching);
    let port = http(rec.clone());
    let tables = run(port.list_tables()).expect("matching tables");
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].id, "t1");
    assert_eq!(tables[0].register_name, "Counter 1");
    assert_eq!(tables[0].seats, 4);
    assert_eq!(tables[0].occupied_sale.as_deref(), Some("s9"));
    assert_eq!(tables[0].occupied_number, "S-9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/front-workspace"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(200, &matching.replace("\"co1\"", "\"co9\""));
    let port = http(rec.clone());
    assert_eq!(
        run(port.list_tables()).expect_err("other company must fail"),
        PosError::Unavailable("workspace company mismatch".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_tables()).expect_err("denied must fail"),
        PosError::Forbidden
    );
}

#[test]
fn http_open_shift_posts_and_receipts() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"sh9"},"context":{}}"#);
    let port = cmd_http(rec.clone());
    assert_eq!(run(port.open_shift("r1", 5_000)).expect("opened"), "sh9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/shift.open"
    );
    assert!(calls[0].0.contains(r#""registerId":"r1""#));
    assert!(calls[0].0.contains(r#""openingMinor":5000"#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(command_key("pos.shift.open", &["r1", "5000"]).as_str())
    );
    let port = cmd_http(CmdRec::new(200, r#"{"data":{},"context":{}}"#));
    assert_eq!(
        run(port.open_shift("r1", 0)).expect_err("empty receipt must fail"),
        PosError::Unavailable("cash session receipt mismatch".to_owned())
    );
    let rec = CmdRec::new(200, r#"{"data":{"id":"sh9"},"context":{}}"#);
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.open_shift("", 0)).expect_err("empty register must fail"),
        PosError::Invalid("register id is required".to_owned())
    );
    assert_eq!(
        run(port.open_shift("r1", -1)).expect_err("negative opening must fail"),
        PosError::Invalid("Review the opening cash.".to_owned())
    );
    assert_eq!(
        run(port.open_shift("r1", 100_000_000_000)).expect_err("huge opening must fail"),
        PosError::Invalid("Review the opening cash.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_close_shift_posts_and_receipts() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"sh1","version":3},"context":{}}"#);
    let port = cmd_http(rec.clone());
    run(port.close_shift("sh1", 2, 9_900, &[])).expect("closed");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/shift.close"
    );
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""countedMinor":9900"#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(command_key("pos.shift.close", &["sh1", "2", "9900"]).as_str())
    );
    for body in [
        r#"{"data":{"id":"sh1","version":9},"context":{}}"#,
        r#"{"data":{"id":"sh2","version":3},"context":{}}"#,
        r#"{"data":{"id":"sh1"},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(port.close_shift("sh1", 2, 9_900, &[])).expect_err("mismatched close receipt must fail"),
            PosError::Unavailable("sale receipt mismatch".to_owned())
        );
    }
    let rec = CmdRec::new(200, r#"{"data":{"id":"sh1","version":3},"context":{}}"#);
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.close_shift("", 2, 0, &[])).expect_err("empty shift must fail"),
        PosError::Invalid("shift id is required".to_owned())
    );
    assert_eq!(
        run(port.close_shift("sh1", 0, 0, &[])).expect_err("zero version must fail"),
        PosError::Invalid("shift version is required".to_owned())
    );
    assert_eq!(
        run(port.close_shift("sh1", 2, -5, &[])).expect_err("negative counted must fail"),
        PosError::Invalid("Review the counted cash.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_close_shift_with_denominations_posts_counts_and_receipts() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"sh1","version":3},"context":{}}"#);
    let port = cmd_http(rec.clone());
    run(port.close_shift("sh1", 2, 9_900, &[(5_000, 1), (200, 2), (500, 1), (2_000, 2)]))
        .expect("closed");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""countedMinor":9900"#));
    assert!(calls[0].0.contains(r#""denominations":{""#));
    assert!(calls[0].0.contains(r#""200":2"#));
    assert!(calls[0].0.contains(r#""500":1"#));
    assert!(calls[0].0.contains(r#""2000":2"#));
    assert!(calls[0].0.contains(r#""5000":1"#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(
            command_key("pos.shift.close", &["sh1", "2", "9900", "200:2,500:1,2000:2,5000:1"])
                .as_str()
        )
    );
    let rec = CmdRec::new(200, r#"{"data":{"id":"sh1","version":3},"context":{}}"#);
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.close_shift("sh1", 2, 9_900, &[(5_000, 1)]))
            .expect_err("short counts must fail"),
        PosError::Invalid("Denomination counts must match the counted amount.".to_owned())
    );
    assert_eq!(
        run(port.close_shift("sh1", 2, 30, &[(30, 1)]))
            .expect_err("unknown denomination must fail"),
        PosError::Invalid("Review the counted denominations.".to_owned())
    );
    assert_eq!(
        run(port.close_shift("sh1", 2, 25, &[(25, 100_001)]))
            .expect_err("over-limit count must fail"),
        PosError::Invalid("Review the counted denominations.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_review_shift_posts_and_receipts() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"sh1","version":4},"context":{}}"#);
    let port = cmd_http(rec.clone());
    run(port.review_shift("sh1", 3, "Count verified with manager"))
        .expect("reviewed");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/shift.review"
    );
    assert!(calls[0].0.contains(r#""reason":"Count verified with manager""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(
            command_key("pos.shift.review", &["sh1", "3", "Count verified with manager"]).as_str()
        )
    );
    let port = cmd_http(CmdRec::new(200, r#"{"data":{"id":"sh1","version":3},"context":{}}"#));
    assert_eq!(
        run(port.review_shift("sh1", 3, "Count verified with manager"))
            .expect_err("same-version review receipt must fail"),
        PosError::Unavailable("sale receipt mismatch".to_owned())
    );
    let rec = CmdRec::new(200, r#"{"data":{"id":"sh1","version":4},"context":{}}"#);
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.review_shift("sh1", 3, "  ab  ")).expect_err("short reason must fail locally"),
        PosError::Invalid("Enter a reason between 3 and 1000 characters.".to_owned())
    );
    assert_eq!(
        run(port.review_shift("", 3, "Count verified")).expect_err("empty shift must fail"),
        PosError::Invalid("shift id is required".to_owned())
    );
    assert_eq!(
        run(port.review_shift("sh1", 0, "Count verified")).expect_err("zero version must fail"),
        PosError::Invalid("shift version is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_cash_movement_posts_to_cash_route() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"m1"},"context":{}}"#);
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_cash_movement("sh1", 2, -2_500, "Supplier refund")).expect("recorded"),
        "m1"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/cash/create"
    );
    assert!(calls[0].0.contains(r#""id":"sh1""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""amountMinor":-2500"#));
    assert!(calls[0].0.contains(r#""reason":"Supplier refund""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(
            command_key("pos.cash.create", &["sh1", "2", "-2500", "Supplier refund"]).as_str()
        )
    );
    let port = cmd_http(CmdRec::new(200, r#"{"data":{},"context":{}}"#));
    assert_eq!(
        run(port.create_cash_movement("sh1", 2, 100, "Float top-up"))
            .expect_err("empty movement receipt must fail"),
        PosError::Unavailable("cash session receipt mismatch".to_owned())
    );
    let rec = CmdRec::new(200, r#"{"data":{"id":"m1"},"context":{}}"#);
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_cash_movement("sh1", 2, 0, "Float top-up"))
            .expect_err("zero amount must fail"),
        PosError::Invalid("Review the cash amount.".to_owned())
    );
    assert_eq!(
        run(port.create_cash_movement("sh1", 2, 100, "ab")).expect_err("short reason must fail"),
        PosError::Invalid("Enter a reason between 3 and 1000 characters.".to_owned())
    );
    assert_eq!(
        run(port.create_cash_movement("", 2, 100, "Float top-up"))
            .expect_err("empty shift must fail"),
        PosError::Invalid("shift id is required".to_owned())
    );
    assert_eq!(
        run(port.create_cash_movement("sh1", 0, 100, "Float top-up"))
            .expect_err("zero version must fail"),
        PosError::Invalid("shift version is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_approve_cash_movement_posts_and_receipts() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"sh1","version":3},"context":{}}"#);
    let port = cmd_http(rec.clone());
    run(port.approve_cash_movement("sh1", 2, "m1")).expect("approved");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/cash.approve"
    );
    assert!(calls[0].0.contains(r#""movementId":"m1""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(command_key("pos.cash.approve", &["sh1", "2", "m1"]).as_str())
    );
    let port = cmd_http(CmdRec::new(200, r#"{"data":{"id":"sh1","version":2},"context":{}}"#));
    assert_eq!(
        run(port.approve_cash_movement("sh1", 2, "m1"))
            .expect_err("same-version approve receipt must fail"),
        PosError::Unavailable("sale receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(403, r#"{"error":{"message":"no"}}"#));
    assert_eq!(
        run(port.approve_cash_movement("sh1", 2, "m1")).expect_err("forbidden must map"),
        PosError::Forbidden
    );
    let rec = CmdRec::new(200, r#"{"data":{"id":"sh1","version":3},"context":{}}"#);
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.approve_cash_movement("sh1", 2, "")).expect_err("empty movement must fail"),
        PosError::Invalid("cash movement id is required".to_owned())
    );
    assert_eq!(
        run(port.approve_cash_movement("", 2, "m1")).expect_err("empty shift must fail"),
        PosError::Invalid("shift id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_default_shift_port_fails_closed() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.open_shift("r1", 0)).expect_err("fabricated opening must fail"),
        PosError::Unavailable(
            "Opening a cash session is not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.close_shift("sh1", 1, 0, &[])).expect_err("fabricated close must fail"),
        PosError::Unavailable(
            "Closing the cash session is not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.review_shift("sh1", 1, "Count verified")).expect_err("fabricated review must fail"),
        PosError::Unavailable("Shift review is not available on this connection.".to_owned())
    );
    assert_eq!(
        run(mock.create_cash_movement("sh1", 1, 100, "Float top-up"))
            .expect_err("fabricated movement must fail"),
        PosError::Unavailable(
            "Cash movements are not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.approve_cash_movement("sh1", 1, "m1")).expect_err("fabricated approval must fail"),
        PosError::Unavailable("Cash approval is not available on this connection.".to_owned())
    );
}

#[test]
fn shift_helpers_gate_actions_by_role_and_state() {
    let page = make_shift_page();
    assert!(shift_can_open(&page));
    assert!(shift_can_close(&page, &make_shift("open", 1)));
    assert!(shift_can_move(&page, &make_shift("open", 1)));
    assert!(!shift_can_close(&page, &make_shift("closed", 1)));
    assert!(!shift_can_close(&page, &make_shift("open", 0)));
    assert!(shift_can_review(&page, &make_shift("closed", 1)));
    assert!(!shift_can_review(&page, &make_shift("open", 1)));
    assert!(!shift_can_review(&page, &make_shift("closed", 0)));
    assert!(movement_can_approve(&page, &make_shift("open", 1), &make_movement(false)));
    assert!(!movement_can_approve(&page, &make_shift("open", 1), &make_movement(true)));
    assert!(!movement_can_approve(&page, &make_shift("closed", 1), &make_movement(false)));
    let found = shift_movements(&page, "sh1");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "m1");
    assert!(shift_movements(&page, "gone").is_empty());
    let mut sell_only = make_shift_page();
    sell_only.can_approve = false;
    assert!(shift_can_open(&sell_only));
    assert!(!shift_can_review(&sell_only, &make_shift("closed", 1)));
    assert!(!movement_can_approve(&sell_only, &make_shift("open", 1), &make_movement(false)));
    let mut approve_only = make_shift_page();
    approve_only.can_sell = false;
    assert!(!shift_can_open(&approve_only));
    assert!(!shift_can_close(&approve_only, &make_shift("open", 1)));
    assert!(!shift_can_move(&approve_only, &make_shift("open", 1)));
    assert!(shift_can_review(&approve_only, &make_shift("closed", 1)));
    let mut neither = make_shift_page();
    neither.can_sell = false;
    neither.can_approve = false;
    assert!(!shift_can_open(&neither));
    assert!(!shift_can_review(&neither, &make_shift("closed", 1)));
}

#[test]
fn shift_text_and_landed_helpers() {
    assert_eq!(minor_from_text("0"), Some(0));
    assert_eq!(minor_from_text("0.00"), Some(0));
    assert_eq!(minor_from_text("12.3"), Some(1_230));
    assert_eq!(minor_from_text("12.34"), Some(1_234));
    assert_eq!(minor_from_text(" 12.34 "), Some(1_234));
    assert_eq!(minor_from_text("-2.50"), Some(-250));
    assert_eq!(minor_from_text("+5"), Some(500));
    assert_eq!(minor_from_text("10."), Some(1_000));
    assert_eq!(minor_from_text(""), None);
    assert_eq!(minor_from_text("abc"), None);
    assert_eq!(minor_from_text("1.234"), None);
    assert_eq!(minor_from_text("1,000"), None);
    assert_eq!(minor_from_text("-"), None);
    assert_eq!(minor_from_text("999999999999"), None);
    assert_eq!(minor_from_text("999999999999999999999"), None);
    assert!(cash_count_ok(minor_from_text("0")));
    assert!(cash_count_ok(minor_from_text("99.99")));
    assert!(!cash_count_ok(minor_from_text("-1")));
    assert!(!cash_count_ok(None));
    assert!(!cash_amount_ok(minor_from_text("0")));
    assert!(cash_amount_ok(minor_from_text("-0.01")));
    assert!(cash_amount_ok(minor_from_text("5")));
    assert!(!cash_amount_ok(None));
    assert!(!shift_reason_ok(""));
    assert!(!shift_reason_ok("ab"));
    assert!(shift_reason_ok("abc"));
    assert!(shift_reason_ok(&"x".repeat(1000)));
    assert!(!shift_reason_ok(&"x".repeat(1001)));
    assert_eq!(shift_done_text("open"), "Cash session opened.");
    assert_eq!(shift_done_text("close"), "Cash session closed.");
    assert_eq!(shift_done_text("review"), "Variance reviewed.");
    assert_eq!(shift_done_text("move"), "Cash movement requested.");
    assert_eq!(shift_done_text("approve"), "Cash movement approved.");
    assert_eq!(shift_done_text("other"), "Shift updated.");
    let mut page = make_shift_page();
    assert!(shift_act_landed(&page, &("sh1".to_owned(), 1)));
    assert!(!shift_act_landed(&page, &("sh1".to_owned(), 2)));
    assert!(shift_act_landed(&page, &("gone".to_owned(), 1)));
    assert!(open_landed(&page, "sh1"));
    assert!(!open_landed(&page, "gone"));
    assert!(open_recorded(&page, "r1", 10_000));
    assert!(!open_recorded(&page, "r1", 5_000));
    assert!(!open_recorded(&page, "r2", 10_000));
    assert!(movement_landed(&page, "m1"));
    assert!(!movement_landed(&page, "gone"));
    assert!(!movement_approved(&page, "m1"));
    assert!(movement_recorded(
        &page,
        &("sh1".to_owned(), 2, -2_500, "Supplier refund".to_owned())
    ));
    assert!(!movement_recorded(
        &page,
        &("sh1".to_owned(), 2, -100, "Supplier refund".to_owned())
    ));
    page.movements[0].approved = true;
    assert!(movement_approved(&page, "m1"));
    page.items[0].state = "closed".to_owned();
    assert!(!open_recorded(&page, "r1", 10_000));
}

#[test]
fn mock_default_create_and_add_fail_closed() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.create_sale("sh1", 1, "retail", None, "nonce-abc-123"))
            .expect_err("create must fail on the default port"),
        PosError::Unavailable(
            "Creating a sale is not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.add_line("s1", 1, "p1", 1000, 0, ""))
            .expect_err("add must fail on the default port"),
        PosError::Unavailable("Adding a line is not available on this connection.".to_owned())
    );
}

#[test]
fn http_create_sale_sends_nonce_key_and_parses_receipt() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let id = run(port.create_sale("sh1", 2, "dine_in", Some("THB"), "nonce-abc-123"))
        .expect("create");
    assert_eq!(id, "123e4567-e89b-42d3-a456-426614174000");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/sale.create"
    );
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""shiftId":"sh1""#));
    assert!(calls[0].0.contains(r#""guests":2"#));
    assert!(calls[0].0.contains(r#""serviceMode":"dine_in""#));
    assert!(calls[0].0.contains(r#""currency":"THB""#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("nonce-abc-123")
    );
    let retry_rec = CmdRec::new(
        200,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000"},"context":{}}"#,
    );
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port
        .create_sale("sh1", 2, "dine_in", Some("THB"), "nonce-abc-123"))
    .expect("retry create");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some("nonce-abc-123")
    );
    let plain_rec = CmdRec::new(
        200,
        r#"{"data":{"id":"223e4567-e89b-42d3-a456-426614174001"},"context":{}}"#,
    );
    let plain_port = cmd_http(plain_rec.clone());
    let plain = run(plain_port.create_sale("sh1", 1, "retail", None, "nonce-plain-1"))
        .expect("create without currency");
    assert_eq!(plain, "223e4567-e89b-42d3-a456-426614174001");
    assert!(!plain_rec.calls()[0].0.contains("currency"));
    let echoed_rec = CmdRec::new(
        200,
        r#"{"data":{"id":"323e4567-e89b-42d3-a456-426614174002","version":1,"state":"open","shiftId":"sh1","guests":2,"serviceMode":"dine_in","currency":"THB","nonce":"nonce-abc-123","saleId":"323e4567-e89b-42d3-a456-426614174002"},"context":{}}"#,
    );
    let echoed_port = cmd_http(echoed_rec.clone());
    let echoed = run(echoed_port.create_sale("sh1", 2, "dine_in", Some("THB"), "nonce-abc-123"))
        .expect("create with matching receipt echo");
    assert_eq!(echoed, "323e4567-e89b-42d3-a456-426614174002");
}

#[test]
fn http_create_sale_validation_and_receipt_fail_closed() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_sale("", 1, "retail", None, "nonce-abc-123"))
            .expect_err("empty shift must fail"),
        PosError::Invalid("shift id is required".to_owned())
    );
    assert_eq!(
        run(port.create_sale("sh1", 0, "retail", None, "nonce-abc-123"))
            .expect_err("zero guests must fail"),
        PosError::Invalid("Choose between 1 and 100 guests.".to_owned())
    );
    assert_eq!(
        run(port.create_sale("sh1", 101, "retail", None, "nonce-abc-123"))
            .expect_err("too many guests must fail"),
        PosError::Invalid("Choose between 1 and 100 guests.".to_owned())
    );
    assert_eq!(
        run(port.create_sale("sh1", 1, "catering", None, "nonce-abc-123"))
            .expect_err("bad mode must fail"),
        PosError::Invalid("Mode does not match the sales point.".to_owned())
    );
    for code in ["thb", "TH", "THB1", "TH1"] {
        assert_eq!(
            run(port.create_sale("sh1", 1, "retail", Some(code), "nonce-abc-123"))
                .expect_err("bad currency must fail"),
            PosError::Invalid("Review the POS currency.".to_owned())
        );
    }
    for nonce in ["", "has space", "tab\tkey"] {
        assert_eq!(
            run(port.create_sale("sh1", 1, "retail", None, nonce))
                .expect_err("bad nonce must fail"),
            PosError::Invalid("Review the sale reference.".to_owned())
        );
    }
    assert!(rec.calls().is_empty());
    for body in [
        r#"{"data":{},"context":{}}"#,
        r#"{"data":{"id":""},"context":{}}"#,
        r#"{"data":{"id":"s-other"},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","shiftId":"sh2"},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","shift_id":"sh2"},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","guests":2},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","guests":"1"},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","serviceMode":"dine_in"},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","currency":"usd"},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","nonce":"nonce-other"},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","idempotencyKey":"nonce-other"},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","saleId":"223e4567-e89b-42d3-a456-426614174001"},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","version":2},"context":{}}"#,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","state":"completed"},"context":{}}"#,
    ] {
        let bad = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(bad.create_sale("sh1", 1, "retail", None, "nonce-abc-123"))
                .expect_err("mismatched create receipt must fail"),
            PosError::Unavailable("sale creation receipt mismatch".to_owned())
        );
    }
    let wrong_currency = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"123e4567-e89b-42d3-a456-426614174000","currency":"USD"},"context":{}}"#,
    ));
    assert_eq!(
        run(wrong_currency.create_sale("sh1", 1, "retail", Some("THB"), "nonce-abc-123"))
            .expect_err("currency mismatched create receipt must fail"),
        PosError::Unavailable("sale creation receipt mismatch".to_owned())
    );
    let envelope = cmd_http(CmdRec::new(200, r#"{"context":{}}"#));
    assert_eq!(
        run(envelope.create_sale("sh1", 1, "retail", None, "nonce-abc-123"))
            .expect_err("missing envelope must fail"),
        PosError::Unavailable("missing data envelope".to_owned())
    );
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.create_sale("sh1", 1, "retail", None, "nonce-abc-123"))
            .expect_err("denied create must fail"),
        PosError::Forbidden
    );
    let down = cmd_http(CmdRec::down("connection refused"));
    assert_eq!(
        run(down.create_sale("sh1", 1, "retail", None, "nonce-abc-123"))
            .expect_err("transport create must fail"),
        PosError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_add_line_sends_idempotent_command() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"s1","version":3},"context":{}}"#);
    let port = cmd_http(rec.clone());
    run(port.add_line("s1", 2, "p1", 2000, 0, "")).expect("add line");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/sale.add"
    );
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""id":"s1""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""productId":"p1""#));
    assert!(calls[0].0.contains(r#""quantityMilli":2000"#));
    assert!(calls[0].0.contains(r#""discountMinor":0"#));
    assert!(calls[0].0.contains(r#""note":"""#));
    let key = command_key("pos.sale.add", &["s1", "2", "p1", "2000", "0", ""]);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(200, r#"{"data":{"id":"s1","version":3},"context":{}}"#);
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port.add_line("s1", 2, "p1", 2000, 0, "")).expect("retry add line");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_add_line_validation_and_receipt_fail_closed() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.add_line("", 1, "p1", 1000, 0, "")).expect_err("empty sale must fail"),
        PosError::Invalid("sale id is required".to_owned())
    );
    assert_eq!(
        run(port.add_line("s1", 1, "", 1000, 0, "")).expect_err("empty product must fail"),
        PosError::Invalid("product id is required".to_owned())
    );
    assert_eq!(
        run(port.add_line("s1", 0, "p1", 1000, 0, "")).expect_err("zero version must fail"),
        PosError::Invalid("ticket version is required".to_owned())
    );
    assert_eq!(
        run(port.add_line("s1", 1, "p1", 0, 0, "")).expect_err("zero quantity must fail"),
        PosError::Invalid("Review the line quantity.".to_owned())
    );
    assert_eq!(
        run(port.add_line("s1", 1, "p1", 1000, -1, ""))
            .expect_err("negative discount must fail"),
        PosError::Invalid("Review the line discount.".to_owned())
    );
    let long = "x".repeat(501);
    assert_eq!(
        run(port.add_line("s1", 1, "p1", 1000, 0, &long))
            .expect_err("long note must fail"),
        PosError::Invalid("Review the line note.".to_owned())
    );
    assert!(rec.calls().is_empty());
    for body in [
        r#"{"data":{"id":"s1","version":9},"context":{}}"#,
        r#"{"data":{"id":"s2","version":2},"context":{}}"#,
        r#"{"data":{"id":"s1"},"context":{}}"#,
    ] {
        let bad = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(bad.add_line("s1", 1, "p1", 1000, 0, ""))
                .expect_err("mismatched add receipt must fail"),
            PosError::Unavailable("sale receipt mismatch".to_owned())
        );
    }
}

#[test]
fn create_helpers_match_server_bounds() {
    assert_eq!(guests_from_text("1"), Some(1));
    assert_eq!(guests_from_text(" 12 "), Some(12));
    assert_eq!(guests_from_text("100"), Some(100));
    assert_eq!(guests_from_text(""), None);
    assert_eq!(guests_from_text("0"), None);
    assert_eq!(guests_from_text("101"), None);
    assert_eq!(guests_from_text("1.5"), None);
    assert_eq!(guests_from_text("+2"), None);
    assert_eq!(guests_from_text("two"), None);
    assert!(sale_mode_ok("retail"));
    assert!(sale_mode_ok("dine_in"));
    assert!(sale_mode_ok("takeaway"));
    assert!(!sale_mode_ok(""));
    assert!(!sale_mode_ok("Retail"));
    assert_eq!(sale_mode_label("retail"), "Retail");
    assert_eq!(sale_mode_label("dine_in"), "Dine in");
    assert_eq!(sale_mode_label("takeaway"), "Takeaway");
    assert_eq!(sale_mode_label("other"), "Sale");
    assert!(sale_currency_ok(""));
    assert!(sale_currency_ok("  "));
    assert!(sale_currency_ok("THB"));
    assert!(sale_currency_ok(" THB "));
    assert!(!sale_currency_ok("thb"));
    assert!(!sale_currency_ok("TH"));
    assert!(!sale_currency_ok("THB1"));
    let mut page = make_shift_page();
    page.items.push(make_shift("closed", 1));
    page.items[1].id = "sh2".to_owned();
    assert_eq!(open_shifts(&page).len(), 1);
    assert_eq!(open_shifts(&page)[0].id, "sh1");
    assert!(create_sale_ready(&page, "sh1", "1", "retail", ""));
    assert!(create_sale_ready(&page, "sh1", "4", "dine_in", "THB"));
    assert!(!create_sale_ready(&page, "sh2", "1", "retail", ""));
    assert!(!create_sale_ready(&page, "gone", "1", "retail", ""));
    assert!(!create_sale_ready(&page, "", "1", "retail", ""));
    assert!(!create_sale_ready(&page, "sh1", "0", "retail", ""));
    assert!(!create_sale_ready(&page, "sh1", "1", "catering", ""));
    assert!(!create_sale_ready(&page, "sh1", "1", "retail", "thb"));
    page.can_sell = false;
    assert!(!create_sale_ready(&page, "sh1", "1", "retail", ""));
    let held = (
        "sh1".to_owned(),
        2,
        "retail".to_owned(),
        None,
        "nonce-abc-123".to_owned(),
    );
    assert!(same_create_intent(
        &held,
        "sh1",
        2,
        "retail",
        &None::<String>
    ));
    assert!(!same_create_intent(
        &held,
        "sh1",
        3,
        "retail",
        &None::<String>
    ));
    assert!(!same_create_intent(
        &held,
        "sh1",
        2,
        "retail",
        &Some("THB".to_owned())
    ));
}

#[test]
fn create_lock_gates_on_uncertain_or_created() {
    let lost = PosError::Unavailable("connection lost".to_owned());
    let denied = PosError::Forbidden;
    let invalid = PosError::Invalid("Choose between 1 and 100 guests.".to_owned());
    assert!(!create_locked(false, None, false));
    assert!(!create_locked(false, Some(&lost), false));
    assert!(create_locked(true, Some(&lost), false));
    assert!(!create_locked(true, Some(&denied), false));
    assert!(!create_locked(true, Some(&invalid), false));
    assert!(!create_locked(true, None, false));
    assert!(create_locked(false, None, true));
    assert!(create_locked(true, Some(&denied), true));
    assert!(create_locked(false, Some(&lost), true));
}

#[test]
fn add_line_helpers_gate_and_land() {
    assert!(add_product_ok("p1"));
    assert!(add_product_ok("  p1  "));
    assert!(!add_product_ok(""));
    assert!(!add_product_ok("   "));
    assert!(add_product_ok(&"x".repeat(200)));
    assert!(!add_product_ok(&"x".repeat(201)));
    let (mut ticket, line) = make_ticket("open", "draft", true, 2);
    assert!(add_line_ready(&ticket, "p1", 1000, false));
    assert!(!add_line_ready(&ticket, "p1", 1000, true));
    assert!(!add_line_ready(&ticket, "", 1000, false));
    assert!(!add_line_ready(&ticket, "p1", 0, false));
    assert!(!add_line_ready(&ticket, "p1", 1_000_000_000, false));
    ticket.sale.state = "held".to_owned();
    assert!(add_line_ready(&ticket, "p1", 1000, false));
    ticket.sale.state = "completed".to_owned();
    assert!(!add_line_ready(&ticket, "p1", 1000, false));
    ticket.sale.state = "open".to_owned();
    ticket.can_sell = false;
    assert!(!add_line_ready(&ticket, "p1", 1000, false));
    ticket.can_sell = true;
    ticket.version = 0;
    assert!(!add_line_ready(&ticket, "p1", 1000, false));
    ticket.version = 2;
    let held = (
        "p1".to_owned(),
        1000,
        0,
        2,
        String::new(),
        vec!["l1".to_owned()],
    );
    assert!(!add_landed(&ticket, &held));
    ticket.version = 3;
    assert!(!add_landed(&ticket, &held));
    let mut added = line.clone();
    added.id = "l2".to_owned();
    ticket.lines.push(added);
    assert!(add_landed(&ticket, &held));
}

const DAY_REPORT_OK: &str = r#"{"data":{"companyId":"co1","branchId":"bkk","businessDate":"2026-12-17","currency":"THB","totals":{"bills":3,"grossMinor":107000,"discountMinor":7000,"salesMinor":100000,"taxMinor":7000,"refundMinor":1000,"refundTaxMinor":70,"netMinor":106000,"netTaxMinor":6930,"costMinor":40000,"wasteMinor":500,"cashVarianceMinor":-250,"roomChargeMinor":0,"received":{"cash":50000,"transfer":56000},"returned":{"cash":1000}},"blockers":[{"code":"OPEN_SALE","id":"s1","message":"Finish bill A1"}],"digest":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"},"context":{"companyId":"co1","permissions":{"finance.approve":false,"pos.approve":true,"pos.reports":true}}}"#;

const DAY_CLOSES_OK: &str = r#"{"rows":[{"id":"dc1","company_id":"co1","branch_id":"bkk","business_date":"2026-12-17","currency":"THB","state":"prepared","prepared_by":"u1","confirmed_by":null,"version":"1","snapshot_json":"{}"},{"id":"dc0","company_id":"co1","branch_id":"bkk","business_date":"2026-12-16","currency":"THB","state":"confirmed","prepared_by":"u1","confirmed_by":"u2","version":"2","snapshot_json":"{}"}]}"#;

#[test]
fn http_get_day_report_request_and_parse() {
    let rec = Rec::new(200, DAY_REPORT_OK);
    let port = http(rec.clone());
    let report = run(port.get_day_report("bkk", "2026-12-17"))
        .expect("day report read")
        .expect("report found");
    assert_eq!(report.company_id, "co1");
    assert_eq!(report.branch_id, "bkk");
    assert_eq!(report.business_date, "2026-12-17");
    assert_eq!(report.currency, "THB");
    assert_eq!(report.totals.bills, 3);
    assert_eq!(report.totals.gross_minor, 107_000);
    assert_eq!(report.totals.discount_minor, 7_000);
    assert_eq!(report.totals.sales_minor, 100_000);
    assert_eq!(report.totals.tax_minor, 7_000);
    assert_eq!(report.totals.refund_minor, 1_000);
    assert_eq!(report.totals.refund_tax_minor, 70);
    assert_eq!(report.totals.net_minor, 106_000);
    assert_eq!(report.totals.net_tax_minor, 6_930);
    assert_eq!(report.totals.cost_minor, 40_000);
    assert_eq!(report.totals.waste_minor, 500);
    assert_eq!(report.totals.cash_variance_minor, -250);
    assert_eq!(report.totals.room_charge_minor, 0);
    assert_eq!(report.totals.received.len(), 2);
    assert!(report.totals.received.contains(&("cash".to_owned(), 50_000)));
    assert!(report
        .totals
        .received
        .contains(&("transfer".to_owned(), 56_000)));
    assert_eq!(report.totals.returned, vec![("cash".to_owned(), 1_000)]);
    assert_eq!(report.blockers.len(), 1);
    assert_eq!(report.blockers[0].code, "OPEN_SALE");
    assert_eq!(report.blockers[0].id, "s1");
    assert_eq!(report.blockers[0].message, "Finish bill A1");
    assert_eq!(report.digest.len(), 64);
    assert!(report.can_prepare);
    assert!(!report.can_confirm);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/day-report?branch=bkk&date=2026-12-17"
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-company"),
        Some("co1")
    );
}

#[test]
fn http_get_day_report_malformed_fails_closed() {
    let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let cases: Vec<(String, PosError)> = vec![
        (
            r#"{"context":{}}"#.to_owned(),
            PosError::Unavailable("missing data envelope".to_owned()),
        ),
        (
            DAY_REPORT_OK.replace("\"branchId\":\"bkk\"", "\"branchId\":\"other\""),
            PosError::Unavailable("day report branch mismatch".to_owned()),
        ),
        (
            DAY_REPORT_OK.replace("\"2026-12-17\"", "\"2026-12-18\""),
            PosError::Unavailable("day report date mismatch".to_owned()),
        ),
        (
            DAY_REPORT_OK.replace("\"co1\"", "\"co9\""),
            PosError::Unavailable("day report company mismatch".to_owned()),
        ),
        (
            DAY_REPORT_OK.replace("\"THB\"", "\"thb\""),
            PosError::Unavailable("malformed day report currency".to_owned()),
        ),
        (
            DAY_REPORT_OK.replace("\"netMinor\":106000,", ""),
            PosError::Unavailable("malformed day totals".to_owned()),
        ),
        (
            DAY_REPORT_OK.replace("\"bills\":3", "\"bills\":\"3\""),
            PosError::Unavailable("malformed day totals".to_owned()),
        ),
        (
            DAY_REPORT_OK.replace(",\"message\":\"Finish bill A1\"", ""),
            PosError::Unavailable("malformed day blocker".to_owned()),
        ),
        (
            DAY_REPORT_OK.replace(
                "\"blockers\":[{\"code\":\"OPEN_SALE\",\"id\":\"s1\",\"message\":\"Finish bill A1\"}],",
                "",
            ),
            PosError::Unavailable("missing day blockers list".to_owned()),
        ),
        (
            DAY_REPORT_OK.replace(&format!("\"digest\":\"{digest}\""), "\"digest\":\"\""),
            PosError::Unavailable("malformed day report".to_owned()),
        ),
    ];
    for (body, want) in cases {
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.get_day_report("bkk", "2026-12-17")).expect_err("malformed report must fail"),
            want
        );
    }
}

#[test]
fn http_get_day_report_not_found_denied_and_down() {
    let missing = http(Rec::new(
        404,
        r#"{"error":{"code":"POS_NOT_FOUND","message":"Branch is outside the current workspace."}}"#,
    ));
    assert!(run(missing.get_day_report("bkk", "2026-12-17"))
        .expect("missing report stays none")
        .is_none());
    let denied = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.get_day_report("bkk", "2026-12-17")).expect_err("denied report must fail"),
        PosError::Forbidden
    );
    let signed_out = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(signed_out.get_day_report("bkk", "2026-12-17"))
            .expect_err("signed-out report must fail"),
        PosError::Unauthorized
    );
    let down = http(Rec::down("connection down"));
    assert_eq!(
        run(down.get_day_report("bkk", "2026-12-17")).expect_err("down report must fail"),
        PosError::Unavailable("connection down".to_owned())
    );
}

#[test]
fn http_list_day_closes_parse() {
    let rec = CmdRec::new(200, DAY_CLOSES_OK);
    let port = cmd_http(rec.clone());
    let page = run(port.list_day_closes()).expect("day closes");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.next_cursor, None);
    assert_eq!(page.items[0].id, "dc1");
    assert_eq!(page.items[0].company_id, "co1");
    assert_eq!(page.items[0].branch_id, "bkk");
    assert_eq!(page.items[0].business_date, "2026-12-17");
    assert_eq!(page.items[0].currency, "THB");
    assert_eq!(page.items[0].state, "prepared");
    assert_eq!(page.items[0].prepared_by, "u1");
    assert_eq!(page.items[0].confirmed_by, None);
    assert_eq!(page.items[0].version, 1);
    assert_eq!(page.items[1].id, "dc0");
    assert_eq!(page.items[1].state, "confirmed");
    assert_eq!(page.items[1].confirmed_by, Some("u2".to_owned()));
    assert_eq!(page.items[1].version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST {}");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/day-closes"
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-company"),
        Some("co1")
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
}

#[test]
fn http_list_day_closes_malformed_and_denied() {
    let cases: Vec<(String, PosError)> = vec![
        (
            r#"{"data":{}}"#.to_owned(),
            PosError::Unavailable("missing day closes list".to_owned()),
        ),
        (
            DAY_CLOSES_OK.replace("\"state\":\"prepared\"", "\"state\":\"open\""),
            PosError::Unavailable("malformed day close row".to_owned()),
        ),
        (
            DAY_CLOSES_OK.replace("\"version\":\"1\"", "\"version\":\"0\""),
            PosError::Unavailable("malformed day close row".to_owned()),
        ),
        (
            DAY_CLOSES_OK.replace("\"version\":\"1\"", "\"version\":\"x\""),
            PosError::Unavailable("malformed day close row".to_owned()),
        ),
        (
            DAY_CLOSES_OK.replace("\"2026-12-17\"", "\"2026-02-30\""),
            PosError::Unavailable("malformed day close row".to_owned()),
        ),
        (
            DAY_CLOSES_OK.replace("\"company_id\":\"co1\"", "\"company_id\":\"co9\""),
            PosError::Unavailable("malformed day close row".to_owned()),
        ),
    ];
    for (body, want) in cases {
        let port = cmd_http(CmdRec::new(200, &body));
        assert_eq!(
            run(port.list_day_closes()).expect_err("malformed closes must fail"),
            want
        );
    }
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.list_day_closes()).expect_err("denied closes must fail"),
        PosError::Forbidden
    );
    let down = cmd_http(CmdRec::down("connection down"));
    assert_eq!(
        run(down.list_day_closes()).expect_err("down closes must fail"),
        PosError::Unavailable("connection down".to_owned())
    );
}

#[test]
fn http_prepare_day_sends_keyed_command_and_replays() {
    let body = r#"{"data":{"id":"dc9","state":"prepared"},"context":{"companyId":"co1"}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.prepare_day("bkk", "2026-12-17")).expect("prepare day"),
        "dc9"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/day/prepare"
    );
    assert!(calls[0].0.contains(r#""branchId":"bkk""#));
    assert!(calls[0].0.contains(r#""businessDate":"2026-12-17""#));
    assert!(!calls[0].0.contains("expectedVersion"));
    let key = command_key("pos.day.prepare", &["bkk", "2026-12-17"]);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    assert_eq!(
        run(retry_port.prepare_day("bkk", "2026-12-17")).expect("replayed prepare"),
        "dc9"
    );
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    let other_rec = CmdRec::new(200, body);
    let other_port = cmd_http(other_rec.clone());
    run(other_port.prepare_day("bkk", "2026-12-18")).expect("other prepare");
    assert_ne!(
        header(&other_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_prepare_day_rejects_foreign_receipt_scope() {
    for (key, value) in [("companyId", "co2"), ("branchId", "chi"), ("businessDate", "2026-12-18")] {
        for source in ["context", "data"] {
            let mut body = serde_json::json!({"data":{"id":"dc9","state":"prepared"},"context":{}});
            body[source][key] = serde_json::json!(value);
            let port = cmd_http(CmdRec::new(200, &body.to_string()));
            assert_eq!(
                run(port.prepare_day("bkk", "2026-12-17")).unwrap_err(),
                PosError::Unavailable("receipt scope mismatch".to_owned())
            );
        }
    }
}

#[test]
fn http_prepare_day_validation_receipt_and_denied_fail_closed() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.prepare_day("", "2026-12-17")).expect_err("empty branch must fail locally"),
        PosError::Invalid("branch id is required".to_owned())
    );
    assert_eq!(
        run(port.prepare_day("bad branch", "2026-12-17"))
            .expect_err("branch shape must fail locally"),
        PosError::Invalid("Review the branch.".to_owned())
    );
    assert_eq!(
        run(port.prepare_day(&"b".repeat(201), "2026-12-17"))
            .expect_err("long branch must fail locally"),
        PosError::Invalid("Review the branch.".to_owned())
    );
    for date in ["", "2026-02-29", "2026-13-01", "17-12-2026"] {
        assert_eq!(
            run(port.prepare_day("bkk", date)).expect_err("bad date must fail locally"),
            PosError::Invalid("Review the business date.".to_owned())
        );
    }
    assert!(rec.calls().is_empty());
    for body in [
        r#"{"data":{"id":"dc9","state":"confirmed"},"context":{}}"#,
        r#"{"data":{"state":"prepared"},"context":{}}"#,
        r#"{"data":{"id":"dc9"},"context":{}}"#,
    ] {
        let bad = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(bad.prepare_day("bkk", "2026-12-17"))
                .expect_err("mismatched prepare receipt must fail"),
            PosError::Unavailable("day preparation receipt mismatch".to_owned())
        );
    }
    let no_envelope = cmd_http(CmdRec::new(200, r#"{"context":{}}"#));
    assert_eq!(
        run(no_envelope.prepare_day("bkk", "2026-12-17"))
            .expect_err("missing envelope must fail"),
        PosError::Unavailable("missing data envelope".to_owned())
    );
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.prepare_day("bkk", "2026-12-17")).expect_err("denied prepare must fail"),
        PosError::Forbidden
    );
    let closed = cmd_http(CmdRec::new(
        409,
        r#"{"error":{"code":"POS_DAY_CLOSED","message":"This business day is already prepared."}}"#,
    ));
    assert_eq!(
        run(closed.prepare_day("bkk", "2026-12-17")).expect_err("closed day must fail"),
        PosError::Conflict("This business day is already prepared.".to_owned())
    );
    let malformed = cmd_http(CmdRec::new(
        422,
        r#"{"error":{"code":"POS_DAY_COMMAND_INVALID","message":"Review the POS day-close fields."}}"#,
    ));
    assert_eq!(
        run(malformed.prepare_day("bkk", "2026-12-17"))
            .expect_err("malformed prepare must fail"),
        PosError::Invalid("Review the POS day-close fields.".to_owned())
    );
}

#[test]
fn http_confirm_day_sends_keyed_command_and_replays() {
    let body = r#"{"data":{"id":"dc1","state":"confirmed"},"context":{"companyId":"co1"}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    run(port.confirm_day("dc1", 1)).expect("confirm day");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/day/confirm"
    );
    assert!(calls[0].0.contains(r#""id":"dc1""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    let key = command_key("pos.day.confirm", &["dc1", "1"]);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port.confirm_day("dc1", 1)).expect("replayed confirm");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    let other_rec = CmdRec::new(200, body);
    let other_port = cmd_http(other_rec.clone());
    run(other_port.confirm_day("dc1", 2)).expect("other confirm");
    assert_eq!(
        header(&other_rec.calls()[0].2, "idempotency-key"),
        Some(command_key("pos.day.confirm", &["dc1", "2"]).as_str())
    );
}

#[test]
fn http_confirm_day_validation_receipt_and_denied_fail_closed() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.confirm_day("", 1)).expect_err("empty id must fail locally"),
        PosError::Invalid("day close id is required".to_owned())
    );
    assert_eq!(
        run(port.confirm_day(&"d".repeat(201), 1))
            .expect_err("long id must fail locally"),
        PosError::Invalid("day close id is required".to_owned())
    );
    assert_eq!(
        run(port.confirm_day("dc1", 0)).expect_err("zero version must fail locally"),
        PosError::Invalid("day close version is required".to_owned())
    );
    assert_eq!(
        run(port.confirm_day("dc1", -1)).expect_err("negative version must fail locally"),
        PosError::Invalid("day close version is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    for body in [
        r#"{"data":{"id":"dc2","state":"confirmed"},"context":{}}"#,
        r#"{"data":{"id":"dc1","state":"prepared"},"context":{}}"#,
    ] {
        let bad = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(bad.confirm_day("dc1", 1))
                .expect_err("mismatched confirm receipt must fail"),
            PosError::Unavailable("day confirmation receipt mismatch".to_owned())
        );
    }
    let no_envelope = cmd_http(CmdRec::new(200, r#"{"context":{}}"#));
    assert_eq!(
        run(no_envelope.confirm_day("dc1", 1)).expect_err("missing envelope must fail"),
        PosError::Unavailable("missing data envelope".to_owned())
    );
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.confirm_day("dc1", 1)).expect_err("denied confirm must fail"),
        PosError::Forbidden
    );
    let signed_out = cmd_http(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(signed_out.confirm_day("dc1", 1)).expect_err("signed-out confirm must fail"),
        PosError::Unauthorized
    );
    let conflict = cmd_http(CmdRec::new(
        409,
        r#"{"error":{"code":"POS_VERSION_CONFLICT","message":"Reload the current close."}}"#,
    ));
    assert_eq!(
        run(conflict.confirm_day("dc1", 1)).expect_err("stale confirm must fail"),
        PosError::Conflict("Reload the current close.".to_owned())
    );
}

fn make_day_totals() -> DayTotals {
    DayTotals {
        bills: 3,
        gross_minor: 107_000,
        discount_minor: 7_000,
        sales_minor: 100_000,
        tax_minor: 7_000,
        refund_minor: 1_000,
        refund_tax_minor: 70,
        net_minor: 106_000,
        net_tax_minor: 6_930,
        cost_minor: 40_000,
        waste_minor: 500,
        cash_variance_minor: -250,
        room_charge_minor: 0,
        received: vec![("cash".to_owned(), 50_000)],
        returned: Vec::new(),
    }
}

fn make_day_report(can_prepare: bool, can_confirm: bool, blocked: bool) -> DayReport {
    DayReport {
        company_id: "co1".to_owned(),
        branch_id: "bkk".to_owned(),
        business_date: "2026-12-17".to_owned(),
        currency: "THB".to_owned(),
        totals: make_day_totals(),
        blockers: if blocked {
            vec![DayBlocker {
                code: "OPEN_SALE".to_owned(),
                id: "s1".to_owned(),
                message: "Finish bill A1".to_owned(),
            }]
        } else {
            Vec::new()
        },
        digest: "d".repeat(64),
        can_prepare,
        can_confirm,
    }
}

fn make_day_close(id: &str, branch: &str, date: &str, state: &str, version: i64) -> DayClose {
    DayClose {
        id: id.to_owned(),
        company_id: "co1".to_owned(),
        branch_id: branch.to_owned(),
        business_date: date.to_owned(),
        currency: "THB".to_owned(),
        state: state.to_owned(),
        prepared_by: "u1".to_owned(),
        confirmed_by: if state == "confirmed" {
            Some("u2".to_owned())
        } else {
            None
        },
        version,
    }
}

#[test]
fn mock_default_day_port_fails_closed() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.get_day_report("bkk", "2026-12-17"))
            .expect_err("fabricated report must fail"),
        PosError::Unavailable("Day report is unavailable in this port.".to_owned())
    );
    assert_eq!(
        run(mock.list_day_closes()).expect_err("fabricated closes must fail"),
        PosError::Unavailable("Day closes are unavailable in this port.".to_owned())
    );
    assert_eq!(
        run(mock.prepare_day("bkk", "2026-12-17")).expect_err("fabricated prepare must fail"),
        PosError::Unavailable(
            "Preparing the day close is not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.confirm_day("dc1", 1)).expect_err("fabricated confirm must fail"),
        PosError::Unavailable(
            "Confirming the day close is not available on this connection.".to_owned()
        )
    );
}

#[test]
fn day_helpers_gate_and_land() {
    assert!(day_branch_ok("bkk"));
    assert!(day_branch_ok("  bkk  "));
    assert!(day_branch_ok("a.b-c_d:1"));
    assert!(!day_branch_ok(""));
    assert!(!day_branch_ok("   "));
    assert!(!day_branch_ok("bad branch"));
    assert!(!day_branch_ok("bad!"));
    assert!(day_branch_ok(&"x".repeat(200)));
    assert!(!day_branch_ok(&"x".repeat(201)));
    assert!(day_date_ok("2026-12-17"));
    assert!(day_date_ok(" 2026-12-17 "));
    assert!(day_date_ok("2024-02-29"));
    assert!(day_date_ok("2000-02-29"));
    assert!(!day_date_ok("1900-02-29"));
    assert!(!day_date_ok("2026-02-29"));
    assert!(!day_date_ok("2026-04-31"));
    assert!(!day_date_ok("2026-13-01"));
    assert!(!day_date_ok("2026-00-10"));
    assert!(!day_date_ok("2026-01-00"));
    assert!(!day_date_ok("2026-1-01"));
    assert!(!day_date_ok("20260101"));
    assert!(!day_date_ok(""));
    assert!(day_load_ready("bkk", "2026-12-17"));
    assert!(!day_load_ready("", "2026-12-17"));
    assert!(!day_load_ready("bkk", "x"));
    let page = DayClosePage {
        items: vec![
            make_day_close("dc1", "bkk", "2026-12-17", "prepared", 1),
            make_day_close("dc0", "bkk", "2026-12-16", "confirmed", 2),
            make_day_close("dc2", "other", "2026-12-17", "prepared", 1),
        ],
        next_cursor: None,
    };
    assert_eq!(
        day_close_for(&page, "bkk", "2026-12-17").map(|close| close.id.as_str()),
        Some("dc1")
    );
    assert_eq!(
        day_close_for(&page, " bkk ", " 2026-12-17 ").map(|close| close.id.as_str()),
        Some("dc1")
    );
    assert_eq!(
        day_close_for(&page, "other", "2026-12-17").map(|close| close.id.as_str()),
        Some("dc2")
    );
    assert!(day_close_for(&page, "bkk", "2026-12-18").is_none());
    assert_eq!(day_recent_closes(&page).len(), 3);
    let many = DayClosePage {
        items: (0..12)
            .map(|index| {
                make_day_close(&format!("dc{index}"), "bkk", "2026-12-17", "prepared", 1)
            })
            .collect(),
        next_cursor: None,
    };
    assert_eq!(day_recent_closes(&many).len(), 10);
    let open = make_day_report(true, false, false);
    let blocked = make_day_report(true, false, true);
    let no_role = make_day_report(false, false, false);
    assert!(day_can_prepare(&open, None));
    assert!(!day_can_prepare(&blocked, None));
    assert!(!day_can_prepare(&no_role, None));
    assert!(!day_can_prepare(
        &open,
        Some(&make_day_close("dc1", "bkk", "2026-12-17", "prepared", 1))
    ));
    let finance = make_day_report(false, true, false);
    assert!(day_can_confirm(
        &finance,
        &make_day_close("dc1", "bkk", "2026-12-17", "prepared", 1)
    ));
    assert!(!day_can_confirm(
        &finance,
        &make_day_close("dc1", "bkk", "2026-12-17", "confirmed", 2)
    ));
    assert!(!day_can_confirm(
        &finance,
        &make_day_close("dc1", "bkk", "2026-12-17", "prepared", 0)
    ));
    assert!(!day_can_confirm(
        &open,
        &make_day_close("dc1", "bkk", "2026-12-17", "prepared", 1)
    ));
    assert_eq!(
        day_state_label("prepared"),
        "Prepared · awaiting finance confirmation"
    );
    assert_eq!(day_state_label("confirmed"), "Confirmed");
    assert_eq!(day_state_label(""), "Unknown status");
    assert_eq!(day_state_label("open"), "open");
    assert!(day_prep_landed(
        &page,
        &("bkk".to_owned(), "2026-12-17".to_owned())
    ));
    assert!(!day_prep_landed(
        &page,
        &("bkk".to_owned(), "2026-12-18".to_owned())
    ));
    assert!(!day_conf_landed(&page, &("dc1".to_owned(), 1)));
    let mut landed = page.clone();
    landed.items[0].state = "confirmed".to_owned();
    landed.items[0].version = 2;
    assert!(day_conf_landed(&landed, &("dc1".to_owned(), 1)));
    assert!(!day_conf_landed(&landed, &("dc1".to_owned(), 2)));
    assert!(!day_conf_landed(&landed, &("missing".to_owned(), 1)));
    assert_eq!(day_done_text(true), "Day close prepared.");
    assert_eq!(day_done_text(false), "Day close confirmed.");
}

const SETTINGS_OK: &str = r#"{"data":{"companyId":"co1","userId":"u1","currency":"THB","timezone":"Asia/Bangkok","settingsVersion":4,"products":[{"id":"p1","company_id":"co1","sku":"SKU1","name":"Latte","unit":"cup","price_minor":4500,"tax_bps":700,"version":3,"barcode":"8850001","category":"Coffee","kind":"recipe","station":"Bar","recipe_json":"[{\"productId\":\"p-bean\",\"quantityMilli\":18000}]","modifiers_json":"[]","tax_inclusive":true,"enabled":true,"image_id":null,"schedule_json":"{}","register_ids_json":"[\"r1\"]","catalog_version":2,"configured":true},{"id":"p2","company_id":"co1","sku":"SKU2","name":"Beans","unit":"bag","price_minor":9000,"tax_bps":0,"version":1,"barcode":null,"category":"","kind":"stock","station":"Kitchen","recipe_json":"[]","modifiers_json":"[]","tax_inclusive":false,"enabled":false,"image_id":null,"schedule_json":"{}","register_ids_json":"[]","catalog_version":0,"configured":false}],"registers":[{"id":"r1","company_id":"co1","branch_id":"bkk","warehouse_id":"w1","name":"Counter 1","mode":"retail","active":true,"version":2,"warehouse_name":"Main warehouse"}]},"context":{"companyId":"co1","permissions":["pos.read","pos.configure"]}}"#;

fn sample_edit() -> CatalogEdit {
    CatalogEdit {
        product_id: "p1".to_owned(),
        expected_version: 2,
        kind: "recipe".to_owned(),
        station: "Bar".to_owned(),
        category: "Coffee".to_owned(),
        barcode: " 8850001 ".to_owned(),
        tax_inclusive: true,
        enabled: true,
        register_ids: Some(vec!["r1".to_owned()]),
        recipe_json: "[{\"productId\":\"p-bean\",\"quantityMilli\":18000}]".to_owned(),
        modifiers_json: "[]".to_owned(),
    }
}

fn make_settings_page(can_configure: bool, can_accounting: bool) -> SettingsPage {
    SettingsPage {
        company_id: "co1".to_owned(),
        currency: "THB".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        settings_version: 4,
        registers: vec![SettingsRegister {
            id: "r1".to_owned(),
            name: "Counter 1".to_owned(),
            mode: "retail".to_owned(),
            active: true,
            warehouse_id: "w1".to_owned(),
            warehouse_name: "Main warehouse".to_owned(),
            version: 2,
        }],
        items: vec![CatalogItem {
            id: "p1".to_owned(),
            name: "Latte".to_owned(),
            sku: "SKU1".to_owned(),
            kind: "recipe".to_owned(),
            station: "Bar".to_owned(),
            category: "Coffee".to_owned(),
            barcode: Some("8850001".to_owned()),
            tax_inclusive: true,
            enabled: true,
            configured: true,
            catalog_version: 2,
            recipe_json: "[{\"productId\":\"p-bean\",\"quantityMilli\":18000}]".to_owned(),
            modifiers_json: "[]".to_owned(),
            register_ids: vec!["r1".to_owned()],
            price_minor: 4500,
            tax_bps: 700,
            product_version: 3,
        }],
        can_configure,
        can_accounting,
    }
}

#[test]
fn http_get_settings_request_and_parse() {
    let rec = Rec::new(200, SETTINGS_OK);
    let port = http(rec.clone());
    let page = run(port.get_settings()).expect("settings read");
    assert_eq!(page.company_id, "co1");
    assert_eq!(page.currency, "THB");
    assert_eq!(page.timezone, "Asia/Bangkok");
    assert_eq!(page.settings_version, 4);
    assert!(page.can_configure);
    assert!(!page.can_accounting);
    assert_eq!(page.registers.len(), 1);
    assert_eq!(page.registers[0].id, "r1");
    assert_eq!(page.registers[0].name, "Counter 1");
    assert_eq!(page.registers[0].mode, "retail");
    assert_eq!(page.registers[0].warehouse_id, "w1");
    assert_eq!(page.registers[0].warehouse_name, "Main warehouse");
    assert_eq!(page.registers[0].version, 2);
    assert!(page.registers[0].active);
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "p1");
    assert_eq!(page.items[0].name, "Latte");
    assert_eq!(page.items[0].kind, "recipe");
    assert_eq!(page.items[0].station, "Bar");
    assert_eq!(page.items[0].barcode, Some("8850001".to_owned()));
    assert_eq!(page.items[0].catalog_version, 2);
    assert_eq!(page.items[0].register_ids, vec!["r1".to_owned()]);
    assert!(page.items[0].configured);
    assert_eq!(page.items[1].catalog_version, 0);
    assert_eq!(page.items[1].barcode, None);
    assert!(!page.items[1].configured);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/catalogue-settings"
    );
    let mapped = http(Rec::new(
        200,
        &SETTINGS_OK.replace(
            r#""permissions":["pos.read","pos.configure"]"#,
            r#""permissions":{"pos.configure":true}"#,
        ),
    ));
    assert!(run(mapped.get_settings()).expect("mapped perms").can_configure);
    let plain = http(Rec::new(
        200,
        &SETTINGS_OK.replace(r#""permissions":["pos.read","pos.configure"]"#, r#""permissions":[]"#),
    ));
    assert!(!run(plain.get_settings()).expect("plain perms").can_configure);
    let accounting = http(Rec::new(
        200,
        &SETTINGS_OK.replace(
            r#""permissions":["pos.read","pos.configure"]"#,
            r#""permissions":["pos.read","pos.accounting.prepare"]"#,
        ),
    ));
    let accounting_page = run(accounting.get_settings()).expect("accounting perms");
    assert!(accounting_page.can_accounting);
    assert!(!accounting_page.can_configure);
    let mapped_accounting = http(Rec::new(
        200,
        &SETTINGS_OK.replace(
            r#""permissions":["pos.read","pos.configure"]"#,
            r#""permissions":{"pos.accounting.prepare":true}"#,
        ),
    ));
    assert!(run(mapped_accounting.get_settings())
        .expect("mapped accounting perms")
        .can_accounting);
    assert!(!run(plain.get_settings()).expect("plain perms").can_accounting);
}

#[test]
fn http_get_settings_malformed_and_denied() {
    let cases: Vec<(String, PosError)> = vec![
        (
            r#"{"context":{}}"#.to_owned(),
            PosError::Unavailable("missing data envelope".to_owned()),
        ),
        (
            SETTINGS_OK.replace("\"kind\":\"recipe\"", "\"kind\":\"combo\""),
            PosError::Unavailable("malformed catalogue item".to_owned()),
        ),
        (
            SETTINGS_OK.replace("\"mode\":\"retail\"", "\"mode\":\"cafe\""),
            PosError::Unavailable("malformed sales point".to_owned()),
        ),
        (
            SETTINGS_OK.replace("\"co1\"", "\"co9\""),
            PosError::Unavailable("POS settings company mismatch".to_owned()),
        ),
        (
            SETTINGS_OK.replace("\"THB\"", "\"thb\""),
            PosError::Unavailable("malformed POS settings".to_owned()),
        ),
        (
            r#"{"data":{"companyId":"co1","currency":"THB","timezone":"Asia/Bangkok","settingsVersion":4,"registers":[]},"context":{}}"#.to_owned(),
            PosError::Unavailable("missing catalogue items list".to_owned()),
        ),
        (
            r#"{"data":{"companyId":"co1","currency":"THB","timezone":"Asia/Bangkok","settingsVersion":4,"products":[]},"context":{}}"#.to_owned(),
            PosError::Unavailable("missing sales points list".to_owned()),
        ),
    ];
    for (body, want) in cases {
        let port = http(Rec::new(200, &body));
        assert_eq!(run(port.get_settings()).expect_err("malformed settings must fail"), want);
    }
    let denied = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.get_settings()).expect_err("denied settings must fail"),
        PosError::Forbidden
    );
    let signed_out = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(signed_out.get_settings()).expect_err("signed-out settings must fail"),
        PosError::Unauthorized
    );
    let down = http(Rec::down("down"));
    assert_eq!(
        run(down.get_settings()).expect_err("transport settings must fail"),
        PosError::Unavailable("down".to_owned())
    );
}

#[test]
fn http_save_register_sends_keyed_command_and_replays() {
    let body = r#"{"data":{"id":"r1","version":3},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.save_register(Some("r1"), "w1", "Counter One", "retail", true, 2))
            .expect("save register"),
        "r1"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/register.save"
    );
    assert!(calls[0].0.contains(r#""id":"r1""#));
    assert!(calls[0].0.contains(r#""warehouseId":"w1""#));
    assert!(calls[0].0.contains(r#""name":"Counter One""#));
    assert!(calls[0].0.contains(r#""mode":"retail""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    let key = command_key(
        "pos.register.save",
        &["r1", "w1", "Counter One", "retail", "true", "2"],
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port
        .save_register(Some("r1"), "w1", "Counter One", "retail", true, 2))
    .expect("replayed register save");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    let create_rec = CmdRec::new(200, r#"{"data":{"id":"r9","version":1},"context":{}}"#);
    let create_port = cmd_http(create_rec.clone());
    assert_eq!(
        run(create_port.save_register(None, "w1", "Counter Two", "restaurant", true, 0))
            .expect("create register"),
        "r9"
    );
    let create_calls = create_rec.calls();
    assert!(!create_calls[0].0.contains(r#""id":"#));
    assert!(create_calls[0].0.contains(r#""expectedVersion":0"#));
    assert_eq!(
        header(&create_calls[0].2, "idempotency-key"),
        Some(
            command_key(
                "pos.register.save",
                &["", "w1", "Counter Two", "restaurant", "true", "0"],
            )
            .as_str()
        )
    );
}

#[test]
fn http_save_register_validation_receipt_and_denied_fail_closed() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let local: Vec<(Option<&str>, &str, &str, &str, bool, i64, PosError)> = vec![
        (
            Some(""),
            "w1",
            "Counter",
            "retail",
            true,
            1,
            PosError::Invalid("register id is required".to_owned()),
        ),
        (
            None,
            "",
            "Counter",
            "retail",
            true,
            0,
            PosError::Invalid("warehouse id is required".to_owned()),
        ),
        (
            None,
            "w1",
            "  ",
            "retail",
            true,
            0,
            PosError::Invalid("Review the sales point name.".to_owned()),
        ),
        (
            Some("r1"),
            "w1",
            "Counter",
            "cafe",
            true,
            1,
            PosError::Invalid("Review the sales point mode.".to_owned()),
        ),
        (
            Some("r1"),
            "w1",
            "Counter",
            "retail",
            true,
            -1,
            PosError::Invalid("Review the sales point version.".to_owned()),
        ),
        (
            None,
            "w1",
            "Counter",
            "retail",
            true,
            1,
            PosError::Invalid("Review the sales point version.".to_owned()),
        ),
        (
            Some("r1"),
            "w1",
            "Counter",
            "retail",
            true,
            0,
            PosError::Invalid("register version is required".to_owned()),
        ),
    ];
    for (id, warehouse, name, mode, active, version, want) in local {
        assert_eq!(
            run(port.save_register(id, warehouse, name, mode, active, version))
                .expect_err("invalid register must fail locally"),
            want
        );
    }
    assert_eq!(
        run(port.save_register(None, "w1", &"n".repeat(101), "retail", true, 0))
            .expect_err("long name must fail locally"),
        PosError::Invalid("Review the sales point name.".to_owned())
    );
    assert!(rec.calls().is_empty());
    for body in [
        r#"{"data":{"id":"r2","version":3},"context":{}}"#,
        r#"{"data":{"id":"r1","version":2},"context":{}}"#,
        r#"{"data":{"id":"r1"},"context":{}}"#,
        r#"{"data":{"version":3},"context":{}}"#,
    ] {
        let bad = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(bad.save_register(Some("r1"), "w1", "Counter One", "retail", true, 2))
                .expect_err("mismatched register receipt must fail"),
            PosError::Unavailable("sales point receipt mismatch".to_owned())
        );
    }
    let no_envelope = cmd_http(CmdRec::new(200, r#"{"context":{}}"#));
    assert_eq!(
        run(no_envelope.save_register(Some("r1"), "w1", "Counter One", "retail", true, 2))
            .expect_err("missing envelope must fail"),
        PosError::Unavailable("missing data envelope".to_owned())
    );
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.save_register(Some("r1"), "w1", "Counter One", "retail", true, 2))
            .expect_err("denied register save must fail"),
        PosError::Forbidden
    );
    let signed_out = cmd_http(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(signed_out.save_register(Some("r1"), "w1", "Counter One", "retail", true, 2))
            .expect_err("signed-out register save must fail"),
        PosError::Unauthorized
    );
}

#[test]
fn http_save_catalog_sends_keyed_command_and_replays() {
    let body = r#"{"data":{"id":"p1","version":3},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    let edit = sample_edit();
    run(port.save_catalog(&edit)).expect("save catalog");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/catalog.save"
    );
    assert!(calls[0].0.contains(r#""productId":"p1""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""barcode":"8850001""#));
    assert!(calls[0].0.contains(r#""kind":"recipe""#));
    assert!(calls[0].0.contains(r#""station":"Bar""#));
    assert!(calls[0].0.contains(r#""recipe":[{"productId":"p-bean","quantityMilli":18000}]"#));
    assert!(calls[0].0.contains(r#""registerIds":["r1"]"#));
    assert!(!calls[0].0.contains("imageId"));
    assert!(!calls[0].0.contains("priceMinor"));
    let key = command_key(
        "pos.catalog.save",
        &[
            "p1",
            "2",
            "recipe",
            "Bar",
            "Coffee",
            "8850001",
            "true",
            "true",
            "[{\"productId\":\"p-bean\",\"quantityMilli\":18000}]",
            "[]",
            "r1",
        ],
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port.save_catalog(&sample_edit())).expect("replayed catalog save");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    let mut moved = sample_edit();
    moved.station = "Kitchen".to_owned();
    let other_rec = CmdRec::new(200, body);
    let other_port = cmd_http(other_rec.clone());
    run(other_port.save_catalog(&moved)).expect("moved catalog save");
    assert_ne!(
        header(&other_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_save_catalog_validation_receipt_and_denied_fail_closed() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut cases: Vec<(CatalogEdit, PosError)> = Vec::new();
    let mut edit = sample_edit();
    edit.product_id = String::new();
    cases.push((edit, PosError::Invalid("product id is required".to_owned())));
    let mut edit = sample_edit();
    edit.expected_version = -1;
    cases.push((
        edit,
        PosError::Invalid("Review the catalogue version.".to_owned()),
    ));
    let mut edit = sample_edit();
    edit.kind = "combo".to_owned();
    cases.push((edit, PosError::Invalid("Review the menu kind.".to_owned())));
    let mut edit = sample_edit();
    edit.station = String::new();
    cases.push((
        edit,
        PosError::Invalid("Review the menu station.".to_owned()),
    ));
    let mut edit = sample_edit();
    edit.category = "c".repeat(101);
    cases.push((edit, PosError::Invalid("Review the menu labels.".to_owned())));
    let mut edit = sample_edit();
    edit.barcode = "b".repeat(101);
    cases.push((edit, PosError::Invalid("Review the menu labels.".to_owned())));
    let mut edit = sample_edit();
    edit.recipe_json = "not json".to_owned();
    cases.push((
        edit,
        PosError::Invalid("Review the recipe ingredients.".to_owned()),
    ));
    let mut edit = sample_edit();
    edit.recipe_json = "[]".to_owned();
    cases.push((
        edit,
        PosError::Invalid("Enter recipe ingredients.".to_owned()),
    ));
    let mut edit = sample_edit();
    edit.recipe_json = "[{\"productId\":\"p-bean\",\"quantityMilli\":0}]".to_owned();
    cases.push((
        edit,
        PosError::Invalid("Review the recipe ingredients.".to_owned()),
    ));
    let mut edit = sample_edit();
    edit.recipe_json = format!("[{}]", vec!["{}"; 51].join(","));
    cases.push((
        edit,
        PosError::Invalid("Review the recipe ingredients.".to_owned()),
    ));
    let mut edit = sample_edit();
    edit.modifiers_json = "not json".to_owned();
    cases.push((
        edit,
        PosError::Invalid("Review the menu options.".to_owned()),
    ));
    let mut edit = sample_edit();
    edit.modifiers_json = "{\"version\":1,\"groups\":[]}".to_owned();
    cases.push((
        edit,
        PosError::Invalid("Review the menu options.".to_owned()),
    ));
    let mut edit = sample_edit();
    edit.modifiers_json = format!("[{}]", vec!["{}"; 31].join(","));
    cases.push((
        edit,
        PosError::Invalid("Review the menu options.".to_owned()),
    ));
    let mut edit = sample_edit();
    edit.register_ids = Some(vec!["r1".to_owned(), "r1".to_owned()]);
    cases.push((
        edit,
        PosError::Invalid("Review the register selections.".to_owned()),
    ));
    let mut edit = sample_edit();
    edit.register_ids = Some((0..101).map(|index| format!("r{index}")).collect());
    cases.push((
        edit,
        PosError::Invalid("Review the register selections.".to_owned()),
    ));
    for (edit, want) in cases {
        assert_eq!(
            run(port.save_catalog(&edit)).expect_err("invalid catalog must fail locally"),
            want
        );
    }
    assert!(rec.calls().is_empty());
    for body in [
        r#"{"data":{"id":"p2","version":3},"context":{}}"#,
        r#"{"data":{"id":"p1","version":2},"context":{}}"#,
        r#"{"data":{"id":"p1"},"context":{}}"#,
    ] {
        let bad = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(bad.save_catalog(&sample_edit()))
                .expect_err("mismatched catalog receipt must fail"),
            PosError::Unavailable("catalogue receipt mismatch".to_owned())
        );
    }
    let no_envelope = cmd_http(CmdRec::new(200, r#"{"context":{}}"#));
    assert_eq!(
        run(no_envelope.save_catalog(&sample_edit())).expect_err("missing envelope must fail"),
        PosError::Unavailable("missing data envelope".to_owned())
    );
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.save_catalog(&sample_edit())).expect_err("denied catalog save must fail"),
        PosError::Forbidden
    );
}

#[test]
fn http_create_table_sends_keyed_command_and_replays() {
    let body = r#"{"data":{"id":"t1"},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    assert_eq!(run(port.create_table("r1", "Table 5", 4)).expect("create table"), "t1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/table.create"
    );
    assert!(calls[0].0.contains(r#""registerId":"r1""#));
    assert!(calls[0].0.contains(r#""name":"Table 5""#));
    assert!(calls[0].0.contains(r#""seats":4"#));
    let key = command_key("pos.table.create", &["r1", "Table 5", "4"]);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    assert_eq!(
        run(retry_port.create_table("r1", "Table 5", 4)).expect("replayed table create"),
        "t1"
    );
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    let other_rec = CmdRec::new(200, body);
    let other_port = cmd_http(other_rec.clone());
    run(other_port.create_table("r1", "Table 5", 6)).expect("other table create");
    assert_ne!(
        header(&other_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_create_table_validation_receipt_and_denied_fail_closed() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_table("", "Table 5", 4)).expect_err("empty register must fail locally"),
        PosError::Invalid("register id is required".to_owned())
    );
    assert_eq!(
        run(port.create_table("r1", "  ", 4)).expect_err("empty name must fail locally"),
        PosError::Invalid("Enter a table name between 1 and 40 characters.".to_owned())
    );
    assert_eq!(
        run(port.create_table("r1", &"t".repeat(41), 4))
            .expect_err("long name must fail locally"),
        PosError::Invalid("Enter a table name between 1 and 40 characters.".to_owned())
    );
    for seats in [0, 101, -1] {
        assert_eq!(
            run(port.create_table("r1", "Table 5", seats))
                .expect_err("bad seats must fail locally"),
            PosError::Invalid("Enter between 1 and 100 seats.".to_owned())
        );
    }
    assert!(rec.calls().is_empty());
    for body in [
        r#"{"data":{},"context":{}}"#,
        r#"{"data":{"version":1},"context":{}}"#,
    ] {
        let bad = cmd_http(CmdRec::new(200, body));
        assert_eq!(
            run(bad.create_table("r1", "Table 5", 4))
                .expect_err("mismatched table receipt must fail"),
            PosError::Unavailable("table receipt mismatch".to_owned())
        );
    }
    let no_envelope = cmd_http(CmdRec::new(200, r#"{"context":{}}"#));
    assert_eq!(
        run(no_envelope.create_table("r1", "Table 5", 4))
            .expect_err("missing envelope must fail"),
        PosError::Unavailable("missing data envelope".to_owned())
    );
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.create_table("r1", "Table 5", 4)).expect_err("denied table must fail"),
        PosError::Forbidden
    );
}

#[test]
fn mock_default_settings_port_fails_closed() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.get_settings()).expect_err("settings default must fail"),
        PosError::Unavailable("POS settings are unavailable in this port.".to_owned())
    );
    assert_eq!(
        run(mock.save_register(None, "w1", "Counter", "retail", true, 0))
            .expect_err("register default must fail"),
        PosError::Unavailable(
            "Saving the sales point is not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.save_catalog(&sample_edit())).expect_err("catalog default must fail"),
        PosError::Unavailable(
            "Saving the menu item is not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.create_table("r1", "Table 5", 4)).expect_err("table default must fail"),
        PosError::Unavailable(
            "Adding a table is not available on this connection.".to_owned()
        )
    );
}

#[test]
fn settings_helpers_gate_and_land() {
    let page = make_settings_page(true, true);
    let mut locked = make_settings_page(false, false);
    locked.registers[0].version = 3;
    locked.items[0].catalog_version = 3;
    assert_eq!(
        settings_register_pick(&page, "r1").map(|register| register.name.as_str()),
        Some("Counter 1")
    );
    assert_eq!(settings_register_pick(&page, "gone"), None);
    assert_eq!(
        settings_item_pick(&page, "p1").map(|item| item.catalog_version),
        Some(2)
    );
    assert_eq!(settings_item_pick(&page, "gone"), None);
    assert!(settings_mode_ok("retail"));
    assert!(settings_mode_ok("restaurant"));
    assert!(!settings_mode_ok("cafe"));
    assert!(settings_register_ready(&page, "w1", "Counter One", "retail"));
    assert!(!settings_register_ready(&page, "", "Counter One", "retail"));
    assert!(!settings_register_ready(&page, "w1", "  ", "retail"));
    assert!(!settings_register_ready(&page, "w1", "Counter One", "cafe"));
    assert!(!settings_register_ready(&locked, "w1", "Counter One", "retail"));
    let edit = sample_edit();
    assert!(catalog_ready(
        &page,
        &edit.kind,
        &edit.station,
        &edit.category,
        &edit.barcode,
        &edit.recipe_json,
        &edit.modifiers_json
    ));
    assert!(!catalog_ready(
        &page,
        "combo",
        &edit.station,
        &edit.category,
        &edit.barcode,
        &edit.recipe_json,
        &edit.modifiers_json
    ));
    assert!(!catalog_ready(
        &page,
        "recipe",
        &edit.station,
        &edit.category,
        &edit.barcode,
        "[]",
        &edit.modifiers_json
    ));
    assert!(!catalog_ready(
        &page,
        &edit.kind,
        "",
        &edit.category,
        &edit.barcode,
        &edit.recipe_json,
        &edit.modifiers_json
    ));
    assert!(!catalog_ready(
        &locked,
        &edit.kind,
        &edit.station,
        &edit.category,
        &edit.barcode,
        &edit.recipe_json,
        &edit.modifiers_json
    ));
    assert_eq!(seats_from_text("4"), Some(4));
    assert_eq!(seats_from_text(" 6 "), Some(6));
    assert_eq!(seats_from_text("0"), None);
    assert_eq!(seats_from_text("101"), None);
    assert_eq!(seats_from_text("four"), None);
    assert!(table_ready(&page, "r1", "Table 5", "4"));
    assert!(!table_ready(&page, "gone", "Table 5", "4"));
    assert!(!table_ready(&page, "r1", "Table 5", "0"));
    assert!(!table_ready(&locked, "r1", "Table 5", "4"));
    let reg_held: RegAct = (
        Some("r1".to_owned()),
        "w1".to_owned(),
        "Counter One".to_owned(),
        "retail".to_owned(),
        true,
        2,
    );
    assert!(!register_landed(&page, &reg_held));
    assert!(register_landed(&locked, &reg_held));
    let reg_new: RegAct = (
        None,
        "w1".to_owned(),
        "Counter 1".to_owned(),
        "retail".to_owned(),
        true,
        0,
    );
    assert!(register_landed(&page, &reg_new));
    assert!(!catalog_landed(&page, &edit));
    assert!(catalog_landed(&locked, &edit));
    assert_eq!(settings_done_text("register"), "Sales point saved.");
    assert_eq!(settings_done_text("catalog"), "Menu item saved.");
    assert_eq!(settings_done_text("table"), "Table added.");
}

#[test]
fn setup_form_affordance_by_duty() {
    let invalid = PosError::Invalid("POS_SETUP_REQUIRED".to_owned());
    let preparer_ops = make_ops_page(false, true);
    let configure_only_ops = make_ops_page(true, false);
    let both_ops = make_ops_page(true, true);
    let preparer_page = make_settings_page(false, true);
    let configure_page = make_settings_page(true, false);
    assert!(setup_form_shown(false, Some(&invalid)));
    assert!(setup_save_ready(None, None));
    assert!(setup_form_shown(false, Some(&PosError::Forbidden)));
    assert!(setup_save_ready(None, Some(&preparer_ops)));
    assert!(setup_save_ready(None, Some(&both_ops)));
    assert!(!setup_save_ready(None, Some(&configure_only_ops)));
    assert!(!setup_save_ready(Some(&configure_page), None));
    assert!(setup_save_ready(Some(&preparer_page), None));
    assert!(!setup_save_ready(Some(&preparer_page), Some(&configure_only_ops)));
    assert!(!setup_form_shown(true, Some(&invalid)));
    assert!(!setup_form_shown(true, Some(&PosError::Forbidden)));
    assert!(!setup_form_shown(false, None));
    assert!(!setup_form_shown(false, Some(&PosError::Unauthorized)));
    assert!(!setup_form_shown(false, Some(&PosError::NotFound)));
    assert!(!setup_form_shown(
        false,
        Some(&PosError::Conflict("x".to_owned()))
    ));
    assert!(!setup_form_shown(
        false,
        Some(&PosError::Unavailable("x".to_owned()))
    ));
    assert_eq!(
        settings_view_texts(&make_settings_page(true, true)),
        Vec::<&str>::new()
    );
    assert_eq!(
        settings_view_texts(&configure_page),
        vec!["Your role cannot change POS settings or the service policy."]
    );
    assert_eq!(
        settings_view_texts(&preparer_page),
        vec!["Your role cannot change sales points, menu items, operations settings or menu schedules."]
    );
    assert_eq!(
        settings_view_texts(&make_settings_page(false, false)),
        vec![
            "Your role cannot change sales points, menu items, operations settings or menu schedules.",
            "Your role cannot change POS settings or the service policy.",
        ]
    );
    let edit = sample_edit();
    assert!(settings_register_ready(
        &configure_page,
        "w1",
        "Counter One",
        "retail"
    ));
    assert!(!settings_register_ready(
        &preparer_page,
        "w1",
        "Counter One",
        "retail"
    ));
    assert!(catalog_ready(
        &configure_page,
        &edit.kind,
        &edit.station,
        &edit.category,
        &edit.barcode,
        &edit.recipe_json,
        &edit.modifiers_json
    ));
    assert!(!catalog_ready(
        &preparer_page,
        &edit.kind,
        &edit.station,
        &edit.category,
        &edit.barcode,
        &edit.recipe_json,
        &edit.modifiers_json
    ));
    assert!(table_ready(&configure_page, "r1", "Table 5", "4"));
    assert!(!table_ready(&preparer_page, "r1", "Table 5", "4"));
    assert!(ops_ready(&configure_only_ops, "750"));
    assert!(!ops_ready(&preparer_ops, "750"));
    assert!(schedules_ready(&configure_only_ops, SCHEDULES_OK));
    assert!(!schedules_ready(&preparer_ops, SCHEDULES_OK));
    assert!(policy_ready(
        &preparer_ops,
        true,
        "1800",
        "6",
        "700",
        "2.00",
        "acc-gratuity",
        "Menu note."
    ));
    assert!(!policy_ready(
        &configure_only_ops,
        true,
        "1800",
        "6",
        "700",
        "2.00",
        "acc-gratuity",
        "Menu note."
    ));
}

const POLICY_OK: &str = r#"{"version":1,"enabled":true,"rateBps":1800,"minimumGuests":6,"base":"net_items_excluding_tax","rounding":"half_up","dineInOnly":true,"taxBps":700,"taxInclusive":false,"revenueAccountId":"acc-gratuity","substitutionsEnabled":true,"substitutionPriceMinor":200,"demoDefault":false,"provenance":"Published menu gratuity note."}"#;
const SCHEDULES_OK: &str = r#"{"lunch":{"availableFromLocal":"10:00","availableUntilLocal":"14:00","daysOfWeek":["mon","tue","wed"]}}"#;

fn ops_body() -> String {
    format!(
        r#"{{"data":{{"companyId":"co1","settings":{{"company_id":"co1","enabled":true,"currency":"THB","timezone":"Asia/Bangkok","cashier_discount_bps":500,"catalogue_schedules_json":{},"service_policy_json":{},"version":4}},"permissions":{{"pos.configure":true,"pos.accounting.prepare":true}}}},"context":{{"companyId":"co1","permissions":["pos.read"]}}}}"#,
        serde_json::to_string(SCHEDULES_OK).expect("schedules json"),
        serde_json::to_string(POLICY_OK).expect("policy json")
    )
}

fn make_ops_page(can_configure: bool, can_accounting: bool) -> OpsPage {
    OpsPage {
        company_id: "co1".to_owned(),
        enabled: true,
        cashier_discount_bps: 500,
        schedules_json: SCHEDULES_OK.to_owned(),
        policy_json: POLICY_OK.to_owned(),
        version: 4,
        can_configure,
        can_accounting,
    }
}

fn sample_policy() -> ServicePolicy {
    ServicePolicy {
        enabled: true,
        rate_bps: 1800,
        minimum_guests: 6,
        base: "net_items_excluding_tax".to_owned(),
        rounding: "half_up".to_owned(),
        dine_in_only: true,
        tax_bps: 700,
        tax_inclusive: false,
        revenue_account_id: Some("acc-gratuity".to_owned()),
        substitutions_enabled: true,
        substitution_price_minor: 200,
        provenance: "Published menu gratuity note.".to_owned(),
    }
}

#[test]
fn http_get_ops_request_and_parse() {
    let rec = Rec::new(200, &ops_body());
    let port = http(rec.clone());
    let page = run(port.get_ops()).expect("ops read");
    assert_eq!(page.company_id, "co1");
    assert!(page.enabled);
    assert_eq!(page.cashier_discount_bps, 500);
    assert_eq!(page.schedules_json, SCHEDULES_OK);
    assert_eq!(page.policy_json, POLICY_OK);
    assert_eq!(page.version, 4);
    assert!(page.can_configure);
    assert!(page.can_accounting);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/backoffice-workspace?tab=settings"
    );
    let plain = http(Rec::new(
        200,
        &ops_body().replace(r#""pos.configure":true"#, r#""pos.configure":false"#),
    ));
    assert!(!run(plain.get_ops()).expect("plain ops").can_configure);
}

#[test]
fn http_get_ops_malformed_and_denied() {
    let cases: Vec<(String, PosError)> = vec![
        (
            r#"{"context":{}}"#.to_owned(),
            PosError::Unavailable("missing data envelope".to_owned()),
        ),
        (
            ops_body().replace(r#""cashier_discount_bps":500"#, r#""cashier_discount_bps":10001"#),
            PosError::Unavailable("malformed POS settings".to_owned()),
        ),
        (
            ops_body().replace("10:00", "25:00"),
            PosError::Unavailable("malformed menu schedules".to_owned()),
        ),
        (
            ops_body().replace(r#"\"rateBps\":1800"#, r#"\"rateBps\":-1"#),
            PosError::Unavailable("malformed service policy".to_owned()),
        ),
        (
            ops_body().replace(r#""co1""#, r#""co9""#),
            PosError::Unavailable("POS settings company mismatch".to_owned()),
        ),
    ];
    for (body, want) in cases {
        let port = http(Rec::new(200, &body));
        assert_eq!(run(port.get_ops()).expect_err("malformed ops must fail"), want);
    }
    let denied = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.get_ops()).expect_err("denied ops must fail"),
        PosError::Forbidden
    );
    let signed_out = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(signed_out.get_ops()).expect_err("signed-out ops must fail"),
        PosError::Unauthorized
    );
    let down = http(Rec::down("down"));
    assert_eq!(
        run(down.get_ops()).expect_err("transport ops must fail"),
        PosError::Unavailable("down".to_owned())
    );
}

#[test]
fn http_save_ops_sends_keyed_command_and_replays() {
    let body = r#"{"data":{"id":"co1","version":5},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    run(port.save_ops(true, 750, 4)).expect("save ops");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/settings.operations"
    );
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0].0.contains(r#""enabled":true"#));
    assert!(calls[0].0.contains(r#""cashierDiscountBps":750"#));
    let key = command_key("pos.settings.operations", &["true", "750", "4"]);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port.save_ops(true, 750, 4)).expect("replayed ops save");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_save_ops_validation_receipt_and_denied_fail_closed() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.save_ops(true, 10001, 4)).expect_err("discount bound must stay local"),
        PosError::Invalid("Review the cashier discount limit.".to_owned())
    );
    assert_eq!(
        run(port.save_ops(true, 750, 0)).expect_err("zero version must stay local"),
        PosError::Invalid("Review the settings version.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let off_version = http_cmd_body(r#"{"data":{"id":"co1","version":9},"context":{}}"#);
    assert_eq!(
        run(off_version.save_ops(true, 750, 4)).expect_err("receipt version must bind"),
        PosError::Unavailable("operations settings receipt mismatch".to_owned())
    );
    let wrong_company = http_cmd_body(r#"{"data":{"id":"co9","version":5},"context":{}}"#);
    assert_eq!(
        run(wrong_company.save_ops(true, 750, 4)).expect_err("receipt company must bind"),
        PosError::Unavailable("operations settings receipt mismatch".to_owned())
    );
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.save_ops(true, 750, 4)).expect_err("denied ops save must fail"),
        PosError::Forbidden
    );
    let down = cmd_http(CmdRec::down("down"));
    assert_eq!(
        run(down.save_ops(true, 750, 4)).expect_err("down ops save must fail"),
        PosError::Unavailable("down".to_owned())
    );
}

fn http_cmd_body(body: &str) -> HttpPosPort<CmdRec> {
    cmd_http(CmdRec::new(200, body))
}

fn setup_save() -> SettingsSave {
    SettingsSave {
        enabled: true,
        currency: "THB".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        cashier_discount_bps: 500,
        accounts: SETTINGS_ACCOUNT_KEYS
            .iter()
            .map(|key| (key.to_string(), format!("acc-{key}")))
            .collect(),
        expected_version: 0,
    }
}

#[test]
fn http_save_settings_sends_keyed_command_and_replays() {
    let body = r#"{"data":{"id":"co1","version":1,"state":"prepared"},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    run(port.save_settings(&setup_save())).expect("save settings");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/settings.save"
    );
    assert!(calls[0].0.contains(r#""expectedVersion":0"#));
    assert!(calls[0].0.contains(r#""currency":"THB""#));
    assert!(calls[0].0.contains(r#""cashierDiscountBps":500"#));
    assert!(calls[0].0.contains(r#""chartId":"acc-chartId""#));
    assert!(calls[0].0.contains(r#""cashDifference":"acc-cashDifference""#));
    let key = header(&calls[0].2, "idempotency-key").expect("key").to_owned();
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port.save_settings(&setup_save())).expect("replayed settings save");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_save_settings_validation_receipt_and_denied_fail_closed() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut bad_currency = setup_save();
    bad_currency.currency = "thb".to_owned();
    assert_eq!(
        run(port.save_settings(&bad_currency)).expect_err("currency must stay local"),
        PosError::Invalid("Review the POS settings.".to_owned())
    );
    let mut short_accounts = setup_save();
    short_accounts.accounts.pop();
    assert_eq!(
        run(port.save_settings(&short_accounts)).expect_err("accounts must stay local"),
        PosError::Invalid("Choose the POS accounts.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let wrong_state = http_cmd_body(
        r#"{"data":{"id":"co1","version":1,"state":"approved"},"context":{}}"#,
    );
    assert_eq!(
        run(wrong_state.save_settings(&setup_save())).expect_err("receipt state must bind"),
        PosError::Unavailable("POS settings receipt mismatch".to_owned())
    );
    let wrong_company = http_cmd_body(
        r#"{"data":{"id":"co9","version":1,"state":"prepared"},"context":{}}"#,
    );
    assert_eq!(
        run(wrong_company.save_settings(&setup_save()))
            .expect_err("receipt company must bind"),
        PosError::Unavailable("POS settings receipt mismatch".to_owned())
    );
    let extra_key = http_cmd_body(
        r#"{"data":{"id":"co1","version":1,"state":"prepared","extra":1},"context":{}}"#,
    );
    assert_eq!(
        run(extra_key.save_settings(&setup_save())).expect_err("receipt keys must bind"),
        PosError::Unavailable("POS settings receipt mismatch".to_owned())
    );
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.save_settings(&setup_save())).expect_err("denied settings save must fail"),
        PosError::Forbidden
    );
}

#[test]
fn settings_setup_ready_and_landed_bind_the_producer_form() {
    let save = setup_save();
    assert!(settings_setup_ready(
        &save.currency,
        &save.cashier_discount_bps.to_string(),
        &save.accounts,
    ));
    assert!(!settings_setup_ready(
        "thb",
        "500",
        &save.accounts,
    ));
    assert!(!settings_setup_ready("THB", "10001", &save.accounts));
    let mut missing = save.accounts.clone();
    missing.pop();
    assert!(!settings_setup_ready("THB", "500", &missing));
    let page = SettingsPage {
        company_id: "co1".to_owned(),
        currency: "THB".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        settings_version: 1,
        registers: Vec::new(),
        items: Vec::new(),
        can_configure: true,
        can_accounting: true,
    };
    assert!(settings_landed(&page, &save));
    let mut stale = page;
    stale.settings_version = 0;
    assert!(!settings_landed(&stale, &save));
    assert_eq!(settings_done_text("settings"), "POS settings saved.");
}

#[test]
fn http_save_schedules_sends_keyed_command_and_replays() {
    let body = r#"{"data":{"id":"co1","version":5},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    run(port.save_schedules(SCHEDULES_OK, 4)).expect("save schedules");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/settings.schedules"
    );
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0].0.contains(r#""availableFromLocal":"10:00""#));
    let key = command_key("pos.settings.schedules", &[SCHEDULES_OK, "4"]);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port.save_schedules(SCHEDULES_OK, 4)).expect("replayed schedules save");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_save_schedules_validation_receipt_and_denied_fail_closed() {
    let invalid = PosError::Invalid("Review the menu hours and weekdays.".to_owned());
    let cases = [
        "not json",
        r#"{"bad id":{}}"#,
        r#"{"lunch":{"availableFromLocal":"10:00","availableUntilLocal":"10:00"}}"#,
        r#"{"lunch":{"availableFromLocal":"9:00"}}"#,
        r#"{"lunch":{"daysOfWeek":["mon","mon"]}}"#,
        r#"{"lunch":{"daysOfWeek":["Mon"]}}"#,
        r#"{"lunch":{"profileId":"other"}}"#,
        r#"{"lunch":{"demoDefault":true}}"#,
        r#"{"lunch":{"unknown":true}}"#,
    ];
    for text in cases {
        let rec = CmdRec::new(200, "{}");
        let port = cmd_http(rec.clone());
        assert_eq!(
            run(port.save_schedules(text, 4)).expect_err("invalid schedules must stay local"),
            invalid
        );
        assert!(rec.calls().is_empty());
    }
    let mut many = String::from("{");
    for index in 0..21 {
        if index > 0 {
            many.push(',');
        }
        many.push_str(&format!(r#""p{index}":{{}}"#));
    }
    many.push('}');
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.save_schedules(&many, 4)).expect_err("too many profiles must stay local"),
        invalid
    );
    assert!(rec.calls().is_empty());
    let off_version = http_cmd_body(r#"{"data":{"id":"co1","version":7},"context":{}}"#);
    assert_eq!(
        run(off_version.save_schedules(SCHEDULES_OK, 4))
            .expect_err("receipt version must bind"),
        PosError::Unavailable("operations settings receipt mismatch".to_owned())
    );
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.save_schedules(SCHEDULES_OK, 4)).expect_err("denied schedules must fail"),
        PosError::Forbidden
    );
}

#[test]
fn http_save_policy_sends_keyed_command_and_replays() {
    let body = r#"{"data":{"id":"co1","version":5,"state":"prepared"},"context":{}}"#;
    let rec = CmdRec::new(200, body);
    let port = cmd_http(rec.clone());
    run(port.save_policy(&sample_policy(), 4)).expect("save policy");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/commands/settings.service_policy"
    );
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0].0.contains(r#""rateBps":1800"#));
    assert!(calls[0].0.contains(r#""revenueAccountId":"acc-gratuity""#));
    assert!(calls[0].0.contains(r#""demoDefault":false"#));
    let key = command_key(
        "pos.settings.service_policy",
        &[
            "true",
            "1800",
            "6",
            "net_items_excluding_tax",
            "half_up",
            "true",
            "700",
            "false",
            "acc-gratuity",
            "true",
            "200",
            "Published menu gratuity note.",
            "4",
        ],
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let retry_rec = CmdRec::new(200, body);
    let retry_port = cmd_http(retry_rec.clone());
    run(retry_port.save_policy(&sample_policy(), 4)).expect("replayed policy save");
    assert_eq!(
        header(&retry_rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_save_policy_validation_receipt_and_denied_fail_closed() {
    let review = PosError::Invalid("Review the service policy.".to_owned());
    let mut bad_rate = sample_policy();
    bad_rate.rate_bps = 10001;
    let mut bad_guests = sample_policy();
    bad_guests.minimum_guests = 0;
    let mut bad_base = sample_policy();
    bad_base.base = "gross".to_owned();
    let mut bad_note = sample_policy();
    bad_note.provenance = "  ".to_owned();
    let mut bad_account = sample_policy();
    bad_account.revenue_account_id = Some(String::new());
    for policy in [&bad_rate, &bad_guests, &bad_base, &bad_note, &bad_account] {
        let rec = CmdRec::new(200, "{}");
        let port = cmd_http(rec.clone());
        assert_eq!(
            run(port.save_policy(policy, 4)).expect_err("invalid policy must stay local"),
            review
        );
        assert!(rec.calls().is_empty());
    }
    let mut no_account = sample_policy();
    no_account.revenue_account_id = None;
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.save_policy(&no_account, 4)).expect_err("enabled policy needs an account"),
        PosError::Invalid("Choose a revenue account for the service charge.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.save_policy(&sample_policy(), 0)).expect_err("zero version must stay local"),
        PosError::Invalid("Review the settings version.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let unprepared = http_cmd_body(r#"{"data":{"id":"co1","version":5},"context":{}}"#);
    assert_eq!(
        run(unprepared.save_policy(&sample_policy(), 4)).expect_err("prepared state must bind"),
        PosError::Unavailable("service policy receipt mismatch".to_owned())
    );
    let off_version =
        http_cmd_body(r#"{"data":{"id":"co1","version":8,"state":"prepared"},"context":{}}"#);
    assert_eq!(
        run(off_version.save_policy(&sample_policy(), 4)).expect_err("receipt version must bind"),
        PosError::Unavailable("service policy receipt mismatch".to_owned())
    );
    let denied = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(denied.save_policy(&sample_policy(), 4)).expect_err("denied policy must fail"),
        PosError::Forbidden
    );
}

#[test]
fn mock_default_ops_port_fails_closed() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.get_ops()).expect_err("ops default must fail"),
        PosError::Unavailable("Operations settings are unavailable in this port.".to_owned())
    );
    assert_eq!(
        run(mock.save_ops(true, 500, 1)).expect_err("ops save default must fail"),
        PosError::Unavailable(
            "Saving operations settings is not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.save_schedules("{}", 1)).expect_err("schedules default must fail"),
        PosError::Unavailable(
            "Saving menu schedules is not available on this connection.".to_owned()
        )
    );
    assert_eq!(
        run(mock.save_policy(&sample_policy(), 1)).expect_err("policy default must fail"),
        PosError::Unavailable(
            "Saving the service policy is not available on this connection.".to_owned()
        )
    );
}

#[test]
fn ops_helpers_gate_and_land() {
    let page = make_ops_page(true, true);
    let locked = make_ops_page(false, false);
    assert_eq!(bps_from_text("0"), Some(0));
    assert_eq!(bps_from_text("10000"), Some(10000));
    assert_eq!(bps_from_text("10001"), None);
    assert_eq!(bps_from_text("-1"), None);
    assert_eq!(bps_from_text("5.5"), None);
    assert!(ops_ready(&page, "750"));
    assert!(!ops_ready(&page, ""));
    assert!(!ops_ready(&page, "10001"));
    assert!(!ops_ready(&locked, "750"));
    assert!(schedules_ok(SCHEDULES_OK));
    assert!(schedules_ok("{}"));
    assert!(!schedules_ok("[]"));
    assert!(!schedules_ok(r#"{"lunch":{"daysOfWeek":[]}}"#));
    assert!(!schedules_ok(r#"{"lunch":{"demoDefault":true}}"#));
    assert!(schedules_ready(&page, SCHEDULES_OK));
    assert!(!schedules_ready(&locked, SCHEDULES_OK));
    assert!(policy_ready(&page, true, "1800", "6", "700", "2.00", "acc-gratuity", "Menu note."));
    assert!(!policy_ready(&page, true, "1800", "6", "700", "2.00", "", "Menu note."));
    assert!(policy_ready(&page, false, "1800", "6", "700", "2.00", "", "Menu note."));
    assert!(!policy_ready(&page, true, "10001", "6", "700", "2.00", "acc", "Menu note."));
    assert!(!policy_ready(&page, true, "1800", "0", "700", "2.00", "acc", "Menu note."));
    assert!(!policy_ready(&page, true, "1800", "6", "700", "2.00", "acc", " "));
    assert!(!policy_ready(&locked, true, "1800", "6", "700", "2.00", "acc", "Menu note."));
    assert!(!ops_landed(&page, &(true, 500, 4)));
    let mut saved = page.clone();
    saved.version = 5;
    saved.cashier_discount_bps = 750;
    assert!(ops_landed(&saved, &(true, 750, 4)));
    assert!(!ops_landed(&saved, &(true, 500, 4)));
    assert!(same_profiles(
        r#"{"b":{"disabled":true},"a":{}}"#,
        r#"{"a":{},"b":{"disabled":true}}"#
    ));
    assert!(!schedules_landed(&page, &(SCHEDULES_OK.to_owned(), 4)));
    let mut scheduled = page.clone();
    scheduled.version = 5;
    assert!(schedules_landed(&scheduled, &(SCHEDULES_OK.to_owned(), 4)));
    assert!(!policy_landed(&page, &(sample_policy(), 4)));
    let mut settled = page.clone();
    settled.version = 5;
    assert!(policy_landed(&settled, &(sample_policy(), 4)));
    let mut public = page.clone();
    public.version = 5;
    public.policy_json = POLICY_OK.replace(r#","revenueAccountId":"acc-gratuity""#, "");
    assert!(policy_landed(&public, &(sample_policy(), 4)));
    assert_eq!(settings_done_text("ops"), "Operations settings saved.");
    assert_eq!(settings_done_text("schedules"), "Menu schedules saved.");
    assert_eq!(settings_done_text("policy"), "Service policy saved.");
}

#[test]
fn room_charge_generic_status_404_keeps_unknown_and_same_id_lookup() {
    let request =
        room_submit_request("cmd-1", "pair-1", "15.00", "prop-1", "stay-1", "acct-1").expect("request");
    let uncertain_send = PosError::Unavailable(
        "Room-charge outcome unknown (connection dropped); check pair status before resubmitting."
            .to_owned(),
    );
    assert!(room_charge_unknown(&request, Some(&uncertain_send), None));
    assert!(!room_submit_can_send(false, true, false, false, true));
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"missing"}}"#,
    );
    let port = HttpPosPort::new("http://pos.test", "acme", Vec::new(), rec.clone());
    let checked = run(port.pair_status("pair-1", "cmd-1"));
    assert_eq!(checked, Err(PosError::NotFound));
    assert!(!retryable(&PosError::NotFound));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://pos.test/api/v1/pos/pair-commands/pair-1/cmd-1/status"
    );
    let unknown_after_check = room_charge_unknown(&request, Some(&uncertain_send), None);
    assert!(unknown_after_check);
    assert!(!room_submit_can_send(
        false,
        unknown_after_check,
        false,
        false,
        true
    ));
    assert_eq!(request.command_id, "cmd-1");
    assert_eq!(request.pair_id, "pair-1");
    assert_eq!(request.amount_minor, 1500);
    let bare_terminal = PairStatus {
        command_id: "cmd-1".to_owned(),
        pair_id: "pair-1".to_owned(),
        company_id: "co-1".to_owned(),
        branch_id: None,
        holding_id: "hold-1".to_owned(),
        user_id: "user-1".to_owned(),
        status: PairCommandStatus::Confirmed,
        payload_hash: "hash-1".to_owned(),
        checked_at: 7,
        held: None,
        inbox_sync: PairInboxSync::not_attempted("cmd-1"),
        receipt: None,
    };
    assert!(!room_status_consistent(&bare_terminal));
    assert!(room_charge_unknown(
        &request,
        Some(&uncertain_send),
        Some(&bare_terminal)
    ));
    let mut confirmed = bare_terminal.clone();
    confirmed.receipt = Some(PairStatusReceipt {
        outcome: PairReceiptOutcome::Confirmed,
        reason: None,
        recorded_at: 7,
        checked_at: 7,
    });
    assert!(room_status_consistent(&confirmed));
    assert!(!confirmed.fully_confirmed());
    confirmed.inbox_sync = PairInboxSync::synced("cmd-1", false);
    assert!(confirmed.fully_confirmed());
    let mut held_status = confirmed.clone();
    held_status.held = Some("FIELD_SHARING_POLICY_EXPIRED".to_owned());
    assert!(!held_status.fully_confirmed());
    assert!(!room_charge_unknown(
        &request,
        Some(&uncertain_send),
        Some(&confirmed)
    ));
}

#[test]
fn room_charge_restart_recovery_blocks_new_charge_until_sender_receipt_settles() {
    let make_status = |state: PairCommandStatus, outcome: Option<PairReceiptOutcome>| PairStatus {
        command_id: "cmd-1".to_owned(),
        pair_id: "pair-1".to_owned(),
        company_id: "co-1".to_owned(),
        branch_id: None,
        holding_id: "hold-1".to_owned(),
        user_id: "user-1".to_owned(),
        status: state,
        payload_hash: "hash-1".to_owned(),
        checked_at: 7,
        held: None,
        inbox_sync: PairInboxSync::synced("cmd-1", false),
        receipt: outcome.map(|outcome| PairStatusReceipt {
            outcome,
            reason: None,
            recorded_at: 7,
            checked_at: 7,
        }),
    };
    let confirmed = make_status(
        PairCommandStatus::Confirmed,
        Some(PairReceiptOutcome::Confirmed),
    );
    assert!(confirmed.fully_confirmed());
    assert!(!room_charge_unresolved(None, Some(&confirmed)));
    assert!(room_submit_can_start_new(
        false,
        false,
        room_charge_unresolved(None, Some(&confirmed))
    ));
    let mut held = confirmed.clone();
    held.held = Some("FIELD_SHARING_POLICY_EXPIRED".to_owned());
    assert!(room_charge_unresolved(None, Some(&held)));
    assert!(!room_submit_can_start_new(
        false,
        false,
        room_charge_unresolved(None, Some(&held))
    ));
    let conflicted = make_status(
        PairCommandStatus::Conflicted,
        Some(PairReceiptOutcome::Conflicted),
    );
    assert!(!room_charge_unresolved(None, Some(&conflicted)));
    assert!(room_submit_can_start_new(
        false,
        false,
        room_charge_unresolved(None, Some(&conflicted))
    ));
    let mut conflicted_pending = conflicted.clone();
    conflicted_pending.inbox_sync = PairInboxSync::not_attempted("cmd-1");
    assert!(room_charge_unresolved(None, Some(&conflicted_pending)));
    assert!(!room_submit_can_start_new(
        false,
        false,
        room_charge_unresolved(None, Some(&conflicted_pending))
    ));
    let mut conflicted_held = conflicted.clone();
    conflicted_held.held = Some("FIELD_SHARING_POLICY_EXPIRED".to_owned());
    assert!(room_charge_unresolved(None, Some(&conflicted_held)));
    let partial = make_status(PairCommandStatus::Partial, Some(PairReceiptOutcome::Partial));
    assert!(!room_charge_unresolved(None, Some(&partial)));
    assert!(room_submit_can_start_new(
        false,
        false,
        room_charge_unresolved(None, Some(&partial))
    ));
    let mut partial_pending = partial.clone();
    partial_pending.inbox_sync = PairInboxSync::not_attempted("cmd-1");
    assert!(room_charge_unresolved(None, Some(&partial_pending)));
    let awaiting = make_status(PairCommandStatus::AwaitingOutcome, None);
    assert!(room_charge_unresolved(None, Some(&awaiting)));
    let mut syncing = confirmed.clone();
    syncing.inbox_sync = PairInboxSync::not_attempted("cmd-1");
    assert!(room_charge_unresolved(None, Some(&syncing)));
    let denied = make_status(PairCommandStatus::Denied, Some(PairReceiptOutcome::Denied));
    assert!(!room_charge_unresolved(None, Some(&denied)));
    assert!(room_submit_can_start_new(
        false,
        false,
        room_charge_unresolved(None, Some(&denied))
    ));
    let not_sent = make_status(PairCommandStatus::NotYetSent, None);
    assert!(!room_charge_unresolved(None, Some(&not_sent)));
    assert!(!room_submit_can_start_new(true, false, false));
    assert!(!room_submit_can_start_new(false, true, false));
}

#[test]
fn room_charge_followed_status_supersedes_stale_reply() {
    let make_status = |command_id: &str, state: PairCommandStatus, outcome: Option<PairReceiptOutcome>| PairStatus {
        command_id: command_id.to_owned(),
        pair_id: "pair-1".to_owned(),
        company_id: "co-1".to_owned(),
        branch_id: None,
        holding_id: "hold-1".to_owned(),
        user_id: "user-1".to_owned(),
        status: state,
        payload_hash: "hash-1".to_owned(),
        checked_at: 7,
        held: None,
        inbox_sync: PairInboxSync::synced(command_id, false),
        receipt: outcome.map(|outcome| PairStatusReceipt {
            outcome,
            reason: None,
            recorded_at: 7,
            checked_at: 7,
        }),
    };
    let awaiting_reply = RoomChargeSubmitReply {
        command_id: "cmd-1".to_owned(),
        status: PairCommandStatus::AwaitingOutcome,
        payload_hash: "hash-1".to_owned(),
        held: None,
        inbox_sync: PairInboxSync::not_attempted("cmd-1"),
        receipt: None,
    };
    let confirmed = make_status(
        "cmd-1",
        PairCommandStatus::Confirmed,
        Some(PairReceiptOutcome::Confirmed),
    );
    assert!(room_charge_unresolved(Some(&awaiting_reply), None));
    assert!(room_charge_waiting(Some(&awaiting_reply), None));
    assert!(!room_charge_unresolved(Some(&awaiting_reply), Some(&confirmed)));
    assert!(!room_charge_waiting(Some(&awaiting_reply), Some(&confirmed)));
    assert!(room_charge_done(Some(&awaiting_reply), Some(&confirmed)));
    assert!(!room_charge_held(Some(&awaiting_reply), Some(&confirmed)));
    assert!(!room_charge_sync_pending(
        Some(&awaiting_reply),
        Some(&confirmed)
    ));
    assert!(room_submit_can_start_new(
        false,
        false,
        room_charge_unresolved(Some(&awaiting_reply), Some(&confirmed))
    ));
    assert!(!room_submit_can_check(
        false,
        room_charge_done(Some(&awaiting_reply), Some(&confirmed))
            && !room_charge_held(Some(&awaiting_reply), Some(&confirmed))
            && !room_charge_sync_pending(Some(&awaiting_reply), Some(&confirmed)),
        "pair-1",
        "cmd-1"
    ));
    let mut held_reply = awaiting_reply.clone();
    held_reply.status = PairCommandStatus::Confirmed;
    held_reply.held = Some("PAIR_APP_GRANT_REVOKED".to_owned());
    held_reply.inbox_sync = PairInboxSync::synced("cmd-1", true);
    assert!(room_charge_unresolved(Some(&held_reply), None));
    assert!(!room_charge_unresolved(Some(&held_reply), Some(&confirmed)));
    assert!(!room_charge_held(Some(&held_reply), Some(&confirmed)));
    let plain_reply = RoomChargeSubmitReply {
        held: None,
        ..held_reply.clone()
    };
    let mut held_status = confirmed.clone();
    held_status.held = Some("FIELD_SHARING_POLICY_EXPIRED".to_owned());
    assert!(room_charge_unresolved(Some(&plain_reply), Some(&held_status)));
    assert!(room_charge_held(Some(&plain_reply), Some(&held_status)));
    let awaiting_status = make_status("cmd-1", PairCommandStatus::AwaitingOutcome, None);
    assert!(room_charge_unresolved(Some(&plain_reply), Some(&awaiting_status)));
    assert!(room_charge_waiting(Some(&plain_reply), Some(&awaiting_status)));
    let other_confirmed = make_status(
        "cmd-9",
        PairCommandStatus::Confirmed,
        Some(PairReceiptOutcome::Confirmed),
    );
    assert!(room_charge_unresolved(
        Some(&awaiting_reply),
        Some(&other_confirmed)
    ));
    assert!(room_charge_waiting(
        Some(&awaiting_reply),
        Some(&other_confirmed)
    ));
    assert!(!room_charge_done(Some(&awaiting_reply), Some(&other_confirmed)));
    assert!(room_charge_unresolved(None, Some(&awaiting_status)));
    assert!(room_charge_waiting(None, Some(&awaiting_status)));
    assert!(!room_charge_unresolved(None, Some(&confirmed)));
    assert!(room_charge_done(None, Some(&confirmed)));
}

#[test]
fn room_charge_status_text_supersedes_stale_reply_text() {
    let make_status = |command_id: &str, state: PairCommandStatus, outcome: Option<PairReceiptOutcome>| PairStatus {
        command_id: command_id.to_owned(),
        pair_id: "pair-1".to_owned(),
        company_id: "co-1".to_owned(),
        branch_id: None,
        holding_id: "hold-1".to_owned(),
        user_id: "user-1".to_owned(),
        status: state,
        payload_hash: "hash-1".to_owned(),
        checked_at: 7,
        held: None,
        inbox_sync: PairInboxSync::synced(command_id, false),
        receipt: outcome.map(|outcome| PairStatusReceipt {
            outcome,
            reason: None,
            recorded_at: 7,
            checked_at: 7,
        }),
    };
    let awaiting_reply = RoomChargeSubmitReply {
        command_id: "cmd-1".to_owned(),
        status: PairCommandStatus::AwaitingOutcome,
        payload_hash: "hash-1".to_owned(),
        held: None,
        inbox_sync: PairInboxSync::not_attempted("cmd-1"),
        receipt: None,
    };
    let confirmed = make_status(
        "cmd-1",
        PairCommandStatus::Confirmed,
        Some(PairReceiptOutcome::Confirmed),
    );
    assert_eq!(room_charge_done_text(Some(&awaiting_reply), None), None);
    assert_eq!(
        room_charge_done_text(Some(&awaiting_reply), Some(&confirmed)),
        Some("Room charge confirmed by the property system.")
    );
    assert_eq!(
        room_charge_held_text(Some(&awaiting_reply), Some(&confirmed)),
        None
    );
    assert_eq!(
        room_charge_sync_text(Some(&awaiting_reply), Some(&confirmed)),
        None
    );
    assert!(!room_submit_can_check(
        false,
        room_charge_done(Some(&awaiting_reply), Some(&confirmed))
            && !room_charge_held(Some(&awaiting_reply), Some(&confirmed))
            && !room_charge_sync_pending(Some(&awaiting_reply), Some(&confirmed)),
        "pair-1",
        "cmd-1"
    ));
    let mut held_reply = awaiting_reply.clone();
    held_reply.status = PairCommandStatus::Confirmed;
    held_reply.held = Some("PAIR_APP_GRANT_REVOKED".to_owned());
    held_reply.inbox_sync = PairInboxSync::synced("cmd-1", true);
    assert_eq!(
        room_charge_held_text(Some(&held_reply), None),
        Some("This room charge is held. Do not treat it as posted. Check the pair status before posting anything else.")
    );
    assert_eq!(
        room_charge_held_text(Some(&held_reply), Some(&confirmed)),
        None
    );
    assert_eq!(
        room_charge_done_text(Some(&held_reply), Some(&confirmed)),
        Some("Room charge confirmed by the property system.")
    );
    let plain_reply = RoomChargeSubmitReply {
        held: None,
        ..held_reply.clone()
    };
    let mut held_status = confirmed.clone();
    held_status.held = Some("FIELD_SHARING_POLICY_EXPIRED".to_owned());
    assert_eq!(
        room_charge_done_text(Some(&plain_reply), Some(&held_status)),
        None
    );
    assert_eq!(
        room_charge_held_text(Some(&plain_reply), Some(&held_status)),
        Some("This room charge is held. Do not treat it as posted. Check the pair status before posting anything else.")
    );
    assert!(!room_submit_can_start_new(
        false,
        false,
        room_charge_unresolved(Some(&plain_reply), Some(&held_status))
    ));
    let mut pending_reply = plain_reply.clone();
    pending_reply.inbox_sync = PairInboxSync::not_attempted("cmd-1");
    assert_eq!(
        room_charge_sync_text(Some(&pending_reply), None),
        Some("The property system outcome is recorded, but the local record is still syncing. Do not submit this charge again; check the pair status.")
    );
    assert_eq!(
        room_charge_sync_text(Some(&pending_reply), Some(&confirmed)),
        None
    );
    let other_confirmed = make_status(
        "cmd-9",
        PairCommandStatus::Confirmed,
        Some(PairReceiptOutcome::Confirmed),
    );
    assert_eq!(
        room_charge_done_text(Some(&awaiting_reply), Some(&other_confirmed)),
        None
    );
    assert_eq!(
        room_charge_done_text(None, Some(&confirmed)),
        Some("Room charge confirmed by the property system.")
    );
    assert_eq!(room_charge_done_text(None, None), None);
    assert_eq!(room_charge_held_text(None, None), None);
    assert_eq!(room_charge_sync_text(None, None), None);
}

#[test]
fn http_stale_context_user_never_transmitted_with_missing_or_invalid_replacement() {
    const STALE: &str = "stale-actor-1";
    const MIXED: &str = "X-ERpx-Context-USER";
    let page =
        r#"{"data":{"sales":[],"salesPage":{"items":[],"nextCursor":null},"companyId":"co1","userId":"fresh-actor"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"fresh-actor"}}"#;
    let receipt = r#"{"data":{"id":"k1","version":3,"state":"preparing","companyId":"co1","userId":"fresh-actor"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"fresh-actor"}}"#;
    let invalid: [Option<String>; 5] = [
        None,
        Some(String::new()),
        Some("bad\nuser".to_owned()),
        Some("usér".to_owned()),
        Some("u".repeat(257)),
    ];
    for replacement in &invalid {
        let rec = Rec::new(200, page);
        let mut port = HttpPosPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                (MIXED.to_owned(), STALE.to_owned()),
            ],
            rec.clone(),
        )
        .with_context(ctx());
        if let Some(user) = replacement {
            port = port.with_context_user(user.clone());
        }
        run(port.list_sales(None)).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
        assert_eq!(header_count(&calls[0].2, "x-erpx-context-user"), 0);
        assert!(!calls[0].2.iter().any(|(_, value)| value.as_str() == STALE));
        let cmd = CmdRec::new(200, receipt);
        let mut cmd_port = HttpPosPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                (MIXED.to_owned(), STALE.to_owned()),
            ],
            cmd.clone(),
        )
        .with_context(ctx());
        if let Some(user) = replacement {
            cmd_port = cmd_port.with_context_user(user.clone());
        }
        run(cmd_port.transition_kitchen("k1", 2, "queued")).expect("transition");
        let cmd_calls = cmd.calls();
        assert_eq!(cmd_calls.len(), 1);
        assert_eq!(header(&cmd_calls[0].2, "x-erpx-context-user"), None);
        assert_eq!(header_count(&cmd_calls[0].2, "x-erpx-context-user"), 0);
        assert!(!cmd_calls[0].2.iter().any(|(_, value)| value.as_str() == STALE));
    }
    let rec = Rec::new(200, page);
    let port = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (MIXED.to_owned(), STALE.to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("fresh-actor");
    run(port.list_sales(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-user"), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("fresh-actor"));
    assert!(!calls[0].2.iter().any(|(_, value)| value.as_str() == STALE));
    let cmd = CmdRec::new(200, receipt);
    let cmd_port = HttpPosPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (MIXED.to_owned(), STALE.to_owned()),
        ],
        cmd.clone(),
    )
    .with_context(ctx())
    .with_context_user("fresh-actor");
    run(cmd_port.transition_kitchen("k1", 2, "queued")).expect("transition");
    let cmd_calls = cmd.calls();
    assert_eq!(cmd_calls.len(), 1);
    assert_eq!(header_count(&cmd_calls[0].2, "x-erpx-context-user"), 1);
    assert_eq!(header(&cmd_calls[0].2, "x-erpx-context-user"), Some("fresh-actor"));
    assert!(!cmd_calls[0].2.iter().any(|(_, value)| value.as_str() == STALE));
}

#[test]
fn http_sequential_user_switch_clears_actor_a_on_invalid_b() {
    const A: &str = "actor-a";
    const C: &str = "actor-c";
    let page =
        r#"{"data":{"sales":[],"salesPage":{"items":[],"nextCursor":null},"companyId":"co1","userId":"actor-a"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"actor-a"}}"#;
    let receipt = r#"{"data":{"id":"k1","version":3,"state":"preparing","companyId":"co1","userId":"actor-a"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"actor-a"}}"#;
    let invalid = [
        String::new(),
        "bad\nuser".to_owned(),
        "usér".to_owned(),
        "u".repeat(257),
    ];
    for bad in &invalid {
        let rec = Rec::new(200, page);
        let port = HttpPosPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec.clone(),
        )
        .with_context(ctx())
        .with_context_user(A);
        run(port.list_sales(None)).expect("page");
        let port = port.with_context_user(bad.clone());
        run(port.list_sales(None)).expect("page");
        let port = port.with_context_user(C);
        assert_eq!(
            run(port.list_sales(None)).unwrap_err(),
            PosError::Unavailable("workspace context mismatch".to_owned())
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some(A));
        assert_eq!(header_count(&calls[0].2, "x-erpx-context-user"), 1);
        assert_eq!(header(&calls[1].2, "x-erpx-context-user"), None);
        assert_eq!(header_count(&calls[1].2, "x-erpx-context-user"), 0);
        assert!(
            !calls[1]
                .2
                .iter()
                .any(|(_, value)| value.as_str() == A || value.as_str() == bad.as_str())
        );
        assert_eq!(header(&calls[2].2, "x-erpx-context-user"), Some(C));
        assert_eq!(header_count(&calls[2].2, "x-erpx-context-user"), 1);
        assert!(
            !calls[2]
                .2
                .iter()
                .any(|(_, value)| value.as_str() == A || value.as_str() == bad.as_str())
        );
        let cmd = CmdRec::new(200, receipt);
        let port = HttpPosPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            cmd.clone(),
        )
        .with_context(ctx())
        .with_context_user(A);
        run(port.transition_kitchen("k1", 2, "queued")).expect("transition");
        let port = port.with_context_user(bad.clone());
        run(port.transition_kitchen("k1", 2, "queued")).expect("transition");
        let port = port.with_context_user(C);
        assert_eq!(
            run(port.transition_kitchen("k1", 2, "queued")).unwrap_err(),
            PosError::Unavailable("receipt scope mismatch".to_owned())
        );
        let calls = cmd.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some(A));
        assert_eq!(header_count(&calls[0].2, "x-erpx-context-user"), 1);
        assert_eq!(header(&calls[1].2, "x-erpx-context-user"), None);
        assert_eq!(header_count(&calls[1].2, "x-erpx-context-user"), 0);
        assert!(
            !calls[1]
                .2
                .iter()
                .any(|(_, value)| value.as_str() == A || value.as_str() == bad.as_str())
        );
        assert_eq!(header(&calls[2].2, "x-erpx-context-user"), Some(C));
        assert_eq!(header_count(&calls[2].2, "x-erpx-context-user"), 1);
        assert!(
            !calls[2]
                .2
                .iter()
                .any(|(_, value)| value.as_str() == A || value.as_str() == bad.as_str())
        );
    }
}

#[test]
fn ctx_scope_restores_record_and_separates_foreign_window() {
    let first = Arc::new(Mock::sample());
    let second = Arc::new(Mock::sample());
    let first_ptr = Arc::as_ptr(&first) as *const () as usize;
    let second_ptr = Arc::as_ptr(&second) as *const () as usize;
    assert_ne!(first_ptr, second_ptr);
    let restored = ctx_scope("acme", first_ptr, "s1");
    assert_eq!(restored, ctx_scope("acme", first_ptr, "s1"));
    assert_ne!(restored, ctx_scope("northstar", first_ptr, "s1"));
    assert_ne!(restored, ctx_scope("acme", second_ptr, "s1"));
    assert_ne!(restored, ctx_scope("acme", first_ptr, "s2"));
    assert_eq!(
        ctx_scope("", first_ptr, "s1"),
        ctx_scope("", first_ptr, "s1")
    );
    assert_ne!(
        ctx_scope("", first_ptr, "s1"),
        ctx_scope("", first_ptr, "s2")
    );
}

#[test]
fn denied_shift_error_hides_linked_ticket_and_forces_refresh() {
    for error in [PosError::Forbidden, PosError::Unauthorized] {
        assert!(revoked(&error));
        assert!(refresh_only(&error));
        assert!(!ticket_shown(Some(&error), None));
        assert!(!ticket_shown(None, Some(&error)));
        assert!(!ticket_shown(Some(&error), Some(&error)));
    }
    for error in [
        PosError::Conflict("Reload this ticket.".to_owned()),
        PosError::Unavailable("connection lost".to_owned()),
    ] {
        assert!(!revoked(&error));
        assert!(ticket_shown(Some(&error), None));
        assert!(ticket_shown(None, Some(&error)));
    }
    assert!(!ticket_shown(
        Some(&PosError::Unavailable("connection lost".to_owned())),
        Some(&PosError::Forbidden)
    ));
    assert!(!ticket_shown(
        Some(&PosError::Forbidden),
        Some(&PosError::Unavailable("connection lost".to_owned()))
    ));
    assert!(ticket_shown(
        Some(&PosError::Unavailable("connection lost".to_owned())),
        Some(&PosError::Unavailable("connection lost".to_owned()))
    ));
    assert!(refresh_only(&PosError::Conflict(
        "Reload this ticket.".to_owned()
    )));
    assert!(!refresh_only(&PosError::Unavailable(
        "connection lost".to_owned()
    )));
    assert!(ticket_shown(None, None));
}

#[test]
fn room_charge_ticket_ready_allows_held_version_one_ticket_only() {
    let (mut held, _) = make_ticket("held", "draft", true, 1);
    held.room_charge_enabled = true;
    assert!(room_charge_ticket_ready(&held));
    let (mut open, _) = make_ticket("open", "draft", true, 1);
    open.room_charge_enabled = true;
    assert!(room_charge_ticket_ready(&open));
    for state in ["cancelled", "payment_pending"] {
        let (mut ticket, _) = make_ticket(state, "draft", true, 1);
        ticket.room_charge_enabled = true;
        assert!(!room_charge_ticket_ready(&ticket), "{state}");
    }
}

#[test]
fn front_desk_record_journey_rejects_foreign_scope_and_stale_actor() {
    assert!(front_desk_record_ok("pos_sale", "overview"));
    let mock = Mock::sample();
    let page = run(mock.list_sales(None)).expect("sale page");
    let id = lookup_sale_id(&page, "S-1").expect("valid record resolves");
    let record = run(mock.get_sale(&id)).expect("record read").expect("record renders");
    assert_eq!(sale_rows(&page)[0].title, record.number);
    for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
        assert!(!front_desk_record_ok(kind, "overview"), "{kind}");
    }
    assert!(!front_desk_record_ok("pos_sale", "details"));
    let scoped = |company: &str, user: &str| -> Arc<dyn PosPort> {
        Arc::new(
            HttpPosPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
                Rec::new(200, "{}"),
            )
            .with_context(
                Context::new(company, "asg1", 7, 3, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
            .with_context_user(user),
        )
    };
    let current = port_scope("acme", &scoped("co1", "u1"), "s1");
    assert_eq!(current, port_scope("acme", &scoped("co1", "u1"), "s1"));
    assert_ne!(current, port_scope("acme", &scoped("co2", "u1"), "s1"));
    assert_ne!(current, port_scope("acme", &scoped("co1", "u2"), "s1"));
    assert_ne!(current, port_scope("northstar", &scoped("co1", "u1"), "s1"));
}

struct ReportProbe {
    closes: Vec<DayClose>,
    report: DayReport,
    lists: Arc<Mutex<i64>>,
    reports: Arc<Mutex<i64>>,
}

impl ReportProbe {
    fn new() -> Self {
        Self {
            closes: vec![make_day_close("dc1", "bkk", "2026-12-17", "prepared", 1)],
            report: make_day_report(false, false, false),
            lists: Arc::new(Mutex::new(0)),
            reports: Arc::new(Mutex::new(0)),
        }
    }

    fn port(&self) -> Arc<dyn PosPort> {
        Arc::new(Self {
            closes: self.closes.clone(),
            report: self.report.clone(),
            lists: self.lists.clone(),
            reports: self.reports.clone(),
        })
    }
}

impl PosPort for ReportProbe {
    fn list_sales<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, SalePage> {
        Box::pin(async move {
            Ok(SalePage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_sale<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Sale>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage> {
        Box::pin(async move {
            Ok(ShiftPage {
                items: Vec::new(),
                next_cursor: None,
                registers: Vec::new(),
                movements: Vec::new(),
                can_sell: false,
                can_approve: false,
            })
        })
    }

    fn get_shift<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Shift>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_day_closes<'a>(&'a self) -> Fut<'a, DayClosePage> {
        *self.lists.lock().expect("lists lock") += 1;
        let items = self.closes.clone();
        Box::pin(async move {
            Ok(DayClosePage {
                items,
                next_cursor: None,
            })
        })
    }

    fn get_day_report<'a>(
        &'a self,
        branch: &'a str,
        date: &'a str,
    ) -> Fut<'a, Option<DayReport>> {
        *self.reports.lock().expect("reports lock") += 1;
        let found = (self.report.branch_id == branch && self.report.business_date == date)
            .then(|| self.report.clone());
        Box::pin(async move { Ok(found) })
    }
}

fn report_denied_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    DayReportRecord(port, "acme".to_owned(), "dc1".to_owned(), "details".to_owned())
}

fn report_overview_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    DayReportRecord(port, "acme".to_owned(), "dc1".to_owned(), "overview".to_owned())
}

fn report_missing_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    DayReportRecord(port, "acme".to_owned(), "dc9".to_owned(), "overview".to_owned())
}

fn front_desk_report_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_day_report".to_owned(),
        "dc1".to_owned(),
        "overview".to_owned(),
    )
}

fn front_desk_report_missing_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_day_report".to_owned(),
        "dc9".to_owned(),
        "overview".to_owned(),
    )
}

fn front_desk_denied_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_day_report".to_owned(),
        "dc1".to_owned(),
        "details".to_owned(),
    )
}

fn drive_report(port: Arc<dyn PosPort>, root: fn(Arc<dyn PosPort>) -> dioxus::prelude::Element) {
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(root, port);
    let _ = dom.rebuild_to_vec();
    for _ in 0..64 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        if mutations.edits.is_empty() {
            break;
        }
    }
}

#[test]
fn day_report_denied_section_makes_zero_port_calls() {
    let probe = ReportProbe::new();
    drive_report(probe.port(), report_denied_root);
    assert_eq!(*probe.lists.lock().expect("lists lock"), 0);
    assert_eq!(*probe.reports.lock().expect("reports lock"), 0);
    let probe = ReportProbe::new();
    drive_report(probe.port(), front_desk_denied_root);
    assert_eq!(*probe.lists.lock().expect("lists lock"), 0);
    assert_eq!(*probe.reports.lock().expect("reports lock"), 0);
    let probe = ReportProbe::new();
    drive_report(probe.port(), report_overview_root);
    assert!(*probe.lists.lock().expect("lists lock") >= 1);
    assert!(*probe.reports.lock().expect("reports lock") >= 1);
}

#[test]
fn front_desk_day_report_wrong_id_never_fetches_report() {
    let probe = ReportProbe::new();
    drive_report(probe.port(), front_desk_report_root);
    assert!(*probe.lists.lock().expect("lists lock") >= 1);
    assert!(*probe.reports.lock().expect("reports lock") >= 1);
    let probe = ReportProbe::new();
    drive_report(probe.port(), report_missing_root);
    assert!(*probe.lists.lock().expect("lists lock") >= 1);
    assert_eq!(*probe.reports.lock().expect("reports lock"), 0);
    let probe = ReportProbe::new();
    drive_report(probe.port(), front_desk_report_missing_root);
    assert!(*probe.lists.lock().expect("lists lock") >= 1);
    assert_eq!(*probe.reports.lock().expect("reports lock"), 0);
}

fn front_desk_sale_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_sale".to_owned(),
        "s1".to_owned(),
        "overview".to_owned(),
    )
}

#[test]
fn front_desk_sale_record_company_scope() {
    let allowed = TICKET_WORKSPACE.replace(
        r#"{"data":{"sale""#,
        r#"{"data":{"companyId":"co1","sale""#,
    );
    let foreign = allowed.replace(r#""co1""#, r#""co9""#);
    let (port, routed) = routed_port(vec![
        ("/pos/workspace?sale=s1", Ok((200, allowed.as_str()))),
        ("/pos/front-workspace?sale=s1", Ok((200, TICKET_REFUNDS))),
    ]);
    let ticket = run(port.get_ticket("s1"))
        .expect("ticket")
        .expect("some ticket");
    assert_eq!(ticket.sale.id, "s1");
    let calls = routed.calls();
    assert!(calls
        .iter()
        .any(|call| call.1.contains("/pos/workspace?sale=s1")));
    assert!(calls
        .iter()
        .any(|call| call.1.contains("/pos/front-workspace?sale=s1")));
    let (port, routed) =
        routed_port(vec![("/pos/workspace?sale=s1", Ok((200, foreign.as_str())))]);
    assert_eq!(
        run(port.get_ticket("s1")).expect_err("foreign company must fail"),
        PosError::Unavailable("workspace company mismatch".to_owned())
    );
    let calls = routed.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.contains("/pos/workspace?sale=s1"));
    let (port, routed) = routed_port(vec![
        ("/pos/workspace?sale=s1", Ok((200, allowed.as_str()))),
        ("/pos/front-workspace?sale=s1", Ok((200, TICKET_REFUNDS))),
    ]);
    let boxed: Arc<dyn PosPort> = Arc::new(port);
    drive_report(boxed, front_desk_sale_root);
    let calls = routed.calls();
    assert!(calls
        .iter()
        .any(|call| call.1.contains("/pos/workspace?sale=s1")));
    assert!(calls
        .iter()
        .any(|call| call.1.contains("/pos/front-workspace?sale=s1")));
    let (port, routed) =
        routed_port(vec![("/pos/workspace?sale=s1", Ok((200, foreign.as_str())))]);
    let boxed: Arc<dyn PosPort> = Arc::new(port);
    drive_report(boxed, front_desk_sale_root);
    let calls = routed.calls();
    assert!(calls
        .iter()
        .any(|call| call.1.contains("/pos/workspace?sale=s1")));
    assert!(!calls
        .iter()
        .any(|call| call.1.contains("/pos/front-workspace?sale=s1")));
}

#[test]
fn front_desk_sale_record_wrong_id_rejected() {
    let wrong = TICKET_WORKSPACE.replace(
        r#"{"id":"s1","number""#,
        r#"{"id":"s9","number""#,
    );
    assert_ne!(wrong, TICKET_WORKSPACE);
    let (port, routed) = routed_port(vec![
        ("/pos/workspace?sale=s1", Ok((200, wrong.as_str()))),
        ("/pos/front-workspace?sale=s1", Ok((200, TICKET_REFUNDS))),
    ]);
    let boxed: Arc<dyn PosPort> = Arc::new(port);
    drive_report(boxed, front_desk_sale_root);
    let calls = routed.calls();
    assert!(calls
        .iter()
        .any(|call| call.1.contains("/pos/workspace?sale=s1")));
    assert!(!calls
        .iter()
        .any(|call| call.1.contains("/pos/front-workspace?sale=s1")));
}

fn pos_home_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    PosHome(port, "acme".to_owned())
}

#[test]
fn pos_home_loads_own_tenant_and_rejects_foreign_tenant() {
    let sales = r#"{"data":{"companyId":"co1","branchId":"bkk","salesPage":{"items":[{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"}],"previousCursor":null,"nextCursor":null,"hasMore":false},"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#;
    let shifts = r#"{"data":{"companyId":"co1","branchId":"bkk","shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true},"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#;
    let kitchen = r#"{"data":{"companyId":"co1","branchId":"bkk","kitchen":[{"id":"k1","state":"queued","product_name":"Rice","quantity_milli":2000,"version":2}],"permissions":{"pos.kitchen":true},"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#;
    let (port, routed) = routed_port(vec![
        ("/pos/workspace?tab=history", Ok((200, sales))),
        ("/pos/workspace?tab=shifts", Ok((200, shifts))),
        ("/pos/front-workspace?tab=kitchen", Ok((200, kitchen))),
    ]);
    let sales_page = run(port.list_sales(None)).expect("own tenant sales");
    assert_eq!(sales_page.items.len(), 1);
    assert_eq!(sales_page.items[0].id, "s1");
    let shifts_page = run(port.list_shifts()).expect("own tenant shifts");
    assert_eq!(shifts_page.items.len(), 1);
    assert!(shifts_page.can_sell);
    let kitchen_page = run(port.list_kitchen()).expect("own tenant kitchen");
    assert_eq!(kitchen_page.items.len(), 1);
    assert!(kitchen_page.can_kitchen);
    assert_eq!(
        home_first_page(
            Some(&sales_page),
            Some(&shifts_page),
            Some(&kitchen_page),
        ),
        Some("Sale")
    );
    let boxed: Arc<dyn PosPort> = Arc::new(port);
    drive_report(boxed, pos_home_root);
    let calls = routed.calls();
    for needle in [
        "/holdings/acme/pos/workspace?tab=history",
        "/holdings/acme/pos/workspace?tab=shifts",
        "/holdings/acme/pos/front-workspace?tab=kitchen",
    ] {
        assert!(calls.iter().any(|call| call.1.contains(needle)), "{needle}");
    }
    let foreign_sales = sales.replacen(r#""co1""#, r#""co9""#, 1);
    let foreign_shifts = shifts.replacen(r#""co1""#, r#""co9""#, 1);
    let foreign_kitchen = kitchen.replacen(r#""co1""#, r#""co9""#, 1);
    let (port, routed) = routed_port(vec![
        (
            "/pos/workspace?tab=history",
            Ok((200, foreign_sales.as_str())),
        ),
        (
            "/pos/workspace?tab=shifts",
            Ok((200, foreign_shifts.as_str())),
        ),
        (
            "/pos/front-workspace?tab=kitchen",
            Ok((200, foreign_kitchen.as_str())),
        ),
    ]);
    let mismatch = PosError::Unavailable("workspace company mismatch".to_owned());
    assert_eq!(
        run(port.list_sales(None)).expect_err("foreign sales must fail"),
        mismatch.clone()
    );
    assert_eq!(
        run(port.list_shifts()).expect_err("foreign shifts must fail"),
        mismatch.clone()
    );
    assert_eq!(
        run(port.list_kitchen()).expect_err("foreign kitchen must fail"),
        mismatch
    );
    assert_eq!(routed.calls().len(), 3);
}

fn shift_list_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    ShiftList(port, "acme".to_owned())
}

#[test]
fn shift_approval_queue_own_tenant_and_wrong_tenant_rejected() {
    let allowed = r#"{"data":{"companyId":"co1","branchId":"bkk","shifts":[{"id":"sh1","register_id":"r1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000,"version":2}],"cashMovements":[{"id":"m1","shift_id":"sh1","amount_minor":-2500,"reason":"Supplier refund","approved_by":null,"created_at":1700000000000}],"permissions":{"pos.sell":true,"pos.approve":true},"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#;
    let (port, routed) = routed_port(vec![("/pos/workspace?tab=shifts", Ok((200, allowed)))]);
    let page = run(port.list_shifts()).expect("own tenant shifts");
    assert!(page.can_approve);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "sh1");
    let movements = shift_movements(&page, "sh1");
    assert_eq!(movements.len(), 1);
    assert_eq!(movements[0].id, "m1");
    assert!(!movements[0].approved);
    assert!(movement_can_approve(&page, &page.items[0], &movements[0]));
    let calls = routed.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?tab=shifts"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    let (port, routed) = routed_port(vec![("/pos/workspace?tab=shifts", Ok((200, allowed)))]);
    drive_report(Arc::new(port), shift_list_root);
    let calls = routed.calls();
    assert!(!calls.is_empty());
    assert!(calls
        .iter()
        .all(|call| call.0 == "GET" && call.1.contains("/pos/workspace?tab=shifts")));
    let wrong_branch = allowed.replace(r#""bkk""#, r#""chi""#);
    let (port, routed) =
        routed_port(vec![("/pos/workspace?tab=shifts", Ok((200, wrong_branch.as_str())))]);
    assert_eq!(
        run(port.list_shifts()).expect_err("foreign branch must fail"),
        PosError::Unavailable("workspace branch mismatch".to_owned())
    );
    assert_eq!(routed.calls().len(), 1);
    let foreign = allowed.replacen(r#""co1""#, r#""co9""#, 1);
    let (port, routed) =
        routed_port(vec![("/pos/workspace?tab=shifts", Ok((200, foreign.as_str())))]);
    assert_eq!(
        run(port.list_shifts()).expect_err("foreign company must fail"),
        PosError::Unavailable("workspace company mismatch".to_owned())
    );
    assert_eq!(routed.calls().len(), 1);
    let (port, routed) =
        routed_port(vec![("/pos/workspace?tab=shifts", Ok((200, foreign.as_str())))]);
    drive_report(Arc::new(port), shift_list_root);
    let calls = routed.calls();
    assert!(!calls.is_empty());
    assert!(calls
        .iter()
        .all(|call| call.0 == "GET" && call.1.contains("/pos/workspace?tab=shifts")));
}

#[test]
fn http_get_shift_detail_own_tenant_and_wrong_tenant_rejected() {
    let allowed = r#"{"data":{"companyId":"co1","branchId":"bkk","shifts":[{"id":"sh1","company_id":"co1","branch_id":"bkk","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000,"version":2}],"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#;
    let (port, routed) =
        routed_port(vec![("/pos/workspace?tab=shifts&shift=sh1", Ok((200, allowed)))]);
    let shift = run(port.get_shift("sh1"))
        .expect("own tenant shift")
        .expect("some shift");
    assert_eq!(shift.id, "sh1");
    assert_eq!(shift.register_name, "Counter 1");
    assert_eq!(shift.state, "open");
    let calls = routed.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/pos/workspace?tab=shifts&shift=sh1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    let company = PosError::Unavailable("workspace company mismatch".to_owned());
    let foreign = allowed.replacen(r#""companyId":"co1""#, r#""companyId":"co9""#, 1);
    let (port, routed) =
        routed_port(vec![("/pos/workspace?tab=shifts&shift=sh1", Ok((200, foreign.as_str())))]);
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("foreign company must fail"),
        company.clone()
    );
    assert_eq!(routed.calls().len(), 1);
    let row_foreign = allowed.replace(r#""company_id":"co1""#, r#""company_id":"co9""#);
    let (port, routed) = routed_port(vec![(
        "/pos/workspace?tab=shifts&shift=sh1",
        Ok((200, row_foreign.as_str())),
    )]);
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("foreign shift row must fail"),
        company
    );
    assert_eq!(routed.calls().len(), 1);
    let branch = PosError::Unavailable("workspace branch mismatch".to_owned());
    let wrong_branch = allowed.replace(r#""branchId":"bkk""#, r#""branchId":"chi""#);
    let (port, routed) = routed_port(vec![(
        "/pos/workspace?tab=shifts&shift=sh1",
        Ok((200, wrong_branch.as_str())),
    )]);
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("foreign branch must fail"),
        branch.clone()
    );
    assert_eq!(routed.calls().len(), 1);
    let row_branch = allowed.replace(r#""branch_id":"bkk""#, r#""branch_id":"chi""#);
    let (port, routed) = routed_port(vec![(
        "/pos/workspace?tab=shifts&shift=sh1",
        Ok((200, row_branch.as_str())),
    )]);
    assert_eq!(
        run(port.get_shift("sh1")).expect_err("foreign shift branch must fail"),
        branch
    );
    assert_eq!(routed.calls().len(), 1);
}

fn home_texts(port: Arc<dyn PosPort>) -> Vec<String> {
    fn collect(
        texts: &mut Vec<String>,
        mutations: dioxus::dioxus_vdom::Mutations,
    ) {
        for edit in mutations.edits {
            match edit {
                dioxus::dioxus_vdom::Mutation::CreateText { value }
                | dioxus::dioxus_vdom::Mutation::SetText { value } => texts.push(value),
                dioxus::dioxus_vdom::Mutation::SetAttribute {
                    value: dioxus::dioxus_vdom::AttributeValue::Text(value),
                    ..
                } => texts.push(value),
                _ => {}
            }
        }
    }
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(pos_home_root, port);
    let mut texts = Vec::new();
    collect(&mut texts, dom.rebuild_to_vec());
    for _ in 0..64 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut texts, mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn pos_home_wrong_tenant_screen_fails_closed() {
    let sales = r#"{"data":{"companyId":"co1","branchId":"bkk","salesPage":{"items":[{"id":"s1","number":"S-1","state":"completed","total_minor":12345,"currency":"THB","business_date":"2026-12-16"}],"previousCursor":null,"nextCursor":null,"hasMore":false},"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#;
    let shifts = r#"{"data":{"companyId":"co1","branchId":"bkk","shifts":[{"id":"sh1","register_name":"Counter 1","business_date":"2026-12-16","state":"open","opening_minor":10000}],"permissions":{"pos.sell":true},"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#;
    let kitchen = r#"{"data":{"companyId":"co1","branchId":"bkk","kitchen":[{"id":"k1","state":"queued","product_name":"Rice","quantity_milli":2000,"version":2}],"permissions":{"pos.kitchen":true},"userId":"user-1"},"context":{"holdingId":"h1","companyId":"co1","assignmentId":"asg1","revision":7,"assignmentVersion":3,"branchId":"bkk","branchSlug":"bkk","userId":"user-1"}}"#;
    let (port, _routed) = routed_port(vec![
        ("/pos/workspace?tab=history", Ok((200, sales))),
        ("/pos/workspace?tab=shifts", Ok((200, shifts))),
        ("/pos/front-workspace?tab=kitchen", Ok((200, kitchen))),
    ]);
    let texts = home_texts(Arc::new(port));
    assert!(texts.iter().any(|text| text == "Sale"));
    assert!(texts.iter().any(|text| text == "Cash shifts"));
    assert!(texts.concat().contains("Starts on Sale."));
    let foreign_sales = sales.replacen(r#""co1""#, r#""co9""#, 1);
    let foreign_shifts = shifts.replacen(r#""co1""#, r#""co9""#, 1);
    let foreign_kitchen = kitchen.replacen(r#""co1""#, r#""co9""#, 1);
    let (port, routed) = routed_port(vec![
        (
            "/pos/workspace?tab=history",
            Ok((200, foreign_sales.as_str())),
        ),
        (
            "/pos/workspace?tab=shifts",
            Ok((200, foreign_shifts.as_str())),
        ),
        (
            "/pos/front-workspace?tab=kitchen",
            Ok((200, foreign_kitchen.as_str())),
        ),
    ]);
    let texts = home_texts(Arc::new(port));
    assert!(texts.iter().any(|text| text == "workspace company mismatch"));
    assert!(texts.iter().any(|text| text == "!"));
    for title in ["Sale", "Kitchen", "Cash shifts", "History"] {
        assert!(!texts.iter().any(|text| text == title), "{title}");
    }
    assert!(!texts.concat().contains("Starts on"));
    let calls = routed.calls();
    assert!(!calls.is_empty());
    assert!(calls.iter().all(|call| {
        call.0 == "GET"
            && [
                "/pos/workspace?tab=history",
                "/pos/workspace?tab=shifts",
                "/pos/front-workspace?tab=kitchen",
            ]
            .iter()
            .any(|needle| call.1.contains(needle))
            && header(&call.2, "x-erpx-context-company") == Some("co1")
    }));
    let branch = PosError::Unavailable("workspace branch mismatch".to_owned());
    let wrong_sales = sales.replace(r#""bkk""#, r#""chi""#);
    let (port, routed) =
        routed_port(vec![("/pos/workspace?tab=history", Ok((200, wrong_sales.as_str())))]);
    assert_eq!(
        run(port.list_sales(None)).expect_err("foreign branch sales must fail"),
        branch.clone()
    );
    assert_eq!(routed.calls().len(), 1);
    let wrong_shifts = shifts.replace(r#""bkk""#, r#""chi""#);
    let (port, routed) = routed_port(vec![(
        "/pos/workspace?tab=shifts",
        Ok((200, wrong_shifts.as_str())),
    )]);
    assert_eq!(
        run(port.list_shifts()).expect_err("foreign branch shifts must fail"),
        branch.clone()
    );
    assert_eq!(routed.calls().len(), 1);
    let wrong_kitchen = kitchen.replace(r#""bkk""#, r#""chi""#);
    let (port, routed) = routed_port(vec![(
        "/pos/front-workspace?tab=kitchen",
        Ok((200, wrong_kitchen.as_str())),
    )]);
    assert_eq!(
        run(port.list_kitchen()).expect_err("foreign branch kitchen must fail"),
        branch
    );
    assert_eq!(routed.calls().len(), 1);
}

struct ReservationProbe {
    calls: Arc<Mutex<i64>>,
}

impl ReservationProbe {
    fn port(&self) -> Arc<dyn PosPort> {
        Arc::new(Self {
            calls: self.calls.clone(),
        })
    }
}

impl PosPort for ReservationProbe {
    fn list_sales<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, SalePage> {
        *self.calls.lock().expect("calls lock") += 1;
        Box::pin(async move {
            Ok(SalePage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_sale<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Sale>> {
        *self.calls.lock().expect("calls lock") += 1;
        Box::pin(async move { Ok(None) })
    }

    fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage> {
        *self.calls.lock().expect("calls lock") += 1;
        Box::pin(async move {
            Ok(ShiftPage {
                items: Vec::new(),
                next_cursor: None,
                registers: Vec::new(),
                movements: Vec::new(),
                can_sell: false,
                can_approve: false,
            })
        })
    }

    fn get_shift<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Shift>> {
        *self.calls.lock().expect("calls lock") += 1;
        Box::pin(async move { Ok(None) })
    }
}

fn reservation_record_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    ReservationRecord(
        port,
        "acme".to_owned(),
        "pms_record".to_owned(),
        "r1".to_owned(),
        "overview".to_owned(),
    )
}

fn reservation_record_foreign_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    ReservationRecord(
        port,
        "northstar".to_owned(),
        "pms_record".to_owned(),
        "r1".to_owned(),
        "overview".to_owned(),
    )
}

fn reservation_record_wrong_id_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    ReservationRecord(
        port,
        "acme".to_owned(),
        "pms_record".to_owned(),
        "r9".to_owned(),
        "overview".to_owned(),
    )
}

fn reservation_record_pos_kind_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    ReservationRecord(
        port,
        "acme".to_owned(),
        "pos_sale".to_owned(),
        "r1".to_owned(),
        "overview".to_owned(),
    )
}

#[test]
fn reservation_record_denied_without_port_calls() {
    assert!(reservation_record_ok("pms", "pms_record", "overview"));
    for root in [
        reservation_record_root,
        reservation_record_foreign_root,
        reservation_record_wrong_id_root,
        reservation_record_pos_kind_root,
    ] {
        let probe = ReservationProbe {
            calls: Arc::new(Mutex::new(0)),
        };
        drive_report(probe.port(), root);
        assert_eq!(*probe.calls.lock().expect("calls lock"), 0);
    }
}

const PERMISSION_LINE: &str =
    "You don't have permission to do this in this workspace. Ask an administrator if you need access.";
const MISSING_LINE: &str = "It may belong to another workspace, or it may no longer exist.";

fn shown(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|text| text == needle)
}

fn shown_part(texts: &[String], needle: &str) -> bool {
    texts.concat().contains(needle)
}

fn settle_texts(dom: &mut dioxus::dioxus_vdom::VirtualDom) -> Vec<String> {
    fn collect(texts: &mut Vec<String>, mutations: dioxus::dioxus_vdom::Mutations) {
        for edit in mutations.edits {
            match edit {
                dioxus::dioxus_vdom::Mutation::CreateText { value }
                | dioxus::dioxus_vdom::Mutation::SetText { value } => texts.push(value),
                dioxus::dioxus_vdom::Mutation::SetAttribute {
                    value: dioxus::dioxus_vdom::AttributeValue::Text(value),
                    ..
                } => texts.push(value),
                dioxus::dioxus_vdom::Mutation::SetAttribute {
                    value: dioxus::dioxus_vdom::AttributeValue::Int(value),
                    ..
                } => texts.push(value.to_string()),
                _ => {}
            }
        }
    }
    let mut texts = Vec::new();
    collect(&mut texts, dom.rebuild_to_vec());
    texts.extend(pump_texts(dom));
    texts
}

fn pump_texts(dom: &mut dioxus::dioxus_vdom::VirtualDom) -> Vec<String> {
    let mut texts = Vec::new();
    for _ in 0..64 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        for edit in mutations.edits {
            match edit {
                dioxus::dioxus_vdom::Mutation::CreateText { value }
                | dioxus::dioxus_vdom::Mutation::SetText { value } => texts.push(value),
                dioxus::dioxus_vdom::Mutation::SetAttribute {
                    value: dioxus::dioxus_vdom::AttributeValue::Text(value),
                    ..
                } => texts.push(value),
                dioxus::dioxus_vdom::Mutation::SetAttribute {
                    value: dioxus::dioxus_vdom::AttributeValue::Int(value),
                    ..
                } => texts.push(value.to_string()),
                _ => {}
            }
        }
        if done {
            break;
        }
    }
    texts
}

fn drive_texts(
    port: Arc<dyn PosPort>,
    root: fn(Arc<dyn PosPort>) -> dioxus::prelude::Element,
) -> Vec<String> {
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(root, port);
    settle_texts(&mut dom)
}

#[derive(Clone)]
struct RecordNavPort(Arc<dyn PosPort>);

impl PartialEq for RecordNavPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct RecordNavProps {
    port: RecordNavPort,
    stage: Arc<AtomicUsize>,
}

impl PartialEq for RecordNavProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port && Arc::ptr_eq(&self.stage, &other.stage)
    }
}

fn nav_props(port: Arc<dyn PosPort>, stage: Arc<AtomicUsize>) -> RecordNavProps {
    RecordNavProps {
        port: RecordNavPort(port),
        stage,
    }
}

fn report_nav_root(props: RecordNavProps) -> dioxus::prelude::Element {
    let id = match props.stage.load(Ordering::Relaxed) {
        1 => "dc2",
        2 => "dc9",
        _ => "dc1",
    };
    DayReportRecord(
        props.port.0.clone(),
        "acme".to_owned(),
        id.to_owned(),
        String::new(),
    )
}

fn initial_nav_root(props: RecordNavProps) -> dioxus::prelude::Element {
    let id = match props.stage.load(Ordering::Relaxed) {
        1 => "cnt-2",
        2 => "cnt-9",
        _ => "cnt-1",
    };
    InitialStockRecord(props.port.0.clone(), "acme".to_owned(), id.to_owned())
}

struct ReportNavProbe {
    closes: Vec<DayClose>,
    reports: Vec<DayReport>,
    fail: Arc<Mutex<Option<PosError>>>,
    lists: Arc<Mutex<i64>>,
    made: Arc<Mutex<i64>>,
}

impl ReportNavProbe {
    fn new() -> Self {
        Self {
            closes: vec![
                make_day_close("dc1", "bkk", "2026-12-17", "prepared", 1),
                make_day_close("dc2", "cnx", "2026-12-18", "prepared", 1),
            ],
            reports: vec![
                make_day_report(false, false, false),
                DayReport {
                    branch_id: "cnx".to_owned(),
                    business_date: "2026-12-18".to_owned(),
                    digest: "e".repeat(64),
                    ..make_day_report(false, false, false)
                },
            ],
            fail: Arc::new(Mutex::new(None)),
            lists: Arc::new(Mutex::new(0)),
            made: Arc::new(Mutex::new(0)),
        }
    }

    fn denied() -> Self {
        let probe = Self::new();
        *probe.fail.lock().expect("fail lock") = Some(PosError::Forbidden);
        probe
    }

    fn port(&self) -> Arc<dyn PosPort> {
        Arc::new(Self {
            closes: self.closes.clone(),
            reports: self.reports.clone(),
            fail: self.fail.clone(),
            lists: self.lists.clone(),
            made: self.made.clone(),
        })
    }
}

impl PosPort for ReportNavProbe {
    fn list_sales<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, SalePage> {
        Box::pin(async move {
            Ok(SalePage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_sale<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Sale>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage> {
        Box::pin(async move {
            Ok(ShiftPage {
                items: Vec::new(),
                next_cursor: None,
                registers: Vec::new(),
                movements: Vec::new(),
                can_sell: false,
                can_approve: false,
            })
        })
    }

    fn get_shift<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Shift>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_day_closes<'a>(&'a self) -> Fut<'a, DayClosePage> {
        *self.lists.lock().expect("lists lock") += 1;
        let fail = self.fail.lock().expect("fail lock").clone();
        let items = self.closes.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(DayClosePage {
                    items,
                    next_cursor: None,
                }),
            }
        })
    }

    fn get_day_report<'a>(
        &'a self,
        branch: &'a str,
        date: &'a str,
    ) -> Fut<'a, Option<DayReport>> {
        *self.made.lock().expect("made lock") += 1;
        let found = self
            .reports
            .iter()
            .find(|report| report.branch_id == branch && report.business_date == date)
            .cloned();
        Box::pin(async move { Ok(found) })
    }
}

fn front_desk_day_report_empty_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_day_report".to_owned(),
        "dc1".to_owned(),
        String::new(),
    )
}

fn day_report_empty_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    DayReportRecord(port, "acme".to_owned(), "dc1".to_owned(), String::new())
}

#[test]
fn front_desk_day_report_empty_section_shows_close_and_report() {
    let probe = ReportNavProbe::new();
    let lists = probe.lists.clone();
    let made = probe.made.clone();
    let texts = drive_texts(probe.port(), front_desk_day_report_empty_root);
    assert!(shown(&texts, "POS report"));
    assert!(shown(&texts, "bkk"));
    assert!(shown(&texts, "u1"));
    assert!(shown_part(&texts, &"d".repeat(64)));
    assert!(shown(&texts, "1,060.00 THB"));
    assert!(!shown(&texts, MISSING_LINE));
    assert!(*lists.lock().expect("lists lock") >= 1);
    assert!(*made.lock().expect("made lock") >= 1);
}

#[test]
fn day_report_forbidden_list_shows_no_permission_without_totals() {
    let probe = ReportNavProbe::denied();
    let made = probe.made.clone();
    let texts = drive_texts(probe.port(), day_report_empty_root);
    assert!(shown(&texts, "POS report"));
    assert!(shown(&texts, "No permission"));
    assert!(shown(&texts, PERMISSION_LINE));
    assert!(!shown(&texts, "Report digest"));
    assert!(!shown_part(&texts, &"d".repeat(64)));
    assert!(!shown_part(&texts, "1,060.00 THB"));
    assert_eq!(*made.lock().expect("made lock"), 0);
}

#[test]
fn day_report_navigation_drops_stale_close() {
    let probe = ReportNavProbe::new();
    let made = probe.made.clone();
    let stage = Arc::new(AtomicUsize::new(0));
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
        report_nav_root,
        nav_props(probe.port(), stage.clone()),
    );
    let first = settle_texts(&mut dom);
    assert!(shown(&first, "POS report"));
    assert!(shown(&first, "bkk"));
    assert!(shown_part(&first, &"d".repeat(64)));
    stage.store(1, Ordering::Relaxed);
    dom.mark_all_dirty();
    let second = pump_texts(&mut dom);
    assert!(shown(&second, "cnx"));
    assert!(shown_part(&second, &"e".repeat(64)));
    assert!(!shown(&second, "bkk"));
    assert!(!shown_part(&second, &"d".repeat(64)));
    let made_before = *made.lock().expect("made lock");
    stage.store(2, Ordering::Relaxed);
    dom.mark_all_dirty();
    let third = pump_texts(&mut dom);
    assert!(shown(&third, "POS report"));
    assert!(shown(&third, MISSING_LINE));
    assert!(!shown(&third, "cnx"));
    assert!(!shown_part(&third, &"e".repeat(64)));
    assert_eq!(*made.lock().expect("made lock"), made_before);
}

struct InitialProbe {
    fail: Arc<Mutex<Option<PosError>>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl InitialProbe {
    fn new() -> Self {
        Self {
            fail: Arc::new(Mutex::new(None)),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn denied() -> Self {
        let probe = Self::new();
        *probe.fail.lock().expect("fail lock") = Some(PosError::Forbidden);
        probe
    }

    fn port(&self) -> Arc<dyn PosPort> {
        Arc::new(Self {
            fail: self.fail.clone(),
            calls: self.calls.clone(),
        })
    }

    fn page_for(id: &str) -> InitialPage {
        let record_id = if id == "cnt-1" || id == "cnt-2" {
            id
        } else {
            "cnt-1"
        };
        InitialPage {
            company_id: "co1".to_owned(),
            available: true,
            currency: "THB".to_owned(),
            context_key: None,
            unavailable_reason: String::new(),
            can_prepare: true,
            sel_warehouse: "wh-1".to_owned(),
            sel_product: "pr-1".to_owned(),
            sel_date: "2026-12-18".to_owned(),
            readiness_posting: true,
            readiness_variance: true,
            readiness_period: true,
            warehouses: Vec::new(),
            branches: Vec::new(),
            products: Vec::new(),
            record: Some(InitialRecord {
                id: record_id.to_owned(),
                number: format!("CNT-{}", record_id.trim_start_matches("cnt-")),
                status: "draft".to_owned(),
                version: 2,
                count_date: "2026-12-18".to_owned(),
                reason: "Opening count".to_owned(),
                warehouse_name: "Store".to_owned(),
                sku: "SKU-1".to_owned(),
                product_name: "Rice".to_owned(),
                unit: "kg".to_owned(),
                tracking_mode: "none".to_owned(),
                counted_quantity: "10".to_owned(),
                counted_value: "500".to_owned(),
                unit_cost: "50".to_owned(),
                journal_id: String::new(),
                can_submit: true,
                can_approve: false,
                can_post: false,
                can_reject: false,
                can_cancel: true,
                lots: Vec::new(),
                decisions: Vec::new(),
            }),
        }
    }
}

impl PosPort for InitialProbe {
    fn list_sales<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, SalePage> {
        Box::pin(async move {
            Ok(SalePage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_sale<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Sale>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage> {
        Box::pin(async move {
            Ok(ShiftPage {
                items: Vec::new(),
                next_cursor: None,
                registers: Vec::new(),
                movements: Vec::new(),
                can_sell: false,
                can_approve: false,
            })
        })
    }

    fn get_shift<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Shift>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_initial_record<'a>(&'a self, id: &'a str) -> Fut<'a, InitialPage> {
        self.calls
            .lock()
            .expect("calls lock")
            .push(id.to_owned());
        let fail = self.fail.lock().expect("fail lock").clone();
        let page = Self::page_for(id);
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_initial_flow<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<FlowView>> {
        Box::pin(async move { Ok(None) })
    }
}

fn initial_record_root(port: Arc<dyn PosPort>) -> dioxus::prelude::Element {
    InitialStockRecord(port, "acme".to_owned(), "cnt-1".to_owned())
}

#[test]
fn initial_stock_record_shows_requested_count_and_decision() {
    let probe = InitialProbe::new();
    let calls = probe.calls.clone();
    let texts = drive_texts(probe.port(), initial_record_root);
    assert!(shown(&texts, "Initial stock count"));
    assert!(shown_part(&texts, "CNT-1 · draft"));
    assert!(shown(&texts, "Store · SKU-1 · Rice"));
    assert!(shown(&texts, "Submit, review or post this count"));
    assert!(!shown_part(&texts, "not available in the current workspace"));
    let seen = calls.lock().expect("calls lock").clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|id| id == "cnt-1"));
}

#[test]
fn initial_stock_record_forbidden_shows_no_permission_without_card() {
    let probe = InitialProbe::denied();
    let calls = probe.calls.clone();
    let texts = drive_texts(probe.port(), initial_record_root);
    assert!(shown(&texts, "Initial stock count"));
    assert!(shown(&texts, "No permission"));
    assert!(shown(&texts, PERMISSION_LINE));
    assert!(!shown_part(&texts, "CNT-1"));
    let seen = calls.lock().expect("calls lock").clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|id| id == "cnt-1"));
}

#[test]
fn initial_stock_record_navigation_drops_stale_count() {
    let probe = InitialProbe::new();
    let calls = probe.calls.clone();
    let stage = Arc::new(AtomicUsize::new(0));
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
        initial_nav_root,
        nav_props(probe.port(), stage.clone()),
    );
    let first = settle_texts(&mut dom);
    assert!(shown_part(&first, "CNT-1 · draft"));
    stage.store(1, Ordering::Relaxed);
    dom.mark_all_dirty();
    let second = pump_texts(&mut dom);
    assert!(shown_part(&second, "CNT-2 · draft"));
    assert!(!shown_part(&second, "CNT-1"));
    stage.store(2, Ordering::Relaxed);
    dom.mark_all_dirty();
    let third = pump_texts(&mut dom);
    assert!(shown(
        &third,
        "This count is not available in the current workspace."
    ));
    assert!(!shown_part(&third, "CNT-2"));
    let seen = calls.lock().expect("calls lock").clone();
    assert!(seen.iter().any(|id| id == "cnt-2"));
    assert!(seen.iter().any(|id| id == "cnt-9"));
}

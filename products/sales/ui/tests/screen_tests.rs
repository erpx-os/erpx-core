use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_sales_product_ui::port::{
    Doc, DocPage, Fut, HttpSalesPort, ReserveAction, SalesError, SalesPort,
};
use erpx_sales_product_ui::screens::{
    approve_reason_ok, doc_rows, error_line, held_retry, money, retryable,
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

#[derive(Clone)]
struct PostRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<(u16, String)>,
}

impl PostRec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new((status, body.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for PostRec {
    fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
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
        Ok(TransportResponse {
            status: self.reply.0,
            body: self.reply.1.clone(),
        })
    }
}

struct Mock {
    quotes: Vec<Doc>,
    orders: Vec<Doc>,
    fail: Option<SalesError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            quotes: vec![Doc {
                id: "q1".to_owned(),
                number: "QT-1".to_owned(),
                counterparty: "Acme".to_owned(),
                total_minor: 186_400,
                currency: "THB".to_owned(),
                state: "draft".to_owned(),
            }],
            orders: vec![
                Doc {
                    id: "o1".to_owned(),
                    number: "SO-1".to_owned(),
                    counterparty: "Northstar".to_owned(),
                    total_minor: 5_000,
                    currency: "THB".to_owned(),
                    state: "confirmed".to_owned(),
                },
                Doc {
                    id: "o2".to_owned(),
                    number: "SO-2".to_owned(),
                    counterparty: "Acme".to_owned(),
                    total_minor: 12_345,
                    currency: "THB".to_owned(),
                    state: "submitted".to_owned(),
                },
            ],
            fail: None,
        }
    }
}

impl SalesPort for Mock {
    fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        let page = DocPage {
            items: self.quotes.clone(),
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

    fn get_quote<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        let found = self.quotes.iter().find(|doc| doc.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        let page = DocPage {
            items: self.orders.clone(),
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

    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        let found = self.orders.iter().find(|doc| doc.id == id).cloned();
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
fn mock_quote_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_quotes(None)).expect("quote page");
    let rows = doc_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "QT-1");
    assert_eq!(rows[0].sub, "Acme · draft");
    assert_eq!(rows[0].amount, "1,864.00 THB");
    let found = run(mock.get_quote("q1")).expect("quote read");
    assert_eq!(found.map(|doc| doc.number), Some("QT-1".to_owned()));
    let absent = run(mock.get_quote("gone")).expect("missing read");
    assert_eq!(absent, None);
    let wrong_kind = run(mock.get_order("q1")).expect("wrong-kind read");
    assert_eq!(wrong_kind, None);
}

#[test]
fn mock_order_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_orders(None)).expect("order page");
    let rows = doc_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "SO-1");
    assert_eq!(rows[0].sub, "Northstar · confirmed");
    assert_eq!(rows[0].amount, "50.00 THB");
    assert_eq!(rows[1].amount, "123.45 THB");
    let found = run(mock.get_order("o1")).expect("order read");
    assert_eq!(
        found.map(|doc| doc.counterparty),
        Some("Northstar".to_owned())
    );
    let absent = run(mock.get_order("nope")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn empty_pages_have_no_rows() {
    let page = DocPage {
        items: Vec::new(),
        next_cursor: None,
    };
    assert!(doc_rows(&page).is_empty());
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
    assert!(error_line(&SalesError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&SalesError::Unauthorized));
    assert!(error_line(&SalesError::Forbidden).contains("permission"));
    assert!(!error_line(&SalesError::Forbidden).contains("Sign-in"));
    assert!(retryable(&SalesError::Forbidden));
    assert!(!held_retry(&SalesError::Forbidden));
    assert!(held_retry(&SalesError::Unauthorized));
    assert_eq!(
        error_line(&SalesError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&SalesError::NotFound));
    assert_eq!(
        error_line(&SalesError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&SalesError::Unavailable("down".to_owned())));
    assert!(!retryable(&SalesError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(SalesError::Unavailable("down".to_owned()));
    let err = run(mock.list_orders(None)).expect_err("page must fail");
    assert_eq!(err, SalesError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpSalesPort<Rec> {
    HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        transport,
    )
    .with_context(ctx())
}

const QUOTE_DETAIL: &str = r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","order_date":"2026-01-01","due_date":"2026-01-15","note":"","version":2,"subtotal_minor":170000,"tax_minor":16400,"discount_approval_required":0},"lines":[{"id":"l1","order_id":"q1","product_id":"prod1","sku":"SKU1","description":"Widget","quantity_milli":1000,"fulfilled_milli":0,"price_minor":170000,"tax_bps":965,"subtotal_minor":170000,"tax_minor":16400,"ordinal":0,"item_type":"stock","unit":"pcs"}]},"context":{}}"##;

const ORDER_DETAIL: &str = r##"{"data":{"order":{"id":"o1","kind":"sales","number":"SO-1","party_id":"p1","party_name":"Northstar","state":"confirmed","currency":"THB","order_date":"2026-01-02","due_date":"2026-01-20","note":"Handle with care","version":3,"subtotal_minor":4000,"tax_minor":1000,"discount_approval_required":1},"lines":[{"id":"l1","order_id":"o1","product_id":"prod1","sku":"SKU1","description":"Widget","quantity_milli":2000,"fulfilled_milli":500,"price_minor":2000,"tax_bps":2500,"subtotal_minor":4000,"tax_minor":1000,"ordinal":0,"item_type":"stock","unit":"pcs"}]},"context":{}}"##;

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_quotes_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_quotes(Some("cur/1"))).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/documents?kind=quote&cursor=cur%2F1"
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
fn http_list_orders_parse_page() {
    let rec = Rec::new(
        200,
        r##"{"data":{"items":[{"id":"o1","kind":"sales","number":"SO-1","party_id":"p1","party_name":"Northstar","state":"confirmed","currency":"THB","subtotal_minor":4000,"tax_minor":1000,"total_minor":5000}],"nextCursor":"cur2","hasMore":true},"context":{}}"##,
    );
    let port = http(rec.clone());
    let page = run(port.list_orders(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.items.len(), 1);
    let doc = &page.items[0];
    assert_eq!(doc.id, "o1");
    assert_eq!(doc.number, "SO-1");
    assert_eq!(doc.counterparty, "Northstar");
    assert_eq!(doc.total_minor, 5_000);
    assert_eq!(doc.currency, "THB");
    assert_eq!(doc.state, "confirmed");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/documents?kind=sales"
    );
}

#[test]
fn http_get_quote_parse_detail() {
    let rec = Rec::new(200, QUOTE_DETAIL);
    let port = http(rec.clone());
    let got = run(port.get_quote("q1")).expect("quote");
    let doc = got.expect("some quote");
    assert_eq!(doc.number, "QT-1");
    assert_eq!(doc.counterparty, "Acme");
    assert_eq!(doc.total_minor, 186_400);
    assert_eq!(doc.state, "draft");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/q1"
    );
}

#[test]
fn http_get_order_parse_detail() {
    let rec = Rec::new(200, ORDER_DETAIL);
    let port = http(rec.clone());
    let got = run(port.get_order("o1")).expect("order");
    let doc = got.expect("some order");
    assert_eq!(doc.total_minor, 5_000);
    assert_eq!(doc.counterparty, "Northstar");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/o1"
    );
}

#[test]
fn http_kind_mismatch_detail_is_none() {
    let rec = Rec::new(
        200,
        r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
    );
    let port = http(rec);
    assert_eq!(run(port.get_order("q1")).expect("read"), None);
    let rec = Rec::new(
        200,
        r##"{"data":{"order":{"id":"o1","kind":"sales","number":"SO-1","party_id":"p1","state":"confirmed","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
    );
    let port = http(rec);
    assert_eq!(run(port.get_quote("o1")).expect("read"), None);
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_quotes(None)).expect_err("must be unauthorized");
    assert_eq!(err, SalesError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_order("o1")).expect_err("must be forbidden");
    assert_eq!(err, SalesError::Forbidden);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ORDER_NOT_FOUND","message":"Order not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_quote("q9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ORDER_NOT_FOUND","message":"Order not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_order("o9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_orders(None)).expect_err("list 404 must fail");
    assert_eq!(err, SalesError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_quotes(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        SalesError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"SALES_UNAVAILABLE","message":"The Sales workspace is unavailable."}}"#,
    ));
    let err = run(port.list_orders(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        SalesError::Unavailable("The Sales workspace is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpSalesPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_quotes(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        SalesError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_quote("")).expect_err("empty id must fail");
    assert_eq!(err, SalesError::Invalid("quote id is required".to_owned()));
    let err = run(port.get_order("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        SalesError::Invalid("sales order id is required".to_owned())
    );
}

#[test]
fn http_list_malformed_bodies_are_unavailable() {
    let bodies = [
        r#"{"data":{"nextCursor":null},"context":{}}"#,
        r#"{"data":{"items":{},"nextCursor":null},"context":{}}"#,
        r#"{"data":{"items":[],"nextCursor":5},"context":{}}"#,
        r#"{"data":{"items":[]},"context":{}}"#,
        r#"{"context":{}}"#,
        r#"{"data":null,"context":{}}"#,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"sales","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0,"total_minor":999}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":"100","tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.list_quotes(None)).expect_err("malformed list must fail");
        assert!(
            matches!(err, SalesError::Unavailable(_)),
            "expected unavailable for {body}, got {err:?}"
        );
    }
    let port = http(Rec::new(
        200,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
    ));
    let err = run(port.list_orders(None)).expect_err("quote row in sales list must fail");
    assert!(matches!(err, SalesError::Unavailable(_)));
}

#[test]
fn http_detail_malformed_bodies_are_unavailable() {
    let bodies = [
        r##"{"data":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[]},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":{}},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":7,"number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":"quote","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
        r##"{"data":{"order":{"id":"q2","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
        r#"{"context":{}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.get_quote("q1")).expect_err("malformed detail must fail");
        assert!(
            matches!(err, SalesError::Unavailable(_)),
            "expected unavailable for {body}, got {err:?}"
        );
    }
}

#[test]
fn http_detail_generic_404_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_quote("q9")).expect_err("generic 404 must fail"),
        SalesError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_order("o9")).expect_err("generic 404 must fail"),
        SalesError::NotFound
    );
    let port = http(Rec::new(404, "{}"));
    assert_eq!(
        run(port.get_quote("q9")).expect_err("codeless 404 must fail"),
        SalesError::NotFound
    );
}

#[test]
fn http_detail_denied_and_transport_are_errors() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_quote("q1")).expect_err("denied detail must fail"),
        SalesError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.get_order("o1")).expect_err("denied detail must fail"),
        SalesError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"SALES_PERMISSION_REQUIRED","message":"No sales read"}}"#,
    ));
    assert_eq!(
        run(port.list_quotes(None)).expect_err("denied list must fail"),
        SalesError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_quote("q1")).expect_err("transport detail must fail"),
        SalesError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        500,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.get_order("o1")).expect_err("server detail must fail");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
}

#[test]
fn http_quote_detail_read_is_by_id_only() {
    let rec = Rec::new(200, QUOTE_DETAIL);
    let port = http(rec.clone());
    let detail = run(port.get_quote_detail("q1"))
        .expect("quote detail")
        .expect("some detail");
    assert_eq!(detail.doc.number, "QT-1");
    assert_eq!(detail.doc.counterparty, "Acme");
    assert_eq!(detail.version, 2);
    assert_eq!(detail.party_id, "p1");
    assert_eq!(detail.lines.len(), 1);
    assert_eq!(detail.lines[0].sku, "SKU1");
    assert!(!detail.discount_approval_required);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/q1"
    );
    let rec = Rec::new(200, QUOTE_DETAIL);
    let port = http(rec);
    assert_eq!(
        run(port.get_order_detail("q1")).expect("wrong-kind detail"),
        None
    );
    let rec = Rec::new(200, ORDER_DETAIL);
    let port = http(rec.clone());
    let detail = run(port.get_order_detail("o1"))
        .expect("order detail")
        .expect("some detail");
    assert_eq!(detail.doc.number, "SO-1");
    assert_eq!(detail.doc.counterparty, "Northstar");
    assert_eq!(detail.version, 3);
    assert_eq!(detail.note, "Handle with care");
    assert!(detail.discount_approval_required);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, ORDER_DETAIL);
    let port = http(rec);
    assert_eq!(
        run(port.get_quote_detail("o1")).expect("wrong-kind detail"),
        None
    );
}

#[test]
fn http_detail_missing_fields_are_unavailable() {
    let variants = [
        QUOTE_DETAIL.replace("\"party_name\":\"Acme\",", ""),
        QUOTE_DETAIL.replace("\"discount_approval_required\":0}", "}"),
        QUOTE_DETAIL.replace("\"discount_approval_required\":0", "\"discount_approval_required\":2"),
        QUOTE_DETAIL.replace("\"note\":\"\",", ""),
        QUOTE_DETAIL.replace("\"order_date\":\"2026-01-01\",", ""),
    ];
    for body in &variants {
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let err = run(port.get_quote_detail("q1")).expect_err("detail must fail");
        assert!(
            matches!(err, SalesError::Unavailable(_)),
            "expected unavailable for {body}, got {err:?}"
        );
        assert_eq!(rec.calls().len(), 1);
        let port = http(Rec::new(200, body));
        let err = run(port.get_quote("q1")).expect_err("doc read must fail");
        assert!(matches!(err, SalesError::Unavailable(_)));
    }
}

#[test]
fn http_get_doc_incomplete_lines_are_unavailable() {
    let body = r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","order_date":"2026-01-01","due_date":"2026-01-15","note":"","version":2,"subtotal_minor":170000,"tax_minor":16400,"discount_approval_required":0},"lines":[{"id":"l1"}]},"context":{}}"##;
    let rec = Rec::new(200, body);
    let port = http(rec.clone());
    let err = run(port.get_quote("q1")).expect_err("incomplete lines must fail");
    assert!(matches!(err, SalesError::Unavailable(_)));
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(200, body));
    let err = run(port.get_quote_detail("q1")).expect_err("incomplete lines must fail");
    assert!(matches!(err, SalesError::Unavailable(_)));
}

#[test]
fn http_detail_not_found_denied_and_transport_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ORDER_NOT_FOUND","message":"Order not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.get_quote_detail("q9")).expect("read"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ORDER_NOT_FOUND","message":"Order not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_order_detail("o9")).expect("read"), None);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_quote_detail("q1")).expect_err("denied detail must fail"),
        SalesError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_order_detail("o1")).expect_err("transport detail must fail"),
        SalesError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_quote_detail("q9")).expect_err("generic 404 must fail"),
        SalesError::NotFound
    );
}

fn http_post(transport: PostRec) -> HttpSalesPort<PostRec> {
    HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

#[test]
fn http_reservation_reason_counts_scalars() {
    let receipt = r#"{"data":{"id":"o1","version":3},"context":{}}"#;
    let rec = PostRec::new(200, receipt);
    let port = http_post(rec.clone());
    let reason = "é".repeat(500);
    let got = run(port.change_reservation(
        "o1",
        ReserveAction::Reserve,
        2,
        "l1",
        1000,
        Some(1_767_225_600_000),
        &reason,
        "sales-stock-o1-reserve-v2-abcdef0123456789",
    ))
    .expect("reservation");
    assert_eq!(got.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/o1/reservations"
    );
    let rec = PostRec::new(200, receipt);
    let port = http_post(rec.clone());
    let err = run(port.change_reservation(
        "o1",
        ReserveAction::Reserve,
        2,
        "l1",
        1000,
        Some(1_767_225_600_000),
        &"é".repeat(501),
        "sales-stock-o1-reserve-v2-abcdef0123456789",
    ))
    .expect_err("overlong reason must fail locally");
    assert_eq!(
        err,
        SalesError::Invalid("Add a reservation reason of 3 to 500 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(200, receipt);
    let port = http_post(rec.clone());
    let err = run(port.change_reservation(
        "o1",
        ReserveAction::Reserve,
        2,
        "l1",
        1000,
        Some(1_767_225_600_000),
        "éé",
        "sales-stock-o1-reserve-v2-abcdef0123456789",
    ))
    .expect_err("short reason must fail locally");
    assert_eq!(
        err,
        SalesError::Invalid("Add a reservation reason of 3 to 500 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn css_uses_horizon_pulse_tokens() {
    let css = include_str!("../src/sales.css");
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
    for hex in ["#17202b", "#62748a", "#d8e0ea", "#b9cbdf", "#1d5fb8"] {
        assert!(
            css.contains(&format!("var(--ui-")),
            "hex {hex} has no token fallback context"
        );
        assert!(!css.contains(&format!(":{hex}")), "bare hex {hex} after colon");
        assert!(!css.contains(&format!(" {hex}")), "bare hex {hex} after space");
    }
}

#[test]
fn css_keyboard_focus_and_reduced_motion_hold() {
    let css = include_str!("../src/sales.css");
    assert!(css.contains(":focus-visible"));
    assert!(css.contains(".sal-input:focus-visible"));
    assert!(css.contains(".sal-row:focus-visible"));
    assert!(css.contains(".sal-btn:focus-visible"));
    assert!(css.contains("@media (prefers-reduced-motion: reduce)"));
    assert!(css.contains("transition:none"));
    assert!(css.contains("animation:none"));
}

#[test]
fn approve_reason_counts_code_points() {
    assert!(approve_reason_ok(true, "abcde"));
    assert!(approve_reason_ok(true, "  abcde  "));
    assert!(!approve_reason_ok(true, "abcd"));
    assert!(!approve_reason_ok(true, "😀😀😀"));
    assert!(approve_reason_ok(true, &"😀".repeat(5)));
    assert!(approve_reason_ok(true, &"a".repeat(1000)));
    assert!(!approve_reason_ok(true, &"a".repeat(1001)));
    assert!(approve_reason_ok(false, ""));
}

#[test]
fn screens_source_has_no_mock_rows() {
    let src = include_str!("../src/screens.rs");
    let port = include_str!("../src/port.rs");
    for banned in ["Mock::", "sample()", "QT-1", "SO-1", "Acme"] {
        assert!(!src.contains(banned), "screens.rs contains {banned}");
        assert!(!port.contains(banned), "port.rs contains {banned}");
    }
}

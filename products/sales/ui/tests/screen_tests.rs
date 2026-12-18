use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::prelude::dioxus_vdom::Mutation;
use dioxus::prelude::{Element, VirtualDom};
use erpx_client::{Context, Transport, TransportResponse};
use erpx_sales_product_ui::port::{
    Action, Detail, Doc, DocPage, FuAct, FuChange, FuCreate, FuDetail, FuEvent, FuItem,
    FuRecipient, FuSource, FuView, Fut, HttpSalesPort, Line, PriceAct, PriceInput, PriceItem,
    PriceItemIn, PriceList, PriceWorkspace, ReserveAction, SalesError, SalesPort, SvcInput,
    SvcProduct, SvcView,
};
use erpx_sales_product_ui::screens::{
    DraftItem, FollowupList, FollowupRecord, OrderList, OrderRecord, PricingList, PricingRecord,
    QuoteList, QuoteRecord, SalesHome, ServiceCatalogue, approve_reason_ok, bps_text, doc_rows,
    draft_items_of, error_line, fu_actions, fu_can_create, fu_change_input, fu_change_key,
    fu_create_key, fu_event_text, fu_form_input, fu_row, fu_status_text, held_retry, money,
    parse_bps, parse_price_minor, parse_tax_percent, price_actions, price_create_key,
    price_filter, price_form_input, price_item_row, price_items_of, price_key, price_reason_ok,
    price_rows, price_status_ok, price_status_text, price_text, retryable, svc_can_create,
    svc_form_input, svc_notice, svc_row, svc_rows, svc_status_text,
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

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by commands".to_owned())
    }
}

struct Mock {
    quotes: Vec<Doc>,
    orders: Vec<Doc>,
    fail: Option<SalesError>,
    quote_detail: Option<Detail>,
    order_detail: Option<Detail>,
    workspace: Option<PriceWorkspace>,
    svc: Option<SvcView>,
    fu_view: Option<FuView>,
    fu_detail: Option<FuDetail>,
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
            quote_detail: None,
            order_detail: None,
            workspace: None,
            svc: None,
            fu_view: None,
            fu_detail: None,
        }
    }
}

fn filtered_page(docs: &[Doc], cursor: Option<&str>, search: &str, status: Option<&str>) -> DocPage {
    let needle = search.trim().to_lowercase();
    let items = docs
        .iter()
        .filter(|doc| {
            status.is_none_or(|want| doc.state == want)
                && (needle.is_empty()
                    || doc.number.to_lowercase().contains(&needle)
                    || doc.counterparty.to_lowercase().contains(&needle)
                    || doc.state.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect();
    let _ = cursor;
    DocPage {
        items,
        next_cursor: None,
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

    fn list_quotes_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        let page = filtered_page(&self.quotes, cursor, search, status);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_orders_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        let page = filtered_page(&self.orders, cursor, search, status);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_quote_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Detail>> {
        let found = self
            .quote_detail
            .as_ref()
            .filter(|detail| detail.doc.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_order_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Detail>> {
        let found = self
            .order_detail
            .as_ref()
            .filter(|detail| detail.doc.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn pricing_workspace<'a>(&'a self) -> Fut<'a, PriceWorkspace> {
        let held = self.workspace.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(held) => Ok(held),
                    None => Err(SalesError::Unavailable(
                        "price-list workspace is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn service_view<'a>(&'a self) -> Fut<'a, SvcView> {
        let held = self.svc.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(held) => Ok(held),
                    None => Err(SalesError::Unavailable(
                        "service catalogue is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn followup_workspace<'a>(&'a self, order_id: Option<&'a str>) -> Fut<'a, FuView> {
        let mut held = self.fu_view.clone();
        if let (Some(view), Some(want)) = (&mut held, order_id) {
            view.items.retain(|item| item.order_id == want);
        }
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(held) => Ok(held),
                    None => Err(SalesError::Unavailable(
                        "follow-up workspace is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn followup_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<FuDetail>> {
        let held = self.fu_detail.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(detail) if detail.item.id == id => Ok(Some(detail)),
                    Some(_) => Ok(None),
                    None => Err(SalesError::Unavailable(
                        "follow-up detail is not available from this source".to_owned(),
                    )),
                },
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

fn plist_draft() -> PriceList {
    PriceList {
        id: "pl1".to_owned(),
        company_id: "co1".to_owned(),
        name: "Standard THB".to_owned(),
        currency: "THB".to_owned(),
        customer_id: None,
        customer_name: None,
        valid_from: "2026-01-01".to_owned(),
        valid_until: "2026-12-31".to_owned(),
        max_bps: 500,
        status: "draft".to_owned(),
        version: 2,
        created_by: "u1".to_owned(),
        approved_by: None,
        approval_reason: None,
        activated_at: None,
    }
}

fn plist_active() -> PriceList {
    PriceList {
        id: "pl2".to_owned(),
        company_id: "co1".to_owned(),
        name: "VIP".to_owned(),
        currency: "THB".to_owned(),
        customer_id: Some("c1".to_owned()),
        customer_name: Some("Acme".to_owned()),
        valid_from: "2026-01-01".to_owned(),
        valid_until: "2026-12-31".to_owned(),
        max_bps: 1000,
        status: "active".to_owned(),
        version: 3,
        created_by: "u1".to_owned(),
        approved_by: Some("u2".to_owned()),
        approval_reason: Some("Approved pricing".to_owned()),
        activated_at: Some(300),
    }
}

fn price_input() -> PriceInput {
    PriceInput {
        name: "Standard THB".to_owned(),
        currency: "thb".to_owned(),
        customer_id: None,
        valid_from: "2026-01-01".to_owned(),
        valid_until: "2026-12-31".to_owned(),
        max_bps: 500,
        items: vec![PriceItemIn {
            product_id: "prod1".to_owned(),
            price_minor: 19_900,
            tax_bps: 700,
        }],
    }
}

fn draft_item() -> DraftItem {
    DraftItem {
        key: "row-0".to_owned(),
        product: "prod1".to_owned(),
        price: "199.00".to_owned(),
        tax: "700".to_owned(),
    }
}

const WS_BODY: &str = r##"{"lists":[{"id":"pl1","company_id":"co1","name":"Standard THB","currency":"THB","customer_id":null,"valid_from":"2026-01-01","valid_until":"2026-12-31","max_auto_discount_bps":500,"status":"draft","version":2,"created_by":"u1","approved_by":null,"approval_reason":null,"activated_at":null,"created_at":100,"updated_at":200,"customer_name":null},{"id":"pl2","company_id":"co1","name":"VIP","currency":"THB","customer_id":"c1","valid_from":"2026-01-01","valid_until":"2026-12-31","max_auto_discount_bps":1000,"status":"active","version":3,"created_by":"u1","approved_by":"u2","approval_reason":"Approved pricing","activated_at":300,"created_at":100,"updated_at":300,"customer_name":"Acme"}],"items":[{"id":"i1","price_list_id":"pl1","product_id":"prod1","price_minor":19900,"tax_bps":700,"ordinal":1,"sku":"SKU1","product_name":"Widget"},{"id":"i3","price_list_id":"pl1","product_id":"prod3","price_minor":500,"tax_bps":0,"ordinal":0,"sku":"SKU3","product_name":"Gadget"},{"id":"i2","price_list_id":"pl2","product_id":"prod2","price_minor":250,"tax_bps":700,"ordinal":0,"sku":"SKU2","product_name":"Cable"}]}"##;

fn post_http(transport: PostRec) -> HttpSalesPort<PostRec> {
    HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

#[test]
fn price_helpers_format_and_parse() {
    assert_eq!(price_text(19_900), "199.00");
    assert_eq!(price_text(0), "0.00");
    assert_eq!(price_text(5), "0.05");
    assert_eq!(price_text(-500), "-5.00");
    assert_eq!(parse_price_minor("199"), Some(19_900));
    assert_eq!(parse_price_minor("199.5"), Some(19_950));
    assert_eq!(parse_price_minor("0.05"), Some(5));
    assert_eq!(parse_price_minor(" 12.3 "), Some(1_230));
    assert_eq!(parse_price_minor("1.234"), None);
    assert_eq!(parse_price_minor("1."), None);
    assert_eq!(parse_price_minor(".5"), None);
    assert_eq!(parse_price_minor("-1"), None);
    assert_eq!(parse_price_minor("1.2.3"), None);
    assert_eq!(parse_price_minor(""), None);
    assert_eq!(parse_bps("500"), Some(500));
    assert_eq!(parse_bps("0"), Some(0));
    assert_eq!(parse_bps("10001"), None);
    assert_eq!(parse_bps("-1"), None);
    assert_eq!(parse_bps("5.0"), None);
    assert_eq!(bps_text(500), "5.00%");
    assert_eq!(bps_text(5), "0.05%");
    assert_eq!(bps_text(10_000), "100.00%");
    assert!(price_status_ok(""));
    assert!(price_status_ok("active"));
    assert!(!price_status_ok("paused"));
    assert_eq!(price_status_text("superseded"), "Superseded");
    assert_eq!(price_actions("draft"), vec![PriceAct::Activate, PriceAct::Cancel]);
    assert!(price_actions("active").is_empty());
    assert!(price_actions("cancelled").is_empty());
    assert!(!price_reason_ok("abc"));
    assert!(price_reason_ok("abcde"));
    assert!(price_reason_ok("ab\ncde"));
    assert!(!price_reason_ok("abcd\u{1}"));
    let key = price_key("pl1", "activate", 2, "abcdef0123456789abcdef0123456789");
    assert!(key.len() <= 100);
    assert!(key.contains("activate"));
    assert!(price_create_key("abcdef0123456789abcdef0123456789").len() <= 100);
}

#[test]
fn price_form_input_builds_and_rejects() {
    let ok = price_form_input(
        "  Standard THB ",
        "thb",
        "",
        "2026-01-01",
        "2026-12-31",
        "500",
        &[draft_item()],
    )
    .expect("valid form");
    assert_eq!(ok.name, "Standard THB");
    assert_eq!(ok.currency, "THB");
    assert_eq!(ok.customer_id, None);
    assert_eq!(ok.max_bps, 500);
    assert_eq!(ok.items[0].product_id, "prod1");
    assert_eq!(ok.items[0].price_minor, 19_900);
    assert_eq!(ok.items[0].tax_bps, 700);
    let scoped = price_form_input(
        "VIP list",
        "USD",
        "c1",
        "2026-01-01",
        "2026-01-01",
        "0",
        &[draft_item()],
    )
    .expect("scoped form");
    assert_eq!(scoped.customer_id.as_deref(), Some("c1"));
    assert_eq!(
        price_form_input("ab", "THB", "", "2026-01-01", "2026-12-31", "0", &[draft_item()])
            .expect_err("short name"),
        "Use a price-list name of 3 to 160 characters."
    );
    assert!(price_form_input(
        "Valid name",
        "THB",
        "",
        "2026-12-31",
        "2026-01-01",
        "0",
        &[draft_item()]
    )
    .is_err());
    assert!(price_form_input(
        "Valid name",
        "THB",
        "",
        "2026-01-01",
        "2026-12-31",
        "10001",
        &[draft_item()]
    )
    .is_err());
    let mut dup = draft_item();
    dup.key = "row-1".to_owned();
    assert_eq!(
        price_form_input(
            "Valid name",
            "THB",
            "",
            "2026-01-01",
            "2026-12-31",
            "0",
            &[draft_item(), dup]
        )
        .expect_err("duplicate product"),
        "Each product may appear once."
    );
    let mut bad_price = draft_item();
    bad_price.price = "1.234".to_owned();
    assert_eq!(
        price_form_input(
            "Valid name",
            "THB",
            "",
            "2026-01-01",
            "2026-12-31",
            "0",
            &[bad_price]
        )
        .expect_err("bad price"),
        "Enter each price with up to two decimals."
    );
    assert!(price_form_input("Valid name", "THB", "", "2026-01-01", "2026-12-31", "0", &[])
        .is_err());
}

#[test]
fn price_rows_filter_and_items() {
    let lists = vec![plist_draft(), plist_active()];
    let rows = price_rows(&lists);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Standard THB");
    assert!(rows[0].sub.contains("draft"));
    assert!(rows[0].sub.contains("All customers"));
    assert_eq!(rows[0].amount, "THB · max 5.00%");
    assert_eq!(rows[1].amount, "THB · max 10.00%");
    assert_eq!(price_filter(&lists, "vip", "").len(), 1);
    assert_eq!(price_filter(&lists, "acme", "")[0].id, "pl2");
    assert_eq!(price_filter(&lists, "", "draft")[0].id, "pl1");
    assert_eq!(price_filter(&lists, "", "").len(), 2);
    assert!(price_filter(&lists, "missing", "").is_empty());
    let ws = PriceWorkspace {
        lists: lists.clone(),
        items: vec![
            PriceItem {
                id: "i1".to_owned(),
                price_list_id: "pl1".to_owned(),
                product_id: "prod1".to_owned(),
                sku: "SKU1".to_owned(),
                product_name: "Widget".to_owned(),
                price_minor: 19_900,
                tax_bps: 700,
                ordinal: 1,
            },
            PriceItem {
                id: "i3".to_owned(),
                price_list_id: "pl1".to_owned(),
                product_id: "prod3".to_owned(),
                sku: "SKU3".to_owned(),
                product_name: "Gadget".to_owned(),
                price_minor: 500,
                tax_bps: 0,
                ordinal: 0,
            },
        ],
    };
    let items = price_items_of(&ws, "pl1");
    assert_eq!(items[0].id, "i3");
    assert_eq!(items[1].id, "i1");
    let drafts = draft_items_of(&items);
    assert_eq!(drafts[1].product, "prod1");
    assert_eq!(drafts[1].price, "199.00");
    assert_eq!(drafts[1].tax, "700");
    let row = price_item_row(&items[1], "THB");
    assert_eq!(row.title, "Widget");
    assert_eq!(row.amount, "199.00 THB");
    assert!(price_items_of(&ws, "pl2").is_empty());
}

#[test]
fn http_pricing_workspace_parse() {
    let rec = Rec::new(200, WS_BODY);
    let port = http(rec.clone());
    let ws = run(port.pricing_workspace()).expect("workspace");
    assert_eq!(ws.lists.len(), 2);
    assert_eq!(ws.items.len(), 3);
    assert_eq!(ws.lists[0].name, "Standard THB");
    assert_eq!(ws.lists[0].status, "draft");
    assert_eq!(ws.lists[0].customer_id, None);
    assert_eq!(ws.lists[1].approved_by.as_deref(), Some("u2"));
    assert_eq!(ws.lists[1].activated_at, Some(300));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/price-list-workspace"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let enveloped = format!(r#"{{"data":{WS_BODY},"context":{{}}}}"#);
    let port = http(Rec::new(200, &enveloped));
    let ws = run(port.pricing_workspace()).expect("enveloped workspace");
    assert_eq!(ws.lists.len(), 2);
}

#[test]
fn http_pricing_workspace_rejects_malformed() {
    let cases = [
        WS_BODY.replace("\"company_id\":\"co1\"", "\"company_id\":\"other\""),
        WS_BODY.replace("\"approved_by\":\"u2\"", "\"approved_by\":null"),
        WS_BODY.replace("\"status\":\"active\"", "\"status\":\"paused\""),
        WS_BODY.replace("\"price_list_id\":\"pl2\"", "\"price_list_id\":\"pl9\""),
        WS_BODY.replace("\"id\":\"pl2\"", "\"id\":\"pl1\""),
        WS_BODY.replace("\"name\":\"Standard THB\"", "\"name\":\"Ab\""),
        format!("{{\"extra\":1,{}", &WS_BODY[1..]),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        let err = run(port.pricing_workspace()).expect_err("must be unavailable");
        assert!(
            matches!(err, SalesError::Unavailable(_)),
            "unexpected error {err:?}"
        );
    }
}

#[test]
fn http_pricing_workspace_errors() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.pricing_workspace()).expect_err("401"),
        SalesError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"COMPANY_PRICING_SCOPE_REQUIRED","message":"Use a Company sales assignment."}}"#,
    ));
    assert_eq!(
        run(port.pricing_workspace()).expect_err("403"),
        SalesError::Forbidden
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"SALES_PRICE_LIST_WORKSPACE_UNAVAILABLE","message":"unavailable"}}"#,
    ));
    assert!(matches!(
        run(port.pricing_workspace()).expect_err("503"),
        SalesError::Unavailable(_)
    ));
    let rec = Rec::new(200, WS_BODY);
    let port = HttpSalesPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    assert_eq!(
        run(port.pricing_workspace()).expect_err("empty slug"),
        SalesError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.pricing_workspace()).expect_err("mock has no workspace"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_create_price_list_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"price-list-test-key-1","status":"draft","version":1},"context":{}}"#,
    );
    let port = post_http(rec.clone());
    let receipt = run(port.create_price_list(&price_input(), "test-key-1")).expect("create");
    assert_eq!(receipt.id, "price-list-test-key-1");
    assert_eq!(receipt.status, "draft");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/pricing"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("test-key-1"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"name\":\"Standard THB\""));
    assert!(body.contains("\"currency\":\"THB\""));
    assert!(body.contains("\"customerId\":null"));
    assert!(body.contains("\"maxAutoDiscountBps\":500"));
    assert!(body.contains("\"productId\":\"prod1\""));
    assert!(body.contains("\"price\":\"199.00\""));
    assert!(body.contains("\"taxBps\":700"));
    let wrong = PostRec::new(
        200,
        r#"{"data":{"id":"price-list-other","status":"draft","version":1},"context":{}}"#,
    );
    let port = post_http(wrong);
    assert!(matches!(
        run(port.create_price_list(&price_input(), "test-key-1")).expect_err("wrong id"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_update_and_decide_shapes() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"pl1","status":"draft","version":3},"context":{}}"#,
    );
    let port = post_http(rec.clone());
    let receipt = run(port.update_price_list("pl1", &price_input(), 2, "test-key-2"))
        .expect("update");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/pricing/pl1/edit"
    );
    assert!(calls[0].0.contains("\"expectedVersion\":2"));
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"pl1","status":"active","version":3},"context":{}}"#,
    );
    let port = post_http(rec.clone());
    let receipt = run(port.decide_price_list(
        "pl1",
        PriceAct::Activate,
        2,
        "  Approved pricing  ",
        "test-key-3",
    ))
    .expect("activate");
    assert_eq!(receipt.status, "active");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/pricing/pl1"
    );
    assert!(calls[0].0.contains("\"action\":\"activate\""));
    assert!(calls[0].0.contains("\"reason\":\"Approved pricing\""));
    assert!(calls[0].0.contains("\"expectedVersion\":2"));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"pl1","status":"cancelled","version":3},"context":{}}"#,
    ));
    let receipt = run(port.decide_price_list(
        "pl1",
        PriceAct::Cancel,
        2,
        "No longer needed",
        "test-key-4",
    ))
    .expect("cancel");
    assert_eq!(receipt.status, "cancelled");
}

#[test]
fn http_pricing_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = post_http(rec.clone());
    let mut bad = price_input();
    bad.name = "ab".to_owned();
    assert!(matches!(
        run(port.create_price_list(&bad, "test-key-1")).expect_err("short name"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.decide_price_list("pl1", PriceAct::Activate, 2, "abc", "test-key-3"))
            .expect_err("short reason"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.update_price_list("pl1", &price_input(), 0, "test-key-2"))
            .expect_err("zero version"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.create_price_list(&price_input(), "short")).expect_err("short key"),
        SalesError::Invalid(_)
    ));
    let long_key = "a".repeat(101);
    assert!(matches!(
        run(port.create_price_list(&price_input(), &long_key)).expect_err("long key"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_pricing_command_errors() {
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_PRICING_PERMISSION_REQUIRED","message":"No pricing access"}}"#,
    ));
    assert_eq!(
        run(port.create_price_list(&price_input(), "test-key-1")).expect_err("403"),
        SalesError::Forbidden
    );
    let port = post_http(PostRec::new(
        409,
        r#"{"error":{"code":"PRICE_LIST_CHANGED","message":"The price list changed. Reload and try again."}}"#,
    ));
    assert_eq!(
        run(port.update_price_list("pl1", &price_input(), 2, "test-key-2")).expect_err("409"),
        SalesError::Conflict("The price list changed. Reload and try again.".to_owned())
    );
    let port = post_http(PostRec::new(
        422,
        r#"{"error":{"code":"PRICE_LIST_PRODUCT_INVALID","message":"Every price-list product must be active."}}"#,
    ));
    assert_eq!(
        run(port.create_price_list(&price_input(), "test-key-1")).expect_err("422"),
        SalesError::Invalid("Every price-list product must be active.".to_owned())
    );
    let port = post_http(PostRec::new(
        404,
        r#"{"error":{"code":"PRICE_LIST_NOT_FOUND","message":"Price list not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.decide_price_list("pl9", PriceAct::Cancel, 1, "No longer needed", "test-key-9"))
            .expect_err("404"),
        SalesError::NotFound
    );
}

fn svc_product() -> SvcProduct {
    SvcProduct {
        id: "p1".to_owned(),
        sku: "SVC-1".to_owned(),
        name: "Support".to_owned(),
        unit: "each".to_owned(),
        price_minor: 1250,
        tax_bps: 700,
        status: "active".to_owned(),
        version: 1,
    }
}

fn svc_view() -> SvcView {
    SvcView {
        company_id: "co1".to_owned(),
        available: true,
        context_key: Some("ctx-1".to_owned()),
        currency: Some("THB".to_owned()),
        can_create: true,
        products: vec![svc_product()],
        unavailable_reason: None,
    }
}

fn svc_input() -> SvcInput {
    SvcInput {
        sku: "SVC-9".to_owned(),
        name: "New service".to_owned(),
        unit: "each".to_owned(),
        price_minor: 1250,
        tax_bps: 700,
    }
}

const SVC_BODY: &str = r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":1250,"taxBps":700,"status":"active","version":1},{"id":"p2","sku":"SVC-2","name":"Old service","unit":"hour","priceMinor":0,"taxBps":0,"status":"archived","version":3}],"unavailableReason":null},"context":{}}"##;

#[test]
fn http_service_view_request_and_parse() {
    let rec = Rec::new(200, SVC_BODY);
    let port = http(rec.clone());
    let view = run(port.service_view()).expect("service view");
    assert_eq!(view.company_id, "co1");
    assert!(view.available);
    assert_eq!(view.context_key.as_deref(), Some("ctx-1"));
    assert_eq!(view.currency.as_deref(), Some("THB"));
    assert!(view.can_create);
    assert_eq!(view.unavailable_reason, None);
    assert_eq!(view.products.len(), 2);
    assert_eq!(view.products[0].sku, "SVC-1");
    assert_eq!(view.products[0].price_minor, 1250);
    assert_eq!(view.products[0].tax_bps, 700);
    assert_eq!(view.products[1].status, "archived");
    assert_eq!(view.products[1].version, 3);
    let rows = svc_rows(&view);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Support");
    assert_eq!(rows[0].sub, "SVC-1 · each · Active");
    assert_eq!(rows[0].amount, "12.50 THB");
    assert_eq!(rows[1].sub, "SVC-2 · hour · Archived");
    assert_eq!(rows[1].amount, "0.00 THB");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-service-products"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_service_view_unavailable_reasons_gate_create() {
    let cases: [(&str, &str, bool); 3] = [
        (
            r##"{"data":{"companyId":"co1","available":false,"contextKey":null,"currency":null,"canCreate":false,"products":[],"unavailableReason":"authority-required"}}"##,
            "Use a current authorized Sales work role.",
            false,
        ),
        (
            r##"{"data":{"companyId":"co1","available":false,"contextKey":null,"currency":null,"canCreate":false,"products":[],"unavailableReason":"purchase-required"}}"##,
            "Current Sales purchase history access is required.",
            false,
        ),
        (
            r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":false,"products":[],"unavailableReason":"sales-posting-required"}}"##,
            "Prepare and independently review Sales posting before adding services.",
            true,
        ),
    ];
    for (body, notice, available) in cases {
        let port = http(Rec::new(200, body));
        let view = run(port.service_view()).expect("view");
        assert_eq!(view.available, available);
        assert_eq!(svc_notice(&view).as_deref(), Some(notice));
        assert!(!svc_can_create(&view));
    }
    let port = http(Rec::new(200, SVC_BODY));
    let view = run(port.service_view()).expect("view");
    assert!(svc_can_create(&view));
    assert_eq!(svc_notice(&view), None);
}

#[test]
fn http_service_view_malformed_bodies_are_unavailable() {
    let bodies: [&str; 8] = [
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[],"unavailableReason":null,"extra":1}}"##,
        r##"{"data":{"companyId":"other","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[],"unavailableReason":null}}"##,
        r##"{"data":{"companyId":"co1","available":false,"contextKey":null,"currency":null,"canCreate":true,"products":[],"unavailableReason":null}}"##,
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":false,"products":[],"unavailableReason":"unknown-reason"}}"##,
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":-1,"taxBps":700,"status":"active","version":1}],"unavailableReason":null}}"##,
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":100,"taxBps":10001,"status":"active","version":1}],"unavailableReason":null}}"##,
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":100,"taxBps":0,"status":"draft","version":1}],"unavailableReason":null}}"##,
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":100,"taxBps":0,"status":"active","version":1},{"id":"p1","sku":"SVC-2","name":"Again","unit":"each","priceMinor":100,"taxBps":0,"status":"active","version":1}],"unavailableReason":null}}"##,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        assert!(matches!(
            run(port.service_view()).expect_err("malformed view"),
            SalesError::Unavailable(_)
        ));
    }
}

#[test]
fn http_create_service_product_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"products-test-key-1","version":1},"context":{}}"#,
    );
    let port = post_http(rec.clone());
    let receipt = run(
        port.create_service_product(&svc_input(), "test-key-1"),
    )
    .expect("create");
    assert_eq!(receipt.id, "products-test-key-1");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-service-products"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("test-key-1")
    );
    assert!(calls[0].0.contains("\"itemType\":\"service\""));
    assert!(calls[0].0.contains("\"trackingMode\":\"none\""));
    assert!(calls[0].0.contains("\"sku\":\"SVC-9\""));
    assert!(calls[0].0.contains("\"name\":\"New service\""));
    assert!(calls[0].0.contains("\"unit\":\"each\""));
    assert!(calls[0].0.contains("\"price\":\"12.50\""));
    assert!(calls[0].0.contains("\"taxBps\":700"));
    assert!(calls[0].0.contains("\"status\":\"active\""));
}

#[test]
fn http_create_service_product_defaults_unit() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"products-test-key-2","version":1}}"#,
    );
    let port = post_http(rec.clone());
    let mut input = svc_input();
    input.unit = "  ".to_owned();
    let receipt = run(port.create_service_product(&input, "test-key-2")).expect("create");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert!(calls[0].0.contains("\"unit\":\"each\""));
}

#[test]
fn http_create_service_product_receipt_and_errors() {
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"products-other","version":1}}"#,
    ));
    assert!(matches!(
        run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("wrong id"),
        SalesError::Unavailable(_)
    ));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"products-test-key-1","version":2}}"#,
    ));
    assert!(matches!(
        run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("wrong version"),
        SalesError::Unavailable(_)
    ));
    let port = post_http(PostRec::new(
        422,
        r#"{"error":{"code":"COMMERCE_SALES_SERVICE_PRODUCT_INVALID","message":"Use a valid service product."}}"#,
    ));
    assert_eq!(
        run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("422"),
        SalesError::Invalid("Use a valid service product.".to_owned())
    );
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_SERVICE_PRODUCT_PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("403"),
        SalesError::Forbidden
    );
    let port = post_http(PostRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("401"),
        SalesError::Unauthorized
    );
}

#[test]
fn http_create_service_product_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = post_http(rec.clone());
    let mut short_sku = svc_input();
    short_sku.sku = "S".to_owned();
    assert!(matches!(
        run(port.create_service_product(&short_sku, "test-key-1")).expect_err("short sku"),
        SalesError::Invalid(_)
    ));
    let mut short_name = svc_input();
    short_name.name = "N".to_owned();
    assert!(matches!(
        run(port.create_service_product(&short_name, "test-key-1")).expect_err("short name"),
        SalesError::Invalid(_)
    ));
    let mut negative = svc_input();
    negative.price_minor = -1;
    assert!(matches!(
        run(port.create_service_product(&negative, "test-key-1")).expect_err("negative price"),
        SalesError::Invalid(_)
    ));
    let mut bad_tax = svc_input();
    bad_tax.tax_bps = 10_001;
    assert!(matches!(
        run(port.create_service_product(&bad_tax, "test-key-1")).expect_err("tax range"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.create_service_product(&svc_input(), "short")).expect_err("short key"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn svc_helpers_format_parse_and_gate() {
    assert_eq!(svc_status_text("active"), "Active");
    assert_eq!(svc_status_text("archived"), "Archived");
    assert_eq!(svc_status_text("other"), "other");
    let row = svc_row(&svc_product(), "THB");
    assert_eq!(row.id, "p1");
    assert_eq!(row.title, "Support");
    assert_eq!(row.sub, "SVC-1 · each · Active");
    assert_eq!(row.amount, "12.50 THB");
    assert_eq!(svc_row(&svc_product(), "").amount, "12.50");
    assert_eq!(parse_tax_percent("7"), Some(700));
    assert_eq!(parse_tax_percent("7.5"), Some(750));
    assert_eq!(parse_tax_percent("0.05"), Some(5));
    assert_eq!(parse_tax_percent("100"), Some(10_000));
    assert_eq!(parse_tax_percent("100.01"), None);
    assert_eq!(parse_tax_percent("7.555"), None);
    assert_eq!(parse_tax_percent("-1"), None);
    assert_eq!(parse_tax_percent(""), None);
    let mut view = svc_view();
    assert!(svc_can_create(&view));
    view.can_create = false;
    assert!(!svc_can_create(&view));
    view.can_create = true;
    view.available = false;
    assert!(!svc_can_create(&view));
}

#[test]
fn svc_form_input_validates_fields() {
    let input = svc_form_input(" SVC-9 ", " New service ", " ", "12.5", "7.5").expect("input");
    assert_eq!(input.sku, "SVC-9");
    assert_eq!(input.name, "New service");
    assert_eq!(input.unit, "each");
    assert_eq!(input.price_minor, 1250);
    assert_eq!(input.tax_bps, 750);
    assert!(svc_form_input("S", "New service", "each", "1", "0").is_err());
    assert!(svc_form_input("SVC-9", "N", "each", "1", "0").is_err());
    assert!(
        svc_form_input("SVC-9", "New service", &"u".repeat(31), "1", "0").is_err()
    );
    assert!(svc_form_input("SVC-9", "New service", "each", "1.234", "0").is_err());
    assert!(svc_form_input("SVC-9", "New service", "each", "1", "100.01").is_err());
    assert!(svc_form_input("SVC-9", "New service", "each", "", "0").is_err());
}

fn fu_item() -> FuItem {
    FuItem {
        id: "f1".to_owned(),
        order_id: "o1".to_owned(),
        order_number: "SO-1".to_owned(),
        customer_name: "Northstar".to_owned(),
        owner_id: "owner".to_owned(),
        owner_name: "Ada Owner".to_owned(),
        owner_eligible: true,
        due_date: "2026-10-01".to_owned(),
        next_action: "Call customer".to_owned(),
        status: "open".to_owned(),
        version: 2,
    }
}

fn fu_view() -> FuView {
    FuView {
        order: Some(FuSource {
            id: "o1".to_owned(),
            kind: "sales".to_owned(),
            number: "SO-1".to_owned(),
            party_name: "Northstar".to_owned(),
            state: "confirmed".to_owned(),
        }),
        items: vec![fu_item()],
        recipients: vec![FuRecipient {
            id: "owner".to_owned(),
            name: "Ada Owner".to_owned(),
        }],
        can_create: true,
        can_manage: false,
        user_id: "owner".to_owned(),
    }
}

fn fu_create() -> FuCreate {
    FuCreate {
        order_id: "o1".to_owned(),
        owner_id: "owner".to_owned(),
        due_date: "2026-10-01".to_owned(),
        next_action: "Call customer".to_owned(),
    }
}

const FU_WORKSPACE: &str = r##"{"data":{"order":{"id":"o1","kind":"sales","number":"SO-1","party_name":"Northstar","state":"confirmed"},"items":[{"id":"f1","order_id":"o1","order_number":"SO-1","customer_name":"Northstar","owner_id":"owner","owner_name":"Ada Owner","owner_eligible":1,"due_date":"2026-10-01","next_action":"Call customer","status":"open","version":2}],"recipients":[{"id":"owner","name":"Ada Owner"}],"canCreate":true,"canManage":false,"userId":"owner"},"context":{}}"##;

const FU_DETAIL: &str = r##"{"data":{"row":{"id":"f1","order_id":"o1","order_number":"SO-1","customer_name":"Northstar","owner_id":"owner","owner_name":"Ada Owner","owner_eligible":1,"due_date":"2026-10-01","next_action":"Call customer","status":"open","version":2},"history":[{"id":"e1","version":1,"action":"create","due_date":"2026-10-01","reason":"Call customer"},{"id":"e2","version":2,"action":"reassign","due_date":"2026-10-01","reason":"Cover leave"}],"recipients":[{"id":"owner","name":"Ada Owner"}],"canComplete":true,"canManage":true},"context":{}}"##;

#[test]
fn http_followup_workspace_shape() {
    let rec = Rec::new(200, FU_WORKSPACE);
    let port = http(rec.clone());
    let view = run(port.followup_workspace(Some("o1"))).expect("workspace");
    assert_eq!(view.user_id, "owner");
    assert!(view.can_create);
    assert!(!view.can_manage);
    let source = view.order.expect("source");
    assert_eq!(source.number, "SO-1");
    assert_eq!(source.party_name, "Northstar");
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.items[0].order_number, "SO-1");
    assert_eq!(view.items[0].customer_name, "Northstar");
    assert!(view.items[0].owner_eligible);
    assert_eq!(view.items[0].version, 2);
    assert_eq!(view.recipients.len(), 1);
    assert_eq!(view.recipients[0].name, "Ada Owner");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups?orderId=o1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(200, FU_WORKSPACE);
    let port = http(rec.clone());
    run(port.followup_workspace(None)).expect("team workspace");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups"
    );
}

#[test]
fn http_followup_detail_and_not_found() {
    let rec = Rec::new(200, FU_DETAIL);
    let port = http(rec.clone());
    let detail = run(port.followup_detail("f1"))
        .expect("detail")
        .expect("some detail");
    assert_eq!(detail.item.id, "f1");
    assert!(detail.can_complete);
    assert!(detail.can_manage);
    assert_eq!(detail.history.len(), 2);
    assert_eq!(detail.history[1].action, "reassign");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups/f1"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.followup_detail("gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.followup_detail("f9")).expect_err("generic 404"),
        SalesError::NotFound
    );
    let wrong = FU_DETAIL.replace("\"id\":\"f1\"", "\"id\":\"other\"");
    let port = http(Rec::new(200, &wrong));
    assert!(matches!(
        run(port.followup_detail("f1")).expect_err("id mismatch"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_followup_workspace_malformed_and_denied() {
    let broken = FU_WORKSPACE.replace(",\"owner_eligible\":1", "");
    let port = http(Rec::new(200, &broken));
    assert!(matches!(
        run(port.followup_workspace(Some("o1"))).expect_err("malformed item"),
        SalesError::Unavailable(_)
    ));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.followup_workspace(None)).expect_err("denied"),
        SalesError::Forbidden
    );
}

#[test]
fn mock_has_no_service_catalogue() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.service_view()).expect_err("mock has no view"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.create_service_product(&svc_input(), "test-key-1"))
            .expect_err("mock has no create"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_create_followup_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"f9","version":1,"status":"open"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = fu_create_key("o1", "abcdef0123456789abcdef0123456789");
    let mut input = fu_create();
    input.next_action = "  Call customer  ".to_owned();
    let receipt = run(port.create_followup(&input, &key)).expect("create");
    assert_eq!(receipt.id, "f9");
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.status, "open");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"orderId\":\"o1\""));
    assert!(body.contains("\"expectedVersion\":1"));
    assert!(body.contains("\"ownerId\":\"owner\""));
    assert!(body.contains("\"dueDate\":\"2026-10-01\""));
    assert!(body.contains("\"nextAction\":\"Call customer\""));
    let wrong = PostRec::new(
        200,
        r#"{"data":{"id":"f9","version":1,"status":"completed"},"context":{}}"#,
    );
    let port = http_post(wrong);
    assert!(matches!(
        run(port.create_followup(&fu_create(), &key)).expect_err("wrong status"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_change_followup_shapes() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"f1","version":3,"status":"completed"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let change = FuChange {
        action: FuAct::Complete,
        owner_id: None,
        due_date: None,
        reason: "Customer confirmed".to_owned(),
    };
    let key = fu_change_key("f1", FuAct::Complete, 2, "abcdef0123456789abcdef0123456789");
    let receipt = run(port.change_followup("f1", 2, &change, &key)).expect("complete");
    assert_eq!(receipt.status, "completed");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups/f1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"action\":\"complete\""));
    assert!(body.contains("\"expectedVersion\":2"));
    assert!(body.contains("\"reason\":\"Customer confirmed\""));
    assert!(!body.contains("\"ownerId\""));
    assert!(!body.contains("\"dueDate\""));
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"f1","version":3,"status":"open"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let reassign = FuChange {
        action: FuAct::Reassign,
        owner_id: Some("owner2".to_owned()),
        due_date: Some("2026-11-02".to_owned()),
        reason: "Cover leave".to_owned(),
    };
    let key = fu_change_key("f1", FuAct::Reassign, 2, "abcdef0123456789abcdef0123456789");
    let receipt = run(port.change_followup("f1", 2, &reassign, &key)).expect("reassign");
    assert_eq!(receipt.status, "open");
    let body = rec.calls()[0]
        .0
        .strip_prefix("POST ")
        .expect("post body")
        .to_owned();
    assert!(body.contains("\"action\":\"reassign\""));
    assert!(body.contains("\"ownerId\":\"owner2\""));
    assert!(body.contains("\"dueDate\":\"2026-11-02\""));
}

#[test]
fn followup_validation_stays_local() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"f1","version":1,"status":"open"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = fu_create_key("o1", "abcdef0123456789abcdef0123456789");
    let mut bad_due = fu_create();
    bad_due.due_date = "2026-02-30".to_owned();
    assert!(matches!(
        run(port.create_followup(&bad_due, &key)).expect_err("bad due date"),
        SalesError::Invalid(_)
    ));
    let mut short = fu_create();
    short.next_action = "Go".to_owned();
    assert!(matches!(
        run(port.create_followup(&short, &key)).expect_err("short next action"),
        SalesError::Invalid(_)
    ));
    let mut bad_owner = fu_create();
    bad_owner.owner_id = "a/b".to_owned();
    assert!(matches!(
        run(port.create_followup(&bad_owner, &key)).expect_err("bad owner"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.create_followup(&fu_create(), "short")).expect_err("short key"),
        SalesError::Invalid(_)
    ));
    let complete_with_owner = FuChange {
        action: FuAct::Complete,
        owner_id: Some("owner".to_owned()),
        due_date: None,
        reason: "Customer confirmed".to_owned(),
    };
    assert!(matches!(
        run(port.change_followup("f1", 2, &complete_with_owner, &key))
            .expect_err("complete carries no owner"),
        SalesError::Invalid(_)
    ));
    let reassign_no_due = FuChange {
        action: FuAct::Reassign,
        owner_id: Some("owner2".to_owned()),
        due_date: None,
        reason: "Cover leave".to_owned(),
    };
    assert!(matches!(
        run(port.change_followup("f1", 2, &reassign_no_due, &key))
            .expect_err("reassign needs due date"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.change_followup(
            "f1",
            0,
            &FuChange {
                action: FuAct::Cancel,
                owner_id: None,
                due_date: None,
                reason: "Customer asked".to_owned(),
            },
            &key,
        ))
        .expect_err("version required"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn fu_helpers_gate_actions() {
    assert_eq!(fu_status_text("open"), "Open");
    assert_eq!(fu_status_text("completed"), "Completed");
    assert_eq!(fu_status_text("cancelled"), "Cancelled");
    assert_eq!(fu_status_text("other"), "other");
    let row = fu_row(&fu_item());
    assert_eq!(row.id, "f1");
    assert_eq!(row.title, "SO-1");
    assert_eq!(row.sub, "Northstar · Ada Owner · Call customer · Open");
    assert_eq!(row.amount, "Due 2026-10-01");
    let event = FuEvent {
        id: "e1".to_owned(),
        version: 1,
        action: "create".to_owned(),
        due_date: "2026-10-01".to_owned(),
        reason: "Call customer".to_owned(),
    };
    assert_eq!(
        fu_event_text(&event),
        "v1 create — Call customer (due 2026-10-01)"
    );
    assert_eq!(fu_actions(&fu_item(), "owner", false), vec![FuAct::Complete]);
    assert_eq!(
        fu_actions(&fu_item(), "owner", true),
        vec![FuAct::Complete, FuAct::Reassign, FuAct::Cancel]
    );
    assert_eq!(fu_actions(&fu_item(), "manager", false), Vec::<FuAct>::new());
    assert_eq!(
        fu_actions(&fu_item(), "manager", true),
        vec![FuAct::Reassign, FuAct::Cancel]
    );
    let mut closed = fu_item();
    closed.status = "completed".to_owned();
    assert_eq!(fu_actions(&closed, "owner", true), Vec::<FuAct>::new());
    let mut ineligible = fu_item();
    ineligible.owner_eligible = false;
    assert_eq!(
        fu_actions(&ineligible, "owner", false),
        Vec::<FuAct>::new()
    );
    let mut view = fu_view();
    assert!(fu_can_create(&view));
    view.can_create = false;
    assert!(!fu_can_create(&view));
    view.can_create = true;
    view.order = None;
    assert!(!fu_can_create(&view));
    let input = fu_form_input(" o1 ", " owner ", "2026-10-01", " Call customer ")
        .expect("valid create input");
    assert_eq!(input.order_id, "o1");
    assert_eq!(input.owner_id, "owner");
    assert_eq!(input.due_date, "2026-10-01");
    assert_eq!(input.next_action, "Call customer");
    assert!(fu_form_input("", "owner", "2026-10-01", "Call customer").is_err());
    assert!(fu_form_input("o1", "", "2026-10-01", "Call customer").is_err());
    assert!(fu_form_input("o1", "owner", "2026-13-01", "Call customer").is_err());
    assert!(fu_form_input("o1", "owner", "2026-10-01", "Go").is_err());
    let change = fu_change_input(FuAct::Complete, "", "", " Customer confirmed ")
        .expect("valid complete");
    assert_eq!(change.reason, "Customer confirmed");
    assert!(change.owner_id.is_none() && change.due_date.is_none());
    let reassign = fu_change_input(FuAct::Reassign, "owner2", "2026-11-02", "Cover leave")
        .expect("valid reassign");
    assert_eq!(reassign.owner_id.as_deref(), Some("owner2"));
    assert_eq!(reassign.due_date.as_deref(), Some("2026-11-02"));
    assert!(fu_change_input(FuAct::Reassign, "", "2026-11-02", "Cover leave").is_err());
    assert!(fu_change_input(FuAct::Cancel, "", "", "Go").is_err());
    let create_key = fu_create_key("o1", "abcdef0123456789abcdef0123456789");
    assert!(create_key.starts_with("sales-fu-new-o1-"));
    assert!(create_key.len() <= 180);
    let change_key = fu_change_key("f1", FuAct::Complete, 2, "abcdef0123456789");
    assert!(change_key.starts_with("sales-fu-f1-complete-v2-"));
    assert!(change_key.len() <= 180);
    assert_eq!(FuAct::Complete.status(), "completed");
    assert_eq!(FuAct::Reassign.status(), "open");
    assert_eq!(FuAct::Cancel.as_str(), "cancel");
}

#[test]
fn mock_has_no_followups() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.followup_workspace(None)).expect_err("mock has no workspace"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.followup_detail("f1")).expect_err("mock has no detail"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.create_followup(&fu_create(), "test-key-1")).expect_err("mock has no create"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.change_followup(
            "f1",
            2,
            &FuChange {
                action: FuAct::Cancel,
                owner_id: None,
                due_date: None,
                reason: "Customer asked".to_owned(),
            },
            "test-key-1",
        ))
        .expect_err("mock has no change"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_transition_shape_and_receipts() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"q1","state":"submitted","version":3,"salesId":null},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.transition(
        "q1",
        Action::Submit,
        2,
        None,
        "sales-transition-submit-1",
    ))
    .expect("submit");
    assert_eq!(receipt.id, "q1");
    assert_eq!(receipt.state, "submitted");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.sales_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/q1/transition"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sales-transition-submit-1")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"action\":\"submit\""));
    assert!(body.contains("\"expectedVersion\":2"));
    assert!(!body.contains("\"reason\""));
    let rec = PostRec::new(
        200,
        r##"{"data":{"id":"q1","state":"converted","version":4,"salesId":"o9"},"context":{}}"##,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.transition(
        "q1",
        Action::Convert,
        3,
        Some("  Customer accepted  "),
        "sales-transition-convert-1",
    ))
    .expect("convert");
    assert_eq!(receipt.state, "converted");
    assert_eq!(receipt.version, 4);
    assert_eq!(receipt.sales_id.as_deref(), Some("o9"));
    let calls = rec.calls();
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"action\":\"convert\""));
    assert!(body.contains("\"reason\":\"Customer accepted\""));
}

#[test]
fn http_transition_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    assert_eq!(
        run(port.transition("", Action::Submit, 1, None, "sales-transition-submit-1"))
            .expect_err("empty id"),
        SalesError::Invalid("sales order id is required".to_owned())
    );
    assert_eq!(
        run(port.transition(
            "a/b",
            Action::Submit,
            1,
            None,
            "sales-transition-submit-1"
        ))
        .expect_err("bad id"),
        SalesError::Invalid("invalid sales order id".to_owned())
    );
    assert_eq!(
        run(port.transition(
            "q1",
            Action::Submit,
            0,
            None,
            "sales-transition-submit-1"
        ))
        .expect_err("zero version"),
        SalesError::Invalid("expected version is required".to_owned())
    );
    assert_eq!(
        run(port.transition("q1", Action::Submit, 1, None, "short")).expect_err("short key"),
        SalesError::Invalid("idempotency key is required".to_owned())
    );
    let long_reason = "a".repeat(1001);
    assert_eq!(
        run(port.transition(
            "q1",
            Action::Cancel,
            1,
            Some(&long_reason),
            "sales-transition-cancel-1"
        ))
        .expect_err("long reason"),
        SalesError::Invalid("reason is too long".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_transition_forbidden_and_unknown_lock() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_ORDER_PERMISSION_REQUIRED","message":"No transition access"}}"#,
    ));
    let err = run(port.transition(
        "q1",
        Action::Approve,
        2,
        Some("Looks correct"),
        "sales-transition-approve-1",
    ))
    .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    assert!(error_line(&err).contains("permission"));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.transition(
        "q1",
        Action::Approve,
        2,
        Some("Looks correct"),
        "sales-transition-approve-1",
    ))
    .expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"q9","state":"submitted","version":3,"salesId":null},"context":{}}"#,
    ));
    let err = run(port.transition(
        "q1",
        Action::Approve,
        2,
        Some("Looks correct"),
        "sales-transition-approve-1",
    ))
    .expect_err("receipt mismatch");
    assert_eq!(
        err,
        SalesError::Unavailable("transition receipt id mismatch".to_owned())
    );
    assert!(held_retry(&err));
    let port = http(Rec::new(200, "{}"));
    let err = run(port.transition(
        "q1",
        Action::Submit,
        2,
        None,
        "sales-transition-submit-1",
    ))
    .expect_err("transport down");
    assert!(matches!(err, SalesError::Unavailable(_)));
    assert!(held_retry(&err));
}

#[test]
fn http_complete_service_shape_and_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"o1","fulfillmentId":"f1","version":4,"state":"fulfilled"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let lines = vec![("l1".to_owned(), 1500), ("l2".to_owned(), 2000)];
    let receipt = run(port.complete_service(
        "o1",
        3,
        "2026-01-10",
        "  Delivered and confirmed by customer  ",
        &lines,
        "sales-service-complete-1",
    ))
    .expect("complete");
    assert_eq!(receipt.id, "o1");
    assert_eq!(receipt.fulfillment_id, "f1");
    assert_eq!(receipt.version, 4);
    assert_eq!(receipt.state, "fulfilled");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/o1/fulfill"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sales-service-complete-1")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"completionMode\":\"service\""));
    assert!(body.contains("\"expectedVersion\":3"));
    assert!(body.contains("\"date\":\"2026-01-10\""));
    assert!(body.contains("\"evidenceNote\":\"Delivered and confirmed by customer\""));
    assert!(body.contains("\"lineId\":\"l1\""));
    assert!(body.contains("\"quantity\":\"1.5\""));
    assert!(body.contains("\"quantity\":\"2\""));
}

#[test]
fn http_complete_service_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    let lines = vec![("l1".to_owned(), 1000)];
    assert_eq!(
        run(port.complete_service(
            "o1",
            3,
            "2026-02-30",
            "Delivered and confirmed",
            &lines,
            "sales-service-complete-1"
        ))
        .expect_err("bad date"),
        SalesError::Invalid("Use a completion date (YYYY-MM-DD).".to_owned())
    );
    assert_eq!(
        run(port.complete_service(
            "o1",
            3,
            "2026-01-10",
            "ab",
            &lines,
            "sales-service-complete-1"
        ))
        .expect_err("short note"),
        SalesError::Invalid(
            "Describe the service completed and who confirmed it (3 to 1,000 characters)."
                .to_owned()
        )
    );
    assert_eq!(
        run(port.complete_service(
            "o1",
            3,
            "2026-01-10",
            "Delivered and confirmed",
            &[],
            "sales-service-complete-1"
        ))
        .expect_err("no lines"),
        SalesError::Invalid("complete at least one service line".to_owned())
    );
    let zero = vec![("l1".to_owned(), 0)];
    assert_eq!(
        run(port.complete_service(
            "o1",
            3,
            "2026-01-10",
            "Delivered and confirmed",
            &zero,
            "sales-service-complete-1"
        ))
        .expect_err("zero quantity"),
        SalesError::Invalid("invalid service line quantity".to_owned())
    );
    assert_eq!(
        run(port.complete_service(
            "o1",
            0,
            "2026-01-10",
            "Delivered and confirmed",
            &lines,
            "sales-service-complete-1"
        ))
        .expect_err("zero version"),
        SalesError::Invalid("expected version is required".to_owned())
    );
    assert_eq!(
        run(port.complete_service(
            "o1",
            3,
            "2026-01-10",
            "Delivered and confirmed",
            &lines,
            "short"
        ))
        .expect_err("short key"),
        SalesError::Invalid("idempotency key is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_complete_service_forbidden_and_unknown_lock() {
    let lines = vec![("l1".to_owned(), 1000)];
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_FULFILLMENT_PERMISSION_REQUIRED","message":"No completion access"}}"#,
    ));
    let err = run(port.complete_service(
        "o1",
        3,
        "2026-01-10",
        "Delivered and confirmed",
        &lines,
        "sales-service-complete-1",
    ))
    .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.complete_service(
        "o1",
        3,
        "2026-01-10",
        "Delivered and confirmed",
        &lines,
        "sales-service-complete-1",
    ))
    .expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"o1","fulfillmentId":"f1","version":9,"state":"fulfilled"},"context":{}}"#,
    ));
    let err = run(port.complete_service(
        "o1",
        3,
        "2026-01-10",
        "Delivered and confirmed",
        &lines,
        "sales-service-complete-1",
    ))
    .expect_err("receipt mismatch");
    assert_eq!(
        err,
        SalesError::Unavailable("fulfillment receipt version mismatch".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_invoice_fulfillment_shape_and_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"inv1","invoiceId":"invoice-sales-invoice-test-1"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.invoice_fulfillment(
        "ful1",
        2,
        "2026-01-10",
        "2026-02-10",
        "sales-invoice-test-1",
    ))
    .expect("invoice");
    assert_eq!(receipt.id, "inv1");
    assert_eq!(receipt.invoice_id, "invoice-sales-invoice-test-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/fulfillments/ful1/invoice"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sales-invoice-test-1")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"expectedVersion\":2"));
    assert!(body.contains("\"date\":\"2026-01-10\""));
    assert!(body.contains("\"dueDate\":\"2026-02-10\""));
}

#[test]
fn http_invoice_fulfillment_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    assert_eq!(
        run(port.invoice_fulfillment("", 1, "2026-01-10", "2026-02-10", "sales-invoice-test-1"))
            .expect_err("empty id"),
        SalesError::Invalid("fulfillment id is required".to_owned())
    );
    assert_eq!(
        run(port.invoice_fulfillment(
            "a/b",
            1,
            "2026-01-10",
            "2026-02-10",
            "sales-invoice-test-1"
        ))
        .expect_err("bad id"),
        SalesError::Invalid("invalid fulfillment id".to_owned())
    );
    assert_eq!(
        run(port.invoice_fulfillment(
            "ful1",
            0,
            "2026-01-10",
            "2026-02-10",
            "sales-invoice-test-1"
        ))
        .expect_err("zero version"),
        SalesError::Invalid("expected version is required".to_owned())
    );
    assert_eq!(
        run(port.invoice_fulfillment("ful1", 1, "2026-01-10", "2026-02-10", "short"))
            .expect_err("short key"),
        SalesError::Invalid("idempotency key is required".to_owned())
    );
    assert_eq!(
        run(port.invoice_fulfillment(
            "ful1",
            1,
            "2026-02-30",
            "2026-03-10",
            "sales-invoice-test-1"
        ))
        .expect_err("bad date"),
        SalesError::Invalid("Use an invoice date (YYYY-MM-DD).".to_owned())
    );
    assert_eq!(
        run(port.invoice_fulfillment(
            "ful1",
            1,
            "2026-02-01",
            "2026-01-01",
            "sales-invoice-test-1"
        ))
        .expect_err("due before date"),
        SalesError::Invalid("Use a due date on or after the invoice date.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_invoice_fulfillment_forbidden_and_unknown_lock() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_INVOICE_PERMISSION_REQUIRED","message":"No invoice access"}}"#,
    ));
    let err = run(port.invoice_fulfillment(
        "ful1",
        2,
        "2026-01-10",
        "2026-02-10",
        "sales-invoice-test-1",
    ))
    .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.invoice_fulfillment(
        "ful1",
        2,
        "2026-01-10",
        "2026-02-10",
        "sales-invoice-test-1",
    ))
    .expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"inv1","invoiceId":"invoice-other"},"context":{}}"#,
    ));
    let err = run(port.invoice_fulfillment(
        "ful1",
        2,
        "2026-01-10",
        "2026-02-10",
        "sales-invoice-test-1",
    ))
    .expect_err("receipt mismatch");
    assert_eq!(
        err,
        SalesError::Unavailable("invoice receipt id mismatch".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_reservation_release_forbidden_and_unknown_lock() {
    let rec = PostRec::new(200, r#"{"data":{"id":"o1","version":3},"context":{}}"#);
    let port = http_post(rec.clone());
    let receipt = run(port.change_reservation(
        "o1",
        ReserveAction::Release,
        2,
        "l1",
        1000,
        None,
        "Customer cancelled the hold",
        "sales-stock-o1-release-v2-abcdef0123456789",
    ))
    .expect("release");
    assert_eq!(receipt.id, "o1");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/o1/reservations"
    );
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"action\":\"release\""));
    assert!(body.contains("\"quantity\":\"1\""));
    assert!(!body.contains("\"expiresAt\""));
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    assert_eq!(
        run(port.change_reservation(
            "o1",
            ReserveAction::Reserve,
            2,
            "l1",
            1000,
            None,
            "Hold stock for delivery",
            "sales-stock-o1-reserve-v2-abcdef0123456789",
        ))
        .expect_err("reserve needs expiry"),
        SalesError::Invalid("reservation expiry is required".to_owned())
    );
    assert_eq!(
        run(port.change_reservation(
            "o1",
            ReserveAction::Reserve,
            2,
            "l1",
            0,
            Some(1_767_225_600_000),
            "Hold stock for delivery",
            "sales-stock-o1-reserve-v2-abcdef0123456789",
        ))
        .expect_err("zero quantity"),
        SalesError::Invalid("quantity is required".to_owned())
    );
    assert_eq!(
        run(port.change_reservation(
            "o1",
            ReserveAction::Reserve,
            2,
            "",
            1000,
            Some(1_767_225_600_000),
            "Hold stock for delivery",
            "sales-stock-o1-reserve-v2-abcdef0123456789",
        ))
        .expect_err("empty line"),
        SalesError::Invalid("order line is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_RESERVATION_PERMISSION_REQUIRED","message":"No reservation access"}}"#,
    ));
    let err = run(port.change_reservation(
        "o1",
        ReserveAction::Reserve,
        2,
        "l1",
        1000,
        Some(1_767_225_600_000),
        "Hold stock for delivery",
        "sales-stock-o1-reserve-v2-abcdef0123456789",
    ))
    .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.change_reservation(
        "o1",
        ReserveAction::Reserve,
        2,
        "l1",
        1000,
        Some(1_767_225_600_000),
        "Hold stock for delivery",
        "sales-stock-o1-reserve-v2-abcdef0123456789",
    ))
    .expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_create_price_list_unknown_lock() {
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"SALES_PRICE_LIST_UNAVAILABLE","message":"The price-list workspace is unavailable."}}"#,
    ));
    let err = run(port.create_price_list(&price_input(), "test-key-1")).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The price-list workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.create_price_list(&price_input(), "test-key-1")).expect_err("401");
    assert_eq!(err, SalesError::Unauthorized);
    assert!(held_retry(&err));
}

#[test]
fn http_update_price_list_forbidden_and_unknown_lock() {
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    assert_eq!(
        run(port.update_price_list("", &price_input(), 2, "test-key-2")).expect_err("empty id"),
        SalesError::Invalid("price list id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_PRICING_PERMISSION_REQUIRED","message":"No pricing access"}}"#,
    ));
    let err = run(port.update_price_list("pl1", &price_input(), 2, "test-key-2")).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"SALES_PRICE_LIST_UNAVAILABLE","message":"The price-list workspace is unavailable."}}"#,
    ));
    let err = run(port.update_price_list("pl1", &price_input(), 2, "test-key-2")).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The price-list workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_decide_price_list_forbidden_and_unknown_lock() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_PRICING_PERMISSION_REQUIRED","message":"No pricing access"}}"#,
    ));
    let err = run(port.decide_price_list(
        "pl1",
        PriceAct::Activate,
        2,
        "Approved pricing",
        "test-key-3",
    ))
    .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"SALES_PRICE_LIST_UNAVAILABLE","message":"The price-list workspace is unavailable."}}"#,
    ));
    let err = run(port.decide_price_list(
        "pl1",
        PriceAct::Activate,
        2,
        "Approved pricing",
        "test-key-3",
    ))
    .expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The price-list workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_create_service_product_unknown_lock() {
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("401");
    assert_eq!(err, SalesError::Unauthorized);
    assert!(held_retry(&err));
}

#[test]
fn http_create_followup_forbidden_and_unknown_lock() {
    let key = fu_create_key("o1", "abcdef0123456789abcdef0123456789");
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_PERMISSION_REQUIRED","message":"No follow-up access"}}"#,
    ));
    let err = run(port.create_followup(&fu_create(), &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_UNAVAILABLE","message":"The follow-up workspace is unavailable."}}"#,
    ));
    let err = run(port.create_followup(&fu_create(), &key)).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The follow-up workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_change_followup_forbidden_and_unknown_lock() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"f1","version":3,"status":"cancelled"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = fu_change_key("f1", FuAct::Cancel, 2, "abcdef0123456789abcdef0123456789");
    let cancel = FuChange {
        action: FuAct::Cancel,
        owner_id: None,
        due_date: None,
        reason: "Customer asked".to_owned(),
    };
    let receipt = run(port.change_followup("f1", 2, &cancel, &key)).expect("cancel");
    assert_eq!(receipt.id, "f1");
    assert_eq!(receipt.status, "cancelled");
    assert_eq!(receipt.version, 3);
    let body = rec.calls()[0]
        .0
        .strip_prefix("POST ")
        .expect("post body")
        .to_owned();
    assert!(body.contains("\"action\":\"cancel\""));
    let complete = FuChange {
        action: FuAct::Complete,
        owner_id: None,
        due_date: None,
        reason: "Customer confirmed".to_owned(),
    };
    let key = fu_change_key("f1", FuAct::Complete, 2, "abcdef0123456789abcdef0123456789");
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_PERMISSION_REQUIRED","message":"No follow-up access"}}"#,
    ));
    let err = run(port.change_followup("f1", 2, &complete, &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_UNAVAILABLE","message":"The follow-up workspace is unavailable."}}"#,
    ));
    let err = run(port.change_followup("f1", 2, &complete, &key)).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The follow-up workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
}

#[derive(Clone)]
struct Root {
    port: Arc<dyn SalesPort>,
    slug: String,
    id: String,
}

fn home_root(root: Root) -> Element {
    SalesHome(root.port, root.slug)
}

fn quote_list_root(root: Root) -> Element {
    QuoteList(root.port, root.slug)
}

fn order_list_root(root: Root) -> Element {
    OrderList(root.port, root.slug)
}

fn quote_record_root(root: Root) -> Element {
    QuoteRecord(root.port, root.slug, root.id)
}

fn order_record_root(root: Root) -> Element {
    OrderRecord(root.port, root.slug, root.id)
}

fn pricing_list_root(root: Root) -> Element {
    PricingList(root.port, root.slug)
}

fn pricing_record_root(root: Root) -> Element {
    PricingRecord(root.port, root.slug, root.id)
}

fn service_root(root: Root) -> Element {
    ServiceCatalogue(root.port, root.slug)
}

fn followup_list_root(root: Root) -> Element {
    FollowupList(root.port, root.slug)
}

fn followup_record_root(root: Root) -> Element {
    FollowupRecord(root.port, root.slug, root.id)
}

fn rich_mock() -> Mock {
    let mut mock = Mock::sample();
    mock.quote_detail = Some(Detail {
        doc: Doc {
            id: "q1".to_owned(),
            number: "QT-1".to_owned(),
            counterparty: "Acme".to_owned(),
            total_minor: 186_400,
            currency: "THB".to_owned(),
            state: "draft".to_owned(),
        },
        party_id: "p1".to_owned(),
        version: 2,
        order_date: "2026-01-01".to_owned(),
        due_date: "2026-01-15".to_owned(),
        note: String::new(),
        subtotal_minor: 170_000,
        tax_minor: 16_400,
        discount_approval_required: false,
        lines: vec![Line {
            id: "l1".to_owned(),
            sku: "SKU1".to_owned(),
            description: "Widget".to_owned(),
            quantity_milli: 1000,
            fulfilled_milli: 0,
            price_minor: 170_000,
            subtotal_minor: 170_000,
            tax_minor: 16_400,
            ordinal: 0,
            item_type: "stock".to_owned(),
            unit: "pcs".to_owned(),
        }],
    });
    mock.order_detail = Some(Detail {
        doc: Doc {
            id: "o1".to_owned(),
            number: "SO-1".to_owned(),
            counterparty: "Northstar".to_owned(),
            total_minor: 5_000,
            currency: "THB".to_owned(),
            state: "confirmed".to_owned(),
        },
        party_id: "p1".to_owned(),
        version: 3,
        order_date: "2026-01-02".to_owned(),
        due_date: "2026-01-20".to_owned(),
        note: "Handle with care".to_owned(),
        subtotal_minor: 4_000,
        tax_minor: 1_000,
        discount_approval_required: true,
        lines: vec![Line {
            id: "l1".to_owned(),
            sku: "SKU1".to_owned(),
            description: "Widget".to_owned(),
            quantity_milli: 2000,
            fulfilled_milli: 500,
            price_minor: 2000,
            subtotal_minor: 4000,
            tax_minor: 1000,
            ordinal: 0,
            item_type: "stock".to_owned(),
            unit: "pcs".to_owned(),
        }],
    });
    mock.workspace = Some(PriceWorkspace {
        lists: vec![plist_draft(), plist_active()],
        items: vec![
            PriceItem {
                id: "i3".to_owned(),
                price_list_id: "pl1".to_owned(),
                product_id: "prod3".to_owned(),
                sku: "SKU3".to_owned(),
                product_name: "Gadget".to_owned(),
                price_minor: 500,
                tax_bps: 0,
                ordinal: 0,
            },
            PriceItem {
                id: "i1".to_owned(),
                price_list_id: "pl1".to_owned(),
                product_id: "prod1".to_owned(),
                sku: "SKU1".to_owned(),
                product_name: "Widget".to_owned(),
                price_minor: 19_900,
                tax_bps: 700,
                ordinal: 1,
            },
            PriceItem {
                id: "i2".to_owned(),
                price_list_id: "pl2".to_owned(),
                product_id: "prod2".to_owned(),
                sku: "SKU2".to_owned(),
                product_name: "Cable".to_owned(),
                price_minor: 250,
                tax_bps: 700,
                ordinal: 0,
            },
        ],
    });
    mock.svc = Some(svc_view());
    mock.fu_view = Some(fu_view());
    mock.fu_detail = Some(FuDetail {
        item: fu_item(),
        history: vec![
            FuEvent {
                id: "e1".to_owned(),
                version: 1,
                action: "create".to_owned(),
                due_date: "2026-10-01".to_owned(),
                reason: "Call customer".to_owned(),
            },
            FuEvent {
                id: "e2".to_owned(),
                version: 2,
                action: "reassign".to_owned(),
                due_date: "2026-10-01".to_owned(),
                reason: "Cover leave".to_owned(),
            },
        ],
        recipients: vec![FuRecipient {
            id: "owner".to_owned(),
            name: "Ada Owner".to_owned(),
        }],
        can_complete: true,
        can_manage: true,
    });
    mock
}

fn rendered_text(dom: &mut VirtualDom) -> String {
    let mut out: Vec<String> = Vec::new();
    for _ in 0..8 {
        let mutations = dom.render_immediate_to_vec();
        if mutations.edits.is_empty() {
            break;
        }
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    out.push(value.clone());
                }
                _ => {}
            }
        }
    }
    out.join("\n")
}

fn dom_for(root_fn: fn(Root) -> Element, mock: Mock, id: &str) -> String {
    let root = Root {
        port: Arc::new(mock),
        slug: "acme".to_owned(),
        id: id.to_owned(),
    };
    let mut dom = VirtualDom::new_with_props(root_fn, root);
    rendered_text(&mut dom)
}

#[test]
fn rendered_sales_home_shows_tiles() {
    let text = dom_for(home_root, Mock::sample(), "");
    assert!(text.contains("Sales home"), "home text:\n{text}");
    assert!(text.contains("Quotations"), "home text:\n{text}");
    assert!(text.contains("Sales orders"), "home text:\n{text}");
    assert!(text.contains("All shown"), "home text:\n{text}");
}

#[test]
fn rendered_sales_home_error_shows_sign_in() {
    let mut mock = Mock::sample();
    mock.fail = Some(SalesError::Unauthorized);
    let text = dom_for(home_root, mock, "");
    assert!(text.contains("Sign-in required"), "home error text:\n{text}");
    assert!(!text.contains("All shown"), "home error text:\n{text}");
}

#[test]
fn rendered_quote_list_shows_rows_and_filter() {
    let text = dom_for(quote_list_root, rich_mock(), "");
    assert!(text.contains("Quotations"), "quote list text:\n{text}");
    assert!(text.contains("QT-1"), "quote list text:\n{text}");
    assert!(text.contains("Acme · draft"), "quote list text:\n{text}");
    assert!(text.contains("1,864.00 THB"), "quote list text:\n{text}");
    assert!(text.contains("Apply filter"), "quote list text:\n{text}");
    assert!(text.contains("All statuses"), "quote list text:\n{text}");
    assert!(!text.contains("SO-1"), "quote list text:\n{text}");
    assert!(!text.contains("No quotations yet"), "quote list text:\n{text}");
}

#[test]
fn rendered_order_list_shows_rows() {
    let text = dom_for(order_list_root, rich_mock(), "");
    assert!(text.contains("Sales orders"), "order list text:\n{text}");
    assert!(text.contains("SO-1"), "order list text:\n{text}");
    assert!(text.contains("Northstar · confirmed"), "order list text:\n{text}");
    assert!(text.contains("50.00 THB"), "order list text:\n{text}");
    assert!(text.contains("SO-2"), "order list text:\n{text}");
    assert!(text.contains("123.45 THB"), "order list text:\n{text}");
    assert!(!text.contains("QT-1"), "order list text:\n{text}");
}

#[test]
fn rendered_quote_list_empty_shows_empty_state() {
    let mut mock = rich_mock();
    mock.quotes = Vec::new();
    let text = dom_for(quote_list_root, mock, "");
    assert!(text.contains("No quotations yet"), "empty quote text:\n{text}");
    assert!(
        text.contains("New records will appear here as soon as they arrive."),
        "empty quote text:\n{text}"
    );
}

#[test]
fn rendered_quote_list_error_shows_no_permission() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(quote_list_root, mock, "");
    assert!(text.contains("No permission"), "quote error text:\n{text}");
    assert!(text.contains("permission"), "quote error text:\n{text}");
    assert!(!text.contains("QT-1"), "quote error text:\n{text}");
}

#[test]
fn rendered_quote_record_shows_detail_and_actions() {
    let text = dom_for(quote_record_root, rich_mock(), "q1");
    assert!(text.contains("QT-1"), "quote record text:\n{text}");
    assert!(text.contains("Acme"), "quote record text:\n{text}");
    assert!(text.contains("draft"), "quote record text:\n{text}");
    assert!(text.contains("2026-01-01"), "quote record text:\n{text}");
    assert!(text.contains("2026-01-15"), "quote record text:\n{text}");
    assert!(text.contains("1,700.00 THB"), "quote record text:\n{text}");
    assert!(text.contains("164.00 THB"), "quote record text:\n{text}");
    assert!(text.contains("1,864.00 THB"), "quote record text:\n{text}");
    assert!(text.contains("Widget"), "quote record text:\n{text}");
    assert!(text.contains("SKU1 · 1 pcs"), "quote record text:\n{text}");
    assert!(text.contains("Submit for review"), "quote record text:\n{text}");
    assert!(text.contains("Cancel quotation"), "quote record text:\n{text}");
    assert!(!text.contains("Stock reservation"), "quote record text:\n{text}");
}

#[test]
fn rendered_order_record_shows_detail_and_stock() {
    let text = dom_for(order_record_root, rich_mock(), "o1");
    assert!(text.contains("SO-1"), "order record text:\n{text}");
    assert!(text.contains("Northstar"), "order record text:\n{text}");
    assert!(text.contains("confirmed"), "order record text:\n{text}");
    assert!(text.contains("Handle with care"), "order record text:\n{text}");
    assert!(text.contains("40.00 THB"), "order record text:\n{text}");
    assert!(text.contains("10.00 THB"), "order record text:\n{text}");
    assert!(text.contains("50.00 THB"), "order record text:\n{text}");
    assert!(text.contains("Widget"), "order record text:\n{text}");
    assert!(text.contains("Stock reservation"), "order record text:\n{text}");
    assert!(text.contains("Cancel sales order"), "order record text:\n{text}");
    assert!(!text.contains("Submit for review"), "order record text:\n{text}");
    assert!(!text.contains("Quotation not found"), "order record text:\n{text}");
}

#[test]
fn rendered_quote_record_not_found() {
    let text = dom_for(quote_record_root, rich_mock(), "gone");
    assert!(
        text.contains("Quotation not found"),
        "quote missing text:\n{text}"
    );
    assert!(
        text.contains("It may belong to another workspace"),
        "quote missing text:\n{text}"
    );
}

#[test]
fn rendered_order_record_not_found() {
    let text = dom_for(order_record_root, rich_mock(), "gone");
    assert!(
        text.contains("Sales order not found"),
        "order missing text:\n{text}"
    );
}

#[test]
fn rendered_pricing_list_shows_rows() {
    let text = dom_for(pricing_list_root, rich_mock(), "");
    assert!(text.contains("Price lists"), "pricing list text:\n{text}");
    assert!(text.contains("Standard THB"), "pricing list text:\n{text}");
    assert!(
        text.contains("draft · All customers · 2026-01-01 to 2026-12-31"),
        "pricing list text:\n{text}"
    );
    assert!(text.contains("THB · max 5.00%"), "pricing list text:\n{text}");
    assert!(text.contains("VIP"), "pricing list text:\n{text}");
    assert!(text.contains("Acme"), "pricing list text:\n{text}");
    assert!(text.contains("New price list"), "pricing list text:\n{text}");
    assert!(!text.contains("No price lists yet"), "pricing list text:\n{text}");
}

#[test]
fn rendered_pricing_record_shows_detail_and_items() {
    let text = dom_for(pricing_record_root, rich_mock(), "pl1");
    assert!(text.contains("Standard THB"), "pricing record text:\n{text}");
    assert!(text.contains("draft"), "pricing record text:\n{text}");
    assert!(text.contains("All customers"), "pricing record text:\n{text}");
    assert!(text.contains("Items"), "pricing record text:\n{text}");
    assert!(text.contains("Widget"), "pricing record text:\n{text}");
    assert!(text.contains("Gadget"), "pricing record text:\n{text}");
    assert!(text.contains("199.00 THB"), "pricing record text:\n{text}");
    assert!(text.contains("Edit draft price list"), "pricing record text:\n{text}");
    assert!(text.contains("Activate price list"), "pricing record text:\n{text}");
    assert!(text.contains("Cancel price list"), "pricing record text:\n{text}");
    assert!(
        !text.contains("Price list not found"),
        "pricing record text:\n{text}"
    );
}

#[test]
fn rendered_pricing_record_not_found() {
    let text = dom_for(pricing_record_root, rich_mock(), "gone");
    assert!(
        text.contains("Price list not found"),
        "pricing missing text:\n{text}"
    );
}

#[test]
fn rendered_service_catalogue_shows_products_and_create() {
    let text = dom_for(service_root, rich_mock(), "");
    assert!(
        text.contains("Sales service catalogue"),
        "service text:\n{text}"
    );
    assert!(text.contains("Support"), "service text:\n{text}");
    assert!(text.contains("SVC-1 · each · Active"), "service text:\n{text}");
    assert!(text.contains("12.50 THB"), "service text:\n{text}");
    assert!(text.contains("Add service item"), "service text:\n{text}");
    assert!(text.contains("Save service item"), "service text:\n{text}");
    assert!(!text.contains("No service items yet"), "service text:\n{text}");
}

#[test]
fn rendered_followup_list_shows_rows() {
    let text = dom_for(followup_list_root, rich_mock(), "");
    assert!(text.contains("Customer follow-ups"), "followup list text:\n{text}");
    assert!(text.contains("SO-1"), "followup list text:\n{text}");
    assert!(
        text.contains("Northstar · Ada Owner · Call customer · Open"),
        "followup list text:\n{text}"
    );
    assert!(text.contains("Due 2026-10-01"), "followup list text:\n{text}");
    assert!(!text.contains("No follow-ups yet"), "followup list text:\n{text}");
}

#[test]
fn rendered_followup_record_shows_history_and_actions() {
    let text = dom_for(followup_record_root, rich_mock(), "f1");
    assert!(text.contains("Customer follow-up"), "followup record text:\n{text}");
    assert!(text.contains("SO-1"), "followup record text:\n{text}");
    assert!(text.contains("Northstar"), "followup record text:\n{text}");
    assert!(
        text.contains("v1 create — Call customer (due 2026-10-01)"),
        "followup record text:\n{text}"
    );
    assert!(
        text.contains("v2 reassign — Cover leave (due 2026-10-01)"),
        "followup record text:\n{text}"
    );
    assert!(text.contains("Complete follow-up"), "followup record text:\n{text}");
    assert!(text.contains("Cancel follow-up"), "followup record text:\n{text}");
    assert!(
        text.contains("Ada Owner (owner)"),
        "followup record text:\n{text}"
    );
    assert!(
        !text.contains("Follow-up not found"),
        "followup record text:\n{text}"
    );
}

#[test]
fn rendered_followup_record_not_found() {
    let text = dom_for(followup_record_root, rich_mock(), "gone");
    assert!(
        text.contains("Follow-up not found"),
        "followup missing text:\n{text}"
    );
}

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_customer_product_ui::port::{
    Customer, CustomerError, CustomerPage, CustomerPort, Doc, DocPage, Fut, HttpCustomerPort,
    TimelineDetail, TimelineItem, TimelinePage,
};
use erpx_customer_product_ui::legal_portal::{share_ready, snapshot_with_preset};
use erpx_customer_product_ui::notes::{NoteChangeInput, NoteCreateInput};
use erpx_customer_product_ui::public_route::PublicRoute;
use erpx_customer_product_ui::screens::{
    Pick, customer_rows, doc_rows, error_line, find_customer, find_doc, pick_customer, pick_doc,
    retryable, support_note_error, timeline_rows,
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
    customers: Vec<Customer>,
    details: Vec<TimelineDetail>,
    docs: Vec<Doc>,
    fail: Option<CustomerError>,
}

impl Mock {
    fn sample() -> Self {
        let acme = Customer {
            id: "c1".to_owned(),
            name: "Acme".to_owned(),
            code: "ACM-1".to_owned(),
        };
        Self {
            details: vec![TimelineDetail {
                customer: acme.clone(),
                items: vec![TimelineItem {
                    id: "order:o1".to_owned(),
                    source_id: "o1".to_owned(),
                    source_type: "order".to_owned(),
                    title: "Order 1001".to_owned(),
                    status: "fulfilled".to_owned(),
                    version: 2,
                    at: 1_700_000_000_000,
                    href: "/orders/o1".to_owned(),
                }],
                has_more: false,
                coverage: vec!["orders".to_owned()],
                limitations: "Visible history only".to_owned(),
                next_cursor: None,
            }],
            customers: vec![
                acme,
                Customer {
                    id: "c2".to_owned(),
                    name: "Northstar".to_owned(),
                    code: "NOR-2".to_owned(),
                },
            ],
            docs: vec![Doc {
                id: "b1".to_owned(),
                number: "INV-9".to_owned(),
                kind: "invoice".to_owned(),
                state: "shared".to_owned(),
                due_date: "2026-01-15".to_owned(),
                currency: "THB".to_owned(),
                shared_files: 2,
                binding_version: 1,
                order_id: "o1".to_owned(),
                actions: Vec::new(),
            }],
            fail: None,
        }
    }
}

impl CustomerPort for Mock {
    fn list_customers<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
        let page = CustomerPage {
            items: self.customers.clone(),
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

    fn get_customer<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TimelinePage>> {
        let found = self
            .details
            .iter()
            .find(|detail| detail.customer.id == id)
            .map(|detail| TimelinePage {
                customer: detail.customer.clone(),
                items: detail.items.clone(),
                next_cursor: detail.next_cursor.clone(),
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_customer_page<'a>(
        &'a self,
        id: &'a str,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, Option<TimelineDetail>> {
        let found = self
            .details
            .iter()
            .find(|detail| detail.customer.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
        let page = DocPage {
            items: self.docs.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_doc<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        let found = self.docs.iter().find(|doc| doc.id == id).cloned();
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
fn mock_customer_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_customers(None)).expect("customer page");
    let rows = customer_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Acme");
    assert_eq!(rows[0].sub, "ACM-1");
    assert_eq!(pick_customer(&page, "c2"), Pick::Show("c2".to_owned()));
    assert_eq!(
        pick_customer(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    assert!(find_customer(&page, "c1").is_some());
    let found = run(mock.get_customer("c1")).expect("timeline read");
    let timeline = found.expect("some timeline");
    assert_eq!(timeline.customer.name, "Acme");
    let rows = timeline_rows(&timeline);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Order 1001");
    assert_eq!(rows[0].sub, "order · fulfilled");
    assert_eq!(run(mock.get_customer("gone")).expect("missing read"), None);
}

#[test]
fn mock_doc_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_docs()).expect("doc page");
    let rows = doc_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "INV-9");
    assert_eq!(rows[0].sub, "invoice · shared");
    assert_eq!(rows[0].amount, "2026-01-15");
    assert_eq!(pick_doc(&page, "b1"), Pick::Show("b1".to_owned()));
    assert_eq!(pick_doc(&page, "nope"), Pick::Missing("nope".to_owned()));
    assert!(find_doc(&page, "b1").is_some());
    let found = run(mock.get_doc("b1")).expect("doc read");
    assert_eq!(found.map(|doc| doc.shared_files), Some(2));
}

#[test]
fn empty_pages_have_no_rows() {
    let customers = CustomerPage {
        items: Vec::new(),
        next_cursor: None,
    };
    let docs = DocPage { items: Vec::new() };
    assert!(customer_rows(&customers).is_empty());
    assert!(doc_rows(&docs).is_empty());
    assert_eq!(pick_customer(&customers, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(pick_doc(&docs, "x"), Pick::Missing("x".to_owned()));
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&CustomerError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&CustomerError::Unauthorized));
    assert_eq!(
        error_line(&CustomerError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&CustomerError::NotFound));
    assert_eq!(
        error_line(&CustomerError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&CustomerError::Unavailable("down".to_owned())));
    assert!(!retryable(&CustomerError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(CustomerError::Unavailable("down".to_owned()));
    let err = run(mock.list_customers(None)).expect_err("page must fail");
    assert_eq!(err, CustomerError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpCustomerPort<Rec> {
    HttpCustomerPort::new(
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
fn http_list_customers_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"hasMore":false,"nextCursor":null}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_customers(Some("cur/1"))).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customers?cursor=cur%2F1"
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
fn http_list_customers_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"c1","name":"Acme","code":"ACM-1"}],"hasMore":true,"nextCursor":"cur2"}}"#,
    );
    let port = http(rec);
    let page = run(port.list_customers(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.items.len(), 1);
    let customer = &page.items[0];
    assert_eq!(customer.id, "c1");
    assert_eq!(customer.name, "Acme");
    assert_eq!(customer.code, "ACM-1");
}

#[test]
fn http_get_customer_parse_timeline() {
    let rec = Rec::new(
        200,
        r#"{"data":{"customer":{"id":"c1","name":"Acme","code":"ACM-1"},"items":[{"id":"order:o1","source_id":"o1","source_type":"order","title":"Order 1001","status":"fulfilled","version":2,"at":1700000000000,"href":"/orders/o1"}],"hasMore":false,"nextCursor":null,"coverage":[],"limitations":"staff"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_customer("c1")).expect("timeline");
    let timeline = got.expect("some timeline");
    assert_eq!(timeline.customer.name, "Acme");
    assert_eq!(timeline.items.len(), 1);
    assert_eq!(timeline.items[0].source_type, "order");
    assert_eq!(timeline.items[0].status, "fulfilled");
    assert_eq!(timeline.next_cursor, None);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customers/c1/timeline"
    );
}

#[test]
fn http_list_docs_parse_projection() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"binding_id":"b1","binding_version":1,"order_id":"o1","number":"INV-9","kind":"invoice","state":"shared","due_date":"2026-01-15","currency":"THB","updated_at":1700000000000,"fulfillments":[],"actions":[],"sharedFiles":[{"linkId":"l1","label":"Invoice","previewAvailable":true},{"linkId":"l2","label":"Receipt","previewAvailable":true}]}],"projectionVersion":"v1"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_docs()).expect("page");
    assert_eq!(page.items.len(), 1);
    let doc = &page.items[0];
    assert_eq!(doc.id, "b1");
    assert_eq!(doc.number, "INV-9");
    assert_eq!(doc.kind, "invoice");
    assert_eq!(doc.state, "shared");
    assert_eq!(doc.due_date, "2026-01-15");
    assert_eq!(doc.currency, "THB");
    assert_eq!(doc.shared_files, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-portal"
    );
}

#[test]
fn http_get_doc_picked_returns_row() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"binding_id":"b1","binding_version":1,"order_id":"o1","number":"INV-9","kind":"invoice","state":"shared","due_date":"2026-01-15","currency":"THB","updated_at":1700000000000,"fulfillments":[],"actions":[],"sharedFiles":[{"linkId":"l1","label":"Invoice","previewAvailable":true},{"linkId":"l2","label":"Receipt","previewAvailable":true}]}]}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_doc("b1")).expect("doc read");
    let doc = got.expect("some doc");
    assert_eq!(doc.id, "b1");
    assert_eq!(doc.number, "INV-9");
    assert_eq!(doc.kind, "invoice");
    assert_eq!(doc.state, "shared");
    assert_eq!(doc.due_date, "2026-01-15");
    assert_eq!(doc.currency, "THB");
    assert_eq!(doc.shared_files, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-portal"
    );
}

#[test]
fn http_get_doc_missing_id_is_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"binding_id":"b1","number":"INV-9","kind":"invoice","state":"shared","due_date":"2026-01-15","currency":"THB","sharedFiles":[]}]}}"#,
    );
    let port = http(rec);
    assert_eq!(run(port.get_doc("gone")).expect("missing read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.get_doc("b1")).expect("not found read"), None);
}

#[test]
fn http_get_doc_transport_failure_is_unavailable() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_doc("b1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        CustomerError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_customers(None)).expect_err("must be unauthorized");
    assert_eq!(err, CustomerError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_customer("c1")).expect_err("must be unauthorized");
    assert_eq!(err, CustomerError::Unauthorized);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Customer not found"}}"#,
    ));
    assert_eq!(run(port.get_customer("c9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_docs()).expect_err("list 404 must fail");
    assert_eq!(err, CustomerError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_docs()).expect_err("must be unavailable");
    assert_eq!(
        err,
        CustomerError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"CUSTOMER_360_UNAVAILABLE","message":"The Customer 360 workspace is unavailable."}}"#,
    ));
    let err = run(port.list_customers(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        CustomerError::Unavailable("The Customer 360 workspace is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpCustomerPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_customers(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        CustomerError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_customer("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        CustomerError::Invalid("customer id is required".to_owned())
    );
    let err = run(port.get_doc("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        CustomerError::Invalid("portal document id is required".to_owned())
    );
}

#[test]
fn http_malformed_success_pages_are_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"customer":{"id":"c1","name":"Acme","code":"ACM-1"},"hasMore":false,"nextCursor":null}}"#,
    ));
    let err = run(port.get_customer("c1")).expect_err("timeline without items must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("invalid customer timeline".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"items":[]}}"#));
    let err = run(port.get_customer("c1")).expect_err("timeline without customer must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("invalid customer timeline".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"customer":{"id":"c1","name":"Acme","code":"ACM-1"},"items":[{"source_id":"o1"}]}}"#,
    ));
    let err = run(port.get_customer("c1")).expect_err("timeline row without id must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("invalid customer timeline".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"hasMore":false,"nextCursor":null}}"#,
    ));
    let err = run(port.list_customers(None)).expect_err("directory without items must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("invalid customer directory".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[{"name":"Acme","code":"ACM-1"}]}}"#,
    ));
    let err = run(port.list_customers(None)).expect_err("directory row without id must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("invalid customer directory".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[{"number":"INV-9","kind":"invoice"}]}}"#,
    ));
    let err = run(port.list_docs()).expect_err("portal row without binding must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("invalid customer portal projection".to_owned())
    );
    let err = run(port.get_doc("b1")).expect_err("portal row without binding must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("invalid customer portal projection".to_owned())
    );
}

#[test]
fn http_denied_and_transport_failures_stay_errors() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"CUSTOMER_PORTAL_BINDING_UNAVAILABLE","message":"not available"}}"#,
    ));
    let err = run(port.list_docs()).expect_err("denied list must fail");
    assert_eq!(err, CustomerError::Unauthorized);
    let err = run(port.get_doc("b1")).expect_err("denied detail must fail");
    assert_eq!(err, CustomerError::Unauthorized);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_customer("c1")).expect_err("transport must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("connection refused".to_owned())
    );
    let err = run(port.list_customers(None)).expect_err("transport must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn mock_get_customer_page_returns_stored_detail() {
    let mock = Mock::sample();
    let got = run(mock.get_customer_page("c1", None)).expect("detail read");
    let detail = got.expect("some detail");
    assert_eq!(detail.coverage, vec!["orders".to_owned()]);
    assert_eq!(detail.limitations, "Visible history only");
    assert_eq!(
        run(mock.get_customer_page("gone", None)).expect("missing read"),
        None
    );
}

#[test]
fn http_get_customer_page_by_id_url_and_detail_fields() {
    let rec = Rec::new(
        200,
        r#"{"data":{"customer":{"id":"c1","name":"Acme","code":"ACM-1"},"items":[{"id":"order:o1","source_id":"o1","source_type":"order","title":"Order 1001","status":"fulfilled","version":2,"at":1700000000000,"href":"/orders/o1"}],"hasMore":true,"nextCursor":"cur2","coverage":["orders"],"limitations":"Visible history only"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_customer_page("c1", Some("cur/1"))).expect("detail page");
    let detail = got.expect("some detail");
    assert_eq!(detail.customer.name, "Acme");
    assert_eq!(detail.items.len(), 1);
    assert!(detail.has_more);
    assert_eq!(detail.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(detail.coverage, vec!["orders".to_owned()]);
    assert_eq!(detail.limitations, "Visible history only");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customers/c1/timeline?cursor=cur%2F1"
    );
}

#[test]
fn http_get_customer_page_error_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.get_customer_page("c9", None)).expect("not found read"),
        None
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_customer_page("c1", None)).expect_err("denied detail must fail");
    assert_eq!(err, CustomerError::Unauthorized);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_customer_page("c1", None)).expect_err("transport must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_portal_projection_rejects_duplicate_bindings() {
    let row = r#"{"binding_id":"b1","binding_version":1,"order_id":"o1","number":"INV-9","kind":"invoice","state":"shared","due_date":"2026-01-15","currency":"THB","actions":[],"sharedFiles":[]}"#;
    let body = "{\"data\":{\"items\":[".to_owned() + row + "," + row + "]}}";
    let port = http(Rec::new(200, &body));
    let err = run(port.list_docs()).expect_err("duplicate list must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("invalid customer portal projection".to_owned())
    );
    let port = http(Rec::new(200, &body));
    let err = run(port.get_doc("b1")).expect_err("duplicate detail must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("invalid customer portal projection".to_owned())
    );
}

#[test]
fn support_note_bound_counts_unicode_scalars() {
    assert_eq!(support_note_error(&"😀".repeat(500)), None);
    assert_eq!(
        support_note_error(&"😀".repeat(501)),
        Some("Record a note of at most 500 characters.".to_owned())
    );
    let doc = Doc {
        id: "b1".to_owned(),
        number: "INV-9".to_owned(),
        kind: "invoice".to_owned(),
        state: "shared".to_owned(),
        due_date: "2026-01-15".to_owned(),
        currency: "THB".to_owned(),
        shared_files: 0,
        binding_version: 1,
        order_id: "o1".to_owned(),
        actions: Vec::new(),
    };
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.request_support(&doc, &"ก".repeat(501), "support-key-0001"))
        .expect_err("501 scalars must fail locally");
    assert_eq!(
        err,
        CustomerError::Invalid("Record a note of at most 500 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.request_support(&doc, &"ก".repeat(500), "support-key-0001"))
        .expect_err("500 scalars must pass validation and reach transport");
    assert_eq!(
        err,
        CustomerError::Unavailable("post is not used by reads".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-portal"
    );
}

#[test]
fn standalone_without_context_strips_stale_headers() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"hasMore":false,"nextCursor":null}}"#,
    );
    let port = HttpCustomerPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("cookie".to_owned(), "session=standalone".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
            (
                "x-erpx-workspace-branch".to_owned(),
                "stale-branch".to_owned(),
            ),
        ],
        rec.clone(),
    );
    let page = run(port.list_customers(None)).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=standalone"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), None);
}

#[test]
fn ticket_port_tracks_context_installed_after_obtaining_it() {
    use erpx_customer_product_ui::tickets::TicketPort;

    let body = "{\"data\":{\"schemaAvailable\":true,\"contextKey\":\"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\",\"items\":[]}}";
    let rec = Rec::new(200, body);
    let port = HttpCustomerPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        rec.clone(),
    );
    let tickets = port.ticket_port().expect("ticket port");
    let port = port.with_context(
        Context::new(
            "co2",
            "asg2",
            9,
            4,
            Some("cnx".to_owned()),
            Some("support".to_owned()),
        )
        .expect("context"),
    );
    assert_eq!(port.active_organization().as_deref(), Some("co2"));
    let page = run(tickets.list_tickets()).expect("ticket page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/tickets"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-branch"),
        Some("cnx")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("support")
    );
}

#[test]
fn stamp_differs_by_branch_and_department() {
    fn styled(branch: Option<&str>, department: Option<&str>) -> HttpCustomerPort<Rec> {
        HttpCustomerPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Rec::new(200, "{}"),
        )
        .with_context(
            Context::new(
                "co1",
                "asg1",
                7,
                3,
                branch.map(str::to_owned),
                department.map(str::to_owned),
            )
            .expect("context"),
        )
    }

    let branched = styled(Some("bkk"), None);
    assert_ne!(branched.scope_stamp(), styled(None, None).scope_stamp());
    assert_ne!(
        branched.scope_stamp(),
        styled(Some("bkk"), Some("support")).scope_stamp()
    );
    assert_eq!(branched.scope_stamp(), styled(Some("bkk"), None).scope_stamp());
}

#[test]
fn mock_notes_default_fails_closed() {
    let mock = Mock::sample();
    let unavailable = || {
        CustomerError::Invalid("Contact notes are not available for this account.".to_owned())
    };
    assert_eq!(run(mock.list_notes("c1")), Err(unavailable()));
    let create = NoteCreateInput {
        customer_id: Some("c1".to_owned()),
        order_id: None,
        expected_version: 1,
        channel: "phone".to_owned(),
        occurred_at: 1,
        body: "Bounded note".to_owned(),
    };
    assert_eq!(
        run(mock.create_note(&create, "note-test-key-0001")),
        Err(unavailable())
    );
    let change = NoteChangeInput {
        id: "contact-1".to_owned(),
        expected_version: 1,
        action: "archive".to_owned(),
        body: "Bounded note".to_owned(),
        reason: "Retire note".to_owned(),
    };
    assert_eq!(
        run(mock.change_note(&change, "note-test-key-0001")),
        Err(unavailable())
    );
}

const CONTINUE_SNAPSHOT: &str = concat!(
    r#"{"data":{"initial":[{"id":"share-1","document_id":"doc-1","name":"Agreement","checksum":"sum1","expires_at":1893456000000,"version":1,"user_id":"u1"}],"initialDetail":{"shareId":"share-1","kind":"document","doc":null,"comments":[],"envelopes":[],"billing":[],"signingEnabled":false},"preferences":{"pinnedIds":null,"version":0},"commandScope":""#,
    "0000000000000000000000000000000000000000000000000000000000000000",
    r#""}}"#
);

#[test]
fn legal_continue_loads_preselected_share_from_real_port() {
    let route =
        PublicRoute::parse("/legal-portal/continue?holding=acme&share=share-1").unwrap();
    let rec = Rec::new(200, CONTINUE_SNAPSHOT);
    let port = http(rec.clone());
    let legal = port.legal_port().expect("legal port");
    let share = route.legal_share().map(str::to_owned);
    let (got, stale) =
        run(snapshot_with_preset(legal.as_ref(), share)).expect("continue snapshot");
    assert_eq!(stale, None);
    assert!(share_ready(&got, "share-1"));
    assert_eq!(got.initial.len(), 1);
    assert_eq!(
        got.initial_detail.map(|detail| detail.share_id),
        Some("share-1".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/legal-portal/acme/presentation-snapshot?share=share-1"
    );
}

#[test]
fn legal_continue_without_sign_in_fails_closed() {
    let route =
        PublicRoute::parse("/legal-portal/continue?holding=acme&share=share-1").unwrap();
    let rec = Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    );
    let port = http(rec.clone());
    let legal = port.legal_port().expect("legal port");
    let share = route.legal_share().map(str::to_owned);
    let err = run(snapshot_with_preset(legal.as_ref(), share)).expect_err("must require sign-in");
    assert_eq!(err, CustomerError::Unauthorized);
    assert_eq!(rec.calls().len(), 1);
}

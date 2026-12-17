use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_supply_product_ui::port::{
    Bill, BillPage, Fut, HttpSupplyPort, Rfq, RfqPage, SupplyError, SupplyPort,
};
use erpx_supply_product_ui::screens::{bill_rows, error_line, money, retryable, rfq_rows};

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
    rfqs: Vec<Rfq>,
    bills: Vec<Bill>,
    fail: Option<SupplyError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            rfqs: vec![
                Rfq {
                    id: "rfq1".to_owned(),
                    title: "Office chairs".to_owned(),
                    status: "collecting".to_owned(),
                    currency: "THB".to_owned(),
                    needed_date: "2027-02-01".to_owned(),
                },
                Rfq {
                    id: "rfq2".to_owned(),
                    title: "Laptops".to_owned(),
                    status: "review".to_owned(),
                    currency: "THB".to_owned(),
                    needed_date: "2027-03-15".to_owned(),
                },
            ],
            bills: vec![Bill {
                id: "bill1".to_owned(),
                reference: "INV-900".to_owned(),
                supplier: "Acme".to_owned(),
                order_number: "PO-1".to_owned(),
                total_minor: 186_400,
                currency: "THB".to_owned(),
                state: "review".to_owned(),
            }],
            fail: None,
        }
    }
}

impl SupplyPort for Mock {
    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
        let page = RfqPage {
            items: self.rfqs.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_rfq<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Rfq>> {
        let found = self.rfqs.iter().find(|rfq| rfq.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
        let page = BillPage {
            items: self.bills.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_bill<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Bill>> {
        let found = self.bills.iter().find(|bill| bill.id == id).cloned();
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
fn mock_rfq_list_and_by_id_read() {
    let mock = Mock::sample();
    let page = run(mock.list_rfqs()).expect("rfq page");
    let rows = rfq_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Office chairs");
    assert_eq!(rows[0].sub, "collecting · THB");
    assert_eq!(rows[0].tag, "2027-02-01");
    let found = run(mock.get_rfq("rfq2")).expect("rfq read");
    assert_eq!(found.map(|rfq| rfq.title), Some("Laptops".to_owned()));
    let absent = run(mock.get_rfq("gone")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn mock_bill_list_and_by_id_read() {
    let mock = Mock::sample();
    let page = run(mock.list_bills()).expect("bill page");
    let rows = bill_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "INV-900");
    assert_eq!(rows[0].sub, "Acme · review");
    assert_eq!(rows[0].tag, "1,864.00 THB");
    let found = run(mock.get_bill("bill1")).expect("bill read");
    assert_eq!(found.map(|bill| bill.order_number), Some("PO-1".to_owned()));
}

#[test]
fn empty_pages_have_no_rows() {
    let rfqs = RfqPage { items: Vec::new() };
    let bills = BillPage { items: Vec::new() };
    assert!(rfq_rows(&rfqs).is_empty());
    assert!(bill_rows(&bills).is_empty());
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
    assert!(error_line(&SupplyError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&SupplyError::Unauthorized));
    assert!(error_line(&SupplyError::Forbidden).contains("permission"));
    assert!(!error_line(&SupplyError::Forbidden).contains("Sign-in required"));
    assert!(retryable(&SupplyError::Forbidden));
    assert_eq!(
        error_line(&SupplyError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&SupplyError::NotFound));
    assert_eq!(
        error_line(&SupplyError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&SupplyError::Unavailable("down".to_owned())));
    assert!(!retryable(&SupplyError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(SupplyError::Unavailable("down".to_owned()));
    let err = run(mock.list_rfqs()).expect_err("page must fail");
    assert_eq!(err, SupplyError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpSupplyPort<Rec> {
    HttpSupplyPort::new(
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

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_rfqs_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"rfqs":[],"products":[],"warehouses":[],"suppliers":[],"currency":"THB"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_rfqs()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs"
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
fn http_list_rfqs_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"rfqs":[{"id":"rfq1","title":"Office chairs","status":"collecting","currency":"THB","needed_date":"2027-02-01","warehouse_id":"w1"}],"products":[],"warehouses":[],"suppliers":[],"currency":"THB"}}"#,
    );
    let port = http(rec);
    let page = run(port.list_rfqs()).expect("page");
    assert_eq!(page.items.len(), 1);
    let rfq = &page.items[0];
    assert_eq!(rfq.id, "rfq1");
    assert_eq!(rfq.title, "Office chairs");
    assert_eq!(rfq.status, "collecting");
    assert_eq!(rfq.currency, "THB");
    assert_eq!(rfq.needed_date, "2027-02-01");
}

#[test]
fn http_get_rfq_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"rfq":{"id":"rfq1","title":"Office chairs","status":"review","currency":"THB","needed_date":"2027-02-01"},"lines":[],"offers":[],"offerLines":[],"events":[],"current":[],"sourceBlocked":false}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_rfq("rfq1")).expect("rfq");
    let rfq = got.expect("some rfq");
    assert_eq!(rfq.status, "review");
    assert_eq!(rfq.needed_date, "2027-02-01");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs/rfq1"
    );
}

#[test]
fn http_list_bills_parse_array() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"bill1","reference":"INV-900","status":"review","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1","receipt_count":1}]}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_bills()).expect("page");
    assert_eq!(page.items.len(), 1);
    let bill = &page.items[0];
    assert_eq!(bill.id, "bill1");
    assert_eq!(bill.reference, "INV-900");
    assert_eq!(bill.supplier, "Acme");
    assert_eq!(bill.order_number, "PO-1");
    assert_eq!(bill.total_minor, 186_400);
    assert_eq!(bill.currency, "THB");
    assert_eq!(bill.state, "review");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/supplier-bills"
    );
}

#[test]
fn http_get_bill_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"bill":{"id":"bill1","reference":"INV-900","status":"approved","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1"},"lines":[],"receipts":[],"events":[],"accounts":[],"canReview":true,"canPrepare":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_bill("bill1")).expect("bill");
    let bill = got.expect("some bill");
    assert_eq!(bill.supplier, "Acme");
    assert_eq!(bill.total_minor, 186_400);
    assert_eq!(bill.state, "approved");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/supplier-bills/bill1"
    );
}

#[test]
fn http_unauthorized_and_forbidden_map_distinctly() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_rfqs()).expect_err("must be unauthorized");
    assert_eq!(err, SupplyError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant Finance read access."}}"#,
    ));
    let err = run(port.get_bill("bill1")).expect_err("must be forbidden");
    assert_eq!(err, SupplyError::Forbidden);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"RFQ_NOT_FOUND","message":"Quotation request not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_rfq("rfq9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPLIER_BILL_NOT_FOUND","message":"Supplier invoice review not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_bill("bill9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_bills()).expect_err("list 404 must fail");
    assert_eq!(err, SupplyError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_bills()).expect_err("must be unavailable");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"SUPPLIER_BILL_WORKSPACE_UNAVAILABLE","message":"The Procurement supplier-bill workspace is unavailable."}}"#,
    ));
    let err = run(port.list_bills()).expect_err("must be unavailable");
    assert_eq!(
        err,
        SupplyError::Unavailable(
            "The Procurement supplier-bill workspace is unavailable.".to_owned()
        )
    );
}

#[test]
fn http_generic_404_detail_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_rfq("rfq9")).expect_err("generic 404 must fail"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"RFQ_NOT_FOUND","message":"Quotation request not found in this scope."}}"#,
    ));
    assert_eq!(
        run(port.get_bill("bill9")).expect_err("foreign code must fail"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(404, r#"{"error":{"message":"gone"}}"#));
    assert_eq!(
        run(port.get_bill("bill9")).expect_err("codeless 404 must fail"),
        SupplyError::NotFound
    );
}

#[test]
fn http_denied_and_invalid_details_stay_errors() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
    ));
    assert_eq!(
        run(port.get_rfq("rfq1")).expect_err("denied rfq must fail"),
        SupplyError::Forbidden
    );
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"PROCUREMENT_REQUEST_INVALID","message":"bad request"}}"#,
    ));
    assert_eq!(
        run(port.get_bill("bill1")).expect_err("invalid bill must fail"),
        SupplyError::Invalid("bad request".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_rfq("rfq1")).expect_err("transport must fail"),
        SupplyError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_list_rfqs_malformed_is_unavailable() {
    let cases = [
        r#"{"data":{"products":[],"warehouses":[],"suppliers":[],"currency":"THB"}}"#,
        r#"{"data":{"rfqs":{}}}"#,
        r#"{"data":{"rfqs":[{"id":"rfq1","status":"collecting","currency":"THB","needed_date":"2027-02-01"}]}}"#,
        r#"{"data":{"rfqs":[{"id":"rfq1","title":"Office chairs","state":"collecting","currency":"THB","neededDate":"2027-02-01"}]}}"#,
        r#"{"data":{"rfqs":[{"id":"","title":"Office chairs","status":"collecting","currency":"THB","needed_date":"2027-02-01"}]}}"#,
        r#"{"data":{"rfqs":[{"id":"rfq1","title":"","status":"collecting","currency":"THB","needed_date":"2027-02-01"}]}}"#,
        r#"{"data":{"rfqs":[{"id":"rfq1","title":"Office chairs","status":"collecting","currency":"THB","needed_date":"2027-02-01"},{"id":"rfq2","title":"Laptops","status":"review","currency":7,"needed_date":"2027-03-15"}]}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        let err = run(port.list_rfqs()).expect_err("malformed rfq list must fail");
        assert!(
            matches!(err, SupplyError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_list_bills_malformed_is_unavailable() {
    let cases = [
        r#"{"data":{"bills":[]}}"#,
        r#"{"data":{"items":[]}}"#,
        r#"{"data":{}}"#,
        r#"{"data":[{"id":"bill1","status":"review","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1"}]}"#,
        r#"{"data":[{"id":"bill1","reference":"INV-900","status":"review","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_id":"sup1","order_number":"PO-1"}]}"#,
        r#"{"data":[{"id":"bill1","reference":"INV-900","status":"review","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_id":"ord1"}]}"#,
        r#"{"data":[{"id":"bill1","reference":"INV-900","state":"review","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1"}]}"#,
        r#"{"data":[{"id":"bill1","reference":"INV-900","status":"review","currency":"THB","total_minor":186400,"supplier_name":"Acme","order_number":"PO-1"}]}"#,
        r#"{"data":[{"id":"bill1","reference":"INV-900","status":"review","currency":"THB","subtotal_minor":"170000","tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1"}]}"#,
        r#"{"data":[{"id":"bill1","reference":"","status":"review","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1"},{"id":"bill2","reference":"INV-901","status":"review","currency":"THB","subtotal_minor":100,"tax_minor":7,"supplier_name":"Beta","order_number":"PO-2"}]}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        let err = run(port.list_bills()).expect_err("malformed bill list must fail");
        assert!(
            matches!(err, SupplyError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_get_rfq_malformed_is_unavailable() {
    let cases = [
        r#"{"data":{}}"#,
        r#"{"data":{"rfq":{"title":"Office chairs","status":"review","currency":"THB","needed_date":"2027-02-01"},"lines":[],"offers":[],"offerLines":[],"events":[],"current":[],"sourceBlocked":false}}"#,
        r#"{"data":{"rfq":{"id":"other","title":"Office chairs","status":"review","currency":"THB","needed_date":"2027-02-01"},"lines":[],"offers":[],"offerLines":[],"events":[],"current":[],"sourceBlocked":false}}"#,
        r#"{"data":{"rfq":{"id":"rfq1","title":"Office chairs","status":"review","currency":"THB","needed_date":"2027-02-01"},"offers":[],"offerLines":[],"events":[],"current":[],"sourceBlocked":false}}"#,
        r#"{"data":{"rfq":{"id":"rfq1","title":"Office chairs","status":"review","currency":"THB","needed_date":"2027-02-01"},"lines":[],"offers":[],"offerLines":[],"events":[],"current":[]}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        let err = run(port.get_rfq("rfq1")).expect_err("malformed rfq detail must fail");
        assert!(
            matches!(err, SupplyError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_get_bill_malformed_is_unavailable() {
    let cases = [
        r#"{"data":{}}"#,
        r#"{"data":{"bill":{"id":"other","reference":"INV-900","status":"approved","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1"},"lines":[],"receipts":[],"events":[],"accounts":[],"canReview":true,"canPrepare":false}}"#,
        r#"{"data":{"bill":{"id":"bill1","reference":"INV-900","status":"approved","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1"},"lines":[],"receipts":[],"events":[],"canReview":true,"canPrepare":false}}"#,
        r#"{"data":{"bill":{"id":"bill1","reference":"INV-900","status":"approved","currency":"THB","tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1"},"lines":[],"receipts":[],"events":[],"accounts":[],"canReview":true,"canPrepare":false}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        let err = run(port.get_bill("bill1")).expect_err("malformed bill detail must fail");
        assert!(
            matches!(err, SupplyError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpSupplyPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_rfqs()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        SupplyError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_rfq("")).expect_err("empty id must fail");
    assert_eq!(err, SupplyError::Invalid("rfq id is required".to_owned()));
    let err = run(port.get_bill("")).expect_err("empty id must fail");
    assert_eq!(err, SupplyError::Invalid("bill id is required".to_owned()));
}

#[test]
fn http_get_bill_detail_parse_and_url() {
    let rec = Rec::new(
        200,
        r#"{"data":{"bill":{"id":"bill1","reference":"INV-900","status":"review","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1","version":3},"lines":[],"receipts":[],"events":[],"accounts":[{"id":"acc1","code":"6000","name":"Freight"}],"canReview":true,"canPrepare":false}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_bill_detail("bill1")).expect("bill detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.bill.id, "bill1");
    assert_eq!(detail.version, 3);
    assert!(detail.can_review);
    assert!(!detail.can_prepare);
    assert_eq!(detail.accounts.len(), 1);
    assert_eq!(detail.accounts[0].code, "6000");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/supplier-bills/bill1"
    );
}

#[test]
fn http_get_stock_count_detail_parse_and_url() {
    let rec = Rec::new(
        200,
        r#"{"data":{"count":{"id":"cnt1","number":"SC-1","status":"draft","version":2,"warehouse_name":"Main","count_date":"2027-01-15","reason":"cycle","net_value_minor":500,"currency":"THB"},"lines":[{"product_id":"prod1","description":"Chairs","unit":"pcs","snapshot_quantity_milli":10000,"counted_quantity_milli":9000,"snapshot_value_minor":600,"counted_value_minor":540}],"lotLines":[],"history":[],"decisions":[]}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_stock_count_detail("cnt1")).expect("count detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.count.id, "cnt1");
    assert_eq!(detail.count.version, 2);
    assert_eq!(detail.currency, "THB");
    assert_eq!(detail.quality_hold_id, None);
    assert_eq!(detail.lines.len(), 1);
    assert_eq!(detail.lines[0].counted_quantity_milli, 9000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/cnt1"
    );
}

#[test]
fn http_get_stock_count_save_seed_parse_and_url() {
    let rec = Rec::new(
        200,
        r#"{"data":{"count":{"id":"cnt1","number":"SC-1","status":"draft","version":2,"warehouse_name":"Main","count_date":"2027-01-15","reason":"cycle","net_value_minor":500,"currency":"THB","warehouse_id":"wh1"},"lines":[{"id":"line1","product_id":"prod1","counted_quantity_milli":9000,"unit_cost_minor":60}],"lotLines":[{"count_line_id":"line1","tracking_mode":"lot","source_lot_id":"lot1","lot_code":"LOT-1","counted_quantity_milli":9000,"unit_cost_minor":60}],"history":[],"decisions":[]}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_stock_count_save_seed("cnt1")).expect("save seed");
    let seed = got.expect("some seed");
    assert_eq!(seed.warehouse_id, "wh1");
    assert_eq!(seed.lines.len(), 1);
    assert_eq!(seed.lines[0].product_id, "prod1");
    assert_eq!(seed.lines[0].lots.len(), 1);
    assert_eq!(seed.lines[0].lots[0].lot_code.as_deref(), Some("LOT-1"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/cnt1"
    );
}

#[test]
fn http_get_promise_detail_parse_and_url() {
    let rec = Rec::new(
        200,
        r#"{"data":{"order":{"id":"ord1","number":"PO-1","supplier_name":"Acme","state":"open","currency":"THB","due_date":"2027-03-01","version":4},"lines":[{"id":"line1","product_id":"prod1","order_id":"ord1","sku":"SKU-1","description":"Chairs","quantity_milli":10000,"fulfilled_milli":4000,"outstanding_milli":6000,"unconfirmed_milli":1000}],"history":[],"schedule":[],"open":[],"canRecord":true}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_promise_detail("ord1")).expect("promise detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.order.id, "ord1");
    assert_eq!(detail.order.version, 4);
    assert!(detail.can_record);
    assert_eq!(detail.lines.len(), 1);
    assert_eq!(detail.lines[0].outstanding_milli, 6000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/supplier-promises/ord1"
    );
}

#[test]
fn http_record_kind_specific_404_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPLIER_BILL_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.get_bill_detail("bill9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"COUNT_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.get_stock_count_detail("cnt9")).expect("read"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"COUNT_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.get_stock_count_save_seed("cnt9")).expect("read"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PURCHASE_ORDER_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.get_promise_detail("ord9")).expect("read"), None);
}

#[test]
fn http_record_kind_generic_and_codeless_404_are_errors() {
    let generic = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    let port = http(Rec::new(404, generic));
    assert_eq!(
        run(port.get_bill_detail("bill9")).expect_err("generic 404 must fail"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(404, generic));
    assert_eq!(
        run(port.get_stock_count_detail("cnt9")).expect_err("generic 404 must fail"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(404, generic));
    assert_eq!(
        run(port.get_stock_count_save_seed("cnt9")).expect_err("generic 404 must fail"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(404, generic));
    assert_eq!(
        run(port.get_promise_detail("ord9")).expect_err("generic 404 must fail"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(404, r#"{"error":{"message":"gone"}}"#));
    assert_eq!(
        run(port.get_stock_count_detail("cnt9")).expect_err("codeless 404 must fail"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(404, r#"{"error":{"message":"gone"}}"#));
    assert_eq!(
        run(port.get_promise_detail("ord9")).expect_err("codeless 404 must fail"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"RFQ_NOT_FOUND","message":"foreign"}}"#,
    ));
    assert_eq!(
        run(port.get_stock_count_detail("cnt9")).expect_err("foreign code must fail"),
        SupplyError::NotFound
    );
}

#[test]
fn http_record_kind_transport_and_server_errors_stay_errors() {
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_bill_detail("bill1")).expect_err("transport must fail"),
        SupplyError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_stock_count_detail("cnt1")).expect_err("transport must fail"),
        SupplyError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_stock_count_save_seed("cnt1")).expect_err("transport must fail"),
        SupplyError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_promise_detail("ord1")).expect_err("transport must fail"),
        SupplyError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"COUNT_UNAVAILABLE","message":"count workspace down"}}"#,
    ));
    assert_eq!(
        run(port.get_stock_count_detail("cnt1")).expect_err("503 must fail"),
        SupplyError::Unavailable("count workspace down".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
    ));
    assert_eq!(
        run(port.get_promise_detail("ord1")).expect_err("denied must fail"),
        SupplyError::Forbidden
    );
}

#[test]
fn http_record_kind_malformed_is_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"bill":{"id":"bill1","reference":"INV-900","status":"review","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1"},"lines":[],"receipts":[],"events":[],"accounts":[],"canReview":true,"canPrepare":false}}"#,
    ));
    assert!(matches!(
        run(port.get_bill_detail("bill1")).expect_err("missing version must fail"),
        SupplyError::Unavailable(_)
    ));
    let port = http(Rec::new(
        200,
        r#"{"data":{"count":{"id":"cnt1","number":"SC-1","status":"draft","version":2,"warehouse_name":"Main","count_date":"2027-01-15","reason":"cycle","net_value_minor":500},"lines":[],"lotLines":[],"history":[],"decisions":[]}}"#,
    ));
    assert!(matches!(
        run(port.get_stock_count_detail("cnt1")).expect_err("missing currency must fail"),
        SupplyError::Unavailable(_)
    ));
    let port = http(Rec::new(
        200,
        r#"{"data":{"order":{"id":"ord1","number":"PO-1","supplier_name":"Acme","state":"open","currency":"THB","due_date":"2027-03-01","version":4},"lines":[],"history":[],"schedule":[],"open":[]}}"#,
    ));
    assert!(matches!(
        run(port.get_promise_detail("ord1")).expect_err("missing canRecord must fail"),
        SupplyError::Unavailable(_)
    ));
    let port = http(Rec::new(
        200,
        r#"{"data":{"count":{"id":"cnt1","number":"SC-1","status":"draft","version":2,"warehouse_name":"Main","count_date":"2027-01-15","reason":"cycle","net_value_minor":500,"currency":"THB","warehouse_id":"wh1"},"lines":[{"id":"line1","product_id":"prod1","counted_quantity_milli":9000,"unit_cost_minor":60}],"lotLines":[{"count_line_id":"other","tracking_mode":"lot","counted_quantity_milli":1}],"history":[],"decisions":[]}}"#,
    ));
    assert_eq!(
        run(port.get_stock_count_save_seed("cnt1")).expect_err("orphan lot must fail"),
        SupplyError::Unavailable("malformed stock count save seed".to_owned())
    );
}

#[test]
fn http_record_kind_invalid_id_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_stock_count_detail("bad id")).expect_err("invalid id must fail"),
        SupplyError::Invalid("Use a current stock count.".to_owned())
    );
    assert_eq!(
        run(port.get_stock_count_save_seed("bad id")).expect_err("invalid id must fail"),
        SupplyError::Invalid("Use a current stock count.".to_owned())
    );
    assert_eq!(
        run(port.get_promise_detail("")).expect_err("invalid id must fail"),
        SupplyError::Invalid("Use a current purchase order.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn trait_detail_defaults_do_not_fabricate() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.get_bill_detail("bill1")).expect_err("default must not fabricate"),
        SupplyError::Unavailable("supplier bill details are not supported by this port".to_owned())
    );
    assert_eq!(
        run(mock.get_stock_count_detail("cnt1")).expect_err("default must not fabricate"),
        SupplyError::Unavailable("stock count details are not supported by this port".to_owned())
    );
    assert_eq!(
        run(mock.get_stock_count_save_seed("cnt1")).expect_err("default must fail"),
        SupplyError::Unavailable("stock count save seed is not supported by this port".to_owned())
    );
    assert_eq!(
        run(mock.get_promise_detail("ord1")).expect_err("default must fail"),
        SupplyError::Unavailable("supplier promises are not supported by this port".to_owned())
    );
}

#[test]
fn http_list_availability_parse_and_url() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"warehouseId":"wh1","productId":"prod1","sku":"SKU-1","name":"Chairs","unit":"pcs","trackingMode":"none","warehouseName":"Main","quantityMilli":10000,"reservedMilli":1000,"quarantinedMilli":0,"inTransitMilli":2000,"valueMinor":60000,"version":3,"availableMilli":9000}],"currency":"THB","context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_availability()).expect("availability page");
    assert_eq!(page.currency, "THB");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].product_id, "prod1");
    assert_eq!(page.items[0].warehouse_id, "wh1");
    assert_eq!(page.items[0].available_milli, 9000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inventory/availability"
    );
}

#[test]
fn http_list_movements_cursor_parse_and_url() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"mov1","warehouseId":"wh1","productId":"prod1","sku":"SKU-1","warehouseName":"Main","quantityMilli":-1000,"valueMinor":-6000,"movementDate":"2027-01-10","sourceType":"issue","sourceId":"src1","orderNumber":"SO-1","fulfillmentDate":"2027-01-11","createdAt":1768000000000}],"nextCursor":"cur2","context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_movements(None)).expect("movement page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "mov1");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    let again = run(port.list_movements(Some("cur2"))).expect("next movement page");
    assert_eq!(again.items.len(), 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inventory/movements"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inventory/movements?cursor=cur2"
    );
    let port = http(Rec::new(200, r#"{"data":[],"nextCursor":null,"context":{}}"#));
    let last = run(port.list_movements(None)).expect("last movement page");
    assert!(last.items.is_empty());
    assert_eq!(last.next_cursor, None);
}

#[test]
fn http_stock_lists_denied_transport_and_not_found_stay_errors() {
    let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#;
    let port = http(Rec::new(403, denied));
    assert_eq!(
        run(port.list_availability()).expect_err("denied availability must fail"),
        SupplyError::Forbidden
    );
    let port = http(Rec::new(403, denied));
    assert_eq!(
        run(port.list_movements(None)).expect_err("denied movements must fail"),
        SupplyError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.list_availability()).expect_err("transport must fail"),
        SupplyError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.list_movements(None)).expect_err("transport must fail"),
        SupplyError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.list_availability()).expect_err("list 404 must fail"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.list_movements(None)).expect_err("list 404 must fail"),
        SupplyError::NotFound
    );
}

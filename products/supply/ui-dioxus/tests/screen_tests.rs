use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_supply_product_ui::port::{
    Availability, Bill, BillAccount, BillDetail, BillPage, CountProductOption, CountStockOption,
    CountWarehouseOption, Fut, HttpSupplyPort, PromiseDetail, PromiseLine, PromiseOrder, Rfq,
    RfqCreateInput, RfqCreateLine, RfqPage, StockCount, StockCountDetail, StockCountOptions,
    SupplyError, SupplyPort,
};
use erpx_supply_product_ui::screens::{
    CountSaveLineDraft, bill_rows, count_input, count_problems, count_ready, count_save_input,
    count_save_problems, count_save_ready, create_input, create_problems, decide_input,
    decide_problems, decide_ready, error_line, money, next_count_status, promise_input,
    promise_problems, promise_ready, retryable, rfq_rows, stock_row,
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
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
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

fn posted_body(call: &(String, String, Vec<(String, String)>)) -> serde_json::Value {
    let body = call.0.strip_prefix("POST ").expect("post call");
    serde_json::from_str(body).expect("post body json")
}

fn sample_count_options() -> StockCountOptions {
    StockCountOptions {
        warehouses: vec![CountWarehouseOption {
            id: "wh1".to_owned(),
            name: "Main".to_owned(),
            branch_id: None,
        }],
        products: vec![CountProductOption {
            id: "prod1".to_owned(),
            sku: "SKU-1".to_owned(),
            name: "Chairs".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
        }],
        stock: vec![CountStockOption {
            warehouse_id: "wh1".to_owned(),
            product_id: "prod1".to_owned(),
            quantity_milli: 10_000,
            value_minor: 60_000,
            version: 3,
        }],
        currency: "THB".to_owned(),
    }
}

fn sample_count_line() -> CountSaveLineDraft {
    CountSaveLineDraft {
        product_id: "prod1".to_owned(),
        counted_quantity: "9".to_owned(),
        unit_cost: String::new(),
        allocations: Vec::new(),
    }
}

fn sample_count_detail() -> StockCountDetail {
    StockCountDetail {
        count: StockCount {
            id: "cnt1".to_owned(),
            number: "SC-1".to_owned(),
            status: "draft".to_owned(),
            version: 2,
            warehouse_name: "Main".to_owned(),
            count_date: "2027-01-15".to_owned(),
            reason: "Cycle count January".to_owned(),
            net_value_minor: 500,
        },
        currency: "THB".to_owned(),
        quality_hold_id: None,
        lines: Vec::new(),
    }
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

#[test]
fn http_create_rfq_success_shape_receipt_and_confirmation() {
    let lines = vec![("prod1".to_owned(), "12.5".to_owned())];
    assert!(create_problems(
        "New chairs quote",
        "wh1",
        "2027-02-01",
        "Demand from facilities team",
        &lines,
    )
    .is_empty());
    let input = create_input(
        "New chairs quote",
        "wh1",
        "2027-02-01",
        "Demand from facilities team",
        &lines,
    );
    let key = "supply-rfq-0123456789abcdef0123456789abcdef-1";
    let rec = Rec::new(201, r#"{"data":{"id":"rfq-new-1","version":1}}"#);
    let port = http(rec.clone());
    let receipt = run(port.create_rfq(&input, key)).expect("created rfq");
    assert_eq!(receipt.id, "rfq-new-1");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["title"], "New chairs quote");
    assert_eq!(body["warehouseId"], "wh1");
    assert_eq!(body["neededDate"], "2027-02-01");
    assert_eq!(body["demandEvidence"], "Demand from facilities team");
    assert_eq!(body["lines"][0]["productId"], "prod1");
    assert_eq!(body["lines"][0]["quantity"], "12.5");
    let confirmation = format!(
        "Quotation request created — {} (version {}). It is selected in the list below.",
        receipt.id, receipt.version
    );
    assert_eq!(
        confirmation,
        "Quotation request created — rfq-new-1 (version 1). It is selected in the list below."
    );
}

#[test]
fn http_decide_bill_success_shape_receipt_and_confirmation() {
    let detail = BillDetail {
        bill: Bill {
            id: "bill1".to_owned(),
            reference: "INV-900".to_owned(),
            supplier: "Acme".to_owned(),
            order_number: "PO-1".to_owned(),
            total_minor: 186_400,
            currency: "THB".to_owned(),
            state: "review".to_owned(),
        },
        version: 3,
        can_review: true,
        can_prepare: false,
        accounts: vec![BillAccount {
            id: "acc1".to_owned(),
            code: "6000".to_owned(),
            name: "Freight".to_owned(),
        }],
    };
    assert!(decide_ready(&detail));
    assert!(decide_problems("approve", 3, "Verified against goods receipt.", "acc1").is_empty());
    let input = decide_input("approve", 3, "Verified against goods receipt.", "acc1");
    let key = "supply-bill-0123456789abcdef0123456789abcdef-1";
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"bill1","version":4,"status":"approved"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.decide_bill("bill1", &input, key)).expect("bill decision");
    assert_eq!(receipt.id, "bill1");
    assert_eq!(receipt.version, 4);
    assert_eq!(receipt.status, "approved");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/supplier-bills/bill1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let body = posted_body(&calls[0]);
    assert_eq!(body["action"], "approve");
    assert_eq!(body["expectedVersion"], 3);
    assert_eq!(body["reason"], "Verified against goods receipt.");
    assert_eq!(body["varianceAccountId"], "acc1");
    let confirmation = format!(
        "Bill decision recorded — {} (version {}).",
        receipt.status, receipt.version
    );
    assert_eq!(confirmation, "Bill decision recorded — approved (version 4).");
    let returned = decide_input("return", 3, "Invoice does not match the order.", "");
    assert_eq!(returned.variance_account_id, None);
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"bill1","version":4,"status":"returned"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.decide_bill("bill1", &returned, key)).expect("bill return");
    assert_eq!(receipt.status, "returned");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    let body = posted_body(&calls[0]);
    assert_eq!(body["action"], "return");
    assert_eq!(body.get("varianceAccountId"), None);
}

#[test]
fn http_save_stock_count_create_success_shape_receipt_and_confirmation() {
    let options = sample_count_options();
    let line = sample_count_line();
    assert!(count_save_problems(
        "wh1",
        "2027-01-15",
        "Cycle count January",
        None,
        false,
        std::slice::from_ref(&line),
        &options,
    )
    .is_empty());
    let input = count_save_input(
        "wh1",
        "2027-01-15",
        "Cycle count January",
        None,
        std::slice::from_ref(&line),
    );
    let key = "supply-count-save-0123456789abcdef0123456789abcdef-1";
    let want_id = format!("count-{key}");
    let reply = serde_json::json!({
        "data": { "id": want_id, "version": 1, "status": "draft" }
    })
    .to_string();
    let rec = Rec::new(201, &reply);
    let port = http(rec.clone());
    let receipt = run(port.save_stock_count(None, &input, key)).expect("saved count");
    assert_eq!(receipt.id, want_id);
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.status, "draft");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let body = posted_body(&calls[0]);
    assert_eq!(body["warehouseId"], "wh1");
    assert_eq!(body["countDate"], "2027-01-15");
    assert_eq!(body["reason"], "Cycle count January");
    assert_eq!(body.get("expectedVersion"), None);
    assert_eq!(body["lines"][0]["productId"], "prod1");
    assert_eq!(body["lines"][0]["countedQuantity"], "9");
    assert_eq!(body["lines"][0].get("unitCost"), None);
    assert_eq!(body["lines"][0].get("allocations"), None);
    let confirmation = format!(
        "Stock count created — {} (version {}). It is selected in the list below.",
        receipt.id, receipt.version
    );
    assert_eq!(
        confirmation,
        format!("Stock count created — {want_id} (version 1). It is selected in the list below.")
    );
}

#[test]
fn http_save_stock_count_revise_success_shape_receipt_and_confirmation() {
    let detail = sample_count_detail();
    assert!(count_save_ready(&detail));
    let options = sample_count_options();
    let line = sample_count_line();
    assert!(count_save_problems(
        "wh1",
        "2027-01-16",
        "Recount after review",
        Some(2),
        true,
        std::slice::from_ref(&line),
        &options,
    )
    .is_empty());
    let input = count_save_input(
        "wh1",
        "2027-01-16",
        "Recount after review",
        Some(2),
        std::slice::from_ref(&line),
    );
    let key = "supply-count-save-0123456789abcdef0123456789abcdef-2";
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"cnt1","version":3,"status":"draft"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.save_stock_count(Some("cnt1"), &input, key)).expect("revised count");
    assert_eq!(receipt.id, "cnt1");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.status, "draft");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/cnt1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let body = posted_body(&calls[0]);
    assert_eq!(body["warehouseId"], "wh1");
    assert_eq!(body["countDate"], "2027-01-16");
    assert_eq!(body["reason"], "Recount after review");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["lines"][0]["productId"], "prod1");
    assert_eq!(body["lines"][0]["countedQuantity"], "9");
    let confirmation = format!(
        "Count saved — {} (version {}).",
        receipt.status, receipt.version
    );
    assert_eq!(confirmation, "Count saved — draft (version 3).");
}

#[test]
fn http_transition_stock_count_success_shape_receipt_and_confirmation() {
    let detail = sample_count_detail();
    assert!(count_ready(&detail));
    assert!(count_problems("submit", "draft", 2, "").is_empty());
    let input = count_input("submit", 2, "");
    assert_eq!(input.reason, None);
    assert_eq!(next_count_status(&input.action), Some("submitted"));
    let key = "supply-count-0123456789abcdef0123456789abcdef-1";
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"cnt1","version":3,"status":"submitted"}}"#,
    );
    let port = http(rec.clone());
    let receipt =
        run(port.transition_stock_count("cnt1", &input, key)).expect("count transition");
    assert_eq!(receipt.id, "cnt1");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.status, "submitted");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/cnt1/submit"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let body = posted_body(&calls[0]);
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body.get("reason"), None);
    let confirmation = format!(
        "Count recorded — {} (version {}).",
        receipt.status, receipt.version
    );
    assert_eq!(confirmation, "Count recorded — submitted (version 3).");
    let approve = count_input("approve", 3, "Reviewed and verified.");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"cnt1","version":4,"status":"approved"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.transition_stock_count("cnt1", &approve, key)).expect("count approve");
    assert_eq!(receipt.status, "approved");
    assert_eq!(receipt.version, 4);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/cnt1/approve"
    );
    let body = posted_body(&calls[0]);
    assert_eq!(body["expectedVersion"], 3);
    assert_eq!(body["reason"], "Reviewed and verified.");
}

#[test]
fn http_record_promise_success_shape_receipt_and_confirmation() {
    let detail = PromiseDetail {
        order: PromiseOrder {
            id: "ord1".to_owned(),
            number: "PO-1".to_owned(),
            supplier_name: "Acme".to_owned(),
            state: "open".to_owned(),
            currency: "THB".to_owned(),
            due_date: "2027-03-01".to_owned(),
            version: 4,
        },
        lines: vec![PromiseLine {
            id: "line1".to_owned(),
            product_id: "prod1".to_owned(),
            description: "Chairs".to_owned(),
            sku: "SKU-1".to_owned(),
            quantity_milli: 10_000,
            fulfilled_milli: 4_000,
            outstanding_milli: 6_000,
            unconfirmed_milli: 1_000,
        }],
        can_record: true,
    };
    assert!(promise_ready(&detail));
    let lines = vec![("line1".to_owned(), "6".to_owned(), "2027-03-01".to_owned())];
    assert!(promise_problems(
        "confirmed",
        4,
        "2027-02-01",
        "SUP-REF-991",
        "Supplier confirmed by email.",
        &lines,
    )
    .is_empty());
    let input = promise_input(
        "confirmed",
        4,
        "2027-02-01",
        "SUP-REF-991",
        "Supplier confirmed by email.",
        &lines,
    );
    let key = "supply-promise-0123456789abcdef0123456789abcdef-1";
    let want_promise = format!("supplier-promise-{key}");
    let reply = serde_json::json!({
        "data": { "id": "ord1", "promiseId": want_promise, "version": 5 }
    })
    .to_string();
    let rec = Rec::new(200, &reply);
    let port = http(rec.clone());
    let receipt = run(port.record_promise("ord1", &input, key)).expect("recorded promise");
    assert_eq!(receipt.id, "ord1");
    assert_eq!(receipt.promise_id, want_promise);
    assert_eq!(receipt.version, 5);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/supplier-promises/ord1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let body = posted_body(&calls[0]);
    assert_eq!(body["expectedVersion"], 4);
    assert_eq!(body["kind"], "confirmed");
    assert_eq!(body["confirmationDate"], "2027-02-01");
    assert_eq!(body["supplierReference"], "SUP-REF-991");
    assert_eq!(body["evidence"], "Supplier confirmed by email.");
    assert_eq!(body["lines"][0]["orderLineId"], "line1");
    assert_eq!(body["lines"][0]["quantity"], "6");
    assert_eq!(body["lines"][0]["promisedDate"], "2027-03-01");
    let confirmation = format!("Supplier promise recorded (version {}).", receipt.version);
    assert_eq!(confirmation, "Supplier promise recorded (version 5).");
}

#[test]
fn rfq_create_validation_mirrors_server_rules() {
    let lines = vec![("prod1".to_owned(), "12.5".to_owned())];
    assert!(create_problems(
        "New chairs quote",
        "wh1",
        "2027-02-30",
        "Demand from facilities team",
        &lines,
    )
    .iter()
    .any(|problem| problem == "Choose a valid needed date."));
    let zero = vec![("prod1".to_owned(), "0".to_owned())];
    assert!(create_problems(
        "New chairs quote",
        "wh1",
        "2027-02-01",
        "Demand from facilities team",
        &zero,
    )
    .iter()
    .any(|problem| problem.contains("positive")));
    let duplicate = vec![
        ("prod1".to_owned(), "1".to_owned()),
        ("prod1".to_owned(), "2".to_owned()),
    ];
    assert!(create_problems(
        "New chairs quote",
        "wh1",
        "2027-02-01",
        "Demand from facilities team",
        &duplicate,
    )
    .iter()
    .any(|problem| problem == "Add each product once."));
    assert!(create_problems(
        "กก",
        "wh1",
        "2027-02-01",
        "Demand from facilities team",
        &lines,
    )
    .iter()
    .any(|problem| problem.contains("Title")));
    assert!(create_problems(
        &"ก".repeat(2000),
        "wh1",
        "2027-02-01",
        "Demand from facilities team",
        &lines,
    )
    .is_empty());
    assert!(decide_problems("approve", 3, &"é".repeat(2000), "").is_empty());
    assert!(decide_problems("approve", 3, &"é".repeat(2001), "").iter().any(|problem| {
        problem == "Reason needs at least 3 characters."
    }));
}

#[test]
fn http_create_and_decide_validation_stays_local() {
    let key = "supply-rfq-0123456789abcdef0123456789abcdef-9";
    let base = RfqCreateInput {
        title: "New chairs quote".to_owned(),
        warehouse_id: "wh1".to_owned(),
        needed_date: "2027-02-01".to_owned(),
        demand_evidence: "Demand from facilities team".to_owned(),
        lines: vec![RfqCreateLine {
            product_id: "prod1".to_owned(),
            quantity: "0".to_owned(),
        }],
    };
    let rec = Rec::new(201, r#"{"data":{"id":"rfq-new-1","version":1}}"#);
    let port = http(rec.clone());
    assert_eq!(
        run(port.create_rfq(&base, key)).expect_err("zero quantity must fail locally"),
        SupplyError::Invalid(
            "Quantity must be a positive number with up to 3 decimal places.".to_owned()
        )
    );
    let mut duplicate = base.clone();
    duplicate.lines = vec![
        RfqCreateLine {
            product_id: "prod1".to_owned(),
            quantity: "1".to_owned(),
        },
        RfqCreateLine {
            product_id: "prod1".to_owned(),
            quantity: "2".to_owned(),
        },
    ];
    assert_eq!(
        run(port.create_rfq(&duplicate, key)).expect_err("duplicate product must fail locally"),
        SupplyError::Invalid("Add each product once.".to_owned())
    );
    let mut bad_date = base.clone();
    bad_date.needed_date = "2027-02-30".to_owned();
    bad_date.lines[0].quantity = "1".to_owned();
    assert_eq!(
        run(port.create_rfq(&bad_date, key)).expect_err("invalid date must fail locally"),
        SupplyError::Invalid("Choose a valid needed date.".to_owned())
    );
    let long_reason = decide_input("approve", 3, &"é".repeat(2001), "");
    assert_eq!(
        run(port.decide_bill("bill1", &long_reason, key)).expect_err("long reason must fail locally"),
        SupplyError::Invalid("Reason needs at least 3 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn stock_row_uses_server_available_quantity() {
    let item = Availability {
        warehouse_id: "wh1".to_owned(),
        product_id: "prod1".to_owned(),
        sku: "SKU-1".to_owned(),
        name: "Chairs".to_owned(),
        unit: "pcs".to_owned(),
        tracking_mode: "none".to_owned(),
        warehouse_name: "Main".to_owned(),
        quantity_milli: 10_000,
        reserved_milli: 1_000,
        quarantined_milli: 0,
        in_transit_milli: 2_000,
        value_minor: 60_000,
        version: 3,
        available_milli: 1_234,
    };
    let row = stock_row(&item);
    assert_eq!(row.tag, "1.234 pcs");
    assert_eq!(row.title, "Chairs");
}

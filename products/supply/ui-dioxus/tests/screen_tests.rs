use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dioxus::prelude::*;
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_supply_product_ui::port::{
    Availability, Bill, BillAccount, BillCaptureInput, BillCaptureLine, BillDecisionInput,
    BillDetail, BillPage, CaptureReceiptRef, CountProductOption,
    CountStockOption, CountWarehouseOption, Fut, HttpSupplyPort, LandedCost, LandedCostDetail,
    LandedCostEvent, LandedCostLine, LandedCostLot, PostingSetupInput, PromiseDetail, QualityCancelInput,
    PromiseLine,
    Movement, Product, ProductPage, PromiseOrder, PromiseRecordInput, PurchaseOrderDetail,
    PurchaseOrderDetailLine, QualityDecision,
    ReorderPage, ReorderPolicy, Warehouse, WarehousePage, WarehouseSaveInput,
    QualityDetail, QualityHoldRow, Rfq, RfqActInput,
    RfqCreateInput, RfqCreateLine,
    RfqCurrentOffer, RfqDetail, RfqDetailLine, RfqOfferInput, RfqOfferLineInput, RfqPage,
    RfqSupplierOption, RfqTransitionInput, StockCount, StockCountDecision, StockCountDetail,
    StockCountHistoryEntry, StockCountLine, StockCountLotLine,
    StockCountOptions,
    StockCountPageQuery,
    StockCountSaveInput, StockRegister, StockRegisterCount, StockRegisterLot, StockRegisterTotals,
    Supplier, SupplierSaveInput, SupplyError, SupplyPort, Transit, TransitActInput, TransitCancelInput,
    TransitDetail, TransitDispatchInput, TransitEvent, TransitLine, TransitLossDecisionInput,
    TransitLossInput, TransitLot, TransitLotAllocationInput, TransitPage, TransitReceiveInput,
    TransitReceiveLineInput, Transfer, TransferLotOption, TransferOptions, TransferSaveAllocation,
    TransferSaveInput, TransferSaveLine, TransferStockOption, TransferTransitionInput,
};
use erpx_supply_product_ui::screens::{
    BillCaptureLineDraft, BillRecord, BillRecordSection, CountSaveLineDraft, InventoryLotRecord,
    LandedCostRecord, LandedCostRecordSection, MovementRecord, MovementRecordSection,
    ProductList, ProductRecord,
    ProductRecordSection, PurchaseOrderRecord, QualityHoldRecord, ReorderPolicyRecord,
    ReorderPolicyRecordSection, RfqRecord, RfqRecordSection, StockCountRecord,
    StockCountRecordSection, StockPositionRecord, StockPositionRecordSection,
    TransitRecord, TransferRecord, WarehouseRecord, WarehouseRecordSection,
    bill_rows, capture_input,
    capture_problems,
    capture_replay_held, count_input, count_problems, count_ready, count_save_input,
    count_save_problems, count_save_ready, create_input, create_problems, current_offer_options,
    decide_action_for, decide_actions, decide_blocked_note, decide_input, decide_problems,
    decide_ready, decide_replay_held, decide_variance_visible, error_line, landed_ready,
    landed_rows, money,
    next_count_status, posting_ready, product_by_id, product_rows, promise_input, promise_problems,
    promise_ready, promise_replay_held,
    retryable, rfq_actions, rfq_act_replay_held, rfq_offer_input, rfq_offer_line_label,
    rfq_offer_problems, rfq_offer_ready, rfq_rows, rfq_transition_input, rfq_transition_problems,
    filter_suppliers, scope_key, stock_row, supplier_by_id, supplier_options, supplier_rows,
    warehouse_replay_held,
    tax_bps_of, transfer_actions, transfer_input,
    transfer_lot_options,
    transfer_problems, transfer_product_options, transfer_ready, transfer_rows, transfer_save_input,
    transfer_save_problems, transfer_source_options, transfer_warehouse_options,
    transit_cancel_input, transit_cancel_problems, transit_decide_input, transit_decide_problems,
    transit_dispatch_input, transit_dispatch_problems, transit_dispatch_ready, transit_lot_available,
    transit_loss_input, transit_loss_problems, transit_lots_for, transit_pending_losses,
    transit_receive_input, transit_receive_problems, transit_receive_ready,
    transit_receivable_lines, transit_rows, TransferSaveAllocationDraft, TransferSaveLineDraft,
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

#[derive(Clone)]
struct SeqRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    replies: Arc<Mutex<std::collections::VecDeque<(u16, String)>>>,
}

impl SeqRec {
    fn new(replies: Vec<(u16, String)>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }

    fn next(&self) -> Result<TransportResponse, String> {
        let reply = self
            .replies
            .lock()
            .expect("replies lock")
            .pop_front()
            .ok_or_else(|| "no queued reply".to_owned())?;
        Ok(TransportResponse {
            status: reply.0,
            body: reply.1,
        })
    }
}

impl Transport for SeqRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        self.next()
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
        self.next()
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
        self.next()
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

fn seq_http(transport: SeqRec) -> HttpSupplyPort<SeqRec> {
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

fn rfq_detail_body(id: &str) -> String {
    format!(
        r#"{{"data":{{"rfq":{{"id":"{id}","title":"New chairs quote","status":"collecting","currency":"THB","needed_date":"2027-02-01","version":1}},"lines":[],"offers":[],"offerLines":[],"events":[],"current":[],"sourceBlocked":false,"canPrepare":true,"canApprove":false,"canCancel":true}}}}"#
    )
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn stamp_values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
    headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
        .collect()
}

const STAMP_NAMES: [&str; 9] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
];

const OWNER_NAMES: [&str; 11] = [
    "x-erpx-context-user",
    "x-erpx-context-permissions",
    "x-erpx-context-modules",
    "x-erpx-context-expires-at",
    "x-erpx-context-branch-id",
    "x-erpx-context-department-id",
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-requested-company",
];

fn stamped_ctx() -> Context {
    ctx()
        .with_module("supply")
        .with_destination("supply")
        .with_proof("__Host-erpx-product=abc123")
}

fn forged_headers() -> Vec<(String, String)> {
    vec![
        ("x-erpx-context-company".to_owned(), "null".to_owned()),
        ("x-erpx-context-assignment".to_owned(), "null".to_owned()),
        ("x-erpx-context-revision".to_owned(), "null".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "null".to_owned(),
        ),
        ("x-erpx-workspace-branch".to_owned(), "branch-evil".to_owned()),
        (
            "x-erpx-workspace-department".to_owned(),
            "department-evil".to_owned(),
        ),
        ("x-erpx-context-module".to_owned(), "evil".to_owned()),
        ("x-erpx-context-destination".to_owned(), "evil".to_owned()),
        ("x-erpx-context-proof".to_owned(), "forged".to_owned()),
        ("X-ERPX-CONTEXT-USER".to_owned(), "user-evil".to_owned()),
        (
            "x-erpx-context-permissions".to_owned(),
            "finance.write".to_owned(),
        ),
        ("x-erpx-context-modules".to_owned(), "inventory".to_owned()),
        ("x-erpx-context-expires-at".to_owned(), "9999999999999".to_owned()),
        ("x-erpx-context-branch-id".to_owned(), "branch-evil".to_owned()),
        (
            "x-erpx-context-department-id".to_owned(),
            "department-evil".to_owned(),
        ),
        ("x-erpx-context-branch".to_owned(), "branch-evil".to_owned()),
        (
            "x-erpx-context-department".to_owned(),
            "department-evil".to_owned(),
        ),
        ("x-erpx-context-role".to_owned(), "owner".to_owned()),
        ("x-erpx-context-roles".to_owned(), "owner".to_owned()),
        (
            "x-erpx-requested-company".to_owned(),
            "company-evil".to_owned(),
        ),
    ]
}

fn assert_no_stamps(headers: &[(String, String)]) {
    for name in STAMP_NAMES.iter().chain(OWNER_NAMES.iter()) {
        assert!(stamp_values(headers, name).is_empty(), "{name}");
    }
}

fn assert_signed_in_stamps(headers: &[(String, String)]) {
    for (name, want) in [
        ("x-erpx-context-company", "co1"),
        ("x-erpx-context-assignment", "asg1"),
        ("x-erpx-context-revision", "7"),
        ("x-erpx-context-assignment-version", "3"),
        ("x-erpx-workspace-branch", "bkk"),
        ("x-erpx-context-module", "supply"),
        ("x-erpx-context-destination", "supply"),
        ("x-erpx-context-proof", "__Host-erpx-product=abc123"),
    ] {
        assert_eq!(stamp_values(headers, name), vec![want], "{name}");
    }
    for name in [
        "x-erpx-workspace-department",
        "x-erpx-context-user",
        "x-erpx-context-permissions",
        "x-erpx-context-modules",
        "x-erpx-context-expires-at",
        "x-erpx-context-branch-id",
        "x-erpx-context-department-id",
        "x-erpx-context-branch",
        "x-erpx-context-department",
        "x-erpx-context-role",
        "x-erpx-context-roles",
        "x-erpx-requested-company",
    ] {
        assert!(stamp_values(headers, name).is_empty(), "{name}");
    }
    for (name, value) in headers {
        if STAMP_NAMES
            .iter()
            .any(|seen| seen.eq_ignore_ascii_case(name))
        {
            assert!(!value.is_empty() && value != "null", "{name}");
        }
    }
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
        lot_lines: Vec::new(),
        decisions: Vec::new(),
        history: Vec::new(),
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
fn signed_in_stamps_present_once_on_read_and_write() {
    let read_rec = Rec::new(
        200,
        r#"{"data":{"rfqs":[],"products":[],"warehouses":[],"suppliers":[],"currency":"THB"}}"#,
    );
    let read_port = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        read_rec.clone(),
    )
    .with_context(stamped_ctx());
    run(read_port.list_rfqs()).expect("page");
    let read_calls = read_rec.calls();
    assert_eq!(read_calls.len(), 1);
    assert_signed_in_stamps(&read_calls[0].2);
    let lines = vec![("prod1".to_owned(), "12.5".to_owned())];
    let input = create_input(
        "New chairs quote",
        "wh1",
        "2027-02-01",
        "Demand from facilities team",
        &lines,
    );
    let write_rec = SeqRec::new(vec![
        (
            201,
            r#"{"data":{"id":"rfq-supply-rfq-stamp-key-1","version":1}}"#.to_owned(),
        ),
        (200, rfq_detail_body("rfq-supply-rfq-stamp-key-1")),
    ]);
    let write_port = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        write_rec.clone(),
    )
    .with_context(stamped_ctx());
    run(write_port.create_rfq(&input, "supply-rfq-stamp-key-1")).expect("created rfq");
    let write_calls = write_rec.calls();
    assert_eq!(write_calls.len(), 2);
    assert!(write_calls[0].0.starts_with("POST "));
    assert_eq!(write_calls[1].0, "GET");
    assert_eq!(
        write_calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs/rfq-supply-rfq-stamp-key-1"
    );
    assert_signed_in_stamps(&write_calls[0].2);
    assert_signed_in_stamps(&write_calls[1].2);
}

#[test]
fn forged_and_null_stamps_never_reach_transport_without_context() {
    let rec = Rec::new(
        200,
        r#"{"data":{"rfqs":[],"products":[],"warehouses":[],"suppliers":[],"currency":"THB"}}"#,
    );
    let port = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "acme",
        forged_headers(),
        rec.clone(),
    );
    run(port.list_rfqs()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_no_stamps(&calls[0].2);
}

#[test]
fn forged_stamps_are_replaced_by_signed_in_context() {
    let rec = Rec::new(
        200,
        r#"{"data":{"rfqs":[],"products":[],"warehouses":[],"suppliers":[],"currency":"THB"}}"#,
    );
    let mut headers = forged_headers();
    headers.push(("x-erpx-context-company".to_owned(), "co-evil".to_owned()));
    let port = HttpSupplyPort::new("http://127.0.0.1:4100", "acme", headers, rec.clone())
        .with_context(stamped_ctx());
    run(port.list_rfqs()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_signed_in_stamps(&calls[0].2);
}

#[test]
fn unstamped_port_sends_no_stamps_and_401_maps_to_unauthorized() {
    let rec = Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    );
    let port = HttpSupplyPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
    let err = run(port.list_rfqs()).expect_err("signed out read must fail");
    assert_eq!(err, SupplyError::Unauthorized);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_no_stamps(&calls[0].2);
}

#[test]
fn plain_404_surfaces_stay_errors_not_none() {
    let plain = || http(Rec::new(404, "Not Found"));
    assert_eq!(
        run(plain().list_availability()).expect_err("availability plain 404"),
        SupplyError::NotFound
    );
    assert_eq!(
        run(plain().list_stock_counts(&StockCountPageQuery::default())).expect_err("counts plain 404"),
        SupplyError::NotFound
    );
    assert_eq!(
        run(plain().list_transfers()).expect_err("transfers plain 404"),
        SupplyError::NotFound
    );
    assert_eq!(
        run(plain().list_transits()).expect_err("transit plain 404"),
        SupplyError::NotFound
    );
    assert_eq!(
        run(plain().get_stock_count_detail("cnt9")).expect_err("count detail plain 404"),
        SupplyError::NotFound
    );
    assert_eq!(
        run(plain().get_transfer("tr9")).expect_err("transfer detail plain 404"),
        SupplyError::NotFound
    );
    assert_eq!(
        run(plain().get_transit_detail("transit9")).expect_err("transit detail plain 404"),
        SupplyError::NotFound
    );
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
fn cross_window_authority_propagates_selection_and_denies_role() {
    let window = Context::new(
        "co9",
        "asg9",
        11,
        5,
        Some("cnx".to_owned()),
        Some("ops".to_owned()),
    )
    .expect("selected window");
    assert!(
        Context::new(
            "co9",
            "asg9",
            11,
            0,
            Some("cnx".to_owned()),
            Some("ops".to_owned()),
        )
        .is_none()
    );
    assert!(
        Context::new(
            "co9",
            "asg9",
            11,
            5,
            Some("CNX".to_owned()),
            Some("ops".to_owned()),
        )
        .is_none()
    );
    let allowed_rec = Rec::new(
        200,
        r#"{"data":{"rfqs":[],"products":[],"warehouses":[],"suppliers":[],"currency":"THB"}}"#,
    );
    let allowed = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "acme",
        forged_headers(),
        allowed_rec.clone(),
    )
    .with_context(window.clone());
    run(allowed.list_rfqs()).expect("authorized read");
    let allowed_calls = allowed_rec.calls();
    assert_eq!(allowed_calls.len(), 1);
    assert_eq!(stamp_values(&allowed_calls[0].2, "x-erpx-context-company"), vec!["co9"]);
    assert_eq!(
        stamp_values(&allowed_calls[0].2, "x-erpx-context-assignment"),
        vec!["asg9"]
    );
    assert_eq!(
        stamp_values(&allowed_calls[0].2, "x-erpx-workspace-branch"),
        vec!["cnx"]
    );
    assert_eq!(
        stamp_values(&allowed_calls[0].2, "x-erpx-workspace-department"),
        vec!["ops"]
    );
    for name in OWNER_NAMES {
        assert!(stamp_values(&allowed_calls[0].2, name).is_empty(), "{name}");
    }
    let denied_rec = Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant procurement read access."}}"#,
    );
    let denied = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "acme",
        forged_headers(),
        denied_rec.clone(),
    )
    .with_context(window.clone());
    let err = run(denied.list_rfqs()).expect_err("selected role lacks procurement read");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(error_line(&err).contains("permission"));
    let denied_calls = denied_rec.calls();
    assert_eq!(denied_calls.len(), 1);
    assert_eq!(header(&denied_calls[0].2, "x-erpx-context-company"), Some("co9"));
    assert_eq!(header(&denied_calls[0].2, "x-erpx-workspace-branch"), Some("cnx"));
    for name in OWNER_NAMES {
        assert!(stamp_values(&denied_calls[0].2, name).is_empty(), "{name}");
    }
    let invalid_rec = Rec::new(200, "{}");
    let invalid = HttpSupplyPort::new("http://127.0.0.1:4100", "", Vec::new(), invalid_rec.clone())
        .with_context(window);
    let err = run(invalid.list_rfqs()).expect_err("invalid holding window must fail");
    assert_eq!(
        err,
        SupplyError::Invalid("holding slug is required".to_owned())
    );
    assert!(invalid_rec.calls().is_empty());
}

#[test]
fn http_product_navigation_rows_restore_by_id_and_deny_foreign() {
    let rec = Rec::new(
        200,
        r#"{"data":{"orders":[],"parties":[],"products":[{"id":"prod-1","sku":"AB-1","name":"Widget","unit":"each","tracking_mode":"lot","item_type":"stock","price_minor":990,"tax_bps":700,"status":"active","version":2},{"id":"prod-2","sku":"AB-2","name":"Gadget","unit":"each","tracking_mode":"none","item_type":"stock","price_minor":2500,"tax_bps":700,"status":"active","version":1}],"warehouses":[],"currency":"THB"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_products()).expect("product page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce"
    );
    let rows = product_rows(&page);
    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        vec!["prod-1", "prod-2"]
    );
    assert_eq!(rows[1].title, "Gadget");
    assert_eq!(rows[1].tag, "25.00 THB");
    let restored = product_by_id(&page.items, &rows[1].id).expect("picked product");
    assert_eq!(restored.sku, "AB-2");
    assert_eq!(restored.version, 1);
    assert!(product_by_id(&page.items, "prod-9").is_none());
    assert!(product_by_id(&page.items, "PROD-2").is_none());
    let picked_port: Arc<dyn SupplyPort> = Arc::new(Mock::sample());
    let alias = Arc::clone(&picked_port);
    let record_scope = scope_key("acme", &picked_port, &rows[1].id);
    assert_eq!(record_scope, scope_key("acme", &alias, "prod-2"));
    assert_ne!(
        record_scope,
        scope_key("northstar", &picked_port, &rows[1].id)
    );
    assert_ne!(record_scope, scope_key("acme", &picked_port, &rows[0].id));
}

#[test]
fn http_get_bill_detail_parse_and_url() {
    let rec = Rec::new(
        200,
        r#"{"data":{"bill":{"id":"bill1","reference":"INV-900","status":"review","currency":"THB","subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1","version":3,"order_id":"po1","fulfillment_id":"ful1","fulfillment_version":2,"invoice_date":"2027-01-20","due_date":"2027-02-19","invoice_id":null,"receipt_count":1,"variance_account_id":null},"lines":[],"receipts":[],"events":[],"accounts":[{"id":"acc1","code":"6000","name":"Freight"}],"canReview":true,"canPrepare":false}}"#,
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
        r#"{"data":{"count":{"id":"cnt1","number":"SC-1","status":"draft","version":2,"warehouse_name":"Main","count_date":"2027-01-15","reason":"cycle","net_value_minor":500,"currency":"THB"},"lines":[{"product_id":"prod1","description":"Chairs","unit":"pcs","snapshot_quantity_milli":10000,"counted_quantity_milli":9000,"snapshot_value_minor":600,"counted_value_minor":540,"snapshot_version":4,"current_version":4}],"lotLines":[{"id":"lotline1","count_line_id":"line1","source_lot_id":"lot1","result_lot_id":"lot1","tracking_mode":"lot","lot_code":"LOT-1","serial_number":null,"snapshot_quantity_milli":10000,"counted_quantity_milli":9000,"snapshot_value_minor":600,"counted_value_minor":540,"snapshot_version":4,"current_version":4}],"history":[{"id":"hist1","action":"inventory.count.submit","actor_name":"Bee","created_at":1799971200000}],"decisions":[{"id":"dec1","count_id":"cnt1","command_id":"cmd1","action":"approve","actor_id":"u1","actor_name":"Bee","reviewed_version":2,"reason":"Verified","created_at":1799971200000}]}}"#,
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
    assert_eq!(detail.lot_lines.len(), 1);
    assert_eq!(detail.lot_lines[0].lot_code.as_deref(), Some("LOT-1"));
    assert_eq!(detail.lot_lines[0].counted_quantity_milli, 9000);
    assert_eq!(detail.lines[0].snapshot_version, 4);
    assert_eq!(detail.lines[0].current_version, 4);
    assert_eq!(detail.lot_lines[0].snapshot_version, 4);
    assert_eq!(detail.lot_lines[0].current_version, 4);
    assert_eq!(detail.decisions.len(), 1);
    assert_eq!(detail.decisions[0].action, "approve");
    assert_eq!(detail.decisions[0].reviewed_version, 2);
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.history[0].action, "inventory.count.submit");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/cnt1"
    );
}

#[test]
fn http_get_stock_count_detail_allowed_then_wrong_id_rejected() {
    let allowed = r#"{"data":{"count":{"id":"cnt1","number":"SC-1","status":"draft","version":2,"warehouse_name":"Main","count_date":"2027-01-15","reason":"cycle","net_value_minor":500,"currency":"THB"},"lines":[{"product_id":"prod1","description":"Chairs","unit":"pcs","snapshot_quantity_milli":10000,"counted_quantity_milli":9000,"snapshot_value_minor":600,"counted_value_minor":540,"snapshot_version":4,"current_version":4}],"lotLines":[],"history":[],"decisions":[]}}"#.to_owned();
    let wrong = allowed.replace("\"id\":\"cnt1\"", "\"id\":\"cnt-other\"");
    let rec = SeqRec::new(vec![(200, allowed), (200, wrong)]);
    let port = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    let got = run(port.get_stock_count_detail("cnt1")).expect("allowed count detail");
    assert_eq!(got.expect("some detail").count.id, "cnt1");
    assert_eq!(
        run(port.get_stock_count_detail("cnt1")).expect_err("wrong id must fail"),
        SupplyError::Unavailable("stock count id mismatch".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert_eq!(
            call.1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/cnt1"
        );
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co1"));
    }
}

#[test]
fn http_get_stock_count_detail_malformed_sections_fail_closed() {
    let bad_decision = r#"{"data":{"count":{"id":"cnt1","number":"SC-1","status":"draft","version":2,"warehouse_name":"Main","count_date":"2027-01-15","reason":"cycle","net_value_minor":500,"currency":"THB"},"lines":[],"lotLines":[],"history":[],"decisions":[{"id":"dec1","action":"explode","actor_name":"Bee","reason":"Verified","reviewed_version":2,"created_at":1799971200000}]}}"#.to_owned();
    let bad_lot = r#"{"data":{"count":{"id":"cnt1","number":"SC-1","status":"draft","version":2,"warehouse_name":"Main","count_date":"2027-01-15","reason":"cycle","net_value_minor":500,"currency":"THB"},"lines":[],"lotLines":[{"id":"lotline1","tracking_mode":"serial","serial_number":null,"snapshot_quantity_milli":0,"counted_quantity_milli":1000,"snapshot_value_minor":0,"counted_value_minor":10,"snapshot_version":0,"current_version":0}],"history":[],"decisions":[]}}"#.to_owned();
    let rec = SeqRec::new(vec![(200, bad_decision), (200, bad_lot)]);
    let port = seq_http(rec);
    assert_eq!(
        run(port.get_stock_count_detail("cnt1")).expect_err("bad decision action must fail"),
        SupplyError::Unavailable("malformed stock count decision row".to_owned())
    );
    assert_eq!(
        run(port.get_stock_count_detail("cnt1")).expect_err("serial lot without serial must fail"),
        SupplyError::Unavailable("malformed stock count lot line row".to_owned())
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
    assert_eq!(
        run(mock.get_rfq_detail("rfq1")).expect_err("default must fail"),
        SupplyError::Unavailable(
            "quotation request details are not supported by this port".to_owned()
        )
    );
    assert_eq!(
        run(mock.list_rfq_suppliers()).expect_err("default must fail"),
        SupplyError::Unavailable("quotation suppliers are not supported by this port".to_owned())
    );
    let transition = RfqActInput::Transition(RfqTransitionInput {
        action: "cancel".to_owned(),
        expected_version: 1,
        offer_id: None,
        reason: "No longer needed".to_owned(),
    });
    assert_eq!(
        run(mock.act_rfq("rfq1", &transition, "supply-rfq-testkey1"))
            .expect_err("default must fail"),
        SupplyError::Unavailable(
            "acting on quotation requests is not supported by this port".to_owned()
        )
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
fn http_movement_visible_in_own_tenant_and_scoped_out_cross_tenant() {
    let body = r#"{"data":{"id":"mov1","warehouseId":"wh1","productId":"prod1","sku":"SKU-1","warehouseName":"Main","quantityMilli":-1000,"valueMinor":-6000,"movementDate":"2027-01-10","sourceType":"issue","sourceId":"src1","orderNumber":"SO-1","fulfillmentDate":"2027-01-11","createdAt":1768000000000}}"#;
    let rec = Rec::new(200, body);
    let port = http(rec.clone());
    let got = run(port.get_movement("mov1")).expect("movement");
    let item = got.expect("some movement");
    assert_eq!(item.id, "mov1");
    assert_eq!(item.sku, "SKU-1");
    assert_eq!(item.quantity_milli, -1000);
    assert_eq!(item.source_type, "issue");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inventory/movements/mov1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let wrong_port = http(Rec::new(200, body));
    assert_eq!(
        run(wrong_port.get_movement("mov9")).expect_err("foreign id must fail"),
        SupplyError::Unavailable("movement id mismatch".to_owned())
    );
    let other_rec = Rec::new(
        404,
        r#"{"error":{"code":"INVENTORY_MOVEMENT_NOT_FOUND","message":"Inventory movement not found in this workspace."}}"#,
    );
    let other_ctx =
        Context::new("co2", "asg2", 7, 3, Some("cnx".to_owned()), None).expect("other context");
    let other = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![
            ("host".to_owned(), "northstar.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        other_rec.clone(),
    )
    .with_context(other_ctx);
    assert_eq!(run(other.get_movement("mov1")).expect("scoped read"), None);
    let other_calls = other_rec.calls();
    assert_eq!(other_calls.len(), 1);
    assert_eq!(other_calls[0].0, "GET");
    assert_eq!(
        other_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/inventory/movements/mov1"
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-company"),
        vec!["co2"]
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-assignment"),
        vec!["asg2"]
    );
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
    let rec = SeqRec::new(vec![
        (
            201,
            r#"{"data":{"id":"rfq-supply-rfq-0123456789abcdef0123456789abcdef-1","version":1}}"#
                .to_owned(),
        ),
        (
            200,
            rfq_detail_body("rfq-supply-rfq-0123456789abcdef0123456789abcdef-1"),
        ),
    ]);
    let port = seq_http(rec.clone());
    let receipt = run(port.create_rfq(&input, key)).expect("created rfq");
    assert_eq!(
        receipt.id,
        "rfq-supply-rfq-0123456789abcdef0123456789abcdef-1"
    );
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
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
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs/rfq-supply-rfq-0123456789abcdef0123456789abcdef-1"
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[1].2, "idempotency-key"), None);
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
        "Quotation request created — rfq-supply-rfq-0123456789abcdef0123456789abcdef-1 (version 1). It is selected in the list below."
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
        quantity_matches: true,
        price_variance: true,
            order_id: "po1".to_owned(),
            fulfillment_id: "ful1".to_owned(),
            fulfillment_version: 2,
            invoice_date: "2027-01-20".to_owned(),
            due_date: "2027-02-19".to_owned(),
            invoice_id: None,
            receipt_count: 1,
            variance_account_id: Some("acc1".to_owned()),
        accounts: vec![BillAccount {
            id: "acc1".to_owned(),
            code: "6000".to_owned(),
            name: "Freight".to_owned(),
        }],
    };
    assert!(decide_ready(&detail));
    let values: Vec<&str> = decide_actions(&detail)
        .iter()
        .map(|(value, _)| *value)
        .collect();
    assert!(values.contains(&"approve") && values.contains(&"return"));
    assert!(decide_variance_visible(&detail, "approve"));
    assert!(!decide_variance_visible(&detail, "return"));
    assert_eq!(decide_action_for(&detail, "approve"), "approve");
    assert!(decide_problems("approve", 3, "Verified against goods receipt.", "acc1").is_empty());
    let input = decide_input("approve", 3, "Verified against goods receipt.", "acc1");
    let key = "supply-bill-0123456789abcdef0123456789abcdef-1";
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"bill1","version":4,"receiptCount":null,"status":"approved","matchingMode":null}}"#,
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
        r#"{"data":{"id":"bill1","version":4,"receiptCount":null,"status":"returned","matchingMode":null}}"#,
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
fn bill_decide_actions_states_denials_mismatch_and_variance() {
    let mk = |state: &str, can_review: bool, quantity_matches: bool, price_variance: bool| {
        BillDetail {
            bill: Bill {
                id: "bill1".to_owned(),
                reference: "INV-900".to_owned(),
                supplier: "Acme".to_owned(),
                order_number: "PO-1".to_owned(),
                total_minor: 186_400,
                currency: "THB".to_owned(),
                state: state.to_owned(),
            },
            version: 3,
            can_review,
            can_prepare: false,
            quantity_matches,
            price_variance,
            order_id: "po1".to_owned(),
            fulfillment_id: "ful1".to_owned(),
            fulfillment_version: 2,
            invoice_date: "2027-01-20".to_owned(),
            due_date: "2027-02-19".to_owned(),
            invoice_id: None,
            receipt_count: 1,
            variance_account_id: None,
            accounts: vec![BillAccount {
                id: "acc1".to_owned(),
                code: "6000".to_owned(),
                name: "Freight".to_owned(),
            }],
        }
    };
    let values = |detail: &BillDetail| {
        decide_actions(detail)
            .iter()
            .map(|(value, _)| *value)
            .collect::<Vec<&str>>()
    };
    let eligible_variance = mk("review", true, true, true);
    let eligible = values(&eligible_variance);
    assert!(eligible.contains(&"approve") && eligible.contains(&"return"));
    assert!(decide_variance_visible(&eligible_variance, "approve"));
    assert!(!decide_variance_visible(&eligible_variance, "return"));
    assert_eq!(decide_action_for(&eligible_variance, "approve"), "approve");
    let clean = mk("review", true, true, false);
    assert!(values(&clean).contains(&"approve"));
    assert!(!decide_variance_visible(&clean, "approve"));
    let mismatch = mk("review", true, false, true);
    assert_eq!(values(&mismatch), vec!["return"]);
    assert!(!decide_variance_visible(&mismatch, "approve"));
    assert_eq!(decide_action_for(&mismatch, "approve"), "return");
    let denied = mk("review", false, true, true);
    assert!(!decide_ready(&denied));
    assert!(values(&denied).is_empty());
    assert!(!decide_variance_visible(&denied, "approve"));
    assert!(decide_blocked_note(&denied)
        .is_some_and(|note| note.contains("cannot review")));
    let mut stale = mk("review", true, true, true);
    stale.version = 0;
    assert!(values(&stale).is_empty());
    assert!(!decide_variance_visible(&stale, "approve"));
    for state in ["approved", "invoiced"] {
        let detail = mk(state, true, true, true);
        assert_eq!(values(&detail), vec!["return"], "{state}");
        assert!(!decide_variance_visible(&detail, "approve"), "{state}");
    }
    let returned = mk("returned", true, true, true);
    assert!(values(&returned).is_empty());
    assert!(decide_blocked_note(&returned)
        .is_some_and(|note| note.contains("returned for correction")));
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

fn sample_rfq_detail() -> RfqDetail {
    RfqDetail {
        rfq: Rfq {
            id: "rfq1".to_owned(),
            title: "Office chairs".to_owned(),
            status: "collecting".to_owned(),
            currency: "THB".to_owned(),
            needed_date: "2027-02-01".to_owned(),
        },
        version: 3,
        selected_offer_id: None,
        source_blocked: false,
        can_prepare: true,
        can_approve: false,
        can_cancel: Some(true),
        lines: vec![
            RfqDetailLine {
                id: "line1".to_owned(),
                product_id: "prod1".to_owned(),
                description: "Office chair".to_owned(),
                unit: "pcs".to_owned(),
                quantity_milli: 12_500,
            },
            RfqDetailLine {
                id: "line2".to_owned(),
                product_id: "prod2".to_owned(),
                description: "Standing desk".to_owned(),
                unit: "pcs".to_owned(),
                quantity_milli: 4_000,
            },
        ],
        current: vec![RfqCurrentOffer {
            id: "offer1".to_owned(),
            supplier_name: "Acme Supply".to_owned(),
            reference: "Q-100".to_owned(),
            valid_until: "2027-03-01".to_owned(),
        }],
    }
}

const RFQ_DETAIL_BODY: &str = r#"{"data":{"rfq":{"id":"rfq1","title":"Office chairs","status":"collecting","currency":"THB","needed_date":"2027-02-01","warehouse_id":"wh1","version":3,"selected_offer_id":null},"lines":[{"id":"line1","rfq_id":"rfq1","product_id":"prod1","description":"Office chair","unit":"pcs","quantity_milli":12500,"ordinal":0},{"id":"line2","rfq_id":"rfq1","product_id":"prod2","description":"Standing desk","unit":"pcs","quantity_milli":4000,"ordinal":1}],"offers":[],"offerLines":[],"events":[],"current":[{"id":"offer1","rfq_id":"rfq1","supplier_id":"sup1","supplier_name":"Acme Supply","reference":"Q-100","valid_until":"2027-03-01","rfq_version":2}],"sourceBlocked":false,"canPrepare":true,"canApprove":false,"canCancel":true,"currentRequestVersion":null}}"#;

#[test]
fn http_get_rfq_detail_parse_and_url() {
    let rec = Rec::new(200, RFQ_DETAIL_BODY);
    let port = http(rec.clone());
    let got = run(port.get_rfq_detail("rfq1")).expect("rfq detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.rfq.id, "rfq1");
    assert_eq!(detail.rfq.status, "collecting");
    assert_eq!(detail.version, 3);
    assert_eq!(detail.selected_offer_id, None);
    assert!(!detail.source_blocked);
    assert!(detail.can_prepare);
    assert!(!detail.can_approve);
    assert_eq!(detail.can_cancel, Some(true));
    assert_eq!(detail.lines.len(), 2);
    assert_eq!(detail.lines[0].id, "line1");
    assert_eq!(detail.lines[0].description, "Office chair");
    assert_eq!(detail.lines[0].quantity_milli, 12_500);
    assert_eq!(detail.current.len(), 1);
    assert_eq!(detail.current[0].id, "offer1");
    assert_eq!(detail.current[0].supplier_name, "Acme Supply");
    assert_eq!(detail.current[0].valid_until, "2027-03-01");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs/rfq1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_rfq_detail_not_found_and_denied_stay_distinct() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"RFQ_NOT_FOUND","message":"Quotation request not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_rfq_detail("rfq9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"OTHER_MISSING","message":"Nothing here."}}"#,
    ));
    assert_eq!(
        run(port.get_rfq_detail("rfq9")).expect_err("generic 404 stays an error"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.get_rfq_detail("rfq1")).expect_err("must be unauthorized"),
        SupplyError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    ));
    assert_eq!(
        run(port.get_rfq_detail("rfq1")).expect_err("must be forbidden"),
        SupplyError::Forbidden
    );
}

#[test]
fn http_rfq_detail_malformed_is_unavailable() {
    let bodies = [
        RFQ_DETAIL_BODY.replace(r#""canPrepare":true,"#, ""),
        RFQ_DETAIL_BODY.replace(r#""canApprove":false,"#, ""),
        RFQ_DETAIL_BODY.replace(r#""warehouse_id":"wh1","version":3,"#, r#""warehouse_id":"wh1","#),
        RFQ_DETAIL_BODY.replace(r#""selected_offer_id":null"#, r#""selected_offer_id":42"#),
        RFQ_DETAIL_BODY.replace(r#""quantity_milli":12500"#, r#""quantity_milli":0"#),
        RFQ_DETAIL_BODY.replace(r#""valid_until":"2027-03-01""#, r#""valid_until":"soon""#),
        RFQ_DETAIL_BODY.replace(r#""rfq":{"id":"rfq1""#, r#""rfq":{"id":"rfqX""#),
        RFQ_DETAIL_BODY.replace(r#""canCancel":true"#, r#""canCancel":"yes""#),
        RFQ_DETAIL_BODY.replace(r#""sourceBlocked":false"#, r#""sourceBlocked":"no""#),
    ];
    for body in bodies {
        let port = http(Rec::new(200, &body));
        let err = run(port.get_rfq_detail("rfq1")).expect_err("malformed detail");
        assert!(
            matches!(err, SupplyError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
    }
}

#[test]
fn http_rfq_detail_visible_in_own_tenant_and_scoped_out_cross_tenant() {
    let rec = Rec::new(200, RFQ_DETAIL_BODY);
    let port = http(rec.clone());
    let got = run(port.get_rfq_detail("rfq1")).expect("rfq detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.rfq.id, "rfq1");
    assert_eq!(detail.rfq.title, "Office chairs");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs/rfq1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let other_rec = Rec::new(
        404,
        r#"{"error":{"code":"RFQ_NOT_FOUND","message":"Quotation request not found in this scope."}}"#,
    );
    let other_ctx =
        Context::new("co2", "asg2", 7, 3, Some("cnx".to_owned()), None).expect("other context");
    let other = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![
            ("host".to_owned(), "northstar.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        other_rec.clone(),
    )
    .with_context(other_ctx);
    assert_eq!(run(other.get_rfq_detail("rfq1")).expect("scoped read"), None);
    let other_calls = other_rec.calls();
    assert_eq!(other_calls.len(), 1);
    assert_eq!(other_calls[0].0, "GET");
    assert_eq!(
        other_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/procurement-rfqs/rfq1"
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-company"),
        vec!["co2"]
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-assignment"),
        vec!["asg2"]
    );
}

#[test]
fn http_list_rfq_suppliers_parse_and_url() {
    let rec = Rec::new(
        200,
        r#"{"data":{"rfqs":[],"products":[],"warehouses":[],"suppliers":[{"id":"sup1","name":"Acme Supply"},{"id":"sup2","name":"Beta Trading"}],"currency":"THB"}}"#,
    );
    let port = http(rec.clone());
    let options = run(port.list_rfq_suppliers()).expect("suppliers");
    assert_eq!(options.currency, "THB");
    assert_eq!(options.items.len(), 2);
    assert_eq!(options.items[0].id, "sup1");
    assert_eq!(options.items[0].name, "Acme Supply");
    assert_eq!(options.items[1].id, "sup2");
    assert_eq!(options.items[1].name, "Beta Trading");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs"
    );
}

#[test]
fn http_list_rfq_suppliers_malformed_is_unavailable() {
    let bodies = [
        r#"{"data":{"currency":"THB"}}"#,
        r#"{"data":{"suppliers":[]}}"#,
        r#"{"data":{"suppliers":[{"id":"sup1"}],"currency":"THB"}}"#,
        r#"{"data":{"suppliers":[{"id":"","name":"Acme"}],"currency":"THB"}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.list_rfq_suppliers()).expect_err("malformed suppliers");
        assert!(
            matches!(err, SupplyError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
    }
}

#[test]
fn http_act_rfq_offer_success_shape_receipt_and_confirmation() {
    let detail = sample_rfq_detail();
    assert!(rfq_offer_ready(&detail));
    let tuples = vec![
        ("line1".to_owned(), "12.50".to_owned(), 700_i64),
        ("line2".to_owned(), "300".to_owned(), 0_i64),
    ];
    assert!(rfq_offer_problems(
        &detail,
        "sup1",
        "Quote Q-100",
        "Supplier terms attached",
        "2027-02-10",
        "2027-03-01",
        &tuples,
    )
    .is_empty());
    let input = RfqActInput::Offer(rfq_offer_input(
        3,
        "sup1",
        "Quote Q-100",
        "Supplier terms attached",
        "2027-02-10",
        "2027-03-01",
        &tuples,
    ));
    let key = "supply-rfq-0123456789abcdef0123456789abcdef-7";
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"rfq1","version":4,"status":"collecting"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.act_rfq("rfq1", &input, key)).expect("offer recorded");
    assert_eq!(receipt.id, "rfq1");
    assert_eq!(receipt.version, 4);
    assert_eq!(receipt.status, "collecting");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs/rfq1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["action"], "offer");
    assert_eq!(body["expectedVersion"], 3);
    assert_eq!(body["supplierId"], "sup1");
    assert_eq!(body["reference"], "Quote Q-100");
    assert_eq!(body["evidence"], "Supplier terms attached");
    assert_eq!(body["arrivalDate"], "2027-02-10");
    assert_eq!(body["validUntil"], "2027-03-01");
    assert_eq!(body["attachmentSetIds"], serde_json::json!([]));
    assert_eq!(body["lines"][0]["lineId"], "line1");
    assert_eq!(body["lines"][0]["price"], "12.50");
    assert_eq!(body["lines"][0]["taxBps"], 700);
    assert_eq!(body["lines"][1]["lineId"], "line2");
    assert_eq!(body["lines"][1]["price"], "300");
    assert_eq!(body["lines"][1]["taxBps"], 0);
    let confirmation = format!(
        "Request updated — {} (version {}).",
        receipt.status, receipt.version
    );
    assert_eq!(confirmation, "Request updated — collecting (version 4).");
}

#[test]
fn http_act_rfq_transitions_success_shape_receipt_and_confirmation() {
    let key = "supply-rfq-0123456789abcdef0123456789abcdef-9";
    let cases: Vec<(RfqTransitionInput, &str, Option<&str>)> = vec![
        (
            RfqTransitionInput {
                action: "submit".to_owned(),
                expected_version: 3,
                offer_id: Some("offer1".to_owned()),
                reason: "Ready for award review.".to_owned(),
            },
            "review",
            Some("offer1"),
        ),
        (
            RfqTransitionInput {
                action: "approve".to_owned(),
                expected_version: 3,
                offer_id: None,
                reason: "Verified against competing offers.".to_owned(),
            },
            "approved",
            None,
        ),
        (
            RfqTransitionInput {
                action: "return".to_owned(),
                expected_version: 3,
                offer_id: None,
                reason: "Quote expired, collect again.".to_owned(),
            },
            "collecting",
            None,
        ),
        (
            RfqTransitionInput {
                action: "cancel".to_owned(),
                expected_version: 3,
                offer_id: None,
                reason: "No longer needed this quarter.".to_owned(),
            },
            "cancelled",
            None,
        ),
    ];
    for (transition, want_status, want_offer) in cases {
        let body = format!(
            r#"{{"data":{{"id":"rfq1","version":4,"status":"{want_status}"}}}}"#
        );
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let input = RfqActInput::Transition(transition.clone());
        let receipt = run(port.act_rfq("rfq1", &input, key)).expect("transition recorded");
        assert_eq!(receipt.id, "rfq1");
        assert_eq!(receipt.version, 4);
        assert_eq!(receipt.status, want_status);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs/rfq1"
        );
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
        let sent = posted_body(&calls[0]);
        assert_eq!(sent["action"], transition.action);
        assert_eq!(sent["expectedVersion"], 3);
        assert_eq!(sent["reason"], transition.reason);
        match want_offer {
            Some(offer) => assert_eq!(sent["offerId"], offer),
            None => assert_eq!(sent.get("offerId"), None),
        }
        let confirmation = format!(
            "Request updated — {} (version {}).",
            receipt.status, receipt.version
        );
        assert_eq!(
            confirmation,
            format!("Request updated — {want_status} (version 4).")
        );
    }
}

#[test]
fn http_act_rfq_receipt_mismatch_is_unavailable() {
    let key = "supply-rfq-0123456789abcdef0123456789abcdef-3";
    let input = RfqActInput::Transition(rfq_transition_input(
        "submit",
        3,
        "offer1",
        "Ready for award review.",
    ));
    let bodies = [
        r#"{"data":{"id":"rfq1","version":4,"status":"approved"}}"#,
        r#"{"data":{"id":"rfq1","version":5,"status":"review"}}"#,
        r#"{"data":{"id":"rfqX","version":4,"status":"review"}}"#,
        r#"{"data":{"id":"rfq1","version":4}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.act_rfq("rfq1", &input, key)).expect_err("mismatched receipt");
        assert!(
            matches!(err, SupplyError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
    }
}

#[test]
fn http_act_rfq_denied_conflict_and_transport_stay_errors() {
    let key = "supply-rfq-0123456789abcdef0123456789abcdef-5";
    let input = RfqActInput::Transition(rfq_transition_input(
        "cancel",
        3,
        "",
        "No longer needed this quarter.",
    ));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.act_rfq("rfq1", &input, key)).expect_err("must be unauthorized"),
        SupplyError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    ));
    assert_eq!(
        run(port.act_rfq("rfq1", &input, key)).expect_err("must be forbidden"),
        SupplyError::Forbidden
    );
    let port = http(Rec::new(
        409,
        r#"{"error":{"code":"RFQ_LOCKED","message":"Return the award to collection first."}}"#,
    ));
    assert_eq!(
        run(port.act_rfq("rfq1", &input, key)).expect_err("conflict is definite"),
        SupplyError::Conflict {
            code: Some("RFQ_LOCKED".to_owned()),
            message: "Return the award to collection first.".to_owned(),
        }
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.act_rfq("rfq1", &input, key)).expect_err("transport stays unavailable"),
        SupplyError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_act_rfq_validation_stays_local() {
    let key = "supply-rfq-0123456789abcdef0123456789abcdef-1";
    let offer_line = |line_id: &str, price: &str, tax_bps: i64| RfqOfferLineInput {
        line_id: line_id.to_owned(),
        price: price.to_owned(),
        tax_bps,
    };
    let offer = |mutate: &dyn Fn(&mut RfqOfferInput)| {
        let mut input = RfqOfferInput {
            expected_version: 3,
            supplier_id: "sup1".to_owned(),
            reference: "Quote Q-100".to_owned(),
            evidence: "Supplier terms attached".to_owned(),
            arrival_date: "2027-02-10".to_owned(),
            valid_until: "2027-03-01".to_owned(),
            lines: vec![offer_line("line1", "12.50", 700)],
        };
        mutate(&mut input);
        RfqActInput::Offer(input)
    };
    let transition = |mutate: &dyn Fn(&mut RfqTransitionInput)| {
        let mut input = RfqTransitionInput {
            action: "cancel".to_owned(),
            expected_version: 3,
            offer_id: None,
            reason: "No longer needed this quarter.".to_owned(),
        };
        mutate(&mut input);
        RfqActInput::Transition(input)
    };
    let cases: Vec<(RfqActInput, &str)> = vec![
        (offer(&|input| input.supplier_id.clear()), key),
        (offer(&|input| input.reference = "ab".to_owned()), key),
        (offer(&|input| input.evidence = "ab".to_owned()), key),
        (offer(&|input| input.arrival_date = "2027-13-01".to_owned()), key),
        (offer(&|input| input.valid_until = "01/02/2027".to_owned()), key),
        (offer(&|input| input.lines.clear()), key),
        (
            offer(&|input| {
                input.lines = vec![
                    offer_line("line1", "12.50", 700),
                    offer_line("line1", "9", 0),
                ];
            }),
            key,
        ),
        (offer(&|input| input.lines[0].line_id.clear()), key),
        (offer(&|input| input.lines[0].price = "1.234".to_owned()), key),
        (offer(&|input| input.lines[0].tax_bps = -1), key),
        (offer(&|input| input.lines[0].tax_bps = 10_001), key),
        (offer(&|input| input.expected_version = 0), key),
        (transition(&|input| input.action = "award".to_owned()), key),
        (transition(&|input| input.reason = "ab".to_owned()), key),
        (
            transition(&|input| input.offer_id = Some(String::new())),
            key,
        ),
        (transition(&|input| input.expected_version = 0), key),
        (transition(&|_| {}), "x"),
    ];
    for (input, case_key) in cases {
        let rec = Rec::new(200, r#"{"data":{"id":"rfq1","version":4,"status":"cancelled"}}"#);
        let port = http(rec.clone());
        let err = run(port.act_rfq("rfq1", &input, case_key)).expect_err("must stay local");
        assert!(
            matches!(err, SupplyError::Invalid(_)),
            "expected Invalid, got {err:?} for {input:?}"
        );
        assert!(rec.calls().is_empty(), "no transport call for {input:?}");
    }
    let rec = Rec::new(200, r#"{"data":{"id":"rfq1","version":4,"status":"cancelled"}}"#);
    let port = http(rec.clone());
    let ok = RfqActInput::Transition(rfq_transition_input(
        "cancel",
        3,
        "",
        "No longer needed this quarter.",
    ));
    let err = run(port.act_rfq("", &ok, key)).expect_err("empty id stays local");
    assert!(matches!(err, SupplyError::Invalid(_)));
    assert!(rec.calls().is_empty());
}

#[test]
fn rfq_act_screen_helpers_mirror_server_rules() {
    let detail = sample_rfq_detail();
    let values = |item: &RfqDetail| rfq_actions(item).iter().map(|(value, _)| value.clone()).collect::<Vec<_>>();
    assert_eq!(values(&detail), vec!["submit", "cancel"]);
    let mut no_current = sample_rfq_detail();
    no_current.current.clear();
    assert_eq!(values(&no_current), vec!["cancel"]);
    let mut review = sample_rfq_detail();
    review.rfq.status = "review".to_owned();
    review.can_approve = true;
    assert_eq!(values(&review), vec!["approve", "return", "cancel"]);
    let mut review_denied = sample_rfq_detail();
    review_denied.rfq.status = "review".to_owned();
    assert_eq!(values(&review_denied), vec!["cancel"]);
    let mut approved = sample_rfq_detail();
    approved.rfq.status = "approved".to_owned();
    approved.can_approve = true;
    assert_eq!(values(&approved), vec!["return", "cancel"]);
    let mut ordered = sample_rfq_detail();
    ordered.rfq.status = "ordered".to_owned();
    assert!(values(&ordered).is_empty());
    let mut no_cancel = sample_rfq_detail();
    no_cancel.can_cancel = Some(false);
    assert_eq!(values(&no_cancel), vec!["submit"]);
    assert!(rfq_offer_ready(&detail));
    let mut blocked = sample_rfq_detail();
    blocked.source_blocked = true;
    assert!(!rfq_offer_ready(&blocked));
    let mut no_prepare = sample_rfq_detail();
    no_prepare.can_prepare = false;
    assert!(!rfq_offer_ready(&no_prepare));
    assert_eq!(tax_bps_of("7"), Some(700));
    assert_eq!(tax_bps_of("7.25"), Some(725));
    assert_eq!(tax_bps_of("0"), Some(0));
    assert_eq!(tax_bps_of("100"), Some(10_000));
    assert_eq!(tax_bps_of("100.01"), None);
    assert_eq!(tax_bps_of("1.234"), None);
    assert_eq!(tax_bps_of(""), None);
    assert_eq!(tax_bps_of("abc"), None);
    assert!(rfq_transition_problems(&detail, "submit", "offer1", "Ready for award review.").is_empty());
    assert!(rfq_transition_problems(&detail, "submit", "offer9", "Ready for award review.")
        .iter()
        .any(|problem| problem.contains("current supplier offer")));
    assert!(rfq_transition_problems(&detail, "submit", "", "Ready for award review.")
        .iter()
        .any(|problem| problem.contains("current supplier offer")));
    assert!(rfq_transition_problems(&detail, "approve", "", "Verified against competing offers.")
        .iter()
        .any(|problem| problem.contains("available action")));
    assert!(rfq_transition_problems(&detail, "cancel", "", "ab")
        .iter()
        .any(|problem| problem.contains("Reason needs")));
    let mut stale = sample_rfq_detail();
    stale.version = 0;
    assert!(rfq_transition_problems(&stale, "cancel", "", "No longer needed this quarter.")
        .iter()
        .any(|problem| problem.contains("Refresh the request")));
    let tuples = vec![
        ("line1".to_owned(), "12.50".to_owned(), 700_i64),
        ("line2".to_owned(), "300".to_owned(), 0_i64),
    ];
    assert!(rfq_offer_problems(&detail, "sup1", "Quote Q-100", "Supplier terms attached", "2027-02-10", "2027-03-01", &tuples).is_empty());
    assert!(rfq_offer_problems(&detail, "sup1", "Quote Q-100", "Supplier terms attached", "2027-02-10", "2027-03-01", &tuples[..1])
        .iter()
        .any(|problem| problem.contains("exactly once")));
    let mut dup = tuples.clone();
    dup[1] = dup[0].clone();
    assert!(rfq_offer_problems(&detail, "sup1", "Quote Q-100", "Supplier terms attached", "2027-02-10", "2027-03-01", &dup)
        .iter()
        .any(|problem| problem.contains("exactly once")));
    let mut foreign = tuples.clone();
    foreign[1].0 = "line9".to_owned();
    assert!(rfq_offer_problems(&detail, "sup1", "Quote Q-100", "Supplier terms attached", "2027-02-10", "2027-03-01", &foreign)
        .iter()
        .any(|problem| problem.contains("exactly once")));
    let mut bad_price = tuples.clone();
    bad_price[0].1 = "1.234".to_owned();
    assert!(rfq_offer_problems(&detail, "sup1", "Quote Q-100", "Supplier terms attached", "2027-02-10", "2027-03-01", &bad_price)
        .iter()
        .any(|problem| problem.contains("Offer price")));
    let mut bad_tax = tuples.clone();
    bad_tax[0].2 = 10_001;
    assert!(rfq_offer_problems(&detail, "sup1", "Quote Q-100", "Supplier terms attached", "2027-02-10", "2027-03-01", &bad_tax)
        .iter()
        .any(|problem| problem.contains("Offer tax")));
    assert!(rfq_offer_problems(&detail, "", "Quote Q-100", "Supplier terms attached", "2027-02-10", "2027-03-01", &tuples)
        .iter()
        .any(|problem| problem.contains("Choose a supplier")));
    assert!(rfq_offer_problems(&detail, "sup1", "Quote Q-100", "Supplier terms attached", "2027-02-30", "2027-03-01", &tuples)
        .iter()
        .any(|problem| problem.contains("arrival date")));
    assert_eq!(
        supplier_options(&[
            RfqSupplierOption { id: "sup1".to_owned(), name: "Acme Supply".to_owned() },
            RfqSupplierOption { id: "sup2".to_owned(), name: String::new() },
        ]),
        vec![
            ("sup1".to_owned(), "Acme Supply".to_owned()),
            ("sup2".to_owned(), "sup2".to_owned()),
        ]
    );
    assert_eq!(
        current_offer_options(&detail),
        vec![("offer1".to_owned(), "Acme Supply · Q-100".to_owned())]
    );
    assert_eq!(detail.lines[0].id, "line1");
    assert_eq!(rfq_offer_line_label(&detail.lines[0]), "Office chair · 12.5 pcs");
    let built = rfq_offer_input(3, " sup1 ", " Quote Q-100 ", " Supplier terms attached ", "2027-02-10", "2027-03-01", &tuples);
    assert_eq!(built.supplier_id, "sup1");
    assert_eq!(built.reference, "Quote Q-100");
    assert_eq!(built.lines[0].tax_bps, 700);
    let transition = rfq_transition_input(" submit ", 3, " offer1 ", " Ready for award review. ");
    assert_eq!(transition.action, "submit");
    assert_eq!(transition.offer_id.as_deref(), Some("offer1"));
    assert_eq!(transition.reason, "Ready for award review.");
}

fn transfer_json(status: &str) -> String {
    format!(
        r#"{{"id":"tr1","company_id":"co1","source_warehouse_id":"wh1","target_warehouse_id":"wh2","source_branch_id":"b1","target_branch_id":"b2","number":"TR-1","transfer_date":"2027-01-20","reason":"Rebalance branch stock","status":"{status}","version":2,"total_value_minor":125000,"currency":"THB","source_warehouse_name":"Main","target_warehouse_name":"Branch","delivery_mode":"direct"}}"#
    )
}

fn sample_transfer() -> Transfer {
    Transfer {
        id: "tr1".to_owned(),
        number: "TR-1".to_owned(),
        status: "submitted".to_owned(),
        version: 2,
        transfer_date: "2027-01-20".to_owned(),
        reason: "Rebalance branch stock".to_owned(),
        total_value_minor: 125_000,
        currency: "THB".to_owned(),
        source_warehouse_id: "wh1".to_owned(),
        source_warehouse_name: "Main".to_owned(),
        target_warehouse_id: "wh2".to_owned(),
        target_warehouse_name: "Branch".to_owned(),
        delivery_mode: "direct".to_owned(),
    }
}

#[test]
fn http_list_transfers_post_read_shape_and_parse() {
    let body = format!(r#"{{"rows":[{}]}}"#, transfer_json("submitted"));
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_transfers()).expect("transfer page");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.id, "tr1");
    assert_eq!(item.number, "TR-1");
    assert_eq!(item.status, "submitted");
    assert_eq!(item.version, 2);
    assert_eq!(item.total_value_minor, 125_000);
    assert_eq!(item.source_warehouse_name, "Main");
    assert_eq!(item.target_warehouse_name, "Branch");
    let rows = transfer_rows(&page);
    assert_eq!(rows[0].title, "TR-1");
    assert_eq!(rows[0].sub, "Main · Branch · submitted");
    assert_eq!(rows[0].tag, "1,250.00 THB");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST {}");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inventory/native-transfer-list/read"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
}

#[test]
fn http_get_transfer_parse_bare_row_and_mismatch() {
    let rec = Rec::new(200, &transfer_json("draft"));
    let port = http(rec.clone());
    let got = run(port.get_transfer("tr1")).expect("transfer");
    let item = got.expect("some transfer");
    assert_eq!(item.status, "draft");
    assert_eq!(item.delivery_mode, "direct");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inventory/native-transfer-detail/read"
    );
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["id"], "tr1");
    let other = transfer_json("draft").replace("\"tr1\"", "\"tr9\"");
    let port = http(Rec::new(200, &other));
    let err = run(port.get_transfer("tr1")).expect_err("id mismatch must fail");
    assert!(matches!(err, SupplyError::Unavailable(_)));
}

#[test]
fn http_transfer_not_found_is_code_aware() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"TRANSFER_NOT_FOUND","message":"Warehouse transfer not found."}}"#,
    ));
    assert_eq!(run(port.get_transfer("tr9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.get_transfer("tr9")).expect_err("generic 404 stays an error"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    ));
    assert_eq!(
        run(port.list_transfers()).expect_err("forbidden must surface"),
        SupplyError::Forbidden
    );
}

#[test]
fn http_get_transfer_wrong_tenant_is_not_found() {
    let rec = Rec::new(200, &transfer_json("draft"));
    let port = http(rec.clone());
    let got = run(port.get_transfer("tr1")).expect("transfer");
    assert_eq!(got.expect("some transfer").id, "tr1");
    let calls = rec.calls();
    assert_eq!(
        stamp_values(&calls[0].2, "x-erpx-context-company"),
        vec!["co1"]
    );
    let other_rec = Rec::new(
        404,
        r#"{"error":{"code":"TRANSFER_NOT_FOUND","message":"Warehouse transfer not found in this scope."}}"#,
    );
    let other_ctx =
        Context::new("co2", "asg2", 7, 3, Some("cnx".to_owned()), None).expect("other context");
    let other = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![
            ("host".to_owned(), "northstar.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        other_rec.clone(),
    )
    .with_context(other_ctx);
    assert_eq!(run(other.get_transfer("tr1")).expect("scoped read"), None);
    let other_calls = other_rec.calls();
    assert_eq!(other_calls.len(), 1);
    assert_eq!(
        other_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/inventory/native-transfer-detail/read"
    );
    assert_eq!(posted_body(&other_calls[0])["id"], "tr1");
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-company"),
        vec!["co2"]
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-assignment"),
        vec!["asg2"]
    );
}

#[test]
fn http_transfer_malformed_rows_fail_closed() {
    let bad_status = format!(r#"{{"rows":[{}]}}"#, transfer_json("archived"));
    let port = http(Rec::new(200, &bad_status));
    assert!(matches!(
        run(port.list_transfers()).expect_err("bad status must fail"),
        SupplyError::Unavailable(_)
    ));
    let negative = transfer_json("draft").replace("125000", "-5");
    let port = http(Rec::new(200, &format!(r#"{{"rows":[{negative}]}}"#)));
    assert!(matches!(
        run(port.list_transfers()).expect_err("negative total must fail"),
        SupplyError::Unavailable(_)
    ));
    let dup = format!(
        r#"{{"rows":[{0},{0}]}}"#,
        transfer_json("draft")
    );
    let port = http(Rec::new(200, &dup));
    assert!(matches!(
        run(port.list_transfers()).expect_err("duplicate ids must fail"),
        SupplyError::Unavailable(_)
    ));
    let port = http(Rec::new(200, r#"{"data":[]}"#));
    assert!(matches!(
        run(port.list_transfers()).expect_err("missing rows must fail"),
        SupplyError::Unavailable(_)
    ));
    let port = http(Rec::new(200, &transfer_json("draft")));
    assert!(matches!(
        run(port.get_transfer("bad id")).expect_err("bad id must fail"),
        SupplyError::Invalid(_)
    ));
}

#[test]
fn http_transition_transfer_submit_and_post() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"tr1","status":"submitted","version":3}}"#,
    );
    let port = http(rec.clone());
    let input = TransferTransitionInput {
        action: "submit".to_owned(),
        expected_version: 2,
        reason: None,
    };
    let receipt = run(port.transition_transfer("tr1", &input, "supply-transfer-test-1"))
        .expect("receipt");
    assert_eq!(receipt.id, "tr1");
    assert_eq!(receipt.status, "submitted");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transfers/tr1/submit"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("supply-transfer-test-1")
    );
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["expectedVersion"], 2);
    assert!(sent.get("reason").is_none());

    let rec = Rec::new(
        200,
        r#"{"data":{"id":"tr1","status":"posted","version":3}}"#,
    );
    let port = http(rec.clone());
    let input = TransferTransitionInput {
        action: "post".to_owned(),
        expected_version: 2,
        reason: Some("Received at Branch.".to_owned()),
    };
    let receipt = run(port.transition_transfer("tr1", &input, "supply-transfer-test-2"))
        .expect("post receipt");
    assert_eq!(receipt.status, "posted");
    let calls = rec.calls();
    assert!(calls[0].1.ends_with("/stock-transfers/tr1/post"));
    assert_eq!(posted_body(&calls[0])["reason"], "Received at Branch.");
}

#[test]
fn http_transition_transfer_rejects_bad_input_and_receipt() {
    let port = http(Rec::new(200, r#"{"data":{"id":"tr1","status":"posted","version":3}}"#));
    let no_reason = TransferTransitionInput {
        action: "post".to_owned(),
        expected_version: 2,
        reason: None,
    };
    assert!(matches!(
        run(port.transition_transfer("tr1", &no_reason, "supply-transfer-test-3"))
            .expect_err("post needs a reason"),
        SupplyError::Invalid(_)
    ));
    let bad_action = TransferTransitionInput {
        action: "approve".to_owned(),
        expected_version: 2,
        reason: Some("Looks fine to post.".to_owned()),
    };
    assert!(matches!(
        run(port.transition_transfer("tr1", &bad_action, "supply-transfer-test-4"))
            .expect_err("approve is not a transfer action"),
        SupplyError::Invalid(_)
    ));
    let stale = TransferTransitionInput {
        action: "post".to_owned(),
        expected_version: 0,
        reason: Some("Received at Branch.".to_owned()),
    };
    assert!(matches!(
        run(port.transition_transfer("tr1", &stale, "supply-transfer-test-5"))
            .expect_err("version must be positive"),
        SupplyError::Invalid(_)
    ));
    let wrong_status = TransferTransitionInput {
        action: "submit".to_owned(),
        expected_version: 2,
        reason: None,
    };
    assert!(matches!(
        run(port.transition_transfer("tr1", &wrong_status, "supply-transfer-test-6"))
            .expect_err("receipt status must match the action"),
        SupplyError::Unavailable(_)
    ));
}

#[test]
fn transfer_actions_are_status_gated() {
    let values = |status: &str| {
        transfer_actions(status)
            .iter()
            .map(|(value, _)| value.clone())
            .collect::<Vec<String>>()
    };
    assert_eq!(values("draft"), vec!["submit", "cancel"]);
    assert_eq!(values("rejected"), vec!["submit", "cancel"]);
    assert_eq!(values("submitted"), vec!["post", "reject", "cancel"]);
    assert!(values("posted").is_empty());
    assert!(values("cancelled").is_empty());
    assert!(values("archived").is_empty());
    let mut finished = sample_transfer();
    finished.status = "posted".to_owned();
    assert!(!transfer_ready(&finished));
    assert!(transfer_ready(&sample_transfer()));
}

#[test]
fn transfer_problems_and_input_follow_server_reason_rules() {
    assert!(transfer_problems("submit", "draft", 1, "").is_empty());
    assert!(transfer_problems("submit", "draft", 1, "Ready now.").is_empty());
    assert!(!transfer_problems("post", "submitted", 2, "").is_empty());
    assert!(!transfer_problems("post", "submitted", 2, "ok").is_empty());
    assert!(transfer_problems("post", "submitted", 2, "Received at Branch.").is_empty());
    assert!(!transfer_problems("post", "draft", 2, "Received at Branch.").is_empty());
    assert!(!transfer_problems("submit", "draft", 0, "").is_empty());
    let submit = transfer_input(" submit ", 2, "  ");
    assert_eq!(submit.action, "submit");
    assert_eq!(submit.reason, None);
    let post = transfer_input("post", 2, " Received at Branch. ");
    assert_eq!(post.reason.as_deref(), Some("Received at Branch."));
}

fn sample_transfer_options() -> TransferOptions {
    TransferOptions {
        warehouses: vec![
            CountWarehouseOption {
                id: "wh1".to_owned(),
                name: "Main".to_owned(),
                branch_id: Some("b1".to_owned()),
            },
            CountWarehouseOption {
                id: "wh2".to_owned(),
                name: "Branch".to_owned(),
                branch_id: Some("b2".to_owned()),
            },
        ],
        sources: vec![CountWarehouseOption {
            id: "wh1".to_owned(),
            name: "Main".to_owned(),
            branch_id: Some("b1".to_owned()),
        }],
        stock: vec![
            TransferStockOption {
                warehouse_id: "wh1".to_owned(),
                product_id: "prod1".to_owned(),
                sku: "SKU-1".to_owned(),
                name: "Chairs".to_owned(),
                unit: "pcs".to_owned(),
                tracking_mode: "none".to_owned(),
                quantity_milli: 10_000,
                available_milli: 9_000,
                value_minor: 60_000,
                version: 3,
            },
            TransferStockOption {
                warehouse_id: "wh1".to_owned(),
                product_id: "prod2".to_owned(),
                sku: "SKU-2".to_owned(),
                name: "Labels".to_owned(),
                unit: "roll".to_owned(),
                tracking_mode: "lot".to_owned(),
                quantity_milli: 5_000,
                available_milli: 5_000,
                value_minor: 25_000,
                version: 2,
            },
            TransferStockOption {
                warehouse_id: "wh1".to_owned(),
                product_id: "prod3".to_owned(),
                sku: "SKU-3".to_owned(),
                name: "Tablets".to_owned(),
                unit: "pcs".to_owned(),
                tracking_mode: "serial".to_owned(),
                quantity_milli: 3_000,
                available_milli: 3_000,
                value_minor: 90_000,
                version: 4,
            },
            TransferStockOption {
                warehouse_id: "wh2".to_owned(),
                product_id: "prod1".to_owned(),
                sku: "SKU-1".to_owned(),
                name: "Chairs".to_owned(),
                unit: "pcs".to_owned(),
                tracking_mode: "none".to_owned(),
                quantity_milli: 7_000,
                available_milli: 7_000,
                value_minor: 42_000,
                version: 5,
            },
        ],
        lots: vec![
            TransferLotOption {
                id: "lot1".to_owned(),
                product_id: "prod2".to_owned(),
                warehouse_id: "wh1".to_owned(),
                tracking_mode: "lot".to_owned(),
                lot_code: Some("LOT-A".to_owned()),
                serial_number: None,
                expiry_date: Some("2028-01-31".to_owned()),
                quantity_milli: 4_000,
                value_minor: 20_000,
                quality_held: false,
            },
            TransferLotOption {
                id: "lot2".to_owned(),
                product_id: "prod2".to_owned(),
                warehouse_id: "wh1".to_owned(),
                tracking_mode: "lot".to_owned(),
                lot_code: Some("LOT-B".to_owned()),
                serial_number: None,
                expiry_date: None,
                quantity_milli: 2_000,
                value_minor: 10_000,
                quality_held: true,
            },
            TransferLotOption {
                id: "lot3".to_owned(),
                product_id: "prod2".to_owned(),
                warehouse_id: "wh2".to_owned(),
                tracking_mode: "lot".to_owned(),
                lot_code: Some("LOT-C".to_owned()),
                serial_number: None,
                expiry_date: None,
                quantity_milli: 1_000,
                value_minor: 5_000,
                quality_held: false,
            },
            TransferLotOption {
                id: "ser1".to_owned(),
                product_id: "prod3".to_owned(),
                warehouse_id: "wh1".to_owned(),
                tracking_mode: "serial".to_owned(),
                lot_code: None,
                serial_number: Some("SN-1".to_owned()),
                expiry_date: None,
                quantity_milli: 1_000,
                value_minor: 30_000,
                quality_held: false,
            },
        ],
    }
}

fn transfer_options_json() -> String {
    r#"{"data":{"warehouses":[{"id":"wh1","name":"Main","branch_id":"b1"},{"id":"wh2","name":"Branch","branch_id":"b2"}],"sources":[{"id":"wh1","name":"Main","branch_id":"b1"}],"stock":[{"warehouse_id":"wh1","product_id":"prod1","sku":"SKU-1","name":"Chairs","unit":"pcs","tracking_mode":"none","quantity_milli":10000,"available_milli":9000,"value_minor":60000,"version":3},{"warehouse_id":"wh1","product_id":"prod2","sku":"SKU-2","name":"Labels","unit":"roll","tracking_mode":"lot","quantity_milli":5000,"available_milli":5000,"value_minor":25000,"version":2}],"lots":[{"id":"lot1","company_id":"co1","product_id":"prod2","warehouse_id":"wh1","tracking_mode":"lot","lot_code":"LOT-A","serial_number":null,"expiry_date":"2028-01-31","quantity_milli":4000,"value_minor":20000,"quality_held":0},{"id":"lot2","company_id":"co1","product_id":"prod2","warehouse_id":"wh1","tracking_mode":"lot","lot_code":"LOT-B","serial_number":null,"expiry_date":null,"quantity_milli":2000,"value_minor":10000,"quality_held":1}]}}"#
        .to_owned()
}

fn none_transfer_line() -> TransferSaveLine {
    TransferSaveLine {
        product_id: "prod1".to_owned(),
        quantity: "2".to_owned(),
        allocations: Vec::new(),
    }
}

fn lot_transfer_line() -> TransferSaveLine {
    TransferSaveLine {
        product_id: "prod2".to_owned(),
        quantity: "2".to_owned(),
        allocations: vec![TransferSaveAllocation {
            lot_id: "lot1".to_owned(),
            quantity: "2".to_owned(),
        }],
    }
}

fn serial_transfer_line() -> TransferSaveLine {
    TransferSaveLine {
        product_id: "prod3".to_owned(),
        quantity: "1".to_owned(),
        allocations: vec![TransferSaveAllocation {
            lot_id: "ser1".to_owned(),
            quantity: "1".to_owned(),
        }],
    }
}

fn valid_transfer_input() -> TransferSaveInput {
    TransferSaveInput {
        source_warehouse_id: "wh1".to_owned(),
        target_warehouse_id: "wh2".to_owned(),
        transfer_date: "2027-01-20".to_owned(),
        delivery_mode: "direct".to_owned(),
        arrival_due_date: None,
        reason: "Rebalance branch stock".to_owned(),
        lines: vec![none_transfer_line(), lot_transfer_line(), serial_transfer_line()],
    }
}

#[test]
fn http_list_transfer_options_parse_and_shape() {
    let rec = Rec::new(200, &transfer_options_json());
    let port = http(rec.clone());
    let options = run(port.list_transfer_options()).expect("options");
    assert_eq!(options.warehouses.len(), 2);
    assert_eq!(options.warehouses[1].name, "Branch");
    assert_eq!(options.sources.len(), 1);
    assert_eq!(options.sources[0].id, "wh1");
    assert_eq!(options.stock.len(), 2);
    assert_eq!(options.stock[0].tracking_mode, "none");
    assert_eq!(options.stock[0].available_milli, 9_000);
    assert_eq!(options.stock[1].tracking_mode, "lot");
    assert_eq!(options.lots.len(), 2);
    assert_eq!(options.lots[0].lot_code.as_deref(), Some("LOT-A"));
    assert_eq!(options.lots[0].expiry_date.as_deref(), Some("2028-01-31"));
    assert!(!options.lots[0].quality_held);
    assert!(options.lots[1].quality_held);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transfers/options"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_list_transfer_options_forbidden_and_malformed() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    assert_eq!(
        run(port.list_transfer_options()).expect_err("prepare permission must gate options"),
        SupplyError::Forbidden
    );
    let missing_lots = transfer_options_json().replace(",\"lots\":", ",\"gone\":");
    let port = http(Rec::new(200, &missing_lots));
    assert!(matches!(
        run(port.list_transfer_options()).expect_err("missing lots must fail"),
        SupplyError::Unavailable(_)
    ));
    let over_available = transfer_options_json().replace("\"available_milli\":9000", "\"available_milli\":11000");
    let port = http(Rec::new(200, &over_available));
    assert!(matches!(
        run(port.list_transfer_options()).expect_err("available above on-hand must fail"),
        SupplyError::Unavailable(_)
    ));
    let bad_held = transfer_options_json().replace("\"quality_held\":0", "\"quality_held\":2");
    let port = http(Rec::new(200, &bad_held));
    assert!(matches!(
        run(port.list_transfer_options()).expect_err("quality_held outside 0 or 1 must fail"),
        SupplyError::Unavailable(_)
    ));
}

#[test]
fn transfer_options_populated_surface_drives_screen_helpers() {
    let port = http(Rec::new(200, &transfer_options_json()));
    let options = run(port.list_transfer_options()).expect("options");
    assert_eq!(
        transfer_source_options(&options),
        vec![("wh1".to_owned(), "Main".to_owned())]
    );
    assert_eq!(
        transfer_warehouse_options(&options)
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<String>>(),
        vec!["wh1".to_owned(), "wh2".to_owned()]
    );
    assert_eq!(
        transfer_product_options(&options, "wh1", &[]),
        vec![
            ("prod1".to_owned(), "SKU-1 · Chairs".to_owned()),
            ("prod2".to_owned(), "SKU-2 · Labels".to_owned()),
        ]
    );
    let lots = transfer_lot_options(&options, "wh1", "prod2", &[]);
    assert_eq!(lots.len(), 1);
    assert_eq!(lots[0].0, "lot1");
    assert!(lots[0].1.contains("LOT-A"));
    assert!(lots[0].1.contains("4 available"));
    let input = TransferSaveInput {
        source_warehouse_id: "wh1".to_owned(),
        target_warehouse_id: "wh2".to_owned(),
        transfer_date: "2027-01-20".to_owned(),
        delivery_mode: "direct".to_owned(),
        arrival_due_date: None,
        reason: "Rebalance branch stock".to_owned(),
        lines: vec![none_transfer_line(), lot_transfer_line()],
    };
    assert!(transfer_save_problems(&input, &options).is_empty());
}

#[test]
fn transfer_options_empty_surface_is_ready_but_offers_nothing() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"warehouses":[],"sources":[],"stock":[],"lots":[]}}"#,
    ));
    let options = run(port.list_transfer_options()).expect("empty options are ready");
    assert!(options.warehouses.is_empty());
    assert!(options.sources.is_empty());
    assert!(options.stock.is_empty());
    assert!(options.lots.is_empty());
    assert!(transfer_source_options(&options).is_empty());
    assert!(transfer_warehouse_options(&options).is_empty());
    assert!(transfer_product_options(&options, "wh1", &[]).is_empty());
    assert!(transfer_lot_options(&options, "wh1", "prod2", &[]).is_empty());
    let problems = transfer_save_problems(&valid_transfer_input(), &options);
    assert_eq!(problems.len(), 3);
    assert!(problems
        .iter()
        .all(|problem| problem == "Choose a product with stock at the source warehouse."));
}

#[test]
fn transfer_options_denied_surfaces_permission_and_sign_in() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let error = run(port.list_transfer_options()).expect_err("prepare permission must gate");
    assert_eq!(error, SupplyError::Forbidden);
    assert!(error_line(&error).contains("don't have permission"));
    assert!(retryable(&error));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"INVENTORY_SCOPE_REQUIRED","message":"An inventory or finance assignment is required."}}"#,
    ));
    assert_eq!(
        run(port.list_transfer_options()).expect_err("scope must gate options"),
        SupplyError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign-in required."}}"#,
    ));
    let error = run(port.list_transfer_options()).expect_err("signed-out must gate options");
    assert_eq!(error, SupplyError::Unauthorized);
    assert!(error_line(&error).contains("Sign-in required"));
    assert!(retryable(&error));
}

#[test]
fn http_list_transfer_options_duplicate_rows_fail_closed() {
    let dup_warehouse = transfer_options_json().replace(
        "{\"id\":\"wh2\",\"name\":\"Branch\",\"branch_id\":\"b2\"}]",
        "{\"id\":\"wh2\",\"name\":\"Branch\",\"branch_id\":\"b2\"},{\"id\":\"wh2\",\"name\":\"Branch\",\"branch_id\":\"b2\"}]",
    );
    let port = http(Rec::new(200, &dup_warehouse));
    assert!(matches!(
        run(port.list_transfer_options()).expect_err("duplicate warehouse must fail"),
        SupplyError::Unavailable(_)
    ));
    let dup_stock = transfer_options_json().replace(
        "\"version\":2}]",
        "\"version\":2},{\"warehouse_id\":\"wh1\",\"product_id\":\"prod2\",\"sku\":\"SKU-2\",\"name\":\"Labels\",\"unit\":\"roll\",\"tracking_mode\":\"lot\",\"quantity_milli\":5000,\"available_milli\":5000,\"value_minor\":25000,\"version\":2}]",
    );
    let port = http(Rec::new(200, &dup_stock));
    assert!(matches!(
        run(port.list_transfer_options()).expect_err("duplicate stock pair must fail"),
        SupplyError::Unavailable(_)
    ));
    let dup_lot = transfer_options_json().replace(
        "\"quality_held\":1}]}",
        "\"quality_held\":1},{\"id\":\"lot2\",\"company_id\":\"co1\",\"product_id\":\"prod2\",\"warehouse_id\":\"wh1\",\"tracking_mode\":\"lot\",\"lot_code\":\"LOT-B\",\"serial_number\":null,\"expiry_date\":null,\"quantity_milli\":2000,\"value_minor\":10000,\"quality_held\":1}]}",
    );
    let port = http(Rec::new(200, &dup_lot));
    assert!(matches!(
        run(port.list_transfer_options()).expect_err("duplicate lot must fail"),
        SupplyError::Unavailable(_)
    ));
}

#[test]
fn http_create_transfer_success_shape_and_receipt() {
    let rec = Rec::new(
        201,
        r#"{"data":{"id":"transfer-supply-transfer-test-1","status":"draft","version":1}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(
        port.create_transfer(&valid_transfer_input(), "supply-transfer-test-1"),
    )
    .expect("receipt");
    assert_eq!(receipt.id, "transfer-supply-transfer-test-1");
    assert_eq!(receipt.status, "draft");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transfers"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("supply-transfer-test-1")
    );
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["sourceWarehouseId"], "wh1");
    assert_eq!(sent["targetWarehouseId"], "wh2");
    assert_eq!(sent["transferDate"], "2027-01-20");
    assert_eq!(sent["deliveryMode"], "direct");
    assert_eq!(sent["reason"], "Rebalance branch stock");
    assert!(sent.get("arrivalDueDate").is_none());
    assert!(sent.get("expectedVersion").is_none());
    assert_eq!(sent["lines"].as_array().expect("lines").len(), 3);
    assert_eq!(sent["lines"][0]["productId"], "prod1");
    assert_eq!(sent["lines"][0]["quantity"], "2");
    assert_eq!(sent["lines"][0]["allocations"].as_array().expect("allocations").len(), 0);
    assert_eq!(sent["lines"][1]["allocations"][0]["lotId"], "lot1");
    assert_eq!(sent["lines"][1]["allocations"][0]["quantity"], "2");
    assert_eq!(sent["lines"][2]["allocations"][0]["lotId"], "ser1");
}

#[test]
fn http_create_transfer_transit_includes_arrival_due() {
    let rec = Rec::new(
        201,
        r#"{"data":{"id":"transfer-supply-transfer-test-2","status":"draft","version":1}}"#,
    );
    let port = http(rec.clone());
    let mut input = valid_transfer_input();
    input.lines = vec![none_transfer_line()];
    input.delivery_mode = "transit".to_owned();
    input.arrival_due_date = Some("2027-01-25".to_owned());
    let receipt = run(port.create_transfer(&input, "supply-transfer-test-2")).expect("receipt");
    assert_eq!(receipt.version, 1);
    let sent = posted_body(&rec.calls()[0]);
    assert_eq!(sent["deliveryMode"], "transit");
    assert_eq!(sent["arrivalDueDate"], "2027-01-25");
}

#[test]
fn http_create_transfer_validation_stays_local() {
    let rec = Rec::new(
        201,
        r#"{"data":{"id":"transfer-supply-transfer-test-3","status":"draft","version":1}}"#,
    );
    let port = http(rec.clone());
    let mut same_warehouse = valid_transfer_input();
    same_warehouse.target_warehouse_id = "wh1".to_owned();
    assert!(matches!(
        run(port.create_transfer(&same_warehouse, "supply-transfer-test-3"))
            .expect_err("same warehouse must fail locally"),
        SupplyError::Invalid(_)
    ));
    let mut short_reason = valid_transfer_input();
    short_reason.reason = "Four".to_owned();
    assert!(matches!(
        run(port.create_transfer(&short_reason, "supply-transfer-test-3"))
            .expect_err("four character reason must fail locally"),
        SupplyError::Invalid(_)
    ));
    let mut transit_no_due = valid_transfer_input();
    transit_no_due.delivery_mode = "transit".to_owned();
    assert!(matches!(
        run(port.create_transfer(&transit_no_due, "supply-transfer-test-3"))
            .expect_err("transit without arrival date must fail locally"),
        SupplyError::Invalid(_)
    ));
    let mut early_due = transit_no_due.clone();
    early_due.arrival_due_date = Some("2027-01-19".to_owned());
    assert!(matches!(
        run(port.create_transfer(&early_due, "supply-transfer-test-3"))
            .expect_err("arrival before transfer date must fail locally"),
        SupplyError::Invalid(_)
    ));
    let mut duplicate = valid_transfer_input();
    duplicate.lines = vec![none_transfer_line(), none_transfer_line()];
    assert!(matches!(
        run(port.create_transfer(&duplicate, "supply-transfer-test-3"))
            .expect_err("duplicate product must fail locally"),
        SupplyError::Invalid(_)
    ));
    let mut zero_qty = valid_transfer_input();
    zero_qty.lines = vec![TransferSaveLine {
        quantity: "0".to_owned(),
        ..none_transfer_line()
    }];
    assert!(matches!(
        run(port.create_transfer(&zero_qty, "supply-transfer-test-3"))
            .expect_err("zero quantity must fail locally"),
        SupplyError::Invalid(_)
    ));
    let mut shape_qty = valid_transfer_input();
    shape_qty.lines = vec![TransferSaveLine {
        quantity: "1.0001".to_owned(),
        ..none_transfer_line()
    }];
    assert!(matches!(
        run(port.create_transfer(&shape_qty, "supply-transfer-test-3"))
            .expect_err("four decimal places must fail locally"),
        SupplyError::Invalid(_)
    ));
    let mut duplicate_lot = valid_transfer_input();
    duplicate_lot.lines = vec![TransferSaveLine {
        allocations: vec![
            TransferSaveAllocation {
                lot_id: "lot1".to_owned(),
                quantity: "1".to_owned(),
            },
            TransferSaveAllocation {
                lot_id: "lot1".to_owned(),
                quantity: "1".to_owned(),
            },
        ],
        ..lot_transfer_line()
    }];
    assert!(matches!(
        run(port.create_transfer(&duplicate_lot, "supply-transfer-test-3"))
            .expect_err("duplicate lot must fail locally"),
        SupplyError::Invalid(_)
    ));
    assert!(matches!(
        run(port.create_transfer(&valid_transfer_input(), "short"))
            .expect_err("short idempotency key must fail locally"),
        SupplyError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_transfer_receipt_and_server_errors_stay_distinct() {
    let input = valid_transfer_input();
    let port = http(Rec::new(
        201,
        r#"{"data":{"id":"transfer-other","status":"draft","version":1}}"#,
    ));
    assert!(matches!(
        run(port.create_transfer(&input, "supply-transfer-test-4"))
            .expect_err("foreign receipt id must fail"),
        SupplyError::Unavailable(_)
    ));
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"transfer-supply-transfer-test-4","status":"posted","version":1}}"#,
    ));
    assert!(matches!(
        run(port.create_transfer(&input, "supply-transfer-test-4"))
            .expect_err("posted receipt for a create must fail"),
        SupplyError::Unavailable(_)
    ));
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"transfer-supply-transfer-test-4","status":"draft","version":2}}"#,
    ));
    assert!(matches!(
        run(port.create_transfer(&input, "supply-transfer-test-4"))
            .expect_err("version two receipt for a create must fail"),
        SupplyError::Unavailable(_)
    ));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"TRANSFER_PREPARER_REQUIRED","message":"An inventory operator must prepare a warehouse transfer."}}"#,
    ));
    assert_eq!(
        run(port.create_transfer(&input, "supply-transfer-test-4"))
            .expect_err("preparer gate must surface as forbidden"),
        SupplyError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.create_transfer(&input, "supply-transfer-test-4"))
            .expect_err("expired session must surface as unauthorized"),
        SupplyError::Unauthorized
    );
    let port = http(Rec::new(
        400,
        r#"{"error":{"code":"TRANSFER_QUANTITY_INVALID","message":"Use a positive quantity with at most three decimal places."}}"#,
    ));
    assert_eq!(
        run(port.create_transfer(&input, "supply-transfer-test-4"))
            .expect_err("server invalid quantity must surface with its message"),
        SupplyError::Invalid(
            "Use a positive quantity with at most three decimal places.".to_owned()
        )
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.create_transfer(&input, "supply-transfer-test-4"))
            .expect_err("transport failure must surface as unavailable"),
        SupplyError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn transfer_save_problems_mirror_server_rules() {
    let options = sample_transfer_options();
    let has = |input: &TransferSaveInput, needle: &str| {
        transfer_save_problems(input, &options)
            .iter()
            .any(|problem| problem.contains(needle))
    };
    assert!(transfer_save_problems(&valid_transfer_input(), &options).is_empty());

    let mut input = valid_transfer_input();
    input.target_warehouse_id = "wh1".to_owned();
    assert!(has(&input, "different source and receiving"));

    input = valid_transfer_input();
    input.reason = "Four".to_owned();
    assert!(has(&input, "between 5 and 2000"));

    input = valid_transfer_input();
    input.delivery_mode = "transit".to_owned();
    assert!(has(&input, "arrival date on or after"));

    input = valid_transfer_input();
    input.delivery_mode = "transit".to_owned();
    input.arrival_due_date = Some("2027-01-19".to_owned());
    assert!(has(&input, "arrival date on or after"));

    input = valid_transfer_input();
    input.arrival_due_date = Some("2027-13-01".to_owned());
    assert!(has(&input, "valid arrival date"));

    input = valid_transfer_input();
    input.delivery_mode = "carrier".to_owned();
    assert!(has(&input, "Choose a delivery mode"));

    input = valid_transfer_input();
    input.lines = vec![TransferSaveLine {
        quantity: "0".to_owned(),
        ..none_transfer_line()
    }];
    assert!(has(&input, "positive number"));

    input = valid_transfer_input();
    input.lines = vec![TransferSaveLine {
        quantity: "10".to_owned(),
        ..none_transfer_line()
    }];
    assert!(has(&input, "within available source stock"));

    input = valid_transfer_input();
    input.lines = vec![none_transfer_line(), none_transfer_line()];
    assert!(has(&input, "one line per product"));

    input = valid_transfer_input();
    input.source_warehouse_id = "wh9".to_owned();
    assert!(has(&input, "stock at the source warehouse"));

    input = valid_transfer_input();
    input.lines = vec![TransferSaveLine {
        allocations: vec![TransferSaveAllocation {
            lot_id: "lot1".to_owned(),
            quantity: "1".to_owned(),
        }],
        ..none_transfer_line()
    }];
    assert!(has(&input, "not lot or serial tracked"));

    input = valid_transfer_input();
    input.lines = vec![TransferSaveLine {
        allocations: Vec::new(),
        ..lot_transfer_line()
    }];
    assert!(has(&input, "Allocate the full transfer quantity"));

    input = valid_transfer_input();
    input.lines = vec![TransferSaveLine {
        quantity: "3".to_owned(),
        ..lot_transfer_line()
    }];
    assert!(has(&input, "Allocate the full transfer quantity"));

    input = valid_transfer_input();
    input.lines = vec![TransferSaveLine {
        allocations: vec![TransferSaveAllocation {
            lot_id: "lot2".to_owned(),
            quantity: "2".to_owned(),
        }],
        ..lot_transfer_line()
    }];
    assert!(has(&input, "unavailable in this source warehouse"));

    input = valid_transfer_input();
    input.lines = vec![TransferSaveLine {
        allocations: vec![TransferSaveAllocation {
            lot_id: "lot3".to_owned(),
            quantity: "2".to_owned(),
        }],
        ..lot_transfer_line()
    }];
    assert!(has(&input, "unavailable in this source warehouse"));

    input = valid_transfer_input();
    input.lines = vec![TransferSaveLine {
        quantity: "5".to_owned(),
        allocations: vec![TransferSaveAllocation {
            lot_id: "lot1".to_owned(),
            quantity: "5".to_owned(),
        }],
        ..lot_transfer_line()
    }];
    assert!(has(&input, "unavailable in this source warehouse"));

    input = valid_transfer_input();
    input.lines = vec![TransferSaveLine {
        quantity: "2".to_owned(),
        allocations: vec![TransferSaveAllocation {
            lot_id: "ser1".to_owned(),
            quantity: "2".to_owned(),
        }],
        ..serial_transfer_line()
    }];
    assert!(has(&input, "exactly one unit"));

    input = valid_transfer_input();
    input.lines = vec![TransferSaveLine {
        allocations: vec![TransferSaveAllocation {
            lot_id: String::new(),
            quantity: "2".to_owned(),
        }],
        ..lot_transfer_line()
    }];
    assert!(has(&input, "Choose a lot or serial"));
}

#[test]
fn transfer_save_input_trims_and_maps_drafts() {
    let drafts = vec![
        TransferSaveLineDraft {
            product_id: " prod1 ".to_owned(),
            quantity: " 2 ".to_owned(),
            allocations: Vec::new(),
        },
        TransferSaveLineDraft {
            product_id: "prod2".to_owned(),
            quantity: "2".to_owned(),
            allocations: vec![TransferSaveAllocationDraft {
                lot_id: " lot1 ".to_owned(),
                quantity: " 2 ".to_owned(),
            }],
        },
    ];
    let staged = transfer_save_input(
        " wh1 ",
        " wh2 ",
        " 2027-01-20 ",
        " transit ",
        " 2027-01-25 ",
        " Rebalance branch stock ",
        &drafts,
    );
    assert_eq!(staged.source_warehouse_id, "wh1");
    assert_eq!(staged.target_warehouse_id, "wh2");
    assert_eq!(staged.delivery_mode, "transit");
    assert_eq!(staged.arrival_due_date.as_deref(), Some("2027-01-25"));
    assert_eq!(staged.reason, "Rebalance branch stock");
    assert_eq!(staged.lines[0].product_id, "prod1");
    assert_eq!(staged.lines[0].quantity, "2");
    assert_eq!(staged.lines[1].allocations[0].lot_id, "lot1");
    assert_eq!(staged.lines[1].allocations[0].quantity, "2");
    let direct = transfer_save_input(
        "wh1",
        "wh2",
        "2027-01-20",
        "direct",
        "  ",
        "Rebalance branch stock",
        &drafts,
    );
    assert_eq!(direct.arrival_due_date, None);
    let empty = TransferSaveLineDraft::empty();
    assert!(empty.product_id.is_empty() && empty.allocations.is_empty());
    let empty_alloc = TransferSaveAllocationDraft::empty();
    assert!(empty_alloc.lot_id.is_empty() && empty_alloc.quantity.is_empty());
}

#[test]
fn transfer_option_helpers_filter_by_source_stock_and_lots() {
    let options = sample_transfer_options();
    assert_eq!(
        transfer_source_options(&options),
        vec![("wh1".to_owned(), "Main".to_owned())]
    );
    assert_eq!(
        transfer_warehouse_options(&options)
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<String>>(),
        vec!["wh1".to_owned(), "wh2".to_owned()]
    );
    let at_main = transfer_product_options(&options, "wh1", &["prod1".to_owned()]);
    assert_eq!(
        at_main
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<String>>(),
        vec!["prod2".to_owned(), "prod3".to_owned()]
    );
    let at_branch = transfer_product_options(&options, "wh2", &[]);
    assert_eq!(
        at_branch
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<String>>(),
        vec!["prod1".to_owned()]
    );
    assert!(transfer_product_options(&options, "wh9", &[]).is_empty());
    let free_lots = transfer_lot_options(&options, "wh1", "prod2", &[]);
    assert_eq!(
        free_lots
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<String>>(),
        vec!["lot1".to_owned()]
    );
    assert!(free_lots[0].1.contains("LOT-A"));
    assert!(free_lots[0].1.contains("4 available"));
    assert!(free_lots[0].1.contains("expires 2028-01-31"));
    assert!(transfer_lot_options(&options, "wh1", "prod2", &["lot1".to_owned()]).is_empty());
    let serials = transfer_lot_options(&options, "wh1", "prod3", &[]);
    assert_eq!(serials.len(), 1);
    assert!(serials[0].1.contains("SN-1"));
    assert!(serials[0].1.contains("1 available"));
    assert!(!serials[0].1.contains("expires"));
}

#[test]
fn replay_held_helpers_lock_only_on_matching_retryable_errors() {
    let unavailable = SupplyError::Unavailable("connection refused".to_owned());
    let forbidden = SupplyError::Forbidden;
    let unauthorized = SupplyError::Unauthorized;
    let invalid = SupplyError::Invalid("bad".to_owned());
    let not_found = SupplyError::NotFound;
    for error in [&unavailable, &forbidden, &unauthorized] {
        assert!(decide_replay_held(Some("bill1"), "bill1", Some(error)));
        assert!(promise_replay_held(Some("ord1"), "ord1", Some(error)));
        assert!(rfq_act_replay_held(Some("rfq1"), "rfq1", Some(error)));
    }
    for error in [&invalid, &not_found] {
        assert!(!decide_replay_held(Some("bill1"), "bill1", Some(error)));
        assert!(!promise_replay_held(Some("ord1"), "ord1", Some(error)));
        assert!(!rfq_act_replay_held(Some("rfq1"), "rfq1", Some(error)));
    }
    assert!(!decide_replay_held(Some("bill1"), "bill1", None));
    assert!(!decide_replay_held(Some("bill2"), "bill1", Some(&forbidden)));
    assert!(!promise_replay_held(None, "ord1", Some(&unavailable)));
    assert!(!promise_replay_held(Some("ord2"), "ord1", Some(&forbidden)));
    assert!(!rfq_act_replay_held(Some("rfq2"), "rfq1", Some(&unavailable)));
    assert!(!rfq_act_replay_held(None, "rfq1", Some(&unauthorized)));
}

#[test]
fn http_act_rfq_result_unknown_locks_replay_for_offer_and_transition() {
    let key = "supply-rfq-0123456789abcdef0123456789abcdef-8";
    let transition = RfqActInput::Transition(rfq_transition_input(
        "cancel",
        3,
        "",
        "No longer needed this quarter.",
    ));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.act_rfq("rfq1", &transition, key)).expect_err("transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(rfq_act_replay_held(Some("rfq1"), "rfq1", Some(&err)));
    assert!(!rfq_act_replay_held(Some("rfq2"), "rfq1", Some(&err)));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs/rfq1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let tuples = vec![("line1".to_owned(), "12.50".to_owned(), 700_i64)];
    let offer = RfqActInput::Offer(rfq_offer_input(
        3,
        "sup1",
        "Quote Q-100",
        "Supplier terms attached",
        "2027-02-10",
        "2027-03-01",
        &tuples,
    ));
    let port = http(Rec::down("connection refused"));
    let err = run(port.act_rfq("rfq1", &offer, key)).expect_err("offer transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(rfq_act_replay_held(Some("rfq1"), "rfq1", Some(&err)));
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"rfq1","version":9,"status":"cancelled"}}"#,
    ));
    let err = run(port.act_rfq("rfq1", &transition, key)).expect_err("bad receipt version");
    assert!(matches!(err, SupplyError::Unavailable(_)));
    assert!(rfq_act_replay_held(Some("rfq1"), "rfq1", Some(&err)));
}

#[test]
fn http_create_rfq_forbidden_and_server_validation_stay_distinct() {
    let lines = vec![("prod1".to_owned(), "12.5".to_owned())];
    let input = create_input(
        "New chairs quote",
        "wh1",
        "2027-02-01",
        "Demand from facilities team",
        &lines,
    );
    let key = "supply-rfq-0123456789abcdef0123456789abcdef-2";
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant procurement create access."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_rfq(&input, key)).expect_err("must be forbidden");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(error_line(&err).contains("permission"));
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/procurement-rfqs"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"PROCUREMENT_REQUEST_INVALID","message":"Warehouse is not in this scope."}}"#,
    ));
    let err = run(port.create_rfq(&input, key)).expect_err("server validation must stay invalid");
    assert_eq!(
        err,
        SupplyError::Invalid("Warehouse is not in this scope.".to_owned())
    );
    assert!(!retryable(&err));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.create_rfq(&input, key)).expect_err("must be unauthorized");
    assert_eq!(err, SupplyError::Unauthorized);
    assert!(retryable(&err));
}

#[test]
fn http_create_rfq_result_unknown_transport_and_receipt_hold_retry() {
    let lines = vec![("prod1".to_owned(), "12.5".to_owned())];
    let input = create_input(
        "New chairs quote",
        "wh1",
        "2027-02-01",
        "Demand from facilities team",
        &lines,
    );
    let key = "supply-rfq-0123456789abcdef0123456789abcdef-3";
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_rfq(&input, key)).expect_err("transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    assert_eq!(error_line(&err), "connection refused");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let bodies = [
        r#"{"data":{"id":"rfq-new-1","version":0}}"#,
        r#"{"data":{"version":1}}"#,
        r#"{"data":{"id":"rfq-new-1"}}"#,
        r#"{"data":{"id":"","version":1}}"#,
        r#"{"data":{"id":"rfq-new-1","version":1}}"#,
        r#"{"data":{"id":"rfq-supply-rfq-0123456789abcdef0123456789abcdef-3","version":2}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(201, body));
        let err = run(port.create_rfq(&input, key)).expect_err("malformed receipt must fail");
        assert_eq!(
            err,
            SupplyError::Unavailable("malformed quotation request receipt".to_owned()),
            "{body}"
        );
        assert!(retryable(&err), "{body}");
    }
}

#[test]
fn http_decide_bill_validation_stays_local() {
    let key = "supply-bill-0123456789abcdef0123456789abcdef-2";
    let cases = vec![
        decide_input("hold", 3, "Verified against goods receipt.", "acc1"),
        decide_input("approve", 0, "Verified against goods receipt.", "acc1"),
        decide_input("approve", 3, "ab", ""),
        BillDecisionInput {
            action: "approve".to_owned(),
            expected_version: 3,
            reason: "Verified against goods receipt.".to_owned(),
            variance_account_id: Some(String::new()),
        },
        BillDecisionInput {
            action: "approve".to_owned(),
            expected_version: 3,
            reason: "Verified against goods receipt.".to_owned(),
            variance_account_id: Some("x".repeat(201)),
        },
    ];
    for input in cases {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"bill1","version":4,"status":"approved"}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.decide_bill("bill1", &input, key)).expect_err("must stay local");
        assert!(
            matches!(err, SupplyError::Invalid(_)),
            "expected Invalid, got {err:?} for {input:?}"
        );
        assert!(rec.calls().is_empty(), "no transport call for {input:?}");
    }
    let ok = decide_input("approve", 3, "Verified against goods receipt.", "");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"bill1","version":4,"status":"approved"}}"#,
    );
    let port = http(rec.clone());
    assert!(matches!(
        run(port.decide_bill("bill1", &ok, "short")).expect_err("short key must fail locally"),
        SupplyError::Invalid(_)
    ));
    assert_eq!(
        run(port.decide_bill("", &ok, key)).expect_err("empty id must fail locally"),
        SupplyError::Invalid("Refresh the bill before deciding.".to_owned())
    );
    assert_eq!(
        run(port.decide_bill("bad id", &ok, key)).expect_err("bad id must fail locally"),
        SupplyError::Invalid("Refresh the bill before deciding.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_decide_bill_forbidden_and_result_unknown_lock_replay() {
    let key = "supply-bill-0123456789abcdef0123456789abcdef-3";
    let input = decide_input("approve", 3, "Verified against goods receipt.", "acc1");
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    ));
    let err = run(port.decide_bill("bill1", &input, key)).expect_err("must be forbidden");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(decide_replay_held(Some("bill1"), "bill1", Some(&err)));
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"SUPPLIER_BILL_INVALID","message":"Bill version is stale."}}"#,
    ));
    let err = run(port.decide_bill("bill1", &input, key)).expect_err("server invalid");
    assert_eq!(
        err,
        SupplyError::Invalid("Bill version is stale.".to_owned())
    );
    assert!(!retryable(&err));
    assert!(!decide_replay_held(Some("bill1"), "bill1", Some(&err)));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.decide_bill("bill1", &input, key)).expect_err("transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(decide_replay_held(Some("bill1"), "bill1", Some(&err)));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/supplier-bills/bill1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let bodies = [
        r#"{"data":{"id":"bill1","version":4,"status":"returned"}}"#,
        r#"{"data":{"id":"bill1","version":9,"status":"approved"}}"#,
        r#"{"data":{"id":"billX","version":4,"status":"approved"}}"#,
        r#"{"data":{"id":"bill1","version":4,"receiptCount":2,"status":"approved","matchingMode":null}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.decide_bill("bill1", &input, key)).expect_err("bad receipt");
        assert_eq!(
            err,
            SupplyError::Unavailable("malformed supplier bill decision receipt".to_owned()),
            "{body}"
        );
        assert!(decide_replay_held(Some("bill1"), "bill1", Some(&err)), "{body}");
    }
}

#[test]
fn http_transition_stock_count_validation_stays_local() {
    let key = "supply-count-0123456789abcdef0123456789abcdef-2";
    let cases = vec![
        count_input("hold", 2, "Ready to submit now."),
        count_input("submit", 0, ""),
        count_input("approve", 2, ""),
        count_input("approve", 2, "ab"),
        count_input("submit", 2, "ab"),
    ];
    for input in cases {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"cnt1","version":3,"status":"submitted"}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.transition_stock_count("cnt1", &input, key))
            .expect_err("must stay local");
        assert!(
            matches!(err, SupplyError::Invalid(_)),
            "expected Invalid, got {err:?} for {input:?}"
        );
        assert!(rec.calls().is_empty(), "no transport call for {input:?}");
    }
    let ok = count_input("submit", 2, "");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"cnt1","version":3,"status":"submitted"}}"#,
    );
    let port = http(rec.clone());
    assert!(matches!(
        run(port.transition_stock_count("cnt1", &ok, "short"))
            .expect_err("short key must fail locally"),
        SupplyError::Invalid(_)
    ));
    assert_eq!(
        run(port.transition_stock_count("", &ok, key)).expect_err("empty id must fail locally"),
        SupplyError::Invalid("Refresh the stock count before continuing.".to_owned())
    );
    assert_eq!(
        run(port.transition_stock_count("bad id", &ok, key))
            .expect_err("bad id must fail locally"),
        SupplyError::Invalid("Refresh the stock count before continuing.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_transition_stock_count_forbidden_and_result_unknown_lock_replay() {
    let key = "supply-count-0123456789abcdef0123456789abcdef-3";
    let input = count_input("submit", 2, "");
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    ));
    let err = run(port.transition_stock_count("cnt1", &input, key))
        .expect_err("must be forbidden");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(decide_replay_held(Some("cnt1"), "cnt1", Some(&err)));
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"COUNT_INVALID","message":"Count version is stale."}}"#,
    ));
    let err = run(port.transition_stock_count("cnt1", &input, key)).expect_err("server invalid");
    assert_eq!(
        err,
        SupplyError::Invalid("Count version is stale.".to_owned())
    );
    assert!(!decide_replay_held(Some("cnt1"), "cnt1", Some(&err)));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.transition_stock_count("cnt1", &input, key)).expect_err("transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(decide_replay_held(Some("cnt1"), "cnt1", Some(&err)));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/cnt1/submit"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let bodies = [
        r#"{"data":{"id":"cnt1","version":3,"status":"approved"}}"#,
        r#"{"data":{"id":"cnt1","version":9,"status":"submitted"}}"#,
        r#"{"data":{"id":"cnt1","version":3,"status":"submitted","journalId":7}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.transition_stock_count("cnt1", &input, key))
            .expect_err("bad receipt");
        assert_eq!(
            err,
            SupplyError::Unavailable("malformed stock count transition receipt".to_owned()),
            "{body}"
        );
        assert!(decide_replay_held(Some("cnt1"), "cnt1", Some(&err)), "{body}");
    }
}

#[test]
fn http_save_stock_count_create_validation_stays_local() {
    let key = "supply-count-save-0123456789abcdef0123456789abcdef-3";
    let line = sample_count_line();
    let base = count_save_input(
        "wh1",
        "2027-01-15",
        "Cycle count January",
        None,
        std::slice::from_ref(&line),
    );
    let mut bad_warehouse = base.clone();
    bad_warehouse.warehouse_id = "bad id".to_owned();
    let mut bad_date = base.clone();
    bad_date.count_date = "2027-02-30".to_owned();
    let mut short_reason = base.clone();
    short_reason.reason = "Four".to_owned();
    let mut with_version = base.clone();
    with_version.expected_version = Some(1);
    let mut no_lines = base.clone();
    no_lines.lines.clear();
    let mut duplicate = base.clone();
    duplicate.lines = vec![base.lines[0].clone(), base.lines[0].clone()];
    let mut bad_quantity = base.clone();
    bad_quantity.lines[0].counted_quantity = "1.0001".to_owned();
    let mut bad_cost = base.clone();
    bad_cost.lines[0].unit_cost = Some("1.234".to_owned());
    let mut bad_product = base.clone();
    bad_product.lines[0].product_id = "bad id".to_owned();
    let cases: Vec<StockCountSaveInput> = vec![
        bad_warehouse,
        bad_date,
        short_reason,
        with_version,
        no_lines,
        duplicate,
        bad_quantity,
        bad_cost,
        bad_product,
    ];
    let want_id = format!("count-{key}");
    let reply = serde_json::json!({
        "data": { "id": want_id, "version": 1, "status": "draft" }
    })
    .to_string();
    let rec = Rec::new(201, &reply);
    let port = http(rec.clone());
    for input in cases {
        let err = run(port.save_stock_count(None, &input, key)).expect_err("must stay local");
        assert!(
            matches!(err, SupplyError::Invalid(_)),
            "expected Invalid, got {err:?} for {input:?}"
        );
    }
    let err = run(port.save_stock_count(None, &base, "short")).expect_err("short key local");
    assert!(matches!(err, SupplyError::Invalid(_)));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_save_stock_count_revise_validation_stays_local() {
    let key = "supply-count-save-0123456789abcdef0123456789abcdef-4";
    let line = sample_count_line();
    let base = count_save_input(
        "wh1",
        "2027-01-16",
        "Recount after review",
        Some(2),
        std::slice::from_ref(&line),
    );
    let mut no_version = base.clone();
    no_version.expected_version = None;
    let mut zero_version = base.clone();
    zero_version.expected_version = Some(0);
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"cnt1","version":3,"status":"draft"}}"#,
    );
    let port = http(rec.clone());
    for input in [no_version, zero_version] {
        let err =
            run(port.save_stock_count(Some("cnt1"), &input, key)).expect_err("must stay local");
        assert!(
            matches!(err, SupplyError::Invalid(_)),
            "expected Invalid, got {err:?} for {input:?}"
        );
    }
    assert_eq!(
        run(port.save_stock_count(Some("bad id"), &base, key))
            .expect_err("bad id must fail locally"),
        SupplyError::Invalid("Refresh the stock count before continuing.".to_owned())
    );
    let err = run(port.save_stock_count(Some("cnt1"), &base, "short"))
        .expect_err("short key must fail locally");
    assert!(matches!(err, SupplyError::Invalid(_)));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_save_stock_count_forbidden_and_result_unknown_hold_retry_both_modes() {
    let line = sample_count_line();
    let create = count_save_input(
        "wh1",
        "2027-01-15",
        "Cycle count January",
        None,
        std::slice::from_ref(&line),
    );
    let create_key = "supply-count-save-0123456789abcdef0123456789abcdef-5";
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.save_stock_count(None, &create, create_key))
        .expect_err("create must be forbidden");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(create_key));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.save_stock_count(None, &create, create_key))
        .expect_err("create transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"COUNT_INVALID","message":"Count date is outside the open period."}}"#,
    ));
    let err = run(port.save_stock_count(None, &create, create_key))
        .expect_err("create server invalid");
    assert_eq!(
        err,
        SupplyError::Invalid("Count date is outside the open period.".to_owned())
    );
    assert!(!retryable(&err));
    let port = http(Rec::new(
        201,
        r#"{"data":{"id":"count-other","version":1,"status":"draft"}}"#,
    ));
    let err = run(port.save_stock_count(None, &create, create_key))
        .expect_err("create bad receipt");
    assert_eq!(
        err,
        SupplyError::Unavailable("malformed stock count save receipt".to_owned())
    );
    assert!(retryable(&err));
    let revise = count_save_input(
        "wh1",
        "2027-01-16",
        "Recount after review",
        Some(2),
        std::slice::from_ref(&line),
    );
    let revise_key = "supply-count-save-0123456789abcdef0123456789abcdef-6";
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.save_stock_count(Some("cnt1"), &revise, revise_key))
        .expect_err("revise must be forbidden");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/cnt1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(revise_key));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.save_stock_count(Some("cnt1"), &revise, revise_key))
        .expect_err("revise transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"cnt1","version":99,"status":"draft"}}"#,
    ));
    let err = run(port.save_stock_count(Some("cnt1"), &revise, revise_key))
        .expect_err("revise bad receipt");
    assert_eq!(
        err,
        SupplyError::Unavailable("malformed stock count save receipt".to_owned())
    );
    assert!(retryable(&err));
}

#[test]
fn http_record_promise_validation_stays_local() {
    let key = "supply-promise-0123456789abcdef0123456789abcdef-2";
    let tuples = vec![("line1".to_owned(), "6".to_owned(), "2027-03-01".to_owned())];
    let base = promise_input(
        "confirmed",
        4,
        "2027-02-01",
        "SUP-REF-991",
        "Supplier confirmed by email.",
        &tuples,
    );
    let mut bad_kind = base.clone();
    bad_kind.kind = "later".to_owned();
    let mut bad_version = base.clone();
    bad_version.expected_version = 0;
    let mut bad_date = base.clone();
    bad_date.confirmation_date = "2027-02-30".to_owned();
    let mut short_reference = base.clone();
    short_reference.supplier_reference = "ab".to_owned();
    let mut short_evidence = base.clone();
    short_evidence.evidence = "tiny".to_owned();
    let mut withdrawn_with_lines = base.clone();
    withdrawn_with_lines.kind = "withdrawn".to_owned();
    let mut no_lines = base.clone();
    no_lines.lines.clear();
    let mut zero_quantity = base.clone();
    zero_quantity.lines[0].quantity = "0".to_owned();
    let mut shape_quantity = base.clone();
    shape_quantity.lines[0].quantity = "1.0001".to_owned();
    let mut early_date = base.clone();
    early_date.lines[0].promised_date = "2027-01-01".to_owned();
    let mut duplicate = base.clone();
    duplicate.lines.push(base.lines[0].clone());
    let mut empty_line = base.clone();
    empty_line.lines[0].order_line_id.clear();
    let cases: Vec<PromiseRecordInput> = vec![
        bad_kind,
        bad_version,
        bad_date,
        short_reference,
        short_evidence,
        withdrawn_with_lines,
        no_lines,
        zero_quantity,
        shape_quantity,
        early_date,
        duplicate,
        empty_line,
    ];
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","promiseId":"supplier-promise-x","version":5}}"#,
    );
    let port = http(rec.clone());
    for input in cases {
        let err = run(port.record_promise("ord1", &input, key)).expect_err("must stay local");
        assert!(
            matches!(err, SupplyError::Invalid(_)),
            "expected Invalid, got {err:?} for {input:?}"
        );
    }
    let err = run(port.record_promise("ord1", &base, "short"))
        .expect_err("short key must fail locally");
    assert!(matches!(err, SupplyError::Invalid(_)));
    assert_eq!(
        run(port.record_promise("", &base, key)).expect_err("empty id must fail locally"),
        SupplyError::Invalid(
            "Refresh the purchase order before recording a promise.".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_record_promise_forbidden_and_result_unknown_lock_replay() {
    let tuples = vec![("line1".to_owned(), "6".to_owned(), "2027-03-01".to_owned())];
    let input = promise_input(
        "confirmed",
        4,
        "2027-02-01",
        "SUP-REF-991",
        "Supplier confirmed by email.",
        &tuples,
    );
    let key = "supply-promise-0123456789abcdef0123456789abcdef-3";
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    ));
    let err = run(port.record_promise("ord1", &input, key)).expect_err("must be forbidden");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(promise_replay_held(Some("ord1"), "ord1", Some(&err)));
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"PROMISE_INVALID","message":"Purchase order version is stale."}}"#,
    ));
    let err = run(port.record_promise("ord1", &input, key)).expect_err("server invalid");
    assert_eq!(
        err,
        SupplyError::Invalid("Purchase order version is stale.".to_owned())
    );
    assert!(!promise_replay_held(Some("ord1"), "ord1", Some(&err)));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.record_promise("ord1", &input, key)).expect_err("transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(promise_replay_held(Some("ord1"), "ord1", Some(&err)));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/supplier-promises/ord1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let want_promise = format!("supplier-promise-{key}");
    let bodies = vec![
        r#"{"data":{"id":"ord1","promiseId":"supplier-promise-other","version":5}}"#.to_owned(),
        r#"{"data":{"id":"ord1","promiseId":"WANT","version":9}}"#.replace("WANT", &want_promise),
        r#"{"data":{"id":"ordX","promiseId":"WANT","version":5}}"#.replace("WANT", &want_promise),
    ];
    for body in bodies {
        let port = http(Rec::new(200, &body));
        let err = run(port.record_promise("ord1", &input, key)).expect_err("bad receipt");
        assert_eq!(
            err,
            SupplyError::Unavailable("malformed supplier promise receipt".to_owned()),
            "{body}"
        );
        assert!(promise_replay_held(Some("ord1"), "ord1", Some(&err)), "{body}");
    }
}

#[test]
fn http_record_promise_withdrawn_success_shape_and_receipt() {
    assert!(promise_problems(
        "withdrawn",
        4,
        "2027-02-02",
        "SUP-REF-992",
        "Supplier withdrew by email.",
        &[],
    )
    .is_empty());
    let input = promise_input(
        "withdrawn",
        4,
        "2027-02-02",
        "SUP-REF-992",
        "Supplier withdrew by email.",
        &[],
    );
    assert!(input.lines.is_empty());
    let key = "supply-promise-0123456789abcdef0123456789abcdef-4";
    let want_promise = format!("supplier-promise-{key}");
    let reply = serde_json::json!({
        "data": { "id": "ord1", "promiseId": want_promise, "version": 5 }
    })
    .to_string();
    let rec = Rec::new(200, &reply);
    let port = http(rec.clone());
    let receipt = run(port.record_promise("ord1", &input, key)).expect("withdrawn promise");
    assert_eq!(receipt.id, "ord1");
    assert_eq!(receipt.promise_id, want_promise);
    assert_eq!(receipt.version, 5);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let body = posted_body(&calls[0]);
    assert_eq!(body["kind"], "withdrawn");
    assert_eq!(body["expectedVersion"], 4);
    assert_eq!(body["lines"].as_array().expect("lines").len(), 0);
}

#[test]
fn http_transition_transfer_validation_stays_local_id_key_and_reason() {
    let key = "supply-transfer-test-7";
    let cases = vec![
        transfer_input("submit", 2, "ab"),
        transfer_input("post", 2, "ab"),
        transfer_input("", 2, ""),
    ];
    for input in cases {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"tr1","status":"submitted","version":3}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.transition_transfer("tr1", &input, key)).expect_err("must stay local");
        assert!(
            matches!(err, SupplyError::Invalid(_)),
            "expected Invalid, got {err:?} for {input:?}"
        );
        assert!(rec.calls().is_empty(), "no transport call for {input:?}");
    }
    let ok = transfer_input("submit", 2, "");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"tr1","status":"submitted","version":3}}"#,
    );
    let port = http(rec.clone());
    assert!(matches!(
        run(port.transition_transfer("tr1", &ok, "short"))
            .expect_err("short key must fail locally"),
        SupplyError::Invalid(_)
    ));
    assert_eq!(
        run(port.transition_transfer("", &ok, key)).expect_err("empty id must fail locally"),
        SupplyError::Invalid("Refresh the warehouse transfer before continuing.".to_owned())
    );
    assert_eq!(
        run(port.transition_transfer("bad id", &ok, key)).expect_err("bad id must fail locally"),
        SupplyError::Invalid("Refresh the warehouse transfer before continuing.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_transition_transfer_forbidden_and_result_unknown_lock_replay() {
    let key = "supply-transfer-test-8";
    let input = transfer_input("submit", 2, "");
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    ));
    let err = run(port.transition_transfer("tr1", &input, key))
        .expect_err("must be forbidden");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(decide_replay_held(Some("tr1"), "tr1", Some(&err)));
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"TRANSFER_INVALID","message":"Transfer version is stale."}}"#,
    ));
    let err = run(port.transition_transfer("tr1", &input, key)).expect_err("server invalid");
    assert_eq!(
        err,
        SupplyError::Invalid("Transfer version is stale.".to_owned())
    );
    assert!(!decide_replay_held(Some("tr1"), "tr1", Some(&err)));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.transition_transfer("tr1", &input, key)).expect_err("transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(decide_replay_held(Some("tr1"), "tr1", Some(&err)));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transfers/tr1/submit"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"tr1","status":"submitted","version":9}}"#,
    ));
    let err = run(port.transition_transfer("tr1", &input, key)).expect_err("bad receipt");
    assert_eq!(
        err,
        SupplyError::Unavailable("malformed warehouse transfer receipt".to_owned())
    );
    assert!(decide_replay_held(Some("tr1"), "tr1", Some(&err)));
}

#[test]
fn http_create_transfer_result_unknown_holds_retry_and_server_invalid_releases() {
    let input = valid_transfer_input();
    let key = "supply-transfer-test-9";
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_transfer(&input, key)).expect_err("transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transfers"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let port = http(Rec::new(
        201,
        r#"{"data":{"id":"transfer-other","status":"draft","version":1}}"#,
    ));
    let err = run(port.create_transfer(&input, key)).expect_err("bad receipt");
    assert!(matches!(err, SupplyError::Unavailable(_)));
    assert!(retryable(&err));
    let port = http(Rec::new(
        400,
        r#"{"error":{"code":"TRANSFER_QUANTITY_INVALID","message":"Use a positive quantity with at most three decimal places."}}"#,
    ));
    let err = run(port.create_transfer(&input, key)).expect_err("server invalid");
    assert_eq!(
        err,
        SupplyError::Invalid(
            "Use a positive quantity with at most three decimal places.".to_owned()
        )
    );
    assert!(!retryable(&err));
}

fn sample_capture_input() -> BillCaptureInput {
    capture_input(
        "INV-900",
        "2027-01-20",
        "2027-02-19",
        "Verified against the goods receipts.",
        &[
            ("ful1".to_owned(), "2".to_owned()),
            ("ful2".to_owned(), "1".to_owned()),
        ],
        &[
            BillCaptureLineDraft {
                fulfillment_line_id: "fline1".to_owned(),
                quantity: "12.5".to_owned(),
                price: "100.00".to_owned(),
                tax_bps: "700".to_owned(),
            },
            BillCaptureLineDraft {
                fulfillment_line_id: "fline2".to_owned(),
                quantity: "3".to_owned(),
                price: "250.5".to_owned(),
                tax_bps: "0".to_owned(),
            },
        ],
    )
}

#[test]
fn http_capture_bill_success_shape_receipt_and_confirmation() {
    let input = sample_capture_input();
    assert!(capture_problems(&input).is_empty());
    let key = "supply-capture-0123456789abcdef0123456789abcdef-1";
    let rec = Rec::new(
        200,
        &format!(
            r#"{{"data":{{"id":"bill-match-{key}","version":1,"receiptCount":2,"status":null,"matchingMode":null}}}}"#
        ),
    );
    let port = http(rec.clone());
    let receipt = run(port.capture_bill(&input, key)).expect("bill capture");
    assert_eq!(receipt.id, format!("bill-match-{key}"));
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.receipt_count, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/supplier-bills/capture"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["receipts"][0]["fulfillmentId"], "ful1");
    assert_eq!(body["receipts"][0]["expectedVersion"], 2);
    assert_eq!(body["receipts"][1]["fulfillmentId"], "ful2");
    assert_eq!(body["receipts"][1]["expectedVersion"], 1);
    assert_eq!(body["reference"], "INV-900");
    assert_eq!(body["invoiceDate"], "2027-01-20");
    assert_eq!(body["dueDate"], "2027-02-19");
    assert_eq!(body["evidence"], "Verified against the goods receipts.");
    assert_eq!(body["lines"][0]["fulfillmentLineId"], "fline1");
    assert_eq!(body["lines"][0]["quantity"], "12.5");
    assert_eq!(body["lines"][0]["price"], "100.00");
    assert_eq!(body["lines"][0]["taxBps"], 700);
    assert_eq!(body["lines"][1]["fulfillmentLineId"], "fline2");
    assert_eq!(body["lines"][1]["taxBps"], 0);
    let confirmation = format!(
        "Supplier bill captured — {} (version {}).",
        receipt.id, receipt.version
    );
    assert_eq!(
        confirmation,
        format!("Supplier bill captured — bill-match-{key} (version 1).")
    );
}

#[test]
fn http_capture_bill_validation_stays_local() {
    let key = "supply-capture-0123456789abcdef0123456789abcdef-2";
    let good_line = BillCaptureLine {
        fulfillment_line_id: "fline1".to_owned(),
        quantity: "12.5".to_owned(),
        price: "100.00".to_owned(),
        tax_bps: 700,
    };
    let good_receipt = CaptureReceiptRef {
        fulfillment_id: "ful1".to_owned(),
        expected_version: 2,
    };
    let base = BillCaptureInput {
        receipts: vec![good_receipt.clone()],
        reference: "INV-900".to_owned(),
        invoice_date: "2027-01-20".to_owned(),
        due_date: "2027-02-19".to_owned(),
        evidence: "Verified against the goods receipts.".to_owned(),
        lines: vec![good_line.clone()],
    };
    let mut cases: Vec<BillCaptureInput> = Vec::new();
    let mut case = base.clone();
    case.receipts.clear();
    cases.push(case);
    let mut case = base.clone();
    case.receipts[0].fulfillment_id = "bad id".to_owned();
    cases.push(case);
    let mut case = base.clone();
    case.receipts[0].expected_version = 0;
    cases.push(case);
    let mut case = base.clone();
    case.receipts.push(good_receipt.clone());
    cases.push(case);
    let mut case = base.clone();
    case.reference = "x".to_owned();
    cases.push(case);
    let mut case = base.clone();
    case.invoice_date = "2027-02-30".to_owned();
    cases.push(case);
    let mut case = base.clone();
    case.evidence = "ab".to_owned();
    cases.push(case);
    let mut case = base.clone();
    case.lines.clear();
    cases.push(case);
    let mut case = base.clone();
    case.lines[0].fulfillment_line_id = String::new();
    cases.push(case);
    let mut case = base.clone();
    case.lines.push(good_line.clone());
    cases.push(case);
    let mut case = base.clone();
    case.lines[0].quantity = "0.000".to_owned();
    cases.push(case);
    let mut case = base.clone();
    case.lines[0].quantity = "1.2345".to_owned();
    cases.push(case);
    let mut case = base.clone();
    case.lines[0].price = "1.234".to_owned();
    cases.push(case);
    let mut case = base.clone();
    case.lines[0].tax_bps = -1;
    cases.push(case);
    let mut case = base.clone();
    case.lines[0].tax_bps = 10_001;
    cases.push(case);
    for input in &cases {
        assert!(
            !capture_problems(input).is_empty(),
            "screen problems must mirror port for {input:?}"
        );
        let rec = Rec::new(200, r#"{"data":{"id":"bill-match-x","version":1,"receiptCount":1}}"#);
        let port = http(rec.clone());
        let err = run(port.capture_bill(input, key)).expect_err("must stay local");
        assert!(
            matches!(err, SupplyError::Invalid(_)),
            "expected Invalid, got {err:?} for {input:?}"
        );
        assert!(rec.calls().is_empty(), "no transport call for {input:?}");
    }
    let rec = Rec::new(200, r#"{"data":{"id":"bill-match-x","version":1,"receiptCount":1}}"#);
    let port = http(rec.clone());
    assert!(matches!(
        run(port.capture_bill(&base, "short")).expect_err("short key must fail locally"),
        SupplyError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_capture_bill_forbidden_and_result_unknown_lock_replay() {
    let key = "supply-capture-0123456789abcdef0123456789abcdef-3";
    let input = sample_capture_input();
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.capture_bill(&input, key)).expect_err("must be forbidden");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(capture_replay_held(true, Some(&err)));
    assert!(!capture_replay_held(false, Some(&err)));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in required."}}"#,
    ));
    let err = run(port.capture_bill(&input, key)).expect_err("must be unauthorized");
    assert_eq!(err, SupplyError::Unauthorized);
    assert!(capture_replay_held(true, Some(&err)));
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"SUPPLIER_BILL_SOURCE_CHANGED","message":"The actual Purchase invoice source changed before commit."}}"#,
    ));
    let err = run(port.capture_bill(&input, key)).expect_err("server conflict");
    assert_eq!(
        err,
        SupplyError::Invalid(
            "The actual Purchase invoice source changed before commit.".to_owned()
        )
    );
    assert!(!retryable(&err));
    assert!(!capture_replay_held(true, Some(&err)));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.capture_bill(&input, key)).expect_err("transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(capture_replay_held(true, Some(&err)));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/supplier-bills/capture"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let bodies = [
        r#"{"data":{"id":"bill-match-other","version":1,"receiptCount":2}}"#.to_owned(),
        format!(r#"{{"data":{{"id":"bill-match-{key}","version":2,"receiptCount":2}}}}"#),
        format!(r#"{{"data":{{"id":"bill-match-{key}","version":1,"receiptCount":1}}}}"#),
        format!(r#"{{"data":{{"id":"bill-match-{key}","version":1}}}}"#),
        format!(r#"{{"data":{{"id":"bill-match-{key}","version":1,"receiptCount":2,"status":"approved","matchingMode":null}}}}"#),
    ];
    for body in bodies {
        let port = http(Rec::new(200, &body));
        let err = run(port.capture_bill(&input, key)).expect_err("bad receipt");
        assert_eq!(
            err,
            SupplyError::Unavailable("malformed supplier bill capture receipt".to_owned()),
            "{body}"
        );
        assert!(capture_replay_held(true, Some(&err)), "{body}");
    }
}

#[test]
fn http_save_warehouse_revise_permission_change_holds_retry_for_selected_warehouse() {
    let key = "supply-warehouse-0123456789abcdef0123456789abcdef-9";
    let input = WarehouseSaveInput {
        code: "WH1".to_owned(),
        name: "Main warehouse west".to_owned(),
        branch_id: "branch-1".to_owned(),
        status: "active".to_owned(),
        expected_version: Some(2),
    };
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.save_warehouse(Some("warehouse-1"), &input, key))
        .expect_err("revise must be forbidden after permission change");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(retryable(&err));
    assert!(warehouse_replay_held(
        Some("warehouse-1"),
        "warehouse-1",
        Some(&err)
    ));
    assert!(!warehouse_replay_held(
        Some("warehouse-2"),
        "warehouse-1",
        Some(&err)
    ));
    assert!(!warehouse_replay_held(None, "warehouse-1", Some(&err)));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/warehouses/warehouse-1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in required."}}"#,
    ));
    let err = run(port.save_warehouse(Some("warehouse-1"), &input, key))
        .expect_err("revise must be unauthorized");
    assert_eq!(err, SupplyError::Unauthorized);
    assert!(warehouse_replay_held(
        Some("warehouse-1"),
        "warehouse-1",
        Some(&err)
    ));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.save_warehouse(Some("warehouse-1"), &input, key))
        .expect_err("revise transport down");
    assert_eq!(
        err,
        SupplyError::Unavailable("connection refused".to_owned())
    );
    assert!(warehouse_replay_held(
        Some("warehouse-1"),
        "warehouse-1",
        Some(&err)
    ));
    assert_eq!(rec.calls().len(), 1);
    let bodies = [
        r#"{"data":{"id":"warehouse-9","version":3}}"#,
        r#"{"data":{"id":"warehouse-1","version":99}}"#,
        r#"{"data":{"id":"warehouse-1"}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.save_warehouse(Some("warehouse-1"), &input, key))
            .expect_err("bad receipt");
        assert_eq!(
            err,
            SupplyError::Unavailable("malformed warehouse receipt".to_owned()),
            "{body}"
        );
        assert!(warehouse_replay_held(
            Some("warehouse-1"),
            "warehouse-1",
            Some(&err)
        ));
    }
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"WAREHOUSE_INVALID","message":"Choose an active branch in this company."}}"#,
    ));
    let err = run(port.save_warehouse(Some("warehouse-1"), &input, key))
        .expect_err("server invalid");
    assert_eq!(
        err,
        SupplyError::Invalid("Choose an active branch in this company.".to_owned())
    );
    assert!(!retryable(&err));
    assert!(!warehouse_replay_held(
        Some("warehouse-1"),
        "warehouse-1",
        Some(&err)
    ));
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let mut stale = input.clone();
    stale.expected_version = None;
    let err = run(port.save_warehouse(Some("warehouse-1"), &stale, key))
        .expect_err("stale selection must fail locally");
    assert_eq!(
        err,
        SupplyError::Invalid("Refresh the warehouse before saving.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

fn transit_json(status: &str, version: i64) -> String {
    format!(
        r#"{{"id":"transit1","transfer_id":"tr1","company_id":"co1","source_warehouse_id":"wh1","target_warehouse_id":"wh2","source_branch_id":"b1","target_branch_id":"b2","status":"{status}","due_date":"2027-01-27","currency":"THB","chart_id":"ch1","inventory_account_id":"inv1","created_by":"user1","approved_by":"user2","dispatched_by":null,"dispatch_date":null,"tracking_reference":null,"version":{version},"created_at":1,"updated_at":2,"dispatch_candidates":1,"receipt_candidates":1,"loss_candidates":0,"receivable_count":1,"number":"TR-1","source_name":"Main","target_name":"Branch","pending_losses":0,"pending_loss_authors":"[]"}}"#
    )
}

fn transit_line_json(tracking: &str) -> String {
    format!(
        r#"{{"id":"line1","transit_id":"transit1","source_line_id":"sline1","product_id":"prod1","quantity_milli":10000,"value_minor":50000,"received_milli":0,"lost_milli":0,"settled_value_minor":0,"sku":"SKU-1","name":"Widget","tracking_mode":"{tracking}","pending_loss_milli":0}}"#
    )
}

fn transit_lot_json() -> String {
    r#"{"id":"tlot1","transit_line_id":"line1","lot_id":"lot1","quantity_milli":10000,"value_minor":50000,"received_milli":0,"lost_milli":0,"settled_value_minor":0,"lot_code":"LOT-1","serial_number":null,"expiry_date":"2027-06-01","pending_loss_milli":0}"#.to_owned()
}

fn transit_loss_event_json() -> String {
    r#"{"id":"evt1","transit_id":"transit1","line_id":"line1","kind":"loss_requested","quantity_milli":2000,"value_minor":10000,"movement_date":"2027-01-28","evidence":"Seal broken on arrival.","actor_id":"user3","reviewed_version":3,"proposal_id":null,"journal_id":null,"created_at":5,"resolution":null}"#.to_owned()
}

fn sample_transit() -> Transit {
    Transit {
        id: "transit1".to_owned(),
        number: "TR-1".to_owned(),
        status: "awaiting_dispatch".to_owned(),
        version: 2,
        transfer_id: "tr1".to_owned(),
        source_name: "Main".to_owned(),
        target_name: "Branch".to_owned(),
        due_date: "2027-01-27".to_owned(),
        currency: "THB".to_owned(),
        dispatch_date: None,
        tracking_reference: None,
        pending_losses: 0,
        receivable_count: 1,
    }
}

#[test]
fn http_list_transits_parse_and_shape() {
    let body = format!(r#"{{"data":[{}]}}"#, transit_json("awaiting_dispatch", 2));
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_transits()).expect("transit page");
    let item = &page.items[0];
    assert_eq!(item.id, "transit1");
    assert_eq!(item.number, "TR-1");
    assert_eq!(item.status, "awaiting_dispatch");
    assert_eq!(item.version, 2);
    assert_eq!(item.transfer_id, "tr1");
    assert_eq!(item.source_name, "Main");
    let rows = transit_rows(&page);
    assert_eq!(rows[0].title, "TR-1");
    assert_eq!(rows[0].sub, "Main · Branch · awaiting_dispatch");
    assert_eq!(rows[0].tag, "2027-01-27");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transit"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
}

#[test]
fn http_get_transit_detail_parse_and_url() {
    let body = format!(
        r#"{{"data":{{"transit":{},"lines":[{}],"lots":[{}],"events":[{}]}}}}"#,
        transit_json("in_transit", 2),
        transit_line_json("lot"),
        transit_lot_json(),
        transit_loss_event_json()
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let detail = run(port.get_transit_detail("transit1"))
        .expect("transit detail")
        .expect("some detail");
    assert_eq!(detail.transit.status, "in_transit");
    assert_eq!(detail.lines[0].sku, "SKU-1");
    assert_eq!(detail.lines[0].tracking_mode, "lot");
    assert_eq!(detail.lots[0].lot_code.as_deref(), Some("LOT-1"));
    assert_eq!(detail.events[0].kind, "loss_requested");
    assert_eq!(detail.events[0].resolution, None);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transit/transit1"
    );
    let other = body.replace("\"transit1\"", "\"transit9\"");
    let port = http(Rec::new(200, &other));
    assert!(matches!(
        run(port.get_transit_detail("transit1")).expect_err("id mismatch must fail"),
        SupplyError::Unavailable(_)
    ));
}

#[test]
fn http_transit_detail_visible_in_own_tenant_and_scoped_out_cross_tenant() {
    let body = format!(
        r#"{{"data":{{"transit":{},"lines":[{}],"lots":[{}],"events":[{}]}}}}"#,
        transit_json("in_transit", 2),
        transit_line_json("lot"),
        transit_lot_json(),
        transit_loss_event_json()
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let got = run(port.get_transit_detail("transit1")).expect("transit detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.transit.id, "transit1");
    assert_eq!(detail.transit.status, "in_transit");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transit/transit1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let foreign_line = format!(
        r#"{{"data":{{"transit":{},"lines":[{}],"lots":[{}],"events":[{}]}}}}"#,
        transit_json("in_transit", 2),
        transit_line_json("lot").replace(
            "\"transit_id\":\"transit1\"",
            "\"transit_id\":\"transit9\""
        ),
        transit_lot_json(),
        transit_loss_event_json()
    );
    let port = http(Rec::new(200, &foreign_line));
    assert!(matches!(
        run(port.get_transit_detail("transit1")).expect_err("foreign line must fail"),
        SupplyError::Unavailable(_)
    ));
    let foreign_event = format!(
        r#"{{"data":{{"transit":{},"lines":[{}],"lots":[{}],"events":[{}]}}}}"#,
        transit_json("in_transit", 2),
        transit_line_json("lot"),
        transit_lot_json(),
        transit_loss_event_json().replace(
            "\"transit_id\":\"transit1\"",
            "\"transit_id\":\"transit9\""
        )
    );
    let port = http(Rec::new(200, &foreign_event));
    assert!(matches!(
        run(port.get_transit_detail("transit1")).expect_err("foreign event must fail"),
        SupplyError::Unavailable(_)
    ));
    let other_rec = Rec::new(
        404,
        r#"{"error":{"code":"TRANSIT_NOT_FOUND","message":"Transport record not found in this scope."}}"#,
    );
    let other_ctx =
        Context::new("co2", "asg2", 7, 3, Some("cnx".to_owned()), None).expect("other context");
    let other = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![
            ("host".to_owned(), "northstar.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        other_rec.clone(),
    )
    .with_context(other_ctx);
    assert_eq!(
        run(other.get_transit_detail("transit1")).expect("scoped read"),
        None
    );
    let other_calls = other_rec.calls();
    assert_eq!(other_calls.len(), 1);
    assert_eq!(other_calls[0].0, "GET");
    assert_eq!(
        other_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/stock-transit/transit1"
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-company"),
        vec!["co2"]
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-assignment"),
        vec!["asg2"]
    );
}

#[test]
fn http_transit_reads_not_found_and_denied_stay_distinct() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"TRANSIT_NOT_FOUND","message":"Transport record not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_transit_detail("transit9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.get_transit_detail("transit9")).expect_err("generic 404 stays an error"),
        SupplyError::NotFound
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    ));
    assert_eq!(
        run(port.list_transits()).expect_err("forbidden must surface"),
        SupplyError::Forbidden
    );
    let port = http(Rec::new(200, &transit_json("awaiting_dispatch", 2)));
    assert!(matches!(
        run(port.get_transit_detail("bad id")).expect_err("bad id must fail"),
        SupplyError::Invalid(_)
    ));
}

#[test]
fn http_transit_detail_missing_session_denied_and_stale_stay_distinct() {
    let rec = Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in required."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_transit_detail("transit1")).expect_err("missing session must fail"),
        SupplyError::Unauthorized
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transit/transit1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in required."}}"#,
    );
    let port = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        rec.clone(),
    );
    assert_eq!(
        run(port.get_transit_detail("transit1")).expect_err("unstamped detail must fail"),
        SupplyError::Unauthorized
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transit/transit1"
    );
    assert_no_stamps(&calls[0].2);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Denied."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_transit_detail("transit1")).expect_err("denied detail must fail"),
        SupplyError::Forbidden
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transit/transit1"
    );
    assert_eq!(
        stamp_values(&calls[0].2, "x-erpx-context-company"),
        vec!["co1"]
    );
    let rec = Rec::new(
        409,
        r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your work role changed. Reload and review before submitting."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_transit_detail("transit1")).expect_err("stale detail must fail"),
        SupplyError::Conflict {
            code: Some("WORK_CONTEXT_CHANGED".to_owned()),
            message: "Your work role changed. Reload and review before submitting.".to_owned(),
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transit/transit1"
    );
    assert_eq!(
        stamp_values(&calls[0].2, "x-erpx-context-company"),
        vec!["co1"]
    );
}

#[test]
fn http_transit_malformed_rows_fail_closed() {
    let bad_status = format!(r#"{{"data":[{}]}}"#, transit_json("shipped", 2));
    let port = http(Rec::new(200, &bad_status));
    assert!(matches!(
        run(port.list_transits()).expect_err("bad status must fail"),
        SupplyError::Unavailable(_)
    ));
    let dup = format!(
        r#"{{"data":[{0},{0}]}}"#,
        transit_json("awaiting_dispatch", 2)
    );
    let port = http(Rec::new(200, &dup));
    assert!(matches!(
        run(port.list_transits()).expect_err("duplicate ids must fail"),
        SupplyError::Unavailable(_)
    ));
    let port = http(Rec::new(
        200,
        &format!(
            r#"{{"data":{{"transit":{},"lines":[{{}}]}}}}"#,
            transit_json("in_transit", 2)
        ),
    ));
    assert!(matches!(
        run(port.get_transit_detail("transit1")).expect_err("missing lots/events must fail"),
        SupplyError::Unavailable(_)
    ));
}

#[test]
fn http_act_transit_dispatch_success_shape_and_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"transit1","status":"in_transit","version":3}}"#,
    );
    let port = http(rec.clone());
    let input = TransitActInput::Dispatch(TransitDispatchInput {
        expected_version: 2,
        date: "2027-01-21".to_owned(),
        tracking_reference: "TRK-1".to_owned(),
        evidence: "Carrier seal verified.".to_owned(),
    });
    let receipt = run(port.act_transit("transit1", &input, "supply-transit-test-1"))
        .expect("dispatch receipt");
    assert_eq!(receipt.id, "transit1");
    assert_eq!(receipt.status.as_deref(), Some("in_transit"));
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-transit/transit1/dispatch"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("supply-transit-test-1")
    );
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["expectedVersion"], 2);
    assert_eq!(sent["date"], "2027-01-21");
    assert_eq!(sent["trackingReference"], "TRK-1");
    assert_eq!(sent["evidence"], "Carrier seal verified.");
}

#[test]
fn http_act_transit_receive_and_loss_success() {
    let rec = Rec::new(200, r#"{"data":{"id":"transit1","version":3}}"#);
    let port = http(rec.clone());
    let input = TransitActInput::Receive(TransitReceiveInput {
        expected_version: 2,
        date: "2027-01-28".to_owned(),
        evidence: "Counted at receiving bay.".to_owned(),
        lines: vec![TransitReceiveLineInput {
            line_id: "line1".to_owned(),
            quantity: "4".to_owned(),
            allocations: vec![TransitLotAllocationInput {
                transit_lot_id: "tlot1".to_owned(),
                quantity: "4".to_owned(),
            }],
        }],
    });
    let receipt = run(port.act_transit("transit1", &input, "supply-transit-test-2"))
        .expect("receive receipt");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.proposal_id, None);
    let calls = rec.calls();
    assert!(calls[0].1.ends_with("/stock-transit/transit1/receive"));
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["lines"][0]["lineId"], "line1");
    assert_eq!(sent["lines"][0]["quantity"], "4");
    assert_eq!(sent["lines"][0]["allocations"][0]["transitLotId"], "tlot1");
    assert_eq!(sent["lines"][0]["allocations"][0]["quantity"], "4");

    let rec = Rec::new(
        200,
        r#"{"data":{"id":"transit1","proposalId":"loss-1","version":3}}"#,
    );
    let port = http(rec.clone());
    let input = TransitActInput::Loss(TransitLossInput {
        expected_version: 2,
        date: "2027-01-28".to_owned(),
        line_id: "line1".to_owned(),
        quantity: "2".to_owned(),
        allocations: vec![TransitLotAllocationInput {
            transit_lot_id: "tlot1".to_owned(),
            quantity: "2".to_owned(),
        }],
        evidence: "Two units missing on arrival.".to_owned(),
    });
    let receipt = run(port.act_transit("transit1", &input, "supply-transit-test-3"))
        .expect("loss receipt");
    assert_eq!(receipt.proposal_id.as_deref(), Some("loss-1"));
    let calls = rec.calls();
    assert!(calls[0].1.ends_with("/stock-transit/transit1/loss"));
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["lineId"], "line1");
    assert_eq!(sent["quantity"], "2");
}

#[test]
fn http_act_transit_decide_loss_and_cancel_success() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"transit1","version":4,"journalId":"journal-1"}}"#,
    );
    let port = http(rec.clone());
    let input = TransitActInput::DecideLoss(TransitLossDecisionInput {
        expected_version: 3,
        date: "2027-01-29".to_owned(),
        proposal_id: "evt1".to_owned(),
        decision: "approve".to_owned(),
        expense_account_id: Some("acct-loss".to_owned()),
        period_id: Some("period-1".to_owned()),
        evidence: "Carrier accepted the loss.".to_owned(),
    });
    let receipt = run(port.act_transit("transit1", &input, "supply-transit-test-4"))
        .expect("decide receipt");
    assert_eq!(receipt.journal_id.as_deref(), Some("journal-1"));
    let calls = rec.calls();
    assert!(calls[0].1.ends_with("/stock-transit/transit1/decide-loss"));
    let sent = posted_body(&calls[0]);
    assert_eq!(sent["proposalId"], "evt1");
    assert_eq!(sent["decision"], "approve");
    assert_eq!(sent["periodId"], "period-1");
    assert_eq!(sent["expenseAccountId"], "acct-loss");

    let rec = Rec::new(
        200,
        r#"{"data":{"id":"transit1","version":4,"journalId":null}}"#,
    );
    let port = http(rec.clone());
    let input = TransitActInput::DecideLoss(TransitLossDecisionInput {
        expected_version: 3,
        date: "2027-01-29".to_owned(),
        proposal_id: "evt1".to_owned(),
        decision: "reject".to_owned(),
        expense_account_id: None,
        period_id: None,
        evidence: "Units found in second carton.".to_owned(),
    });
    let receipt = run(port.act_transit("transit1", &input, "supply-transit-test-5"))
        .expect("reject receipt");
    assert_eq!(receipt.journal_id, None);
    let sent = posted_body(&rec.calls()[0]);
    assert!(sent.get("periodId").is_none());
    assert!(sent.get("expenseAccountId").is_none());

    let rec = Rec::new(
        200,
        r#"{"data":{"id":"transit1","status":"cancelled","version":3}}"#,
    );
    let port = http(rec.clone());
    let input = TransitActInput::Cancel(TransitCancelInput {
        expected_version: 2,
        reason: "Source stock changed, reprepare.".to_owned(),
    });
    let receipt = run(port.act_transit("transit1", &input, "supply-transit-test-6"))
        .expect("cancel receipt");
    assert_eq!(receipt.status.as_deref(), Some("cancelled"));
    assert!(rec.calls()[0].1.ends_with("/stock-transit/transit1/cancel"));
}

#[test]
fn http_act_transit_validation_and_bad_receipts_stay_local() {
    let port = http(Rec::new(200, r#"{"data":{"id":"transit1","version":3}}"#));
    let short_evidence = TransitActInput::Dispatch(TransitDispatchInput {
        expected_version: 2,
        date: "2027-01-21".to_owned(),
        tracking_reference: "TRK-1".to_owned(),
        evidence: "ok".to_owned(),
    });
    assert!(matches!(
        run(port.act_transit("transit1", &short_evidence, "supply-transit-test-7"))
            .expect_err("evidence too short"),
        SupplyError::Invalid(_)
    ));
    let approve_without_period = TransitActInput::DecideLoss(TransitLossDecisionInput {
        expected_version: 2,
        date: "2027-01-29".to_owned(),
        proposal_id: "evt1".to_owned(),
        decision: "approve".to_owned(),
        expense_account_id: Some("acct-loss".to_owned()),
        period_id: None,
        evidence: "Carrier accepted the loss.".to_owned(),
    });
    assert!(matches!(
        run(port.act_transit("transit1", &approve_without_period, "supply-transit-test-8"))
            .expect_err("approve needs a period"),
        SupplyError::Invalid(_)
    ));
    let stale = TransitActInput::Cancel(TransitCancelInput {
        expected_version: 0,
        reason: "Source stock changed, reprepare.".to_owned(),
    });
    assert!(matches!(
        run(port.act_transit("transit1", &stale, "supply-transit-test-9"))
            .expect_err("version must be positive"),
        SupplyError::Invalid(_)
    ));
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"transit1","status":"awaiting_dispatch","version":3}}"#,
    ));
    let dispatch = TransitActInput::Dispatch(TransitDispatchInput {
        expected_version: 2,
        date: "2027-01-21".to_owned(),
        tracking_reference: "TRK-1".to_owned(),
        evidence: "Carrier seal verified.".to_owned(),
    });
    assert!(matches!(
        run(port.act_transit("transit1", &dispatch, "supply-transit-test-10"))
            .expect_err("receipt status must be in_transit"),
        SupplyError::Unavailable(_)
    ));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"INDEPENDENT_RECEIVER_REQUIRED","message":"Denied."}}"#,
    ));
    let receive = TransitActInput::Receive(TransitReceiveInput {
        expected_version: 2,
        date: "2027-01-28".to_owned(),
        evidence: "Counted at receiving bay.".to_owned(),
        lines: vec![TransitReceiveLineInput {
            line_id: "line1".to_owned(),
            quantity: "4".to_owned(),
            allocations: Vec::new(),
        }],
    });
    assert_eq!(
        run(port.act_transit("transit1", &receive, "supply-transit-test-11"))
            .expect_err("forbidden must surface"),
        SupplyError::Forbidden
    );
}

#[test]
fn transit_screen_helpers_mirror_server_rules() {
    let awaiting = TransitDetail {
        transit: sample_transit(),
        lines: vec![TransitLine {
            id: "line1".to_owned(),
            product_id: "prod1".to_owned(),
            sku: "SKU-1".to_owned(),
            name: "Widget".to_owned(),
            tracking_mode: "lot".to_owned(),
            quantity_milli: 10_000,
            received_milli: 0,
            lost_milli: 0,
            pending_loss_milli: 0,
            value_minor: 50_000,
            settled_value_minor: 0,
        }],
        lots: vec![TransitLot {
            id: "tlot1".to_owned(),
            transit_line_id: "line1".to_owned(),
            lot_code: Some("LOT-1".to_owned()),
            serial_number: None,
            expiry_date: None,
            quantity_milli: 10_000,
            received_milli: 0,
            lost_milli: 0,
            pending_loss_milli: 0,
        }],
        events: Vec::new(),
    };
    assert!(transit_dispatch_ready(&awaiting));
    assert!(!transit_receive_ready(&awaiting));
    let dispatch = transit_dispatch_input(2, "2027-01-21", "TRK-1", "Carrier seal verified.");
    assert!(transit_dispatch_problems(&awaiting, &dispatch).is_empty());
    let early = transit_dispatch_input(2, "2027-01-21", "x", "Carrier seal verified.");
    assert!(!transit_dispatch_problems(&awaiting, &early).is_empty());
    let cancel = transit_cancel_input(2, "Source stock changed, reprepare.");
    assert!(transit_cancel_problems(&awaiting, &cancel).is_empty());

    let mut in_transit = awaiting.clone();
    in_transit.transit.status = "in_transit".to_owned();
    in_transit.transit.dispatch_date = Some("2027-01-21".to_owned());
    in_transit.events = vec![TransitEvent {
        id: "evt1".to_owned(),
        kind: "loss_requested".to_owned(),
        line_id: Some("line1".to_owned()),
        quantity_milli: 2_000,
        movement_date: "2027-01-28".to_owned(),
        evidence: "Seal broken on arrival.".to_owned(),
        actor_id: "user3".to_owned(),
        proposal_id: None,
        resolution: None,
    }];
    assert!(!transit_dispatch_ready(&in_transit));
    assert!(transit_receive_ready(&in_transit));
    assert_eq!(transit_receivable_lines(&in_transit).len(), 1);
    assert_eq!(transit_lots_for(&in_transit, "line1").len(), 1);
    assert_eq!(transit_lot_available(&in_transit.lots[0]), 10_000);
    assert_eq!(transit_pending_losses(&in_transit).len(), 1);

    let good_receive = transit_receive_input(
        2,
        "2027-01-29",
        "Counted at receiving bay.",
        "line1",
        "4",
        &[("tlot1".to_owned(), "4".to_owned())],
    );
    assert!(transit_receive_problems(&in_transit, &good_receive).is_empty());
    let no_lots = transit_receive_input(
        2,
        "2027-01-29",
        "Counted at receiving bay.",
        "line1",
        "4",
        &[],
    );
    assert!(!transit_receive_problems(&in_transit, &no_lots).is_empty());
    let wrong_total = transit_receive_input(
        2,
        "2027-01-29",
        "Counted at receiving bay.",
        "line1",
        "5",
        &[("tlot1".to_owned(), "4".to_owned())],
    );
    assert!(!transit_receive_problems(&in_transit, &wrong_total).is_empty());
    let before_dispatch = transit_receive_input(
        2,
        "2027-01-20",
        "Counted at receiving bay.",
        "line1",
        "4",
        &[("tlot1".to_owned(), "4".to_owned())],
    );
    assert!(!transit_receive_problems(&in_transit, &before_dispatch).is_empty());

    let loss = transit_loss_input(
        2,
        "2027-01-29",
        "Two units missing on arrival.",
        "line1",
        "2",
        &[("tlot1".to_owned(), "2".to_owned())],
    );
    assert!(transit_loss_problems(&in_transit, &loss).is_empty());

    let reject = transit_decide_input(
        2,
        "2027-01-29",
        "evt1",
        "reject",
        "",
        "",
        "Units found in second carton.",
    );
    assert!(transit_decide_problems(&in_transit, &reject).is_empty());
    let approve = transit_decide_input(
        2,
        "2027-01-29",
        "evt1",
        "approve",
        "",
        "",
        "Carrier accepted the loss.",
    );
    assert!(!transit_decide_problems(&in_transit, &approve).is_empty());
    let approve_ready = transit_decide_input(
        2,
        "2027-01-29",
        "evt1",
        "approve",
        "period-1",
        "acct-loss",
        "Carrier accepted the loss.",
    );
    assert!(transit_decide_problems(&in_transit, &approve_ready).is_empty());
    let before_proposal = transit_decide_input(
        2,
        "2027-01-27",
        "evt1",
        "reject",
        "",
        "",
        "Units found in second carton.",
    );
    assert!(!transit_decide_problems(&in_transit, &before_proposal).is_empty());
    let stale_proposal = transit_decide_input(
        2,
        "2027-01-29",
        "evt-other",
        "reject",
        "",
        "",
        "Units found in second carton.",
    );
    assert!(!transit_decide_problems(&in_transit, &stale_proposal).is_empty());

    let mut serial = in_transit.clone();
    serial.lines[0].tracking_mode = "serial".to_owned();
    let bad_serial = transit_receive_input(
        2,
        "2027-01-29",
        "Counted at receiving bay.",
        "line1",
        "2",
        &[("tlot1".to_owned(), "2".to_owned())],
    );
    assert!(!transit_receive_problems(&serial, &bad_serial).is_empty());
}

const STOCK_POSITION_BODY: &str = r#"{"data":{"warehouseId":"wh1","productId":"prod1","sku":"SKU-1","name":"Chairs","unit":"pcs","trackingMode":"none","warehouseName":"Main","quantityMilli":10000,"reservedMilli":2000,"quarantinedMilli":0,"inTransitMilli":2000,"valueMinor":60000,"version":3,"availableMilli":8000}}"#;

#[test]
fn stock_position_http_allowed_and_wrong_id_or_tenant_rejected() {
    let rec = Rec::new(200, STOCK_POSITION_BODY);
    let port = http(rec.clone());
    let item = run(port.get_availability_detail("wh1", "prod1"))
        .expect("stock position read")
        .expect("allowed record present");
    assert_eq!(item.warehouse_id, "wh1");
    assert_eq!(item.product_id, "prod1");
    assert_eq!(item.sku, "SKU-1");
    assert_eq!(item.name, "Chairs");
    assert_eq!(item.warehouse_name, "Main");
    assert_eq!(item.available_milli, 8_000);
    assert_eq!(item.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert!(
        calls[0]
            .1
            .ends_with("/api/v1/holdings/acme/inventory/availability/wh1/prod1"),
        "{}",
        calls[0].1
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));

    let wrong_id = http(Rec::new(
        404,
        "{\"error\":{\"code\":\"INVENTORY_AVAILABILITY_NOT_FOUND\",\"message\":\"Stock position not found in this workspace.\"}}",
    ));
    assert_eq!(
        run(wrong_id.get_availability_detail("wh1", "prod-gone")).expect("wrong id read"),
        None
    );

    let mismatch_body =
        STOCK_POSITION_BODY.replace("\"productId\":\"prod1\"", "\"productId\":\"prod-other\"");
    let mismatch = http(Rec::new(200, &mismatch_body));
    assert_eq!(
        run(mismatch.get_availability_detail("wh1", "prod1")),
        Err(SupplyError::Unavailable("availability id mismatch".to_owned()))
    );

    let other_rec = Rec::new(
        404,
        "{\"error\":{\"code\":\"INVENTORY_AVAILABILITY_NOT_FOUND\",\"message\":\"Stock position not found in this workspace.\"}}",
    );
    let other_tenant = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "other",
        vec![("host".to_owned(), "other.jesadakorn.com".to_owned())],
        other_rec.clone(),
    )
    .with_context(ctx());
    assert_eq!(
        run(other_tenant.get_availability_detail("wh1", "prod1")).expect("cross tenant read"),
        None
    );
    let other_calls = other_rec.calls();
    assert_eq!(other_calls.len(), 1);
    assert!(
        other_calls[0]
            .1
            .ends_with("/api/v1/holdings/other/inventory/availability/wh1/prod1"),
        "{}",
        other_calls[0].1
    );
}

#[test]
fn posting_setup_http_allowed_and_wrong_tenant_rejected() {
    let key = "supply-posting-0123456789abcdef0123456789abcdef-1";
    let context_key = "a".repeat(64);
    let view_body = |company: &str, seen_key: &str| {
        serde_json::json!({
            "data": {
                "id": company,
                "status": "configured",
                "companyId": company,
                "available": true,
                "configured": false,
                "version": 0,
                "canConfigure": true,
                "contextKey": seen_key,
                "configuration": null,
                "charts": [{"id": "chart-1", "name": "Main", "baseCurrency": "THB"}],
                "accounts": [{"id": "a1", "chartId": "chart-1", "code": "1100", "name": "Cash", "category": "asset", "currency": "THB", "controlKind": "bank"}],
                "unavailableReason": null,
            }
        })
        .to_string()
    };
    let input = PostingSetupInput {
        context_key: context_key.clone(),
        chart_id: "chart-1".to_owned(),
        currency: "THB".to_owned(),
        reason: "Initial company setup".to_owned(),
        receivable_account_id: "a1".to_owned(),
        payable_account_id: "a2".to_owned(),
        revenue_account_id: "a3".to_owned(),
        inventory_account_id: "a4".to_owned(),
        clearing_account_id: "a5".to_owned(),
        cogs_account_id: "a6".to_owned(),
        input_tax_account_id: "a7".to_owned(),
        output_tax_account_id: "a8".to_owned(),
        cash_account_id: "a9".to_owned(),
    };

    let rec = Rec::new(200, &view_body("co1", &context_key));
    let port = http(rec.clone());
    let view = run(port.get_posting_setup()).expect("posting setup read");
    assert_eq!(view.company_id, "co1");
    assert!(view.available && view.can_configure);
    assert_eq!(view.configured, Some(false));
    assert_eq!(view.version, Some(0));
    assert_eq!(view.context_key.as_deref(), Some(context_key.as_str()));
    assert_eq!(view.charts.len(), 1);
    assert_eq!(view.charts[0].base_currency, "THB");
    assert_eq!(view.accounts.len(), 1);
    assert_eq!(view.accounts[0].control_kind, "bank");
    assert!(posting_ready(&view));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/posting-setup"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));

    let foreign_view_rec = Rec::new(200, &view_body("co-other", &context_key));
    let foreign_view = http(foreign_view_rec.clone());
    assert_eq!(
        run(foreign_view.get_posting_setup()),
        Err(SupplyError::Unavailable("malformed posting setup".to_owned()))
    );
    assert_eq!(foreign_view_rec.calls().len(), 1);

    let receipt_body = serde_json::json!({
        "data": {"id": "co1", "status": "configured", "version": 1}
    })
    .to_string();
    let init_rec = SeqRec::new(vec![
        (200, view_body("co1", &context_key)),
        (200, receipt_body),
    ]);
    let init = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        init_rec.clone(),
    )
    .with_context(ctx());
    let receipt = run(init.initialize_posting_setup(&input, key)).expect("posting setup initialize");
    assert_eq!(receipt.id, "co1");
    assert_eq!(receipt.status, "configured");
    assert_eq!(receipt.version, 1);
    let calls = init_rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert!(calls[1].0.starts_with("POST "), "{}", calls[1].0);
    assert_eq!(calls[1].1, calls[0].1);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some(key));
    let sent = posted_body(&calls[1]);
    assert_eq!(sent["expectedVersion"], 0);
    assert_eq!(sent["chartId"], "chart-1");
    assert_eq!(sent["currency"], "THB");
    assert_eq!(sent["contextKey"], context_key.as_str());
    assert_eq!(sent["cashAccountId"], "a9");

    let foreign_rec = Rec::new(200, &view_body("co-other", &context_key));
    let foreign = http(foreign_rec.clone());
    assert_eq!(
        run(foreign.initialize_posting_setup(&input, key)),
        Err(SupplyError::Unavailable("malformed posting setup".to_owned()))
    );
    let calls = foreign_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");

    let stale_key = "b".repeat(64);
    let stale_rec = Rec::new(200, &view_body("co1", &stale_key));
    let stale = http(stale_rec.clone());
    assert_eq!(
        run(stale.initialize_posting_setup(&input, key)),
        Err(SupplyError::Invalid(
            "Refresh posting setup before configuring.".to_owned()
        ))
    );
    let calls = stale_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
}

const LANDED_COST_BODY: &str = r#"{"id":"landed-1","company_id":"co1","number":"LC-1","status":"submitted","version":1,"fulfillment_id":"fulfillment-1","fulfillment_number":"FR-1","order_id":"order-1","order_number":"PO-1","cost_date":"2026-12-01","description":"Freight charges","allocation_method":"quantity","amount_minor":5000,"currency":"THB","credit_account_id":"account-1","warehouse_name":"Main warehouse"}"#;

fn landed_detail_body() -> String {
    format!(
        r#"{{"data":{{"cost":{},"lines":[{{"id":"lline-1","landed_cost_id":"landed-1","product_id":"product-1","sku":"SKU-1","name":"Widget","unit":"pcs","tracking_mode":"none","quantity_milli":1000,"receipt_value_minor":4000,"allocated_minor":500}}],"lots":[{{"id":"llot-1","landed_cost_line_id":"lline-1","lot_id":"lot-1","lot_code":"LOT-1","serial_number":null,"quantity_milli":1000,"receipt_value_minor":4000,"allocated_minor":500}}],"events":[{{"id":"levent-1","landed_cost_id":"landed-1","action":"created","actor_id":"user-1","reason":"Created","created_at":1700000000000}}]}}}}"#, LANDED_COST_BODY
    )
}

#[test]
fn landed_cost_http_allowed_and_wrong_id_or_tenant_rejected() {
    let list_body = format!(r#"{{"data":[{}]}}"#, LANDED_COST_BODY);
    let rec = Rec::new(200, &list_body);
    let port = http(rec.clone());
    let items = run(port.list_landed_for_order("order-1")).expect("landed cost list");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "landed-1");
    assert_eq!(items[0].number, "LC-1");
    assert_eq!(items[0].order_number, "PO-1");
    let rows = landed_rows(&items);
    assert_eq!(rows[0].title, "LC-1");
    assert_eq!(rows[0].sub, "PO-1 · submitted");
    assert_eq!(rows[0].tag, "50.00 THB");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/landed-costs/for-order/order-1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));

    let unstamped_body = format!(
        r#"{{"data":[{}]}}"#,
        LANDED_COST_BODY.replace("\"company_id\":\"co1\",", "")
    );
    let unstamped = http(Rec::new(200, &unstamped_body));
    assert_eq!(
        run(unstamped.list_landed_for_order("order-1")),
        Err(SupplyError::Unavailable("malformed landed cost row".to_owned()))
    );
    let alien_body = format!(
        r#"{{"data":[{}]}}"#,
        LANDED_COST_BODY.replace("\"company_id\":\"co1\"", "\"company_id\":\"co2\"")
    );
    let alien = http(Rec::new(200, &alien_body));
    assert_eq!(
        run(alien.list_landed_for_order("order-1")),
        Err(SupplyError::Unavailable("malformed landed cost row".to_owned()))
    );

    let rec = Rec::new(200, &landed_detail_body());
    let port = http(rec.clone());
    let detail = run(port.get_landed_cost_detail("landed-1"))
        .expect("landed cost detail")
        .expect("allowed record present");
    assert_eq!(detail.cost.id, "landed-1");
    assert_eq!(detail.cost.number, "LC-1");
    assert_eq!(detail.cost.status, "submitted");
    assert_eq!(detail.cost.version, 1);
    assert_eq!(detail.lines.len(), 1);
    assert_eq!(detail.lines[0].sku, "SKU-1");
    assert_eq!(detail.lots.len(), 1);
    assert_eq!(detail.lots[0].lot_code, "LOT-1");
    assert_eq!(detail.events.len(), 1);
    assert_eq!(detail.events[0].action, "created");
    assert!(landed_ready(&detail));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/landed-costs/landed-1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));

    let wrong_id = http(Rec::new(
        404,
        "{\"error\":{\"code\":\"LANDED_COST_NOT_FOUND\",\"message\":\"Landed cost not found in this scope.\"}}",
    ));
    assert_eq!(
        run(wrong_id.get_landed_cost_detail("landed-9")).expect("wrong id read"),
        None
    );

    let mismatch_body =
        landed_detail_body().replace("\"id\":\"landed-1\"", "\"id\":\"landed-9\"");
    let mismatch = http(Rec::new(200, &mismatch_body));
    assert_eq!(
        run(mismatch.get_landed_cost_detail("landed-1")),
        Err(SupplyError::Unavailable("landed cost id mismatch".to_owned()))
    );

    let other_rec = Rec::new(
        404,
        "{\"error\":{\"code\":\"LANDED_COST_NOT_FOUND\",\"message\":\"Landed cost not found in this scope.\"}}",
    );
    let other_ctx =
        Context::new("co2", "asg2", 7, 3, Some("cnx".to_owned()), None).expect("other context");
    let other_tenant = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![
            ("host".to_owned(), "northstar.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        other_rec.clone(),
    )
    .with_context(other_ctx);
    assert_eq!(
        run(other_tenant.get_landed_cost_detail("landed-1")).expect("cross tenant read"),
        None
    );
    let other_calls = other_rec.calls();
    assert_eq!(other_calls.len(), 1);
    assert_eq!(other_calls[0].0, "GET");
    assert_eq!(
        other_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/landed-costs/landed-1"
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-company"),
        vec!["co2"]
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-assignment"),
        vec!["asg2"]
    );
}

#[test]
fn suppliers_http_allowed_and_wrong_id_or_tenant_rejected() {
    let rec = Rec::new(
        200,
        r#"{"data":{"orders":[],"parties":[{"id":"party-1","kind":"supplier","code":"SUP-1","name":"Acme Supply","currency":"THB","status":"active","version":2,"payment_terms_days":45,"credit_limit_minor":250000,"notification_email":"ap@acme.co","notification_consent":"granted"},{"id":"party-2","kind":"supplier","code":"SUP-2","name":"Beta Trading","currency":"THB","status":"blocked","version":1},{"id":"party-3","kind":"customer","code":"CUS-1","name":"Buyer","currency":"THB","status":"active","version":1}],"products":[],"warehouses":[],"currency":"THB"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_suppliers()).expect("supplier page");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "party-1");
    assert_eq!(page.items[0].code, "SUP-1");
    assert_eq!(page.items[0].version, 2);
    assert_eq!(page.items[0].payment_terms_days, 45);
    assert_eq!(page.items[0].credit_limit_minor, 250_000);
    assert_eq!(page.items[0].notification_email, "ap@acme.co");
    assert_eq!(page.items[0].notification_consent, "granted");
    assert_eq!(page.items[1].id, "party-2");
    assert_eq!(page.items[1].status, "blocked");
    assert_eq!(page.items[1].payment_terms_days, 30);
    assert_eq!(page.items[1].credit_limit_minor, 0);
    assert_eq!(page.items[1].notification_email, "");
    assert_eq!(page.items[1].notification_consent, "unknown");
    let rows = supplier_rows(&page);
    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        vec!["party-1", "party-2"]
    );
    assert_eq!(rows[0].title, "Acme Supply");
    assert_eq!(rows[0].sub, "SUP-1 · active");
    assert_eq!(rows[0].tag, "THB");
    assert_eq!(rows[1].title, "Beta Trading");
    assert_eq!(rows[1].sub, "SUP-2 · blocked");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));

    let restored = supplier_by_id(&page.items, &rows[1].id).expect("picked supplier");
    assert_eq!(restored.code, "SUP-2");
    assert!(supplier_by_id(&page.items, "party-9").is_none());
    assert!(supplier_by_id(&page.items, "PARTY-2").is_none());
    let filtered = filter_suppliers(&page.items, "sup-2");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, "party-2");

    let other_rec = Rec::new(
        403,
        "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Supplier list is not available in this scope.\"}}",
    );
    let other_ctx =
        Context::new("co2", "asg2", 7, 3, Some("cnx".to_owned()), None).expect("other context");
    let other_tenant = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![
            ("host".to_owned(), "northstar.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        other_rec.clone(),
    )
    .with_context(other_ctx);
    assert_eq!(
        run(other_tenant.list_suppliers()),
        Err(SupplyError::Forbidden)
    );
    let other_calls = other_rec.calls();
    assert_eq!(other_calls.len(), 1);
    assert_eq!(other_calls[0].0, "GET");
    assert_eq!(
        other_calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/commerce"
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-company"),
        vec!["co2"]
    );
    assert_eq!(
        stamp_values(&other_calls[0].2, "x-erpx-context-assignment"),
        vec!["asg2"]
    );
}


#[derive(Clone)]
struct AliasPort(Arc<dyn SupplyPort>);

impl PartialEq for AliasPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Props)]
struct AliasNavProps {
    port: AliasPort,
    holding_slug: String,
    gate: Arc<AtomicBool>,
}

impl PartialEq for AliasNavProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port
            && self.holding_slug == other.holding_slug
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn alias_lot(id: &str, code: &str, sku: &str) -> StockRegisterLot {
    StockRegisterLot {
        id: id.to_owned(),
        warehouse_id: "wh1".to_owned(),
        product_id: "prod1".to_owned(),
        sku: sku.to_owned(),
        tracking_mode: "lot".to_owned(),
        warehouse_name: "Main warehouse".to_owned(),
        lot_code: Some(code.to_owned()),
        serial_number: None,
        manufactured_date: None,
        expiry_date: None,
        status: "active".to_owned(),
        quantity_milli: 1_000,
        value_minor: 5_000,
        version: 1,
        quality_hold_milli: 0,
        quality_status: None,
    }
}

fn alias_movement(id: &str, sku: &str, order_number: &str) -> Movement {
    Movement {
        id: id.to_owned(),
        warehouse_id: "wh1".to_owned(),
        product_id: "prod1".to_owned(),
        sku: sku.to_owned(),
        warehouse_name: "Main warehouse".to_owned(),
        quantity_milli: 5_000,
        value_minor: 30_000,
        movement_date: "2027-01-10".to_owned(),
        source_type: "receipt".to_owned(),
        source_id: "rcpt-1".to_owned(),
        order_number: order_number.to_owned(),
        fulfillment_date: "2027-01-10".to_owned(),
        created_at: 1_768_003_200,
    }
}

fn alias_product(id: &str, sku: &str, name: &str) -> Product {
    Product {
        id: id.to_owned(),
        sku: sku.to_owned(),
        name: name.to_owned(),
        unit: "pcs".to_owned(),
        tracking_mode: "lot".to_owned(),
        item_type: "goods".to_owned(),
        price_minor: 1_250,
        tax_bps: 700,
        status: "active".to_owned(),
        version: 1,
    }
}

fn alias_warehouse(id: &str, code: &str, name: &str) -> Warehouse {
    Warehouse {
        id: id.to_owned(),
        branch_id: "branch-a1".to_owned(),
        code: code.to_owned(),
        name: name.to_owned(),
        status: "active".to_owned(),
        version: 2,
    }
}

fn alias_reorder(id: &str, sku: &str, product_name: &str) -> ReorderPolicy {
    ReorderPolicy {
        id: id.to_owned(),
        warehouse_id: "wh1".to_owned(),
        warehouse_name: "Main warehouse".to_owned(),
        branch_id: "branch-a1".to_owned(),
        product_id: "prod1".to_owned(),
        sku: sku.to_owned(),
        product_name: product_name.to_owned(),
        unit: "pcs".to_owned(),
        current_reorder_point_milli: Some(5_000),
        proposed_reorder_point_milli: Some(8_000),
        requested_by: "user1".to_owned(),
        approved_by: None,
        retired_at: None,
        version: 2,
        last_decision: None,
        last_review_reason: None,
    }
}

fn alias_availability(product_id: &str, sku: &str, name: &str) -> Availability {
    Availability {
        warehouse_id: "wh1".to_owned(),
        product_id: product_id.to_owned(),
        sku: sku.to_owned(),
        name: name.to_owned(),
        unit: "pcs".to_owned(),
        tracking_mode: "lot".to_owned(),
        warehouse_name: "Main warehouse".to_owned(),
        quantity_milli: 10_000,
        reserved_milli: 2_000,
        quarantined_milli: 0,
        in_transit_milli: 0,
        value_minor: 60_000,
        version: 1,
        available_milli: 8_000,
    }
}

fn alias_transfer(id: &str, number: &str, reason: &str) -> Transfer {
    Transfer {
        id: id.to_owned(),
        number: number.to_owned(),
        status: "draft".to_owned(),
        version: 1,
        transfer_date: "2027-01-20".to_owned(),
        reason: reason.to_owned(),
        total_value_minor: 125_000,
        currency: "THB".to_owned(),
        source_warehouse_id: "wh1".to_owned(),
        source_warehouse_name: "Main".to_owned(),
        target_warehouse_id: "wh2".to_owned(),
        target_warehouse_name: "Branch".to_owned(),
        delivery_mode: "direct".to_owned(),
    }
}

fn alias_count(id: &str, number: &str) -> StockCountDetail {
    StockCountDetail {
        count: StockCount {
            id: id.to_owned(),
            number: number.to_owned(),
            status: "draft".to_owned(),
            version: 1,
            warehouse_name: "Main warehouse".to_owned(),
            count_date: "2027-01-15".to_owned(),
            reason: "Cycle count".to_owned(),
            net_value_minor: 0,
        },
        currency: "THB".to_owned(),
        quality_hold_id: None,
        lines: vec![StockCountLine {
            product_id: "prod1".to_owned(),
            description: "Chairs".to_owned(),
            unit: "pcs".to_owned(),
            snapshot_quantity_milli: 10_000,
            counted_quantity_milli: 9_000,
            snapshot_value_minor: 60_000,
            counted_value_minor: 54_000,
            snapshot_version: 3,
            current_version: 3,
        }],
        lot_lines: Vec::new(),
        decisions: Vec::new(),
        history: Vec::new(),
    }
}

fn alias_bill(id: &str, reference: &str, supplier: &str, order_number: &str) -> BillDetail {
    BillDetail {
        bill: Bill {
            id: id.to_owned(),
            reference: reference.to_owned(),
            supplier: supplier.to_owned(),
            order_number: order_number.to_owned(),
            total_minor: 186_400,
            currency: "THB".to_owned(),
            state: "review".to_owned(),
        },
        version: 1,
        can_review: false,
        can_prepare: false,
        quantity_matches: true,
        price_variance: false,
            order_id: "po1".to_owned(),
            fulfillment_id: "ful1".to_owned(),
            fulfillment_version: 2,
            invoice_date: "2027-01-20".to_owned(),
            due_date: "2027-02-19".to_owned(),
            invoice_id: None,
            receipt_count: 1,
            variance_account_id: None,
        accounts: Vec::new(),
    }
}

fn alias_quality(id: &str, product_name: &str, reason: &str) -> QualityDetail {
    QualityDetail {
        hold: QualityHoldRow {
            id: id.to_owned(),
            warehouse_id: "wh1".to_owned(),
            product_id: "prod1".to_owned(),
            product_name: product_name.to_owned(),
            product_unit: "pcs".to_owned(),
            tracking_mode: "lot".to_owned(),
            warehouse_name: "Main warehouse".to_owned(),
            lot_id: Some("lot-a".to_owned()),
            lot_code: "LOT-A".to_owned(),
            serial_number: String::new(),
            expiry_date: String::new(),
            reason: reason.to_owned(),
            due_date: "2027-03-04".to_owned(),
            status: "held".to_owned(),
            version: 1,
            last_result: None,
            held_quantity_milli: Some(5_000),
            quantity_scope: "lot".to_owned(),
            spec_id: None,
            eligible_count: 1,
            decision: QualityDecision {
                can_inspect: true,
                can_release: false,
                can_cancel: true,
                can_review_cancellation: false,
                can_disposition: false,
            },
            next_action: "Inspect the held stock".to_owned(),
        },
        inspections: Vec::new(),
        spec_metrics: Vec::new(),
    }
}

fn alias_transit(
    id: &str,
    number: &str,
    source: &str,
    target: &str,
    tracking: &str,
    sku: &str,
    name: &str,
    lot_code: &str,
) -> TransitDetail {
    TransitDetail {
        transit: Transit {
            id: id.to_owned(),
            number: number.to_owned(),
            status: "in_transit".to_owned(),
            version: 3,
            transfer_id: "tr1".to_owned(),
            source_name: source.to_owned(),
            target_name: target.to_owned(),
            due_date: "2027-01-27".to_owned(),
            currency: "THB".to_owned(),
            dispatch_date: Some("2027-01-21".to_owned()),
            tracking_reference: Some(tracking.to_owned()),
            pending_losses: 0,
            receivable_count: 1,
        },
        lines: vec![TransitLine {
            id: "line1".to_owned(),
            product_id: "prod1".to_owned(),
            sku: sku.to_owned(),
            name: name.to_owned(),
            tracking_mode: "lot".to_owned(),
            quantity_milli: 10_000,
            received_milli: 0,
            lost_milli: 0,
            pending_loss_milli: 0,
            value_minor: 50_000,
            settled_value_minor: 0,
        }],
        lots: vec![TransitLot {
            id: "tlot1".to_owned(),
            transit_line_id: "line1".to_owned(),
            lot_code: Some(lot_code.to_owned()),
            serial_number: None,
            expiry_date: Some("2027-06-01".to_owned()),
            quantity_milli: 10_000,
            received_milli: 0,
            lost_milli: 0,
            pending_loss_milli: 0,
        }],
        events: Vec::new(),
    }
}

fn alias_order(
    id: &str,
    number: &str,
    party_name: &str,
    description: &str,
    sku: &str,
) -> PurchaseOrderDetail {
    PurchaseOrderDetail {
        id: id.to_owned(),
        number: number.to_owned(),
        state: "draft".to_owned(),
        version: 2,
        party_id: "party-1".to_owned(),
        party_name: party_name.to_owned(),
        warehouse_id: Some("wh-1".to_owned()),
        currency: "THB".to_owned(),
        order_date: "2027-01-05".to_owned(),
        due_date: "2027-02-05".to_owned(),
        note: String::new(),
        subtotal_minor: 1_000,
        tax_minor: 70,
        discount_approval_required: false,
        lines: vec![PurchaseOrderDetailLine {
            id: "line-1".to_owned(),
            product_id: "prod-1".to_owned(),
            description: description.to_owned(),
            sku: sku.to_owned(),
            unit: "each".to_owned(),
            tracking_mode: "lot".to_owned(),
            item_type: "stock".to_owned(),
            quantity_milli: 10_000,
            fulfilled_milli: 0,
            price_minor: 100,
            tax_bps: 700,
            subtotal_minor: 1_000,
            tax_minor: 70,
            ordinal: 0,
        }],
    }
}

fn alias_landed(
    id: &str,
    number: &str,
    order_number: &str,
    description: &str,
    line_name: &str,
    serial: &str,
    event_reason: &str,
) -> LandedCostDetail {
    LandedCostDetail {
        cost: LandedCost {
            id: id.to_owned(),
            number: number.to_owned(),
            status: "submitted".to_owned(),
            version: 1,
            fulfillment_id: "receipt-1".to_owned(),
            fulfillment_number: "GR-1".to_owned(),
            order_id: "order-1".to_owned(),
            order_number: order_number.to_owned(),
            cost_date: "2027-01-18".to_owned(),
            description: description.to_owned(),
            allocation_method: "quantity".to_owned(),
            amount_minor: 1_250,
            currency: "THB".to_owned(),
            credit_account_id: "acct-1".to_owned(),
            warehouse_name: "Main".to_owned(),
        },
        lines: vec![LandedCostLine {
            id: "line1".to_owned(),
            product_id: "prod1".to_owned(),
            sku: "SKU-1".to_owned(),
            name: line_name.to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            quantity_milli: 10_000,
            receipt_value_minor: 60_000,
            allocated_minor: 1_250,
        }],
        lots: vec![LandedCostLot {
            id: "lotrow1".to_owned(),
            lot_id: "lot-1".to_owned(),
            lot_code: "L-7".to_owned(),
            serial_number: serial.to_owned(),
            quantity_milli: 10_000,
            receipt_value_minor: 45_000,
            allocated_minor: 1_250,
        }],
        events: vec![LandedCostEvent {
            id: "ev1".to_owned(),
            action: "cost_submitted".to_owned(),
            actor_id: "user1".to_owned(),
            reason: event_reason.to_owned(),
            created_at: 1_766_000_000_000,
        }],
    }
}

fn alias_rfq_detail(id: &str, title: &str, needed_date: &str) -> RfqDetail {
    RfqDetail {
        rfq: Rfq {
            id: id.to_owned(),
            title: title.to_owned(),
            status: "collecting".to_owned(),
            currency: "THB".to_owned(),
            needed_date: needed_date.to_owned(),
        },
        version: 2,
        selected_offer_id: None,
        source_blocked: false,
        can_prepare: true,
        can_approve: false,
        can_cancel: Some(true),
        lines: vec![RfqDetailLine {
            id: "line1".to_owned(),
            product_id: "prod1".to_owned(),
            description: "Chairs".to_owned(),
            unit: "pcs".to_owned(),
            quantity_milli: 10_000,
        }],
        current: vec![RfqCurrentOffer {
            id: "offer1".to_owned(),
            supplier_name: "Acme Supplies".to_owned(),
            reference: "QT-1".to_owned(),
            valid_until: "2027-02-20".to_owned(),
        }],
    }
}

struct AliasFake;

impl SupplyPort for AliasFake {
    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
        Box::pin(async { Err(SupplyError::Unavailable("unused".to_owned())) })
    }

    fn get_rfq<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Rfq>> {
        Box::pin(async { Err(SupplyError::Unavailable("unused".to_owned())) })
    }

    fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
        Box::pin(async { Err(SupplyError::Unavailable("unused".to_owned())) })
    }

    fn get_bill<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Bill>> {
        Box::pin(async { Err(SupplyError::Unavailable("unused".to_owned())) })
    }

    fn get_bill_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BillDetail>> {
        let id = id.to_owned();
        Box::pin(async move {
            Ok(match id.as_str() {
                "bill-a" => Some(alias_bill("bill-a", "INV-A", "Supplier A", "PO-BILL-A")),
                "bill-b" => Some(alias_bill("bill-b", "INV-B", "Supplier B", "PO-BILL-B")),
                _ => None,
            })
        })
    }

    fn get_stock_count_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<StockCountDetail>> {
        let id = id.to_owned();
        Box::pin(async move {
            Ok(match id.as_str() {
                "cnt-a" => Some(alias_count("cnt-a", "SC-A")),
                "cnt-b" => Some(alias_count("cnt-b", "SC-B")),
                _ => None,
            })
        })
    }

    fn get_movement<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Movement>> {
        let id = id.to_owned();
        Box::pin(async move {
            Ok(match id.as_str() {
                "mov-a" => Some(alias_movement("mov-a", "SKU-MA", "PO-A")),
                "mov-b" => Some(alias_movement("mov-b", "SKU-MB", "PO-B")),
                _ => None,
            })
        })
    }

    fn list_stock_register<'a>(&'a self) -> Fut<'a, StockRegister> {
        Box::pin(async {
            Ok(StockRegister {
                stock: Vec::new(),
                lots: vec![
                    alias_lot("lot-a", "LOT-A", "SKU-A"),
                    alias_lot("lot-b", "LOT-B", "SKU-B"),
                ],
                counts: vec![StockRegisterCount {
                    id: "cnt-9".to_owned(),
                    number: "SC-9".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                    count_date: "2027-01-15".to_owned(),
                    reason: "Cycle count".to_owned(),
                    warehouse_id: "wh1".to_owned(),
                    warehouse_name: "Main warehouse".to_owned(),
                    net_value_minor: 0,
                    posted_at: None,
                    journal_id: None,
                    initial_physical_source: false,
                    created_at: 0,
                    updated_at: 0,
                }],
                totals: StockRegisterTotals {
                    tracked_quantity_milli: 2_000,
                    tracked_value_minor: 10_000,
                    lot_quantity_milli: 2_000,
                    lot_value_minor: 10_000,
                    consistent: true,
                },
                currency: "THB".to_owned(),
            })
        })
    }

    fn list_products<'a>(&'a self) -> Fut<'a, ProductPage> {
        Box::pin(async {
            Ok(ProductPage {
                items: vec![
                    alias_product("prod-a", "SKU-GA", "Gauge A"),
                    alias_product("prod-b", "SKU-GB", "Gauge B"),
                ],
                currency: "THB".to_owned(),
            })
        })
    }

    fn get_quality_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<QualityDetail>> {
        let id = id.to_owned();
        Box::pin(async move {
            Ok(match id.as_str() {
                "hold-a" => Some(alias_quality("hold-a", "Held gadget A", "Damaged A")),
                "hold-b" => Some(alias_quality("hold-b", "Held gadget B", "Damaged B")),
                _ => None,
            })
        })
    }

    fn list_warehouses<'a>(&'a self) -> Fut<'a, WarehousePage> {
        Box::pin(async {
            Ok(WarehousePage {
                items: vec![
                    alias_warehouse("wh-a", "WH-A", "Depot A"),
                    alias_warehouse("wh-b", "WH-B", "Depot B"),
                ],
            })
        })
    }

    fn list_reorder_policies<'a>(&'a self) -> Fut<'a, ReorderPage> {
        Box::pin(async {
            Ok(ReorderPage {
                items: vec![
                    alias_reorder("reorder-a", "SKU-RA", "Widget A"),
                    alias_reorder("reorder-b", "SKU-RB", "Widget B"),
                ],
            })
        })
    }

    fn get_availability_detail<'a>(
        &'a self,
        warehouse_id: &'a str,
        product_id: &'a str,
    ) -> Fut<'a, Option<Availability>> {
        let warehouse_id = warehouse_id.to_owned();
        let product_id = product_id.to_owned();
        Box::pin(async move {
            Ok(match (warehouse_id.as_str(), product_id.as_str()) {
                ("wh1", "prod-a") => Some(alias_availability("prod-a", "SKU-SA", "Gauge A")),
                ("wh1", "prod-b") => Some(alias_availability("prod-b", "SKU-SB", "Gauge B")),
                _ => None,
            })
        })
    }

    fn get_transfer<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Transfer>> {
        let id = id.to_owned();
        Box::pin(async move {
            Ok(match id.as_str() {
                "tr-a" => Some(alias_transfer("tr-a", "TR-A", "Rebalance A")),
                "tr-b" => Some(alias_transfer("tr-b", "TR-B", "Rebalance B")),
                _ => None,
            })
        })
    }

    fn get_transit_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TransitDetail>> {
        let id = id.to_owned();
        Box::pin(async move {
            Ok(match id.as_str() {
                "tn-a" => Some(alias_transit(
                    "tn-a", "TNT-A", "Main A", "Branch A", "TRK-A", "SKU-TA", "Widget A", "LOT-TA",
                )),
                "tn-b" => Some(alias_transit(
                    "tn-b", "TNT-B", "Main B", "Branch B", "TRK-B", "SKU-TB", "Widget B", "LOT-TB",
                )),
                _ => None,
            })
        })
    }

    fn get_landed_cost_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LandedCostDetail>> {
        let id = id.to_owned();
        Box::pin(async move {
            Ok(match id.as_str() {
                "lc-a" => Some(alias_landed(
                    "lc-a", "LC-A", "PO-LA", "Freight A", "Chairs A", "SN-A", "Freight received A",
                )),
                "lc-b" => Some(alias_landed(
                    "lc-b", "LC-B", "PO-LB", "Freight B", "Chairs B", "SN-B", "Freight received B",
                )),
                _ => None,
            })
        })
    }

    fn get_purchase_order_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<PurchaseOrderDetail>> {
        let id = id.to_owned();
        Box::pin(async move {
            Ok(match id.as_str() {
                "ord-a" => Some(alias_order("ord-a", "PO-A", "Supplier A", "Crates A", "SKU-PA")),
                "ord-b" => Some(alias_order("ord-b", "PO-B", "Supplier B", "Crates B", "SKU-PB")),
                _ => None,
            })
        })
    }

    fn get_rfq_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RfqDetail>> {
        let id = id.to_owned();
        Box::pin(async move {
            Ok(match id.as_str() {
                "rfq-a" => Some(alias_rfq_detail("rfq-a", "Office chairs A", "2027-02-01")),
                "rfq-b" => Some(alias_rfq_detail("rfq-b", "Office chairs B", "2027-03-01")),
                _ => None,
            })
        })
    }
}

struct AliasDeniedFake;

impl SupplyPort for AliasDeniedFake {
    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_rfq<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Rfq>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_bill<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Bill>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn list_products<'a>(&'a self) -> Fut<'a, ProductPage> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn list_reorder_policies<'a>(&'a self) -> Fut<'a, ReorderPage> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn list_warehouses<'a>(&'a self) -> Fut<'a, WarehousePage> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_availability_detail<'a>(
        &'a self,
        _warehouse_id: &'a str,
        _product_id: &'a str,
    ) -> Fut<'a, Option<Availability>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_transfer<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Transfer>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_transit_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TransitDetail>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_landed_cost_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<LandedCostDetail>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_purchase_order_detail<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<PurchaseOrderDetail>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_rfq_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<RfqDetail>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_bill_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<BillDetail>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_stock_count_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<StockCountDetail>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_quality_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<QualityDetail>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn get_movement<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Movement>> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }

    fn list_stock_register<'a>(&'a self) -> Fut<'a, StockRegister> {
        Box::pin(async { Err(SupplyError::Forbidden) })
    }
}

fn collect_alias_texts(out: &mut Vec<String>, mutations: &dioxus::dioxus_vdom::Mutations) {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation};
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.push(value.clone());
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.push(value.clone()),
            _ => {}
        }
    }
}

fn settle_alias(dom: &mut VirtualDom, out: &mut Vec<String>) {
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_alias_texts(out, &mutations);
        if done {
            break;
        }
    }
}

fn render_alias_with(
    port: Arc<dyn SupplyPort>,
    root: fn(AliasNavProps) -> Element,
    gate: Arc<AtomicBool>,
) -> (VirtualDom, Vec<String>) {
    let mut dom = VirtualDom::new_with_props(
        root,
        AliasNavProps {
            port: AliasPort(port),
            holding_slug: "acme".to_owned(),
            gate,
        },
    );
    let mut out = Vec::new();
    collect_alias_texts(&mut out, &dom.rebuild_to_vec());
    settle_alias(&mut dom, &mut out);
    (dom, out)
}

fn render_alias_nav(
    root: fn(AliasNavProps) -> Element,
    gate: Arc<AtomicBool>,
) -> (VirtualDom, Vec<String>) {
    render_alias_with(Arc::new(AliasFake), root, gate)
}

fn render_alias_denied(root: fn(AliasNavProps) -> Element) -> Vec<String> {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, out) = render_alias_with(Arc::new(AliasDeniedFake), root, gate);
    out
}

fn navigate_alias(dom: &mut VirtualDom, gate: &AtomicBool) -> Vec<String> {
    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    let mut out = Vec::new();
    settle_alias(dom, &mut out);
    out
}

fn assert_alias_has(texts: &[String], needle: &str) {
    assert!(
        texts.iter().any(|text| text == needle),
        "missing {needle:?} in {texts:?}"
    );
}

fn assert_alias_lacks(texts: &[String], needle: &str) {
    assert!(
        !texts.iter().any(|text| text == needle),
        "unexpected {needle:?} in {texts:?}"
    );
}

fn alias_lot_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "lot-gone"
    } else {
        "lot-a"
    };
    InventoryLotRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_quality_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "hold-b"
    } else {
        "hold-a"
    };
    QualityHoldRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_movement_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "mov-b"
    } else {
        "mov-a"
    };
    MovementRecordSection(
        props.port.0,
        props.holding_slug,
        id.to_owned(),
        "overview".to_owned(),
    )
}

fn alias_product_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "prod-b"
    } else {
        "prod-a"
    };
    ProductRecordSection(
        props.port.0,
        props.holding_slug,
        id.to_owned(),
        "overview".to_owned(),
    )
}

fn alias_count_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "cnt-b"
    } else {
        "cnt-a"
    };
    StockCountRecordSection(
        props.port.0,
        props.holding_slug,
        id.to_owned(),
        "overview".to_owned(),
    )
}

fn alias_product_record_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "prod-b"
    } else {
        "prod-a"
    };
    ProductRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_reorder_record_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "reorder-b"
    } else {
        "reorder-a"
    };
    ReorderPolicyRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_reorder_section_root(props: AliasNavProps) -> Element {
    ReorderPolicyRecordSection(
        props.port.0,
        props.holding_slug,
        "reorder-a".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_reorder_bogus_section_root(props: AliasNavProps) -> Element {
    ReorderPolicyRecordSection(
        props.port.0,
        props.holding_slug,
        "reorder-a".to_owned(),
        "history".to_owned(),
    )
}

fn alias_stock_position_nav_root(props: AliasNavProps) -> Element {
    let product_id = if props.gate.load(Ordering::Relaxed) {
        "prod-b"
    } else {
        "prod-a"
    };
    StockPositionRecord(
        props.port.0,
        props.holding_slug,
        "wh1".to_owned(),
        product_id.to_owned(),
    )
}

fn alias_stock_position_section_root(props: AliasNavProps) -> Element {
    StockPositionRecordSection(
        props.port.0,
        props.holding_slug,
        "wh1".to_owned(),
        "prod-a".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_stock_position_bogus_section_root(props: AliasNavProps) -> Element {
    StockPositionRecordSection(
        props.port.0,
        props.holding_slug,
        "wh1".to_owned(),
        "prod-a".to_owned(),
        "history".to_owned(),
    )
}

fn alias_warehouse_record_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "wh-b"
    } else {
        "wh-a"
    };
    WarehouseRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_warehouse_section_root(props: AliasNavProps) -> Element {
    WarehouseRecordSection(
        props.port.0,
        props.holding_slug,
        "wh-a".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_warehouse_bogus_section_root(props: AliasNavProps) -> Element {
    WarehouseRecordSection(
        props.port.0,
        props.holding_slug,
        "wh-a".to_owned(),
        "history".to_owned(),
    )
}

fn alias_transfer_record_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "tr-b"
    } else {
        "tr-a"
    };
    TransferRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_transit_record_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "tn-b"
    } else {
        "tn-a"
    };
    TransitRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_order_record_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "ord-b"
    } else {
        "ord-a"
    };
    PurchaseOrderRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_landed_record_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "lc-b"
    } else {
        "lc-a"
    };
    LandedCostRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_landed_section_root(props: AliasNavProps) -> Element {
    LandedCostRecordSection(
        props.port.0,
        props.holding_slug,
        "lc-a".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_landed_bogus_section_root(props: AliasNavProps) -> Element {
    LandedCostRecordSection(
        props.port.0,
        props.holding_slug,
        "lc-a".to_owned(),
        "history".to_owned(),
    )
}

fn alias_rfq_section_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "rfq-b"
    } else {
        "rfq-a"
    };
    RfqRecordSection(
        props.port.0,
        props.holding_slug,
        id.to_owned(),
        "overview".to_owned(),
    )
}

fn alias_rfq_section_root(props: AliasNavProps) -> Element {
    RfqRecordSection(
        props.port.0,
        props.holding_slug,
        "rfq-a".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_rfq_bogus_section_root(props: AliasNavProps) -> Element {
    RfqRecordSection(
        props.port.0,
        props.holding_slug,
        "rfq-a".to_owned(),
        "history".to_owned(),
    )
}

#[test]
fn inventory_lot_record_shows_identity_and_navigation_drops_stale_lot() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_lot_nav_root, gate.clone());
    assert_alias_has(&initial, "LOT-A");
    assert_alias_has(&initial, "SKU-A");
    assert_alias_has(&initial, "Counts at this warehouse");
    assert_alias_has(&initial, "SC-9");
    assert_alias_lacks(&initial, "Inventory lot not found");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "Inventory lot not found");
    assert_alias_lacks(&navigated, "LOT-A");
    assert_alias_lacks(&navigated, "SKU-A");
    assert_alias_lacks(&navigated, "SC-9");
}

#[test]
fn quality_hold_record_navigation_drops_stale_hold() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_quality_nav_root, gate.clone());
    assert_alias_has(&initial, "Held gadget A");
    assert_alias_has(&initial, "Damaged A");
    assert_alias_lacks(&initial, "Held gadget B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "Held gadget B");
    assert_alias_has(&navigated, "Damaged B");
    assert_alias_lacks(&navigated, "Held gadget A");
    assert_alias_lacks(&navigated, "Damaged A");
}

#[test]
fn movement_record_section_navigation_drops_stale_movement() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_movement_nav_root, gate.clone());
    assert_alias_has(&initial, "PO-A");
    assert_alias_has(&initial, "SKU-MA");
    assert_alias_lacks(&initial, "PO-B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "PO-B");
    assert_alias_has(&navigated, "SKU-MB");
    assert_alias_lacks(&navigated, "PO-A");
    assert_alias_lacks(&navigated, "SKU-MA");
}

#[test]
fn product_record_section_navigation_drops_stale_product() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_product_nav_root, gate.clone());
    assert_alias_has(&initial, "Gauge A");
    assert_alias_has(&initial, "SKU-GA");
    assert_alias_lacks(&initial, "Gauge B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "Gauge B");
    assert_alias_has(&navigated, "SKU-GB");
    assert_alias_lacks(&navigated, "Gauge A");
    assert_alias_lacks(&navigated, "SKU-GA");
}

#[test]
fn stock_count_record_section_navigation_drops_stale_count() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_count_nav_root, gate.clone());
    assert_alias_has(&initial, "SC-A");
    assert_alias_has(&initial, "Chairs");
    assert_alias_lacks(&initial, "SC-B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "SC-B");
    assert_alias_lacks(&navigated, "SC-A");
}

#[test]
fn product_record_navigation_drops_stale_product_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_product_record_nav_root, gate.clone());
    assert_alias_has(&initial, "Gauge A");
    assert_alias_has(&initial, "SKU-GA");
    assert_alias_lacks(&initial, "Gauge B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "Gauge B");
    assert_alias_has(&navigated, "SKU-GB");
    assert_alias_lacks(&navigated, "Gauge A");
    assert_alias_lacks(&navigated, "SKU-GA");
    let denied = render_alias_denied(alias_product_record_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "Gauge A");
    assert_alias_lacks(&denied, "SKU-GA");
}

#[test]
fn reorder_policy_record_navigation_drops_stale_policy_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_reorder_record_nav_root, gate.clone());
    assert_alias_has(&initial, "SKU-RA · Widget A");
    assert_alias_has(&initial, "Current point");
    assert_alias_lacks(&initial, "SKU-RB · Widget B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "SKU-RB · Widget B");
    assert_alias_lacks(&navigated, "SKU-RA · Widget A");
    let denied = render_alias_denied(alias_reorder_record_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "SKU-RA · Widget A");
    assert_alias_lacks(&denied, "Current point");
}

#[test]
fn reorder_policy_record_section_shows_overview_and_bogus_section_is_safe() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, overview) = render_alias_nav(alias_reorder_section_root, gate.clone());
    assert_alias_has(&overview, "SKU-RA · Widget A");
    assert_alias_has(&overview, "Current point");
    assert_alias_lacks(&overview, "Reorder policy section not found");
    let (_dom, bogus) = render_alias_nav(alias_reorder_bogus_section_root, gate.clone());
    assert_alias_has(&bogus, "Reorder policy section not found");
    assert_alias_lacks(&bogus, "SKU-RA · Widget A");
    assert_alias_lacks(&bogus, "Current point");
    let denied = render_alias_denied(alias_reorder_section_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "SKU-RA · Widget A");
}

#[test]
fn stock_position_record_navigation_drops_stale_position_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_stock_position_nav_root, gate.clone());
    assert_alias_has(&initial, "SKU-SA");
    assert_alias_has(&initial, "Gauge A");
    assert_alias_lacks(&initial, "SKU-SB");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "SKU-SB");
    assert_alias_has(&navigated, "Gauge B");
    assert_alias_lacks(&navigated, "SKU-SA");
    assert_alias_lacks(&navigated, "Gauge A");
    let denied = render_alias_denied(alias_stock_position_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "SKU-SA");
    assert_alias_lacks(&denied, "Gauge A");
}

#[test]
fn stock_position_record_section_shows_overview_and_bogus_section_is_safe() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, overview) = render_alias_nav(alias_stock_position_section_root, gate.clone());
    assert_alias_has(&overview, "SKU-SA");
    assert_alias_has(&overview, "Available");
    assert_alias_lacks(&overview, "Stock position section not found");
    let (_dom, bogus) = render_alias_nav(alias_stock_position_bogus_section_root, gate.clone());
    assert_alias_has(&bogus, "Stock position section not found");
    assert_alias_lacks(&bogus, "SKU-SA");
    assert_alias_lacks(&bogus, "Available");
    let denied = render_alias_denied(alias_stock_position_section_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "SKU-SA");
    assert_alias_lacks(&denied, "Available");
}

#[test]
fn warehouse_record_navigation_drops_stale_warehouse_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_warehouse_record_nav_root, gate.clone());
    assert_alias_has(&initial, "WH-A");
    assert_alias_has(&initial, "Depot A");
    assert_alias_lacks(&initial, "WH-B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "WH-B");
    assert_alias_has(&navigated, "Depot B");
    assert_alias_lacks(&navigated, "WH-A");
    assert_alias_lacks(&navigated, "Depot A");
    let denied = render_alias_denied(alias_warehouse_record_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "WH-A");
    assert_alias_lacks(&denied, "Depot A");
}

#[test]
fn warehouse_record_section_shows_overview_and_bogus_section_is_safe() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, overview) = render_alias_nav(alias_warehouse_section_root, gate.clone());
    assert_alias_has(&overview, "WH-A");
    assert_alias_has(&overview, "Depot A");
    assert_alias_lacks(&overview, "Warehouse section not found");
    let (_dom, bogus) = render_alias_nav(alias_warehouse_bogus_section_root, gate.clone());
    assert_alias_has(&bogus, "Warehouse section not found");
    assert_alias_lacks(&bogus, "Warehouse not found");
    assert_alias_lacks(&bogus, "WH-A");
    assert_alias_lacks(&bogus, "Depot A");
    let denied = render_alias_denied(alias_warehouse_section_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "WH-A");
}

#[test]
fn transfer_record_navigation_drops_stale_transfer_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_transfer_record_nav_root, gate.clone());
    assert_alias_has(&initial, "TR-A");
    assert_alias_has(&initial, "Rebalance A");
    assert_alias_lacks(&initial, "TR-B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "TR-B");
    assert_alias_has(&navigated, "Rebalance B");
    assert_alias_lacks(&navigated, "TR-A");
    assert_alias_lacks(&navigated, "Rebalance A");
    let denied = render_alias_denied(alias_transfer_record_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "TR-A");
    assert_alias_lacks(&denied, "Rebalance A");
}

#[test]
fn transit_record_navigation_drops_stale_transit_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_transit_record_nav_root, gate.clone());
    assert_alias_has(&initial, "TNT-A");
    assert_alias_has(&initial, "Main A → Branch A");
    assert_alias_has(&initial, "TRK-A");
    assert_alias_has(&initial, "Transport lines");
    assert_alias_has(&initial, "SKU-TA · Widget A");
    assert_alias_has(&initial, "Lots and serials");
    assert_alias_lacks(&initial, "TNT-B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "TNT-B");
    assert_alias_has(&navigated, "Main B → Branch B");
    assert_alias_has(&navigated, "SKU-TB · Widget B");
    assert_alias_lacks(&navigated, "TNT-A");
    assert_alias_lacks(&navigated, "Main A → Branch A");
    assert_alias_lacks(&navigated, "TRK-A");
    assert_alias_lacks(&navigated, "SKU-TA · Widget A");
    let denied = render_alias_denied(alias_transit_record_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "TNT-A");
    assert_alias_lacks(&denied, "Transport lines");
    assert_alias_lacks(&denied, "SKU-TA · Widget A");
}

#[test]
fn purchase_order_record_navigation_drops_stale_order_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_order_record_nav_root, gate.clone());
    assert_alias_has(&initial, "PO-A");
    assert_alias_has(&initial, "Supplier A");
    assert_alias_has(&initial, "Lines");
    assert_alias_has(&initial, "Crates A");
    assert_alias_lacks(&initial, "PO-B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "PO-B");
    assert_alias_has(&navigated, "Supplier B");
    assert_alias_has(&navigated, "Crates B");
    assert_alias_lacks(&navigated, "PO-A");
    assert_alias_lacks(&navigated, "Supplier A");
    assert_alias_lacks(&navigated, "Crates A");
    let denied = render_alias_denied(alias_order_record_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "PO-A");
    assert_alias_lacks(&denied, "Supplier A");
    assert_alias_lacks(&denied, "Crates A");
}

#[test]
fn landed_cost_record_navigation_drops_stale_cost_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_landed_record_nav_root, gate.clone());
    assert_alias_has(&initial, "LC-A");
    assert_alias_has(&initial, "PO-LA");
    assert_alias_has(&initial, "Freight A");
    assert_alias_has(&initial, "Allocation");
    assert_alias_has(&initial, "Chairs A");
    assert_alias_has(&initial, "Audit history");
    assert_alias_has(&initial, "Freight received A");
    assert_alias_lacks(&initial, "LC-B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "LC-B");
    assert_alias_has(&navigated, "PO-LB");
    assert_alias_has(&navigated, "Freight B");
    assert_alias_has(&navigated, "Chairs B");
    assert_alias_has(&navigated, "Freight received B");
    assert_alias_lacks(&navigated, "LC-A");
    assert_alias_lacks(&navigated, "PO-LA");
    assert_alias_lacks(&navigated, "Freight A");
    assert_alias_lacks(&navigated, "Chairs A");
    assert_alias_lacks(&navigated, "Freight received A");
    let denied = render_alias_denied(alias_landed_record_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "LC-A");
    assert_alias_lacks(&denied, "Freight A");
    assert_alias_lacks(&denied, "Allocation");
}

#[test]
fn landed_cost_record_section_shows_overview_and_bogus_section_is_safe() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, overview) = render_alias_nav(alias_landed_section_root, gate.clone());
    assert_alias_has(&overview, "LC-A");
    assert_alias_has(&overview, "Freight A");
    assert_alias_has(&overview, "Allocation");
    assert_alias_lacks(&overview, "Landed cost section not found");
    let (_dom, bogus) = render_alias_nav(alias_landed_bogus_section_root, gate.clone());
    assert_alias_has(&bogus, "Landed cost section not found");
    assert_alias_lacks(&bogus, "LC-A");
    assert_alias_lacks(&bogus, "Allocation");
    let denied = render_alias_denied(alias_landed_section_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "LC-A");
    assert_alias_lacks(&denied, "Allocation");
}

#[test]
fn rfq_record_section_navigation_drops_stale_request_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_rfq_section_nav_root, gate.clone());
    assert_alias_has(&initial, "Office chairs A");
    assert_alias_has(&initial, "collecting");
    assert_alias_has(&initial, "2027-02-01");
    assert_alias_lacks(&initial, "Office chairs B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "Office chairs B");
    assert_alias_has(&navigated, "2027-03-01");
    assert_alias_lacks(&navigated, "Office chairs A");
    assert_alias_lacks(&navigated, "2027-02-01");
    let denied = render_alias_denied(alias_rfq_section_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "Office chairs A");
    assert_alias_lacks(&denied, "2027-02-01");
}

#[test]
fn rfq_record_section_shows_overview_and_bogus_section_is_safe() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, overview) = render_alias_nav(alias_rfq_section_root, gate.clone());
    assert_alias_has(&overview, "Office chairs A");
    assert_alias_has(&overview, "collecting");
    assert_alias_lacks(&overview, "Request for quotation section not found");
    let (_dom, bogus) = render_alias_nav(alias_rfq_bogus_section_root, gate.clone());
    assert_alias_has(&bogus, "Request for quotation section not found");
    assert_alias_lacks(&bogus, "Office chairs A");
    assert_alias_lacks(&bogus, "collecting");
    let denied = render_alias_denied(alias_rfq_section_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "Office chairs A");
}

fn alias_bill_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "bill-b"
    } else {
        "bill-a"
    };
    BillRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_bill_section_root(props: AliasNavProps) -> Element {
    BillRecordSection(
        props.port.0,
        props.holding_slug,
        "bill-a".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_bill_bogus_section_root(props: AliasNavProps) -> Element {
    BillRecordSection(
        props.port.0,
        props.holding_slug,
        "bill-a".to_owned(),
        "history".to_owned(),
    )
}

fn alias_rfq_record_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "rfq-b"
    } else {
        "rfq-a"
    };
    RfqRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_count_record_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "cnt-b"
    } else {
        "cnt-a"
    };
    StockCountRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_count_section_root(props: AliasNavProps) -> Element {
    StockCountRecordSection(
        props.port.0,
        props.holding_slug,
        "cnt-a".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_count_bogus_section_root(props: AliasNavProps) -> Element {
    StockCountRecordSection(
        props.port.0,
        props.holding_slug,
        "cnt-a".to_owned(),
        "history".to_owned(),
    )
}

#[test]
fn bill_record_navigation_drops_stale_bill_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_bill_nav_root, gate.clone());
    assert_alias_has(&initial, "INV-A");
    assert_alias_has(&initial, "Supplier A");
    assert_alias_has(&initial, "PO-BILL-A");
    assert_alias_lacks(&initial, "INV-B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "INV-B");
    assert_alias_has(&navigated, "Supplier B");
    assert_alias_has(&navigated, "PO-BILL-B");
    assert_alias_lacks(&navigated, "INV-A");
    assert_alias_lacks(&navigated, "Supplier A");
    assert_alias_lacks(&navigated, "PO-BILL-A");
    let denied = render_alias_denied(alias_bill_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "INV-A");
    assert_alias_lacks(&denied, "Supplier A");
}

#[test]
fn bill_record_section_shows_overview_and_bogus_section_is_safe() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, overview) = render_alias_nav(alias_bill_section_root, gate.clone());
    assert_alias_has(&overview, "INV-A");
    assert_alias_has(&overview, "Supplier A");
    assert_alias_lacks(&overview, "Supplier bill section not found");
    let (_dom, bogus) = render_alias_nav(alias_bill_bogus_section_root, gate.clone());
    assert_alias_has(&bogus, "Supplier bill section not found");
    assert_alias_lacks(&bogus, "INV-A");
    assert_alias_lacks(&bogus, "Supplier A");
    let denied = render_alias_denied(alias_bill_section_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "INV-A");
    assert_alias_lacks(&denied, "Supplier A");
}

#[test]
fn rfq_record_navigation_drops_stale_request_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_rfq_record_nav_root, gate.clone());
    assert_alias_has(&initial, "Office chairs A");
    assert_alias_has(&initial, "collecting");
    assert_alias_has(&initial, "2027-02-01");
    assert_alias_lacks(&initial, "Office chairs B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "Office chairs B");
    assert_alias_has(&navigated, "2027-03-01");
    assert_alias_lacks(&navigated, "Office chairs A");
    assert_alias_lacks(&navigated, "2027-02-01");
    let denied = render_alias_denied(alias_rfq_record_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "Office chairs A");
    assert_alias_lacks(&denied, "2027-02-01");
}

#[test]
fn stock_count_record_navigation_drops_stale_count_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_count_record_nav_root, gate.clone());
    assert_alias_has(&initial, "SC-A");
    assert_alias_has(&initial, "Chairs");
    assert_alias_has(&initial, "Counted lines");
    assert_alias_lacks(&initial, "SC-B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "SC-B");
    assert_alias_has(&navigated, "Counted lines");
    assert_alias_lacks(&navigated, "SC-A");
    let denied = render_alias_denied(alias_count_record_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "SC-A");
    assert_alias_lacks(&denied, "Chairs");
    assert_alias_lacks(&denied, "Counted lines");
}

#[test]
fn stock_count_record_section_shows_overview_and_bogus_section_is_safe() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, overview) = render_alias_nav(alias_count_section_root, gate.clone());
    assert_alias_has(&overview, "SC-A");
    assert_alias_has(&overview, "Chairs");
    assert_alias_has(&overview, "Counted lines");
    assert_alias_lacks(&overview, "Stock count section not found");
    let (_dom, bogus) = render_alias_nav(alias_count_bogus_section_root, gate.clone());
    assert_alias_has(&bogus, "Stock count section not found");
    assert_alias_lacks(&bogus, "SC-A");
    assert_alias_lacks(&bogus, "Chairs");
    assert_alias_lacks(&bogus, "Counted lines");
    let denied = render_alias_denied(alias_count_section_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "SC-A");
    assert_alias_lacks(&denied, "Counted lines");
}

#[test]
fn quality_hold_record_denied_shows_no_permission() {
    let denied = render_alias_denied(alias_quality_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "Held gadget A");
    assert_alias_lacks(&denied, "Damaged A");
}

#[test]
fn inventory_lot_record_denied_shows_no_permission() {
    let denied = render_alias_denied(alias_lot_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "LOT-A");
    assert_alias_lacks(&denied, "SKU-A");
}

fn alias_movement_record_nav_root(props: AliasNavProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "mov-b"
    } else {
        "mov-a"
    };
    MovementRecord(props.port.0, props.holding_slug, id.to_owned())
}

fn alias_movement_section_root(props: AliasNavProps) -> Element {
    MovementRecordSection(
        props.port.0,
        props.holding_slug,
        "mov-a".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_movement_bogus_section_root(props: AliasNavProps) -> Element {
    MovementRecordSection(
        props.port.0,
        props.holding_slug,
        "mov-a".to_owned(),
        "history".to_owned(),
    )
}

fn alias_product_section_root(props: AliasNavProps) -> Element {
    ProductRecordSection(
        props.port.0,
        props.holding_slug,
        "prod-a".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_product_bogus_section_root(props: AliasNavProps) -> Element {
    ProductRecordSection(
        props.port.0,
        props.holding_slug,
        "prod-a".to_owned(),
        "history".to_owned(),
    )
}

#[test]
fn movement_record_navigation_drops_stale_movement_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (mut dom, initial) = render_alias_nav(alias_movement_record_nav_root, gate.clone());
    assert_alias_has(&initial, "PO-A");
    assert_alias_has(&initial, "SKU-MA");
    assert_alias_lacks(&initial, "PO-B");
    let navigated = navigate_alias(&mut dom, &gate);
    assert_alias_has(&navigated, "PO-B");
    assert_alias_has(&navigated, "SKU-MB");
    assert_alias_lacks(&navigated, "PO-A");
    assert_alias_lacks(&navigated, "SKU-MA");
    let denied = render_alias_denied(alias_movement_record_nav_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "PO-A");
    assert_alias_lacks(&denied, "SKU-MA");
}

#[test]
fn movement_record_section_shows_overview_and_bogus_section_is_safe() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, overview) = render_alias_nav(alias_movement_section_root, gate.clone());
    assert_alias_has(&overview, "PO-A");
    assert_alias_has(&overview, "SKU-MA");
    assert_alias_lacks(&overview, "Inventory movement section not found");
    let (_dom, bogus) = render_alias_nav(alias_movement_bogus_section_root, gate.clone());
    assert_alias_has(&bogus, "Inventory movement section not found");
    assert_alias_lacks(&bogus, "Inventory movement not found");
    assert_alias_lacks(&bogus, "PO-A");
    assert_alias_lacks(&bogus, "SKU-MA");
    let denied = render_alias_denied(alias_movement_section_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "PO-A");
    assert_alias_lacks(&denied, "SKU-MA");
}

#[test]
fn product_record_section_shows_overview_and_bogus_section_is_safe() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, overview) = render_alias_nav(alias_product_section_root, gate.clone());
    assert_alias_has(&overview, "Gauge A");
    assert_alias_has(&overview, "SKU-GA");
    assert_alias_lacks(&overview, "Product section not found");
    let (_dom, bogus) = render_alias_nav(alias_product_bogus_section_root, gate.clone());
    assert_alias_has(&bogus, "Product section not found");
    assert_alias_lacks(&bogus, "Product not found");
    assert_alias_lacks(&bogus, "Gauge A");
    assert_alias_lacks(&bogus, "SKU-GA");
    let denied = render_alias_denied(alias_product_section_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "Gauge A");
    assert_alias_lacks(&denied, "SKU-GA");
}

fn alias_product_list_root(props: AliasNavProps) -> Element {
    ProductList(props.port.0, props.holding_slug)
}

fn alias_movement_default_section_root(props: AliasNavProps) -> Element {
    MovementRecordSection(
        props.port.0,
        props.holding_slug,
        "mov-a".to_owned(),
        String::new(),
    )
}

fn alias_movement_gone_root(props: AliasNavProps) -> Element {
    MovementRecordSection(
        props.port.0,
        props.holding_slug,
        "mov-gone".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_warehouse_default_section_root(props: AliasNavProps) -> Element {
    WarehouseRecordSection(
        props.port.0,
        props.holding_slug,
        "wh-a".to_owned(),
        String::new(),
    )
}

fn alias_warehouse_gone_root(props: AliasNavProps) -> Element {
    WarehouseRecordSection(
        props.port.0,
        props.holding_slug,
        "wh-gone".to_owned(),
        "overview".to_owned(),
    )
}

fn alias_order_gone_root(props: AliasNavProps) -> Element {
    PurchaseOrderRecord(props.port.0, props.holding_slug, "ord-gone".to_owned())
}

#[test]
fn product_list_shows_rows_and_denied_shows_no_permission() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, listed) = render_alias_nav(alias_product_list_root, gate.clone());
    assert_alias_has(&listed, "Products");
    assert_alias_has(&listed, "Gauge A");
    assert_alias_has(&listed, "SKU-GA · active");
    assert_alias_has(&listed, "12.50 THB");
    assert_alias_has(&listed, "Gauge B");
    assert_alias_has(&listed, "SKU-GB · active");
    assert_alias_lacks(&listed, "No products yet");
    assert_alias_lacks(&listed, "No permission");
    let denied = render_alias_denied(alias_product_list_root);
    assert_alias_has(&denied, "No permission");
    assert_alias_lacks(&denied, "Gauge A");
    assert_alias_lacks(&denied, "SKU-GA · active");
    assert_alias_lacks(&denied, "12.50 THB");
}

#[test]
fn movement_record_default_section_shows_record_and_missing_id_is_not_found() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, shown) = render_alias_nav(alias_movement_default_section_root, gate.clone());
    assert_alias_has(&shown, "PO-A");
    assert_alias_has(&shown, "SKU-MA");
    assert_alias_lacks(&shown, "Inventory movement section not found");
    let (_dom, gone) = render_alias_nav(alias_movement_gone_root, gate.clone());
    assert_alias_has(&gone, "Inventory movement not found");
    assert_alias_lacks(&gone, "Inventory movement section not found");
    assert_alias_lacks(&gone, "PO-A");
    assert_alias_lacks(&gone, "SKU-MA");
}

#[test]
fn warehouse_record_default_section_shows_record_and_missing_id_is_not_found() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, shown) = render_alias_nav(alias_warehouse_default_section_root, gate.clone());
    assert_alias_has(&shown, "WH-A");
    assert_alias_has(&shown, "Depot A");
    assert_alias_lacks(&shown, "Warehouse section not found");
    let (_dom, gone) = render_alias_nav(alias_warehouse_gone_root, gate.clone());
    assert_alias_has(&gone, "Warehouse not found");
    assert_alias_lacks(&gone, "Warehouse section not found");
    assert_alias_lacks(&gone, "WH-A");
    assert_alias_lacks(&gone, "Depot A");
}

#[test]
fn purchase_order_record_missing_id_is_not_found() {
    let gate = Arc::new(AtomicBool::new(false));
    let (_dom, gone) = render_alias_nav(alias_order_gone_root, gate.clone());
    assert_alias_has(&gone, "Purchase order not found");
    assert_alias_lacks(&gone, "PO-A");
    assert_alias_lacks(&gone, "Supplier A");
    assert_alias_lacks(&gone, "Lines");
}

#[derive(Clone)]
struct PartyRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    rows: Arc<Mutex<Vec<serde_json::Value>>>,
    receipts: Arc<Mutex<Vec<(String, String, i64)>>>,
    denied: Arc<Mutex<bool>>,
}

impl PartyRec {
    fn new() -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            rows: Arc::new(Mutex::new(Vec::new())),
            receipts: Arc::new(Mutex::new(Vec::new())),
            denied: Arc::new(Mutex::new(false)),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }

    fn deny(&self, value: bool) {
        *self.denied.lock().expect("denied lock") = value;
    }
}

fn party_credit_minor(text: &str) -> i64 {
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (text, ""),
    };
    let mut minor = whole.parse::<i64>().unwrap_or(0) * 100;
    let mut digits = fraction.to_owned();
    while digits.len() < 2 {
        digits.push('0');
    }
    digits.truncate(2);
    minor += digits.parse::<i64>().unwrap_or(0);
    minor
}

fn party_row(id: &str, body: &serde_json::Value, version: i64) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "kind": "supplier",
        "code": body["code"],
        "name": body["name"],
        "currency": "THB",
        "status": body["status"],
        "version": version,
        "payment_terms_days": body["paymentTermsDays"],
        "credit_limit_minor": party_credit_minor(body["creditLimit"].as_str().unwrap_or("0")),
        "notification_email": body["notificationEmail"],
        "notification_consent": body["notificationConsent"],
    })
}

impl Transport for PartyRec {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        if !url.ends_with("/commerce") {
            return Err("unexpected get".to_owned());
        }
        let rows = self.rows.lock().expect("rows lock").clone();
        let body = serde_json::json!({
            "data": {
                "orders": [],
                "parties": rows,
                "products": [],
                "warehouses": [],
                "currency": "THB",
            }
        })
        .to_string();
        Ok(TransportResponse { status: 200, body })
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
        if *self.denied.lock().expect("denied lock") {
            let body = "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Your selected role does not grant this permission.\"}}".to_owned();
            return Ok(TransportResponse { status: 403, body });
        }
        let key = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
            .map(|(_, value)| value.clone())
            .expect("idempotency key");
        let seen = self
            .receipts
            .lock()
            .expect("receipts lock")
            .iter()
            .find(|(seen_key, _, _)| seen_key == &key)
            .map(|(_, id, version)| (id.clone(), *version));
        if let Some((id, version)) = seen {
            let body = serde_json::json!({"data": {"id": id, "version": version}}).to_string();
            return Ok(TransportResponse { status: 200, body });
        }
        let sent: serde_json::Value = serde_json::from_str(body).expect("party body json");
        let create = url.ends_with("/commerce/parties");
        let id = if create {
            format!("parties-{key}")
        } else {
            url.rsplit('/').next().expect("party id").to_owned()
        };
        let mut rows = self.rows.lock().expect("rows lock");
        let version = if create {
            rows.push(party_row(&id, &sent, 1));
            1
        } else {
            let row = rows
                .iter_mut()
                .find(|row| row["id"].as_str() == Some(id.as_str()))
                .expect("stored party");
            if row["version"] != sent["expectedVersion"] {
                let body = "{\"error\":{\"code\":\"VERSION_CONFLICT\",\"message\":\"The master record changed. Refresh and try again.\"}}".to_owned();
                return Ok(TransportResponse { status: 409, body });
            }
            let version = row["version"].as_i64().expect("stored version") + 1;
            *row = party_row(&id, &sent, version);
            version
        };
        self.receipts
            .lock()
            .expect("receipts lock")
            .push((key, id.clone(), version));
        let body = serde_json::json!({"data": {"id": id, "version": version}}).to_string();
        Ok(TransportResponse { status: 200, body })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("unexpected patch".to_owned())
    }
}

fn party_http(transport: PartyRec) -> HttpSupplyPort<PartyRec> {
    HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

fn supplier_save_input() -> SupplierSaveInput {
    SupplierSaveInput {
        code: "SUP-9".to_owned(),
        name: "Acme Supply".to_owned(),
        payment_terms_days: 45,
        credit_limit: "2500.50".to_owned(),
        status: "active".to_owned(),
        notification_email: "ap@acme.co".to_owned(),
        notification_consent: "granted".to_owned(),
        expected_version: None,
    }
}

fn stored_supplier(id: &str, version: i64, payment_terms_days: i64) -> Supplier {
    Supplier {
        id: id.to_owned(),
        code: "SUP-9".to_owned(),
        name: "Acme Supply".to_owned(),
        currency: "THB".to_owned(),
        status: "active".to_owned(),
        version,
        payment_terms_days,
        credit_limit_minor: 250050,
        notification_email: "ap@acme.co".to_owned(),
        notification_consent: "granted".to_owned(),
    }
}

#[test]
fn http_save_supplier_round_trip_and_replay_keeps_retry_key() {
    let key = "supply-supplier-0123456789abcdef0123456789abcdef-1";
    let want_id = format!("parties-{key}");
    let rec = PartyRec::new();
    let port = party_http(rec.clone());
    let input = supplier_save_input();
    let created = run(port.save_supplier(None, &input, key)).expect("create supplier");
    assert_eq!(created.id, want_id);
    assert_eq!(created.version, 1);
    let listed = run(port.list_suppliers()).expect("list suppliers");
    assert_eq!(listed.items, vec![stored_supplier(&want_id, 1, 45)]);
    let replayed = run(port.save_supplier(None, &input, key)).expect("replay supplier");
    assert_eq!(replayed, created);
    let relisted = run(port.list_suppliers()).expect("relist suppliers");
    assert_eq!(relisted.items, vec![stored_supplier(&want_id, 1, 45)]);
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].1.ends_with("/commerce/parties"), "{}", calls[0].1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    assert_eq!(calls[1].0, "GET");
    assert!(calls[1].1.ends_with("/commerce"), "{}", calls[1].1);
    assert_eq!(calls[2].0, calls[0].0);
    assert_eq!(calls[2].1, calls[0].1);
    assert_eq!(header(&calls[2].2, "idempotency-key"), Some(key));
    assert_eq!(posted_body(&calls[0])["creditLimit"], "2500.50");
    assert_eq!(posted_body(&calls[2])["creditLimit"], "2500.50");
}

#[test]
fn http_save_supplier_stale_and_denied_keep_retry_key() {
    let key = "supply-supplier-0123456789abcdef0123456789abcdef-1";
    let want_id = format!("parties-{key}");
    let rec = PartyRec::new();
    let port = party_http(rec.clone());
    let input = supplier_save_input();
    rec.deny(true);
    assert_eq!(
        run(port.save_supplier(None, &input, key)),
        Err(SupplyError::Forbidden)
    );
    assert!(run(port.list_suppliers())
        .expect("list after denied")
        .items
        .is_empty());
    rec.deny(false);
    let created = run(port.save_supplier(None, &input, key)).expect("retry denied save");
    assert_eq!(created.id, want_id);
    assert_eq!(created.version, 1);
    let mut revise = input.clone();
    revise.payment_terms_days = 60;
    revise.expected_version = Some(1);
    let revise_key = "supply-supplier-0123456789abcdef0123456789abcdef-2";
    let revised = run(port.save_supplier(Some(&want_id), &revise, revise_key))
        .expect("revise supplier");
    assert_eq!(revised.version, 2);
    assert_eq!(
        run(port.list_suppliers()).expect("list revised").items,
        vec![stored_supplier(&want_id, 2, 60)]
    );
    let stale_key = "supply-supplier-0123456789abcdef0123456789abcdef-3";
    assert_eq!(
        run(port.save_supplier(Some(&want_id), &revise, stale_key)),
        Err(SupplyError::Conflict {
            code: Some("VERSION_CONFLICT".to_owned()),
            message: "The master record changed. Refresh and try again.".to_owned(),
        })
    );
    let mut local_stale = revise.clone();
    local_stale.expected_version = Some(0);
    let calls_before = rec.calls().len();
    assert_eq!(
        run(port.save_supplier(Some(&want_id), &local_stale, stale_key)),
        Err(SupplyError::Invalid(
            "Refresh the supplier before saving.".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), calls_before);
    assert_eq!(
        run(port.list_suppliers()).expect("list after stale").items,
        vec![stored_supplier(&want_id, 2, 60)]
    );
    let calls = rec.calls();
    let posts: Vec<_> = calls
        .iter()
        .filter(|call| call.0.starts_with("POST "))
        .collect();
    assert_eq!(posts.len(), 4);
    assert_eq!(header(&posts[0].2, "idempotency-key"), Some(key));
    assert_eq!(header(&posts[1].2, "idempotency-key"), Some(key));
    assert_eq!(header(&posts[2].2, "idempotency-key"), Some(revise_key));
    assert_eq!(header(&posts[3].2, "idempotency-key"), Some(stale_key));
    assert!(
        posts[2].1.ends_with(&format!("/commerce/parties/{want_id}")),
        "{}",
        posts[2].1
    );
}

#[test]
fn http_initialize_posting_setup_forbidden_on_read_and_write() {
    let key = "supply-posting-0123456789abcdef0123456789abcdef-2";
    let context_key = "a".repeat(64);
    let input = PostingSetupInput {
        context_key: context_key.clone(),
        chart_id: "chart-1".to_owned(),
        currency: "THB".to_owned(),
        reason: "Initial company setup".to_owned(),
        receivable_account_id: "a1".to_owned(),
        payable_account_id: "a2".to_owned(),
        revenue_account_id: "a3".to_owned(),
        inventory_account_id: "a4".to_owned(),
        clearing_account_id: "a5".to_owned(),
        cogs_account_id: "a6".to_owned(),
        input_tax_account_id: "a7".to_owned(),
        output_tax_account_id: "a8".to_owned(),
        cash_account_id: "a9".to_owned(),
    };
    let denied_body = "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}";
    let read_rec = Rec::new(403, denied_body);
    let read_port = http(read_rec.clone());
    assert_eq!(
        run(read_port.initialize_posting_setup(&input, key)),
        Err(SupplyError::Forbidden)
    );
    let read_calls = read_rec.calls();
    assert_eq!(read_calls.len(), 1);
    assert_eq!(read_calls[0].0, "GET");
    assert!(
        read_calls[0].1.ends_with("/commerce/posting-setup"),
        "{}",
        read_calls[0].1
    );
    let view_body = serde_json::json!({
        "data": {
            "id": "co1",
            "status": "configured",
            "companyId": "co1",
            "available": true,
            "configured": false,
            "version": 0,
            "canConfigure": true,
            "contextKey": context_key,
            "configuration": null,
            "charts": [{"id": "chart-1", "name": "Main", "baseCurrency": "THB"}],
            "accounts": [{"id": "a1", "chartId": "chart-1", "code": "1100", "name": "Cash", "category": "asset", "currency": "THB", "controlKind": "bank"}],
            "unavailableReason": null,
        }
    })
    .to_string();
    let write_rec = SeqRec::new(vec![(200, view_body), (403, denied_body.to_owned())]);
    let write_port = HttpSupplyPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        write_rec.clone(),
    )
    .with_context(ctx());
    assert_eq!(
        run(write_port.initialize_posting_setup(&input, key)),
        Err(SupplyError::Forbidden)
    );
    let write_calls = write_rec.calls();
    assert_eq!(write_calls.len(), 2);
    assert_eq!(write_calls[0].0, "GET");
    assert!(
        write_calls[1].0.starts_with("POST "),
        "{}",
        write_calls[1].0
    );
    assert!(
        write_calls[1].1.ends_with("/commerce/posting-setup"),
        "{}",
        write_calls[1].1
    );
    assert_eq!(header(&write_calls[1].2, "idempotency-key"), Some(key));
}

#[test]
fn http_cancel_quality_hold_forbidden_for_request_approve_and_reject() {
    let denied_body = "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}";
    for (index, action) in ["request", "approve", "reject"].into_iter().enumerate() {
        let key = format!("supply-quality-cancel-0123456789abcdef0123456789abcdef-{index}");
        let input = QualityCancelInput {
            expected_version: 2,
            action: action.to_owned(),
            reason: "Incorrect hold created in error.".to_owned(),
        };
        let rec = Rec::new(403, denied_body);
        let port = http(rec.clone());
        assert_eq!(
            run(port.cancel_quality_hold("hold-1", &input, &key)),
            Err(SupplyError::Forbidden),
            "{action}"
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "{action}");
        assert!(calls[0].0.starts_with("POST "), "{}", calls[0].0);
        assert!(
            calls[0].1.ends_with("/quality/hold-1/cancel"),
            "{}",
            calls[0].1
        );
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    }
}

fn matrix_denied_body() -> &'static str {
    r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#
}

fn matrix_unauth_body() -> &'static str {
    r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in required."}}"#
}

// ===== GATE A: bill capture =====
// Gate: modules/procurement/server/src/domain/supplier_bill_command.rs:72-75
//   require_permissions(&["finance.write", "commerce.read"])
// Dioxus: products/supply/ui-dioxus/src/screens.rs:7463 BillCaptureJourney,
//   submit screens.rs:7483 p.capture_bill(&input, &key)
#[test]
fn matrix_a1_bill_capture_allow_both_permissions() {
    let key = "supply-capture-0123456789abcdef0123456789abcdef-a1";
    let input = sample_capture_input();
    let rec = Rec::new(200, &format!(r#"{{"data":{{"id":"bill-match-{key}","version":1,"receiptCount":2,"status":null,"matchingMode":null}}}}"#));
    let port = http(rec.clone());
    let receipt = run(port.capture_bill(&input, key)).expect("A1 allow: finance.write+commerce.read");
    assert_eq!(receipt.id, format!("bill-match-{key}"));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(header(&rec.calls()[0].2, "idempotency-key"), Some(key));
}

#[test]
fn matrix_a2_bill_capture_deny_missing_finance_write() {
    let key = "supply-capture-0123456789abcdef0123456789abcdef-a2";
    let input = sample_capture_input();
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    let err = run(port.capture_bill(&input, key)).expect_err("A2 deny missing finance.write");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(capture_replay_held(true, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(header(&rec.calls()[0].2, "idempotency-key"), Some(key));
}

#[test]
fn matrix_a3_bill_capture_deny_missing_commerce_read() {
    let key = "supply-capture-0123456789abcdef0123456789abcdef-a3";
    let input = sample_capture_input();
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    let err = run(port.capture_bill(&input, key)).expect_err("A3 deny missing commerce.read");
    assert_eq!(err, SupplyError::Forbidden);
    assert!(capture_replay_held(true, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn matrix_a4_bill_capture_deny_signed_out() {
    let key = "supply-capture-0123456789abcdef0123456789abcdef-a4";
    let input = sample_capture_input();
    let rec = Rec::new(401, matrix_unauth_body());
    let port = http(rec.clone());
    let err = run(port.capture_bill(&input, key)).expect_err("A4 deny signed-out visitor");
    assert_eq!(err, SupplyError::Unauthorized);
    assert!(capture_replay_held(true, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn matrix_a5_bill_capture_deny_other_holding() {
    let key = "supply-capture-0123456789abcdef0123456789abcdef-a5";
    let input = sample_capture_input();
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    let err = run(port.capture_bill(&input, key)).expect_err("A5 deny other-holding member");
    assert_eq!(err, SupplyError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    assert!(rec.calls()[0].1.contains("/holdings/acme/supplier-bills/capture"));
}

// ===== GATE B: posting setup =====
// Gate: modules/commerce/server/src/adapters/posting-setup.ts:48
//   !hasPermission(actor,'finance.write') -> unavailable(...,'authority-required')
//   (also finance.read, holding scope, no branch/department)
// Dioxus: products/supply/ui-dioxus/src/screens.rs:21361 PostingSetupJourney,
//   submit screens.rs:21386 p.initialize_posting_setup(&input, &key)
fn matrix_posting_input(context_key: &str) -> PostingSetupInput {
    PostingSetupInput {
        context_key: context_key.to_owned(),
        chart_id: "chart-1".to_owned(),
        currency: "THB".to_owned(),
        reason: "Initial company setup".to_owned(),
        receivable_account_id: "a1".to_owned(),
        payable_account_id: "a2".to_owned(),
        revenue_account_id: "a3".to_owned(),
        inventory_account_id: "a4".to_owned(),
        clearing_account_id: "a5".to_owned(),
        cogs_account_id: "a6".to_owned(),
        input_tax_account_id: "a7".to_owned(),
        output_tax_account_id: "a8".to_owned(),
        cash_account_id: "a9".to_owned(),
    }
}

fn matrix_posting_view_body(company: &str, seen_key: &str) -> String {
    serde_json::json!({"data": {"id": company, "status": "configured", "companyId": company, "available": true, "configured": false, "version": 0, "canConfigure": true, "contextKey": seen_key, "configuration": null, "charts": [{"id": "chart-1", "name": "Main", "baseCurrency": "THB"}], "accounts": [{"id": "a1", "chartId": "chart-1", "code": "1100", "name": "Cash", "category": "asset", "currency": "THB", "controlKind": "bank"}], "unavailableReason": null}}).to_string()
}

#[test]
fn matrix_b1_posting_setup_allow_read_and_write() {
    let key = "supply-posting-0123456789abcdef0123456789abcdef-b1";
    let context_key = "a".repeat(64);
    let input = matrix_posting_input(&context_key);
    let receipt_body = serde_json::json!({"data": {"id": "co1", "status": "configured", "version": 1}}).to_string();
    let rec = SeqRec::new(vec![(200, matrix_posting_view_body("co1", &context_key)), (200, receipt_body)]);
    let port = seq_http(rec.clone());
    let receipt = run(port.initialize_posting_setup(&input, key)).expect("B1 allow finance.read+finance.write");
    assert_eq!(receipt.id, "co1");
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(rec.calls()[0].0, "GET");
    assert_eq!(header(&rec.calls()[1].2, "idempotency-key"), Some(key));
}

#[test]
fn matrix_b2_posting_setup_deny_missing_finance_write_on_read() {
    let key = "supply-posting-0123456789abcdef0123456789abcdef-b2";
    let input = matrix_posting_input(&"a".repeat(64));
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    assert_eq!(run(port.initialize_posting_setup(&input, key)), Err(SupplyError::Forbidden));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(rec.calls()[0].0, "GET");
}

#[test]
fn matrix_b3_posting_setup_deny_missing_finance_write_on_write() {
    let key = "supply-posting-0123456789abcdef0123456789abcdef-b3";
    let context_key = "a".repeat(64);
    let input = matrix_posting_input(&context_key);
    let rec = SeqRec::new(vec![(200, matrix_posting_view_body("co1", &context_key)), (403, matrix_denied_body().to_owned())]);
    let port = seq_http(rec.clone());
    assert_eq!(run(port.initialize_posting_setup(&input, key)), Err(SupplyError::Forbidden));
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(header(&rec.calls()[1].2, "idempotency-key"), Some(key));
}

#[test]
fn matrix_b4_posting_setup_deny_missing_finance_read() {
    let key = "supply-posting-0123456789abcdef0123456789abcdef-b4";
    let input = matrix_posting_input(&"a".repeat(64));
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    assert_eq!(run(port.initialize_posting_setup(&input, key)), Err(SupplyError::Forbidden));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn matrix_b5_posting_setup_deny_signed_out() {
    let key = "supply-posting-0123456789abcdef0123456789abcdef-b5";
    let input = matrix_posting_input(&"a".repeat(64));
    let rec = Rec::new(401, matrix_unauth_body());
    let port = http(rec.clone());
    assert_eq!(run(port.initialize_posting_setup(&input, key)), Err(SupplyError::Unauthorized));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn matrix_b6_posting_setup_deny_other_holding_foreign_company() {
    let key = "supply-posting-0123456789abcdef0123456789abcdef-b6";
    let context_key = "a".repeat(64);
    let input = matrix_posting_input(&context_key);
    let rec = Rec::new(200, &matrix_posting_view_body("co-other", &context_key));
    let port = http(rec.clone());
    assert_eq!(run(port.initialize_posting_setup(&input, key)), Err(SupplyError::Unavailable("malformed posting setup".to_owned())));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(rec.calls()[0].0, "GET");
}

// ===== GATE C: quality cancellation REQUEST =====
// Gate: modules/quality/server/src/domain/quality.rs:135
//   Self::Request => "quality.hold"
// Actor facts: modules/quality/server/src/application/quality.rs:513
//   can_hold = actor.can("quality.hold")
// Negative clause: quality.rs:133-137 maps ONLY hold/release; no finance.write.
// Dioxus: products/supply/ui-dioxus/src/screens.rs:17485 QualityJourney,
//   submit screens.rs:18252 p.cancel_quality_hold(&hold_id, &input, &key) [§2.2]
fn matrix_quality_input(action: &str) -> QualityCancelInput {
    QualityCancelInput {
        expected_version: 2,
        action: action.to_owned(),
        reason: "Incorrect hold created in error.".to_owned(),
    }
}

#[test]
fn matrix_c2_quality_request_deny_missing_quality_hold() {
    let key = "supply-quality-cancel-0123456789abcdef0123456789abcdef-c2";
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    assert_eq!(run(port.cancel_quality_hold("hold-1", &matrix_quality_input("request"), key)), Err(SupplyError::Forbidden));
    assert_eq!(rec.calls().len(), 1);
    assert!(rec.calls()[0].1.ends_with("/quality/hold-1/cancel"));
    assert_eq!(header(&rec.calls()[0].2, "idempotency-key"), Some(key));
}

#[test]
fn matrix_c3_quality_request_deny_signed_out() {
    let key = "supply-quality-cancel-0123456789abcdef0123456789abcdef-c3";
    let rec = Rec::new(401, matrix_unauth_body());
    let port = http(rec.clone());
    assert_eq!(run(port.cancel_quality_hold("hold-1", &matrix_quality_input("request"), key)), Err(SupplyError::Unauthorized));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn matrix_c4_quality_request_deny_other_holding() {
    let key = "supply-quality-cancel-0123456789abcdef0123456789abcdef-c4";
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    assert_eq!(run(port.cancel_quality_hold("hold-1", &matrix_quality_input("request"), key)), Err(SupplyError::Forbidden));
    assert_eq!(rec.calls().len(), 1);
}

// C1 POSITIVE CONTROL (no transport stub here): quality.hold WITHOUT
// finance.write must NOT be finance-denied (quality.rs:133-137).
// Transport allow body VERIFY-ON-GRANT (see header). Rendered allow:
// Section R case r_c1_ walks the same clause through Fake (act_error=None).

// ===== GATE D: quality cancellation APPROVE / REJECT =====
// Gate: modules/quality/server/src/domain/quality.rs:136
//   Self::Approve | Self::Reject => "quality.release"
// Actor facts: modules/quality/server/src/application/quality.rs:514,519
//   can_manage_specs/can_release = actor.can("quality.release")
// Same-person: quality_decision_with_same_person (application quality.rs:526);
//   requester==approver and inspector==approver must refuse server-side.
//   Transport records all as 403; PG/server drive OWED to distinguish.
#[test]
fn matrix_d3_quality_approve_deny_missing_quality_release() {
    let key = "supply-quality-cancel-0123456789abcdef0123456789abcdef-d3";
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    assert_eq!(run(port.cancel_quality_hold("hold-1", &matrix_quality_input("approve"), key)), Err(SupplyError::Forbidden));
    assert_eq!(rec.calls().len(), 1);
    assert!(rec.calls()[0].1.ends_with("/quality/hold-1/cancel"));
}

#[test]
fn matrix_d4_quality_reject_deny_missing_quality_release() {
    let key = "supply-quality-cancel-0123456789abcdef0123456789abcdef-d4";
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    assert_eq!(run(port.cancel_quality_hold("hold-1", &matrix_quality_input("reject"), key)), Err(SupplyError::Forbidden));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn matrix_d5_quality_approve_deny_requester_equals_approver() {
    let key = "supply-quality-cancel-0123456789abcdef0123456789abcdef-d5";
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    assert_eq!(run(port.cancel_quality_hold("hold-1", &matrix_quality_input("approve"), key)), Err(SupplyError::Forbidden), "D5 same-person requester==approver (PG drive owed)");
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn matrix_d6_quality_approve_deny_inspector_equals_approver() {
    let key = "supply-quality-cancel-0123456789abcdef0123456789abcdef-d6";
    let rec = Rec::new(403, matrix_denied_body());
    let port = http(rec.clone());
    assert_eq!(run(port.cancel_quality_hold("hold-1", &matrix_quality_input("approve"), key)), Err(SupplyError::Forbidden), "D6 same-person inspector==approver (PG drive owed)");
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn matrix_d7_quality_approve_deny_signed_out_and_other_holding() {
    let key1 = "supply-quality-cancel-0123456789abcdef0123456789abcdef-d7a";
    let rec1 = Rec::new(401, matrix_unauth_body());
    let port1 = http(rec1.clone());
    assert_eq!(run(port1.cancel_quality_hold("hold-1", &matrix_quality_input("approve"), key1)), Err(SupplyError::Unauthorized));
    let key2 = "supply-quality-cancel-0123456789abcdef0123456789abcdef-d7b";
    let rec2 = Rec::new(403, matrix_denied_body());
    let port2 = http(rec2.clone());
    assert_eq!(run(port2.cancel_quality_hold("hold-1", &matrix_quality_input("reject"), key2)), Err(SupplyError::Forbidden));
    assert_eq!(rec1.calls().len(), 1);
    assert_eq!(rec2.calls().len(), 1);
}

// ===== GATE E (SEPARATE — does NOT close .02): held-count dual rule =====
// Rule: docs/status/foundation/delivery/p05-supply.md:96 — Post/Reject need
// BOTH inventory.approve AND quality.release, same company, actor distinct
// from requester/creator/inspector/count-creator/preparer. Server 19/19 at
// 72357a924c recorded (sdoc540:23); settling-candidate proof OWED (§6.5).
// Cases below are transport surfacing ONLY; same-person/wrong-company need
// a server/PG drive. Never tick .02 from this block.

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Transport, TransportResponse};
use erpx_supply_product_ui::port::{
    Bill, BillPage, Fut, HttpSupplyPort, ReqProgressState, ReqProgressStep, RequisitionProgress,
    Rfq, RfqPage, SupplyError, SupplyPort,
};
use erpx_supply_product_ui::screens::{req_progress_summary, req_step_link};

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
    status: u16,
    body: String,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            status,
            body: body.to_owned(),
            seen: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.seen.lock().expect("seen").push(url.to_owned());
        Ok(TransportResponse {
            status: self.status,
            body: self.body.clone(),
        })
    }

    fn post(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("unexpected post".to_owned())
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

fn port(reply: Rec) -> HttpSupplyPort<Rec> {
    HttpSupplyPort::new("https://acme.example.com", "acme", Vec::new(), reply)
}

fn steps_json(hrefs: [&str; 6]) -> String {
    let ids = [
        "approval",
        "sourcing",
        "order",
        "receiving",
        "invoice",
        "payment",
    ];
    let labels = [
        "Request approval",
        "Supplier quotations",
        "Purchase order",
        "Goods receipt",
        "Supplier invoice and posting",
        "Supplier payment",
    ];
    let states = [
        "complete",
        "complete",
        "current",
        "waiting",
        "waiting",
        "waiting",
    ];
    let parts: Vec<String> = (0..6)
        .map(|i| {
            let href = if hrefs[i].is_empty() {
                "null".to_owned()
            } else {
                format!("\"{}\"", hrefs[i])
            };
            format!(
                "{{\"id\":\"{}\",\"label\":\"{}\",\"state\":\"{}\",\"detail\":\"detail-{i}\",\"href\":{href}}}",
                ids[i], labels[i], states[i]
            )
        })
        .collect();
    format!("[{}]", parts.join(","))
}

fn body(can_purchase: bool, can_finance: bool, hrefs: [&str; 6]) -> String {
    format!(
        "{{\"data\":{{\"steps\":{},\"completed\":2,\"total\":6}},\"context\":{{\"userId\":\"user-1\",\"canPurchase\":{can_purchase},\"canFinance\":{can_finance}}}}}",
        steps_json(hrefs)
    )
}

#[test]
fn loads_typed_progress_with_permission_gated_hrefs() {
    let rec = Rec::new(
        200,
        &body(
            true,
            false,
            [
                "",
                "/procurement-rfqs/rfq-1",
                "/commerce/orders/po-1",
                "/commerce/orders/po-1",
                "",
                "",
            ],
        ),
    );
    let seen = rec.seen.clone();
    let got = run(port(rec).get_requisition_progress("req-1"))
        .expect("progress")
        .expect("some progress");
    assert_eq!(
        seen.lock().expect("seen").as_slice(),
        ["https://acme.example.com/api/v1/holdings/acme/procurement/requisitions/req-1/progress"]
    );
    assert!(got.can_purchase && !got.can_finance);
    assert_eq!(got.completed, 2);
    assert_eq!(got.total, 6);
    assert_eq!(got.steps[0].state, ReqProgressState::Complete);
    assert_eq!(got.steps[2].state, ReqProgressState::Current);
    assert_eq!(
        req_step_link(&got.steps[1], &got, "acme"),
        Some("/holdings/acme/purchasing/rfqs/rfq-1".to_owned())
    );
    assert_eq!(
        req_step_link(&got.steps[2], &got, "acme"),
        Some("/holdings/acme/purchasing/orders/po-1".to_owned())
    );
    assert_eq!(req_step_link(&got.steps[4], &got, "acme"), None);
    assert_eq!(req_progress_summary(&got), "2 of 6 stages complete");
}

#[test]
fn req_step_link_rejects_foreign_injection() {
    fn progress(step_id: &str, href: &str) -> RequisitionProgress {
        RequisitionProgress {
            steps: vec![ReqProgressStep {
                id: step_id.to_owned(),
                label: "step".to_owned(),
                state: ReqProgressState::Current,
                detail: "detail".to_owned(),
                href: Some(href.to_owned()),
            }],
            completed: 0,
            total: 1,
            can_purchase: true,
            can_finance: true,
        }
    }
    let ok = progress("sourcing", "/procurement-rfqs/rfq-1");
    assert_eq!(
        req_step_link(&ok.steps[0], &ok, "acme"),
        Some("/holdings/acme/purchasing/rfqs/rfq-1".to_owned())
    );
    for href in [
        "https://evil.example.com/x",
        "//evil.example.com/x",
        "/procurement-rfqs/../../evil",
        "/procurement-rfqs/rfq-1/../evil",
        "/procurement-rfqs/rfq-1/extra",
        "/procurement-rfqs/rfq-1?next=https://evil.example.com",
        "/procurement-rfqs/rfq-1#frag",
        "/procurement-rfqs/%2e%2e%2fevil",
        "/procurement-rfqs/rfq-1\\evil",
        "/commerce/orders/po-1",
        "",
    ] {
        let got = progress("sourcing", href);
        assert_eq!(
            req_step_link(&got.steps[0], &got, "acme"),
            None,
            "expected none for foreign href {href}"
        );
    }
    for slug in [
        "",
        "../evil",
        "acme/evil",
        "acme?next=evil",
        "acme#evil",
        "acme.example.com",
    ] {
        assert_eq!(
            req_step_link(&ok.steps[0], &ok, slug),
            None,
            "expected none for foreign holding slug {slug}"
        );
    }
}

#[test]
fn missing_requisition_is_none_and_other_codes_fail() {
    let missing = "{\"error\":{\"code\":\"PURCHASE_REQUEST_NOT_FOUND\",\"message\":\"missing\"}}";
    let got = run(port(Rec::new(404, missing)).get_requisition_progress("req-1"))
        .expect("not found maps to none");
    assert_eq!(got, None);
    let conflict = "{\"error\":{\"code\":\"WORK_CONTEXT_CHANGED\",\"message\":\"changed\"}}";
    assert!(matches!(
        run(port(Rec::new(409, conflict)).get_requisition_progress("req-1")),
        Err(SupplyError::Conflict { .. })
    ));
    let invalid = "{\"error\":{\"code\":\"PURCHASE_REQUEST_REQUIRED\",\"message\":\"bad\"}}";
    assert!(matches!(
        run(port(Rec::new(422, invalid)).get_requisition_progress("req-1")),
        Err(SupplyError::Invalid(_))
    ));
}

#[test]
fn empty_id_fails_before_transport() {
    let rec = Rec::new(200, &body(true, true, ["", "", "", "", "", ""]));
    let seen = rec.seen.clone();
    assert!(matches!(
        run(port(rec).get_requisition_progress("")),
        Err(SupplyError::Invalid(_))
    ));
    assert!(seen.lock().expect("seen").is_empty());
}

#[test]
fn malformed_progress_is_unavailable() {
    let cases = [
        body(true, true, ["", "", "", "", "", ""]).replace("\"total\":6", "\"total\":5"),
        body(true, true, ["", "", "", "", "", ""]).replace("\"completed\":2", "\"completed\":1"),
        body(false, true, ["", "/procurement-rfqs/rfq-1", "", "", "", ""]),
        body(true, false, ["", "", "", "", "/supplier-bills", ""]),
        body(true, true, ["/nowhere", "", "", "", "", ""]),
        body(true, true, ["", "https://evil.example.com/x", "", "", "", ""]),
        body(true, true, ["", "", "", "", "", ""]).replace("detail-0", ""),
        body(true, true, ["", "", "", "", "", ""]).replace("\"waiting\"", "\"paused\""),
        body(true, true, ["", "", "", "", "", ""]).replace("\"canFinance\":true", "\"canFinance\":\"yes\""),
    ];
    for case in cases {
        assert!(
            matches!(
                run(port(Rec::new(200, &case)).get_requisition_progress("req-1")),
                Err(SupplyError::Unavailable(_))
            ),
            "expected unavailable for {case}"
        );
    }
}

struct Stub {
    progress: Option<RequisitionProgress>,
}

impl SupplyPort for Stub {
    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
        Box::pin(async move { Ok(RfqPage { items: Vec::new() }) })
    }

    fn get_rfq<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Rfq>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
        Box::pin(async move { Ok(BillPage { items: Vec::new() }) })
    }

    fn get_bill<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Bill>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_requisition_progress<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<RequisitionProgress>> {
        let progress = self.progress.clone();
        Box::pin(async move { Ok(progress) })
    }
}

#[test]
fn default_port_reports_progress_unsupported() {
    struct Bare;
    impl SupplyPort for Bare {
        fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
            Box::pin(async move { Ok(RfqPage { items: Vec::new() }) })
        }

        fn get_rfq<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Rfq>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
            Box::pin(async move { Ok(BillPage { items: Vec::new() }) })
        }

        fn get_bill<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Bill>> {
            Box::pin(async move { Ok(None) })
        }
    }
    assert!(matches!(
        run(Bare.get_requisition_progress("req-1")),
        Err(SupplyError::Unavailable(_))
    ));
    let stub: Arc<dyn SupplyPort> = Arc::new(Stub { progress: None });
    assert_eq!(run(stub.get_requisition_progress("req-1")), Ok(None));
}

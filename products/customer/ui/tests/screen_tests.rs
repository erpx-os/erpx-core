use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_customer_product_ui::attachments::{
    AttachmentPort, BytesTransport, EvidenceReservation, HttpAttachmentPort, UPLOAD_MAX_BYTES,
    UploadFile, UploadIntent, UploadView, evidence_create_key, evidence_reserve_key,
    evidence_set_for_upload, evidence_withdraw_key, upload_file_ok, upload_media_type,
    upload_view_for,
};
use erpx_customer_product_ui::booking::{
    BookingPort, GuestInput, HttpBookingPort, RoomSelection, SearchInput,
};
use erpx_customer_product_ui::forms::{
    HttpPublicFormPort, PublicFormConfig, PublicFormError, PublicFormPort, PublicFormSubmission,
};
use erpx_customer_product_ui::legal_portal::{
    HttpLegalPortalPort, LegalPortalPort, share_ready, snapshot_with_preset,
};
use erpx_customer_product_ui::duplicates::{
    DupChangeInput, DupChangeIntent, DupChangeView, DupReceipt, DupRequestInput,
    DupRequestIntent, DupRequestView, DupRow, dup_allowed_actions, dup_change_body,
    dup_change_input_for, dup_change_view_for, dup_evidence_error, dup_pair_error,
    dup_reason_error, dup_request_body, dup_request_view_for,
};
use erpx_customer_product_ui::notes::{NoteChangeInput, NoteCreateInput, note_history};
use erpx_customer_product_ui::portal_enroll::{
    AcceptIntent, AcceptView, HttpPortalEnrollPort, PortalAccept, PortalEnrollPort, PortalSignup,
    SignupIntent, SignupView, accept_view_for, signup_view_for,
};
use erpx_customer_product_ui::port::{
    AckOutcome, Customer, CustomerError, CustomerPage, CustomerPort, Doc, DocPage, Fut,
    HttpCustomerPort, OrgChoice, OrgList, OrgSwitch, SupportEvidenceLink, SupportEvidenceSet,
    TimelineDetail, TimelineItem, TimelinePage,
};
use erpx_customer_product_ui::quick_access::{
    QuickAccess, QuickIntent, QuickView, pin_id_of, pins_dirty, quick_view_for, toggle_pin,
};
use erpx_customer_product_ui::public_route::PublicRoute;
use erpx_customer_product_ui::screens::{
    AckIntent, AckView, EvidenceIntent, EvidenceView, OrgIntent, OrgView, Pick, SupportIntent,
    SupportView, ack_view_for, acknowledgeable, customer_rows, doc_rows, definitive_rejection,
    error_line,
    evidence_bindable, evidence_label, evidence_view_for, find_customer, find_doc, org_changed,
    org_view_for, pick_customer, pick_doc, refreshable, retryable, selected_labels,
    support_note_error,
    support_view_for, supportable, timeline_rows, toggle_set,
};
use erpx_customer_product_ui::tickets::{
    HttpTicketPort, SharedFile, Ticket, TicketPort, TicketResponse,
};
use serde_json::Value;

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
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    reply: Arc<Result<(u16, String), String>>,
    queue: Arc<Mutex<VecDeque<(u16, String)>>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            queue: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
            queue: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    fn queued(replies: &[(u16, &str)]) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err("no reply queued".to_owned())),
            queue: Arc::new(Mutex::new(
                replies
                    .iter()
                    .map(|(status, body)| (*status, body.to_string()))
                    .collect(),
            )),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }

    fn next(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            method.to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        if let Some((status, reply)) = self.queue.lock().expect("queue lock").pop_front() {
            return Ok(TransportResponse {
                status,
                body: reply,
            });
        }
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.next("GET", url, headers, "")
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.next("POST", url, headers, body)
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.next("PATCH", url, headers, body)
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
                fulfillments: Vec::new(),
                pending_refunds: Vec::new(),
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
    assert!(definitive_rejection(&CustomerError::NotFound));
    assert!(definitive_rejection(&CustomerError::Conflict(
        "busy".to_owned()
    )));
    assert!(definitive_rejection(&CustomerError::Invalid(
        "stale".to_owned()
    )));
    assert!(!definitive_rejection(&CustomerError::Unauthorized));
    assert!(!definitive_rejection(&CustomerError::Unavailable(
        "down".to_owned()
    )));
    assert!(refreshable(&CustomerError::NotFound));
    assert!(refreshable(&CustomerError::Unauthorized));
    assert!(!refreshable(&CustomerError::Unavailable("down".to_owned())));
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
        r#"{"data":{"items":[{"binding_id":"b1","binding_version":1,"order_id":"o1","number":"INV-9","kind":"invoice","state":"shared","due_date":"2026-01-15","currency":"THB","sharedFiles":[]}]}}"#,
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
        r#"{"data":{"customer":{"id":"c1","name":"Acme","code":"ACM-1"},"items":[{"id":"order:o1","source_id":"o1","source_type":"order","title":"Order 1001","status":"fulfilled","version":2,"at":1700000000000,"href":"/orders/o1"}],"hasMore":true,"nextCursor":"eyJzY29wZSI6IltcImNvMVwiLFwiYmtrXCIsbnVsbCxcImMxXCJdIiwiYXQiOjE3MDAwMDAwMDAwMDAsImlkIjoib3JkZXI6bzEifQ","coverage":["orders"],"limitations":"Visible history only"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_customer_page("c1", Some("cur/1"))).expect("detail page");
    let detail = got.expect("some detail");
    assert_eq!(detail.customer.name, "Acme");
    assert_eq!(detail.items.len(), 1);
    assert!(detail.has_more);
    assert_eq!(
        detail.next_cursor.as_deref(),
        Some("eyJzY29wZSI6IltcImNvMVwiLFwiYmtrXCIsbnVsbCxcImMxXCJdIiwiYXQiOjE3MDAwMDAwMDAwMDAsImlkIjoib3JkZXI6bzEifQ")
    );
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
fn http_get_customer_page_malformed_cursor_is_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"customer":{"id":"c1","name":"Acme","code":"ACM-1"},"items":[{"id":"order:o1","source_id":"o1","source_type":"order","title":"Order 1001","status":"fulfilled","version":2,"at":1700000000000,"href":"/orders/o1"}],"hasMore":true,"nextCursor":"cur2","coverage":["orders"],"limitations":"Visible history only"},"context":{}}"#,
    ));
    let err = run(port.get_customer_page("c1", None)).expect_err("malformed cursor must fail");
    assert_eq!(
        err,
        CustomerError::Unavailable("invalid customer timeline".to_owned())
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
        fulfillments: Vec::new(),
        pending_refunds: Vec::new(),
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
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ack-1","bindingId":"b1","orderId":"o1","action":"request_support","status":"recorded","createdAt":1700000000000}}"#,
    );
    let port = http(rec.clone());
    let outcome = run(port.request_support(&doc, &"ก".repeat(500), "support-key-0001"))
        .expect("500 scalars must pass validation and reach transport");
    assert_eq!(outcome.action, "request_support");
    assert_eq!(outcome.binding_id, "b1");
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

fn preload_actor_port(rec: Rec, replacement: &Option<String>) -> HttpCustomerPort<Rec> {
    let port = HttpCustomerPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "origin".to_owned(),
                "https://acme.jesadakorn.com".to_owned(),
            ),
            (
                "X-ERPX-Context-User".to_owned(),
                "stale-actor-7f3a".to_owned(),
            ),
        ],
        rec,
    )
    .with_context(ctx());
    match replacement {
        Some(user_id) => port.with_context_user(user_id.as_str()),
        None => port,
    }
}

fn assert_no_actor(headers: &[(String, String)]) {
    assert_eq!(header_count(headers, "x-erpx-context-user"), 0);
    assert_eq!(header(headers, "x-erpx-context-user"), None);
}

fn assert_actor(headers: &[(String, String)], want: &str) {
    assert_eq!(header_count(headers, "x-erpx-context-user"), 1);
    assert_eq!(header(headers, "x-erpx-context-user"), Some(want));
}

fn exercise_actor_replacement(replacement: &Option<String>, want: Option<&str>) {
    let check_actor = |headers: &[(String, String)]| match want {
        Some(user_id) => assert_actor(headers, user_id),
        None => assert_no_actor(headers),
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"hasMore":false,"nextCursor":null}}"#,
    );
    let port = preload_actor_port(rec.clone(), replacement);
    run(port.list_customers(None)).expect("customer list");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    check_actor(&calls[0].2);
    let rec = Rec::new(
        200,
        "{\"data\":{\"schemaAvailable\":true,\"contextKey\":\"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\",\"items\":[]}}",
    );
    let port = preload_actor_port(rec.clone(), replacement);
    let tickets = port.ticket_port().expect("ticket port");
    run(tickets.list_tickets()).expect("ticket page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    check_actor(&calls[0].2);
    let rec = Rec::new(200, CONTINUE_SNAPSHOT);
    let port = preload_actor_port(rec.clone(), replacement);
    let legal = port.legal_port().expect("legal port");
    run(snapshot_with_preset(
        legal.as_ref(),
        Some("share-1".to_owned()),
    ))
    .expect("legal snapshot");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    check_actor(&calls[0].2);
    let rec = Rec::new(201, CREATED_SET_BODY);
    let port = preload_actor_port(rec.clone(), replacement);
    let attachment = port.attachment_port().expect("attachment port");
    run(attachment.create_set(&portal_doc(), ATTACH_KEY)).expect("evidence set");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    check_actor(&calls[0].2);
    let reply = format!(r#"{{"data":{{"quote":{QUOTE_JSON},"token":"tok-1"}}}}"#);
    let rec = Rec::new(200, &reply);
    let port = preload_actor_port(rec.clone(), replacement);
    let booking = port.booking_port().expect("booking port");
    run(booking.quote("hotel-1", &[room_selection(2)])).expect("booking quote");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_no_actor(&calls[0].2);
    let rec = Rec::new(200, PORTAL_ACCEPT_REPLY);
    let port = preload_actor_port(rec.clone(), replacement);
    let enroll = port.portal_enroll_port().expect("enroll port");
    run(enroll.accept("invite-secret", ENROLL_KEY)).expect("portal accept");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_no_actor(&calls[0].2);
    let rec = Rec::new(201, r#"{"data":{"id":"cand-1","status":"pending"}}"#);
    let port = preload_actor_port(rec.clone(), replacement);
    let form = port.form_port().expect("form port");
    form.submit(&form_config(), 2, &form_submission(), FORM_KEY)
        .expect("form receipt");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_no_actor(&calls[0].2);
}

#[test]
fn http_stale_context_user_never_transmitted_across_typed_ports() {
    let missing: Vec<Option<String>> = vec![
        None,
        Some(String::new()),
        Some("bad\nactor".to_owned()),
        Some("usér-actor".to_owned()),
        Some("a".repeat(257)),
    ];
    for replacement in &missing {
        exercise_actor_replacement(replacement, None);
    }
    exercise_actor_replacement(&Some("usr-valid-42".to_owned()), Some("usr-valid-42"));
}

#[test]
fn ticket_port_tracks_context_installed_after_obtaining_it() {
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

#[test]
fn mock_quick_access_default_fails_closed() {
    let mock = Mock::sample();
    let unavailable = || {
        CustomerError::Invalid("Quick access is not available for this account.".to_owned())
    };
    assert_eq!(run(mock.list_quick_access()), Err(unavailable()));
    let pins = vec!["order:b1".to_owned()];
    assert_eq!(
        run(mock.save_quick_access(&pins, 0, "pin-test-key-0001")),
        Err(unavailable())
    );
}

#[test]
fn http_quick_access_list_request_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"pinnedIds":["order:b1"],"version":2}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.list_quick_access()).expect("quick access");
    assert_eq!(got.pinned_ids, vec!["order:b1"]);
    assert_eq!(got.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/quick-access"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_quick_access_denied_and_malformed() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_quick_access()),
        Err(CustomerError::Unauthorized)
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"pinnedIds":["order:b1","order:b1"],"version":1}}"#,
    ));
    assert_eq!(
        run(port.list_quick_access()),
        Err(CustomerError::Unavailable(
            "invalid quick-access preference".to_owned()
        ))
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"pinnedIds":[],"version":-1}}"#,
    ));
    assert_eq!(
        run(port.list_quick_access()),
        Err(CustomerError::Unavailable(
            "invalid quick-access preference".to_owned()
        ))
    );
}

#[test]
fn quick_pin_helpers_from_public_port() {
    let mock = Mock::sample();
    let page = run(mock.list_docs()).expect("doc page");
    assert_eq!(pin_id_of(&page.items[0]), "order:b1");
    let none: Vec<String> = Vec::new();
    let one = toggle_pin(&none, "order:b1");
    assert_eq!(one, vec!["order:b1"]);
    assert!(pins_dirty(&none, &one));
    assert!(!pins_dirty(&one, &one.clone()));
    assert_eq!(toggle_pin(&one, "order:b1"), none);
}

const ACK_KEY: &str = "ack0123456789abcdef0123456789abcdef";
const SUPPORT_KEY: &str = "support-key-0001";
const NOTE_KEY: &str = "note-test-key-0001";
const PIN_KEY: &str = "pin-test-key-0001";
const ORG_KEY: &str = "org-switch-key-0001";
const BOOK_KEY: &str = "booking-key-0001";
const FORM_KEY: &str = "pubform-0123456789abcdef0123456789abcdef";

fn portal_doc() -> Doc {
    Doc {
        id: "b1".to_owned(),
        number: "INV-9".to_owned(),
        kind: "invoice".to_owned(),
        state: "fulfilled".to_owned(),
        due_date: "2026-01-15".to_owned(),
        currency: "THB".to_owned(),
        shared_files: 0,
        binding_version: 1,
        order_id: "o1".to_owned(),
        fulfillments: Vec::new(),
        pending_refunds: Vec::new(),
        actions: Vec::new(),
    }
}

fn http_origin(transport: Rec) -> HttpCustomerPort<Rec> {
    HttpCustomerPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "origin".to_owned(),
                "https://acme.jesadakorn.com".to_owned(),
            ),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        transport,
    )
    .with_context(ctx())
}

fn sent(call: &(String, String, Vec<(String, String)>, String)) -> Value {
    serde_json::from_str(&call.3).expect("sent body json")
}

fn header_count(headers: &[(String, String)], name: &str) -> usize {
    headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .count()
}

fn err_body(message: &str) -> String {
    format!(r#"{{"error":{{"code":"X","message":"{message}"}}}}"#)
}

fn note_create_input() -> NoteCreateInput {
    NoteCreateInput {
        customer_id: Some("c1".to_owned()),
        order_id: None,
        expected_version: 3,
        channel: "phone".to_owned(),
        occurred_at: 1709251140000,
        body: "Bounded note".to_owned(),
    }
}

fn note_change_input() -> NoteChangeInput {
    NoteChangeInput {
        id: "contact-1".to_owned(),
        expected_version: 2,
        action: "archive".to_owned(),
        body: "Bounded note".to_owned(),
        reason: "Retire note".to_owned(),
    }
}

fn ack_reply(action: &str) -> String {
    format!(
        r#"{{"data":{{"id":"ack-1","bindingId":"b1","orderId":"o1","action":"{action}","status":"recorded","createdAt":1700000000000}}}}"#
    )
}

#[test]
fn http_acknowledge_delivery_success_and_request_shape() {
    let rec = Rec::new(200, &ack_reply("acknowledge_delivery"));
    let port = http(rec.clone());
    let outcome = run(port.acknowledge_delivery(&portal_doc(), ACK_KEY)).expect("ack");
    assert_eq!(outcome.id, "ack-1");
    assert_eq!(outcome.binding_id, "b1");
    assert_eq!(outcome.order_id, "o1");
    assert_eq!(outcome.action, "acknowledge_delivery");
    assert_eq!(outcome.status, "recorded");
    assert_eq!(outcome.created_at, 1700000000000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-portal"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(ACK_KEY));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({
            "bindingId": "b1",
            "expectedBindingVersion": 1,
            "action": "acknowledge_delivery",
            "note": "",
            "attachmentSetIds": []
        })
    );
}

#[test]
fn http_request_cancellation_success_trims_reason_and_posts() {
    let rec = Rec::new(200, &ack_reply("request_cancellation"));
    let port = http(rec.clone());
    let outcome =
        run(port.request_cancellation(&portal_doc(), "  Changed plans  ", ACK_KEY)).expect("cancel");
    assert_eq!(outcome.action, "request_cancellation");
    assert_eq!(outcome.binding_id, "b1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({
            "bindingId": "b1",
            "expectedBindingVersion": 1,
            "action": "request_cancellation",
            "note": "Changed plans",
            "attachmentSetIds": []
        })
    );
}

#[test]
fn http_request_cancellation_local_validation_makes_no_call() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.request_cancellation(&portal_doc(), "   ", ACK_KEY)),
        Err(CustomerError::Invalid(
            "Record the reason you are requesting cancellation.".to_owned()
        ))
    );
    assert_eq!(
        run(port.request_cancellation(&portal_doc(), &"x".repeat(501), ACK_KEY)),
        Err(CustomerError::Invalid(
            "Record a note of at most 500 characters.".to_owned()
        ))
    );
    assert_eq!(
        run(port.request_cancellation(&portal_doc(), "Changed plans", "x")),
        Err(CustomerError::Invalid(
            "Use a valid Idempotency-Key for this action.".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_acknowledge_delivery_local_validation_makes_no_call() {
    let missing_version = CustomerError::Invalid(
        "Document access version is missing. Refresh the document, then try again.".to_owned(),
    );
    let bad_key = CustomerError::Invalid(
        "Use a valid Idempotency-Key for this action.".to_owned(),
    );
    let mut no_id = portal_doc();
    no_id.id = String::new();
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.acknowledge_delivery(&no_id, ACK_KEY)),
        Err(CustomerError::Invalid(
            "portal document id is required".to_owned()
        ))
    );
    let mut stale = portal_doc();
    stale.binding_version = 0;
    assert_eq!(
        run(port.acknowledge_delivery(&stale, ACK_KEY)),
        Err(missing_version)
    );
    assert_eq!(
        run(port.acknowledge_delivery(&portal_doc(), "x")),
        Err(bad_key)
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_acknowledge_delivery_error_mapping_and_malformed_reply() {
    let port = http(Rec::new(409, &err_body("already recorded")));
    assert_eq!(
        run(port.acknowledge_delivery(&portal_doc(), ACK_KEY)),
        Err(CustomerError::Conflict("already recorded".to_owned()))
    );
    let port = http(Rec::new(403, &err_body("No access")));
    assert_eq!(
        run(port.acknowledge_delivery(&portal_doc(), ACK_KEY)),
        Err(CustomerError::Unauthorized)
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.acknowledge_delivery(&portal_doc(), ACK_KEY)),
        Err(CustomerError::Unavailable("connection refused".to_owned()))
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"ack-1","bindingId":"b9","orderId":"o1","action":"acknowledge_delivery","status":"recorded","createdAt":1}}"#,
    ));
    assert_eq!(
        run(port.acknowledge_delivery(&portal_doc(), ACK_KEY)),
        Err(CustomerError::Unavailable(
            "invalid portal acknowledgement".to_owned()
        ))
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"ack-1","bindingId":"b1","orderId":"o1","action":"acknowledge_delivery","status":"recorded"}}"#,
    ));
    assert_eq!(
        run(port.acknowledge_delivery(&portal_doc(), ACK_KEY)),
        Err(CustomerError::Unavailable(
            "invalid portal acknowledgement".to_owned()
        ))
    );
    for reply in [
        r#"{"data":{"id":"ack-1","bindingId":"b1","orderId":"o1","action":"acknowledge_delivery","status":"pending","createdAt":1}}"#,
        r#"{"data":{"id":"ack-1","bindingId":"b1","orderId":"o1","action":"acknowledge_delivery","status":"recorded","createdAt":-1}}"#,
        r#"{"data":{"id":"ack-1","bindingId":"b1","orderId":"o1","action":"acknowledge_delivery","status":"recorded","createdAt":9007199254740992}}"#,
    ] {
        let port = http(Rec::new(200, reply));
        assert_eq!(
            run(port.acknowledge_delivery(&portal_doc(), ACK_KEY)),
            Err(CustomerError::Unavailable(
                "invalid portal acknowledgement".to_owned()
            ))
        );
    }
}

#[test]
fn http_request_support_success_trims_note_and_posts() {
    let rec = Rec::new(200, &ack_reply("request_support"));
    let port = http(rec.clone());
    let outcome = run(port.request_support(&portal_doc(), "  Need help  ", SUPPORT_KEY))
        .expect("support request");
    assert_eq!(outcome.action, "request_support");
    assert_eq!(outcome.binding_id, "b1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-portal"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(SUPPORT_KEY));
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({
            "bindingId": "b1",
            "expectedBindingVersion": 1,
            "action": "request_support",
            "note": "Need help",
            "attachmentSetIds": []
        })
    );
}

#[test]
fn http_request_support_local_validation_makes_no_call() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let doc = portal_doc();
    assert_eq!(
        run(port.request_support(&doc, "   ", SUPPORT_KEY)),
        Err(CustomerError::Invalid(
            "Write a short note describing the help you need.".to_owned()
        ))
    );
    assert_eq!(
        run(port.request_support(&doc, "bad\u{1}note", SUPPORT_KEY)),
        Err(CustomerError::Invalid(
            "Record a note of at most 500 characters.".to_owned()
        ))
    );
    assert_eq!(
        run(port.request_support(&doc, "Need help", "x")),
        Err(CustomerError::Invalid(
            "Use a valid Idempotency-Key for this action.".to_owned()
        ))
    );
    let mut stale = portal_doc();
    stale.binding_version = 0;
    assert_eq!(
        run(port.request_support(&stale, "Need help", SUPPORT_KEY)),
        Err(CustomerError::Invalid(
            "Document access version is missing. Refresh the document, then try again."
                .to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_request_support_evidence_posts_attachment_sets() {
    let rec = Rec::new(200, &ack_reply("request_support"));
    let port = http(rec.clone());
    let sets = vec!["set-1".to_owned(), "set-2".to_owned()];
    let outcome = run(port.request_support_evidence(&portal_doc(), "Need help", &sets, SUPPORT_KEY))
        .expect("support with evidence");
    assert_eq!(outcome.action, "request_support");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(sent(&calls[0])["attachmentSetIds"], serde_json::json!(["set-1", "set-2"]));
    assert_eq!(sent(&calls[0])["action"], "request_support");
    let rec = Rec::new(200, &ack_reply("request_support"));
    let port = http(rec.clone());
    let plain = run(port.request_support_evidence(&portal_doc(), "Need help", &[], SUPPORT_KEY))
        .expect("support without evidence");
    assert_eq!(plain, outcome);
    assert_eq!(sent(&rec.calls()[0])["attachmentSetIds"], serde_json::json!([]));
}

#[test]
fn http_request_support_evidence_local_validation_makes_no_call() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let doc = portal_doc();
    let many: Vec<String> = (0..21).map(|index| format!("set-{index}")).collect();
    assert_eq!(
        run(port.request_support_evidence(&doc, "Need help", &many, SUPPORT_KEY)),
        Err(CustomerError::Invalid(
            "Choose at most 20 available attachments.".to_owned()
        ))
    );
    let dup = vec!["set-1".to_owned(), "set-1".to_owned()];
    assert_eq!(
        run(port.request_support_evidence(&doc, "Need help", &dup, SUPPORT_KEY)),
        Err(CustomerError::Invalid(
            "Choose available file sets to attach.".to_owned()
        ))
    );
    let blank = vec![String::new()];
    assert_eq!(
        run(port.request_support_evidence(&doc, "Need help", &blank, SUPPORT_KEY)),
        Err(CustomerError::Invalid(
            "Choose available file sets to attach.".to_owned()
        ))
    );
    let long = vec!["a".repeat(181)];
    assert_eq!(
        run(port.request_support_evidence(&doc, "Need help", &long, SUPPORT_KEY)),
        Err(CustomerError::Invalid(
            "Choose available file sets to attach.".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_request_support_error_mapping() {
    let port = http(Rec::new(409, &err_body("already requested")));
    assert_eq!(
        run(port.request_support(&portal_doc(), "Need help", SUPPORT_KEY)),
        Err(CustomerError::Conflict("already requested".to_owned()))
    );
    let port = http(Rec::new(404, &err_body("gone")));
    assert_eq!(
        run(port.request_support(&portal_doc(), "Need help", SUPPORT_KEY)),
        Err(CustomerError::NotFound)
    );
    let port = http(Rec::new(200, &ack_reply("acknowledge_delivery")));
    assert_eq!(
        run(port.request_support(&portal_doc(), "Need help", SUPPORT_KEY)),
        Err(CustomerError::Unavailable(
            "invalid portal acknowledgement".to_owned()
        ))
    );
}

#[test]
fn http_support_retry_after_permission_denied_reuses_key_note_and_selection() {
    let doc = portal_doc();
    let sets = toggle_set(&[], "set-1");
    let intent = SupportIntent {
        doc: doc.clone(),
        note: "Need help".to_owned(),
        sets: sets.clone(),
        key: SUPPORT_KEY.to_owned(),
    };
    let evidence = evidence_view_for(
        &doc,
        Some(&EvidenceIntent { doc: doc.clone() }),
        Some(&Ok(Some(vec![evidence_set()]))),
    );
    assert_eq!(selected_labels(&evidence, &sets), vec!["photo.png"]);
    let denied = CustomerError::Unauthorized;
    assert!(retryable(&denied));
    assert_eq!(
        support_view_for(&doc, Some(&intent), Some(&Err(denied.clone()))),
        SupportView::Failed(denied)
    );
    let denied_body = err_body("sign-in required");
    let recorded = ack_reply("request_support");
    let rec = Rec::queued(&[(401, denied_body.as_str()), (200, recorded.as_str())]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.request_support_evidence(
            &doc,
            &intent.note,
            &intent.sets,
            &intent.key
        )),
        Err(CustomerError::Unauthorized)
    );
    let outcome = run(port.request_support_evidence(
        &doc,
        &intent.note,
        &intent.sets,
        &intent.key,
    ))
    .expect("support retry");
    assert_eq!(outcome.action, "request_support");
    assert_eq!(
        support_view_for(&doc, Some(&intent), Some(&Ok(Some(outcome.clone())))),
        SupportView::Recorded(outcome)
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(SUPPORT_KEY));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some(SUPPORT_KEY));
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(sent(&calls[1])["note"], serde_json::json!("Need help"));
    assert_eq!(
        sent(&calls[1])["attachmentSetIds"],
        serde_json::json!(["set-1"])
    );
    assert_eq!(selected_labels(&evidence, &sets), vec!["photo.png"]);
}

#[test]
fn http_list_support_evidence_parses_bindable_sets() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"set-1","componentRef":"request_support","expectedTargetVersion":1,"requiredCount":1,"state":"draft","links":[{"id":"link-1","filename":"photo.png","sourceState":"available","linkState":"draft"}]}]}"#,
    );
    let port = http(rec.clone());
    let doc = portal_doc();
    let sets = run(port.list_support_evidence(&doc)).expect("evidence sets");
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].id, "set-1");
    assert_eq!(sets[0].links[0].filename, "photo.png");
    assert!(evidence_bindable(&doc, &sets[0]));
    assert_eq!(evidence_label(&sets[0]), "photo.png");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/attachment-sets?targetType=customer_access_binding&targetId=b1&purposeKey=customer_support_evidence&componentKind=action&expectedTargetVersion=1"
    );
}

#[test]
fn http_list_support_evidence_validation_and_errors() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let mut stale = portal_doc();
    stale.binding_version = 0;
    assert_eq!(
        run(port.list_support_evidence(&stale)),
        Err(CustomerError::Invalid(
            "Document access version is missing. Refresh the document, then try again."
                .to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
    let row = r#"{"id":"set-1","componentRef":"request_support","expectedTargetVersion":1,"requiredCount":0,"state":"draft","links":[]}"#;
    let body = format!("{{\"data\":[{row},{row}]}}");
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.list_support_evidence(&portal_doc())),
        Err(CustomerError::Unavailable(
            "invalid support evidence sets".to_owned()
        ))
    );
    let port = http(Rec::new(403, &err_body("No access")));
    assert_eq!(
        run(port.list_support_evidence(&portal_doc())),
        Err(CustomerError::Unauthorized)
    );
}

#[test]
fn http_list_organizations_parses_with_active_context() {
    let rec = Rec::new(
        200,
        r#"{"data":{"companies":[{"id":"co1","slug":"acme","name":"Acme"},{"id":"co2","slug":"north","name":"Northstar"}]}}"#,
    );
    let port = http(rec.clone());
    let list = run(port.list_organizations()).expect("org list");
    assert_eq!(list.active_id.as_deref(), Some("co1"));
    assert_eq!(list.items.len(), 2);
    assert_eq!(list.items[1].slug, "north");
    assert_eq!(list.items[1].name, "Northstar");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/work-roles/companies"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn http_list_organizations_malformed_and_empty_slug() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"companies":[{"id":"co1","slug":"acme","name":"Acme"},{"id":"co2","slug":"acme","name":"Again"}]}}"#,
    ));
    assert_eq!(
        run(port.list_organizations()),
        Err(CustomerError::Unavailable(
            "invalid organization list".to_owned()
        ))
    );
    let port = http(Rec::new(200, r#"{"data":{}}"#));
    assert_eq!(
        run(port.list_organizations()),
        Err(CustomerError::Unavailable(
            "invalid organization list".to_owned()
        ))
    );
    let rec = Rec::new(200, "{}");
    let port = HttpCustomerPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    assert_eq!(
        run(port.list_organizations()),
        Err(CustomerError::Invalid("holding slug is required".to_owned()))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_switch_organization_posts_then_installs_context() {
    let rec = Rec::queued(&[
        (200, r#"{"data":{"company":{"companyId":"co2"}}}"#),
        (
            200,
            r#"{"data":{"valid":true,"companyId":"co2","selection":{"assignmentId":"asg2","revision":9,"assignmentVersion":4},"options":[{"id":"asg2","companyId":"co2","version":4,"branchSlug":"cnx","departmentSlug":"support"}]}}"#,
        ),
    ]);
    let port = http(rec.clone());
    let before = port.scope_stamp();
    let switched = run(port.switch_organization("co2", ORG_KEY)).expect("switch");
    assert_eq!(switched.organization_id, "co2");
    assert_eq!(port.active_organization().as_deref(), Some("co2"));
    assert_ne!(port.scope_stamp(), before);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/work-roles/preferences"
    );
    assert_eq!(sent(&calls[0]), serde_json::json!({"companyId": "co2"}));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(ORG_KEY));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/work-roles/context"
    );
}

#[test]
fn http_switch_organization_validation_makes_no_call() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let required = || CustomerError::Invalid("organization id is required".to_owned());
    assert_eq!(run(port.switch_organization("", ORG_KEY)), Err(required()));
    assert_eq!(
        run(port.switch_organization(&"a".repeat(129), ORG_KEY)),
        Err(required())
    );
    assert_eq!(
        run(port.switch_organization("co2", "x")),
        Err(CustomerError::Invalid(
            "Use a valid Idempotency-Key for this action.".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_switch_organization_mismatch_and_invalid_context_fail() {
    let rec = Rec::queued(&[(200, r#"{"data":{"company":{"companyId":"co9"}}}"#)]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.switch_organization("co2", ORG_KEY)),
        Err(CustomerError::Unavailable(
            "invalid organization switch".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::queued(&[
        (200, r#"{"data":{"company":{"companyId":"co2"}}}"#),
        (200, r#"{"data":{"valid":false,"companyId":"co2"}}"#),
    ]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.switch_organization("co2", ORG_KEY)),
        Err(CustomerError::Unavailable(
            "invalid organization switch".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(port.active_organization().as_deref(), Some("co1"));
    for context in [
        r#"{"data":{"valid":true,"companyId":"co2","selection":{"assignmentId":"asg2","revision":9,"assignmentVersion":4},"options":[{"id":"asg2","companyId":"co2","version":9,"branchSlug":"cnx","departmentSlug":"support"}]}}"#,
        r#"{"data":{"valid":true,"companyId":"co2","selection":{"assignmentId":"asg2","revision":9,"assignmentVersion":4},"options":[{"id":"asg2","companyId":"co2","branchSlug":"cnx","departmentSlug":"support"}]}}"#,
        r#"{"data":{"valid":true,"companyId":"co2","selection":{"assignmentId":"asg2","revision":9,"assignmentVersion":4},"options":[{"id":"asg2","version":4,"branchSlug":"cnx","departmentSlug":"support"}]}}"#,
    ] {
        let rec = Rec::queued(&[
            (200, r#"{"data":{"company":{"companyId":"co2"}}}"#),
            (200, context),
        ]);
        let port = http(rec.clone());
        assert_eq!(
            run(port.switch_organization("co2", ORG_KEY)),
            Err(CustomerError::Unavailable(
                "invalid organization switch".to_owned()
            ))
        );
        assert_eq!(port.active_organization().as_deref(), Some("co1"));
        assert_eq!(rec.calls().len(), 2);
    }
    let port = http(Rec::new(403, &err_body("No access")));
    assert_eq!(
        run(port.switch_organization("co2", ORG_KEY)),
        Err(CustomerError::Unauthorized)
    );
}

#[test]
fn http_switch_retry_after_failed_readback_reuses_ack_without_repost() {
    let failed = err_body("readback down");
    let context = r#"{"data":{"valid":true,"companyId":"co2","selection":{"assignmentId":"asg2","revision":9,"assignmentVersion":4},"options":[{"id":"asg2","companyId":"co2","version":4,"branchSlug":"cnx","departmentSlug":"support"}]}}"#;
    let rec = Rec::queued(&[
        (200, r#"{"data":{"company":{"companyId":"co2"}}}"#),
        (500, failed.as_str()),
        (200, context),
    ]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.switch_organization("co2", ORG_KEY)),
        Err(CustomerError::Unavailable("readback down".to_owned()))
    );
    assert_eq!(port.active_organization().as_deref(), Some("co1"));
    let switched = run(port.switch_organization("co2", ORG_KEY)).expect("switch retry");
    assert_eq!(switched.organization_id, "co2");
    assert_eq!(port.active_organization().as_deref(), Some("co2"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[1].0, "GET");
    assert_eq!(calls[2].0, "GET");
    assert_eq!(
        calls[2].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/work-roles/context"
    );
}

#[test]
fn http_switched_window_scopes_next_request_and_failed_switch_keeps_window() {
    let page = r#"{"data":{"items":[],"hasMore":false,"nextCursor":null}}"#;
    let rec = Rec::queued(&[
        (200, r#"{"data":{"company":{"companyId":"co2"}}}"#),
        (
            200,
            r#"{"data":{"valid":true,"companyId":"co2","selection":{"assignmentId":"asg2","revision":9,"assignmentVersion":4},"options":[{"id":"asg2","companyId":"co2","version":4,"branchSlug":"cnx","departmentSlug":"support"}]}}"#,
        ),
        (200, page),
    ]);
    let port = http(rec.clone());
    run(port.switch_organization("co2", ORG_KEY)).expect("switch");
    run(port.list_customers(None)).expect("scoped page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(
        calls[2].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customers"
    );
    assert_eq!(header_count(&calls[2].2, "x-erpx-context-company"), 1);
    assert_eq!(header(&calls[2].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(
        header(&calls[2].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(header(&calls[2].2, "x-erpx-context-revision"), Some("9"));
    assert_eq!(
        header(&calls[2].2, "x-erpx-context-assignment-version"),
        Some("4")
    );
    assert_eq!(header(&calls[2].2, "x-erpx-workspace-branch"), Some("cnx"));
    assert_eq!(
        header(&calls[2].2, "x-erpx-workspace-department"),
        Some("support")
    );
    let rec = Rec::queued(&[
        (200, r#"{"data":{"company":{"companyId":"co2"}}}"#),
        (200, r#"{"data":{"valid":false,"companyId":"co2"}}"#),
        (200, page),
    ]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.switch_organization("co2", ORG_KEY)),
        Err(CustomerError::Unavailable(
            "invalid organization switch".to_owned()
        ))
    );
    run(port.list_customers(None)).expect("scoped page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(header_count(&calls[2].2, "x-erpx-context-company"), 1);
    assert_eq!(header(&calls[2].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[2].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[2].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[2].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[2].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[2].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_switch_organization_invalidates_prior_account_data() {
    let rec = Rec::queued(&[
        (
            200,
            r#"{"data":{"items":[{"id":"c1","name":"Acme","code":"ACM-1"}],"hasMore":false,"nextCursor":null}}"#,
        ),
        (
            200,
            r#"{"data":{"customer":{"id":"c1","name":"Acme","code":"ACM-1"},"items":[],"hasMore":false,"nextCursor":null,"coverage":[],"limitations":"staff"},"context":{}}"#,
        ),
        (200, r#"{"data":{"company":{"companyId":"co2"}}}"#),
        (
            200,
            r#"{"data":{"valid":true,"companyId":"co2","selection":{"assignmentId":"asg2","revision":9,"assignmentVersion":4},"options":[{"id":"asg2","companyId":"co2","version":4,"branchSlug":"cnx","departmentSlug":"support"}]}}"#,
        ),
        (
            200,
            r#"{"data":{"items":[{"id":"c9","name":"Coastal","code":"CST-9"}],"hasMore":false,"nextCursor":null}}"#,
        ),
        (404, r#"{"error":{"code":"NOT_FOUND"}}"#),
    ]);
    let port = http(rec.clone());
    let before_org = port.active_organization();
    let before_stamp = port.scope_stamp();
    let prior = run(port.list_customers(None)).expect("prior page");
    let prior_rows = customer_rows(&prior);
    assert_eq!(prior_rows.len(), 1);
    assert_eq!(prior_rows[0].title, "Acme");
    assert_eq!(pick_customer(&prior, "c1"), Pick::Show("c1".to_owned()));
    let prior_record = run(port.get_customer("c1"))
        .expect("prior timeline")
        .expect("some prior timeline");
    assert_eq!(prior_record.customer.name, "Acme");
    let switched = run(port.switch_organization("co2", ORG_KEY)).expect("switch");
    assert_eq!(switched.organization_id, "co2");
    assert!(org_changed(&before_org, &port.active_organization()));
    assert_ne!(port.scope_stamp(), before_stamp);
    let fresh = run(port.list_customers(None)).expect("fresh page");
    let fresh_rows = customer_rows(&fresh);
    assert_eq!(fresh_rows.len(), 1);
    assert_eq!(fresh_rows[0].title, "Coastal");
    assert_eq!(
        pick_customer(&fresh, "c1"),
        Pick::Missing("c1".to_owned())
    );
    assert!(find_customer(&fresh, "c1").is_none());
    assert!(run(port.get_customer("c1")).expect("old record lookup").is_none());
    let calls = rec.calls();
    assert_eq!(calls.len(), 6);
    assert!(calls[5].1.ends_with("/customers/c1/timeline"));
    assert_eq!(header(&calls[5].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header_count(&calls[4].2, "x-erpx-context-company"), 1);
    assert_eq!(header(&calls[4].2, "x-erpx-context-company"), Some("co2"));
}

#[test]
fn http_create_note_posts_customer_source_and_parses() {
    let rec = Rec::new(200, r#"{"data":{"id":"contact-2","version":1,"status":"active"}}"#);
    let port = http(rec.clone());
    let input = note_create_input();
    let result = run(port.create_note(&input, NOTE_KEY)).expect("create note");
    assert_eq!(result.id, "contact-2");
    assert_eq!(result.version, 1);
    assert_eq!(result.status, "active");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-notes"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(NOTE_KEY));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({
            "customerId": "c1",
            "expectedVersion": 3,
            "channel": "phone",
            "occurredAt": 1709251140000_i64,
            "body": "Bounded note"
        })
    );
}

#[test]
fn http_create_note_posts_order_source() {
    let rec = Rec::new(200, r#"{"data":{"id":"contact-3","version":1,"status":"active"}}"#);
    let port = http(rec.clone());
    let mut input = note_create_input();
    input.customer_id = None;
    input.order_id = Some("o1".to_owned());
    input.expected_version = 7;
    let result = run(port.create_note(&input, NOTE_KEY)).expect("create order note");
    assert_eq!(result.id, "contact-3");
    let body = sent(&rec.calls()[0]);
    assert_eq!(body["orderId"], "o1");
    assert_eq!(body.get("customerId"), None);
    assert_eq!(body["expectedVersion"], 7);
}

#[test]
fn http_create_note_local_validation_makes_no_call() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    assert_eq!(
        run(port.create_note(&note_create_input(), "x")),
        Err(invalid("Use a valid Idempotency-Key for this action."))
    );
    let mut both = note_create_input();
    both.order_id = Some("o1".to_owned());
    assert_eq!(
        run(port.create_note(&both, NOTE_KEY)),
        Err(invalid("Choose exactly one order or customer source."))
    );
    let mut neither = note_create_input();
    neither.customer_id = None;
    assert_eq!(
        run(port.create_note(&neither, NOTE_KEY)),
        Err(invalid("Choose exactly one order or customer source."))
    );
    let mut empty_source = note_create_input();
    empty_source.customer_id = Some(String::new());
    assert_eq!(
        run(port.create_note(&empty_source, NOTE_KEY)),
        Err(invalid("Choose an available source."))
    );
    let mut stale = note_create_input();
    stale.expected_version = 0;
    assert_eq!(
        run(port.create_note(&stale, NOTE_KEY)),
        Err(invalid("Refresh the Customer 360 record before recording a note."))
    );
    let mut fax = note_create_input();
    fax.channel = "fax".to_owned();
    assert_eq!(
        run(port.create_note(&fax, NOTE_KEY)),
        Err(invalid("Choose an available contact channel."))
    );
    let mut past = note_create_input();
    past.occurred_at = -1;
    assert_eq!(
        run(port.create_note(&past, NOTE_KEY)),
        Err(invalid("Record a contact that already happened."))
    );
    let mut short = note_create_input();
    short.body = "x".to_owned();
    assert_eq!(
        run(port.create_note(&short, NOTE_KEY)),
        Err(invalid("Record a contact summary between 3 and 4000 characters."))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_note_conflict_malformed_and_down() {
    let port = http(Rec::new(
        409,
        &err_body("Refresh the Customer 360 record before recording a note."),
    ));
    assert_eq!(
        run(port.create_note(&note_create_input(), NOTE_KEY)),
        Err(CustomerError::Conflict(
            "Refresh the Customer 360 record before recording a note.".to_owned()
        ))
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"contact-2","version":0,"status":"active"}}"#,
    ));
    assert_eq!(
        run(port.create_note(&note_create_input(), NOTE_KEY)),
        Err(CustomerError::Unavailable(
            "invalid contact note result".to_owned()
        ))
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.create_note(&note_create_input(), NOTE_KEY)),
        Err(CustomerError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn http_change_note_posts_exact_body_and_parses() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"contact-1","version":3,"status":"archived"}}"#,
    );
    let port = http(rec.clone());
    let input = note_change_input();
    let result = run(port.change_note(&input, NOTE_KEY)).expect("change note");
    assert_eq!(result.version, 3);
    assert_eq!(result.status, "archived");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(NOTE_KEY));
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({
            "id": "contact-1",
            "expectedVersion": 2,
            "action": "archive",
            "body": "Bounded note",
            "reason": "Retire note"
        })
    );
}

#[test]
fn http_change_note_id_binding_validation_and_denied() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"contact-9","version":3,"status":"archived"}}"#,
    ));
    assert_eq!(
        run(port.change_note(&note_change_input(), NOTE_KEY)),
        Err(CustomerError::Unavailable(
            "invalid contact note result".to_owned()
        ))
    );
    let port = http(Rec::new(403, &err_body("not the author")));
    assert_eq!(
        run(port.change_note(&note_change_input(), NOTE_KEY)),
        Err(CustomerError::Unauthorized)
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    let mut deleted = note_change_input();
    deleted.action = "delete".to_owned();
    assert_eq!(
        run(port.change_note(&deleted, NOTE_KEY)),
        Err(invalid("Choose correct or archive."))
    );
    let mut short_reason = note_change_input();
    short_reason.reason = "no".to_owned();
    assert_eq!(
        run(port.change_note(&short_reason, NOTE_KEY)),
        Err(invalid("Record a summary and reason between 3 and 4000 characters."))
    );
    let mut stale = note_change_input();
    stale.expected_version = 0;
    assert_eq!(
        run(port.change_note(&stale, NOTE_KEY)),
        Err(invalid("Refresh the contact note before changing it."))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_list_notes_parses_scoped_view() {
    let rec = Rec::new(
        200,
        r#"{"data":{"customer":{"id":"c1","name":"Acme","code":"ACM-1","version":3},"notes":[{"id":"contact-1","customer_id":"c1","order_id":null,"channel":"phone","occurred_at":1709251140000,"body":"Bounded note","status":"active","version":2,"created_by":"user-1","created_at":1709251200000,"updated_at":1709251200000,"canChange":true}],"history":[{"id":"contact-event-1","note_id":"contact-1","version":1,"action":"create","body":"Bounded note","reason":"Initial contact record","actor_id":"user-1","created_at":1709251200000}],"canCreate":true}}"#,
    );
    let port = http(rec.clone());
    let view = run(port.list_notes("c1")).expect("notes view");
    assert_eq!(view.notes.len(), 1);
    assert!(view.can_create);
    assert_eq!(view.create_source(), (Some("c1".to_owned()), None, 3));
    assert_eq!(note_history(&view, "contact-1").len(), 1);
    assert!(note_history(&view, "missing").is_empty());
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-notes?customerId=c1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.list_notes("")),
        Err(CustomerError::Invalid("customer id is required".to_owned()))
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(404, &err_body("gone")));
    assert_eq!(run(port.list_notes("c1")), Err(CustomerError::NotFound));
}

#[test]
fn http_save_quick_access_posts_exact_body_with_origin() {
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":["order:b1"],"version":3}}"#);
    let port = http_origin(rec.clone());
    let pins = vec!["order:b1".to_owned()];
    let got = run(port.save_quick_access(&pins, 2, PIN_KEY)).expect("saved pins");
    assert_eq!(got.pinned_ids, pins);
    assert_eq!(got.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/quick-access"
    );
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({"pinnedIds": ["order:b1"], "expectedVersion": 2})
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(PIN_KEY));
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://acme.jesadakorn.com")
    );
    assert_eq!(header_count(&calls[0].2, "origin"), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
}

#[test]
fn http_save_quick_access_empty_base_posts_relative_url() {
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":["order:b1"],"version":3}}"#);
    let port = HttpCustomerPort::new("", "acme", vec![], rec.clone());
    let pins = vec!["order:b1".to_owned()];
    let got = run(port.save_quick_access(&pins, 2, PIN_KEY)).expect("saved pins");
    assert_eq!(got.pinned_ids, pins);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, "/api/customer-portal/acme/quick-access");
    assert_eq!(header(&calls[0].2, "origin"), None);
}

#[test]
fn http_save_quick_access_https_base_injects_derived_origin() {
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":["order:b1"],"version":3}}"#);
    let port = HttpCustomerPort::new(
        "https://api.example.test",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let pins = vec!["order:b1".to_owned()];
    let got = run(port.save_quick_access(&pins, 2, PIN_KEY)).expect("saved pins");
    assert_eq!(got.pinned_ids, pins);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://api.example.test/api/customer-portal/acme/quick-access"
    );
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://api.example.test")
    );
    assert_eq!(header_count(&calls[0].2, "origin"), 1);
}

#[test]
fn http_save_quick_access_clears_empty_and_rejects_mismatch() {
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":[],"version":4}}"#);
    let port = http_origin(rec.clone());
    let got = run(port.save_quick_access(&[], 3, PIN_KEY)).expect("cleared pins");
    assert!(got.pinned_ids.is_empty());
    assert_eq!(got.version, 4);
    assert_eq!(
        sent(&rec.calls()[0]),
        serde_json::json!({"pinnedIds": [], "expectedVersion": 3})
    );
    let port = http_origin(Rec::new(
        200,
        r#"{"data":{"pinnedIds":["order:b2"],"version":3}}"#,
    ));
    let pins = vec!["order:b1".to_owned()];
    assert_eq!(
        run(port.save_quick_access(&pins, 2, PIN_KEY)),
        Err(CustomerError::Unavailable(
            "invalid quick-access preference".to_owned()
        ))
    );
}

#[test]
fn http_save_quick_access_error_mapping() {
    let pins = vec!["order:b1".to_owned()];
    let port = http_origin(Rec::new(409, &err_body("stale version")));
    assert_eq!(
        run(port.save_quick_access(&pins, 2, PIN_KEY)),
        Err(CustomerError::Conflict("stale version".to_owned()))
    );
    let port = http_origin(Rec::new(403, &err_body("No access")));
    assert_eq!(
        run(port.save_quick_access(&pins, 2, PIN_KEY)),
        Err(CustomerError::Unauthorized)
    );
    let port = http_origin(Rec::new(422, &err_body("bad pins")));
    assert_eq!(
        run(port.save_quick_access(&pins, 2, PIN_KEY)),
        Err(CustomerError::Invalid("bad pins".to_owned()))
    );
    let port = http_origin(Rec::down("connection refused"));
    assert_eq!(
        run(port.save_quick_access(&pins, 2, PIN_KEY)),
        Err(CustomerError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn http_save_quick_access_local_validation_makes_no_call() {
    let pins = vec!["order:b1".to_owned()];
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    let rec = Rec::new(200, "{}");
    let port = http_origin(rec.clone());
    assert_eq!(
        run(port.save_quick_access(&pins, 2, "x")),
        Err(invalid("Use a valid Idempotency-Key for this action."))
    );
    assert_eq!(
        run(port.save_quick_access(&pins, -1, PIN_KEY)),
        Err(invalid(
            "Quick access version is missing. Refresh quick access, then try again."
        ))
    );
    let many: Vec<String> = (0..7).map(|index| format!("order:b{index}")).collect();
    assert_eq!(
        run(port.save_quick_access(&many, 0, PIN_KEY)),
        Err(invalid("Choose at most 6 documents for quick access."))
    );
    let dup = vec!["order:b1".to_owned(), "order:b1".to_owned()];
    assert_eq!(
        run(port.save_quick_access(&dup, 0, PIN_KEY)),
        Err(invalid("Quick access includes an invalid document."))
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.save_quick_access(&pins, 0, PIN_KEY)),
        Err(invalid(
            "Quick access needs the application origin. Reload the page, then try again."
        ))
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = HttpCustomerPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    assert_eq!(
        run(port.save_quick_access(&pins, 0, PIN_KEY)),
        Err(invalid("holding slug is required"))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_portal_and_org_writes_default_fail_closed() {
    let mock = Mock::sample();
    let doc = portal_doc();
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    assert_eq!(
        run(mock.acknowledge_delivery(&doc, ACK_KEY)),
        Err(invalid(
            "Delivery acknowledgement is not available for this document."
        ))
    );
    assert_eq!(
        run(mock.request_support(&doc, "Need help", SUPPORT_KEY)),
        Err(invalid("Support requests are not available for this document."))
    );
    assert_eq!(
        run(mock.request_support_evidence(&doc, "Need help", &[], SUPPORT_KEY)),
        Err(invalid("Support requests are not available for this document."))
    );
    let sets = vec!["set-1".to_owned()];
    assert_eq!(
        run(mock.request_support_evidence(&doc, "Need help", &sets, SUPPORT_KEY)),
        Err(invalid(
            "Support requests with file sets are not available for this document."
        ))
    );
    assert_eq!(
        run(mock.list_support_evidence(&doc)),
        Err(invalid("Support file sets are not available for this document."))
    );
    assert_eq!(
        run(mock.list_organizations()),
        Err(invalid("Organization switching is not available for this account."))
    );
    assert_eq!(
        run(mock.switch_organization("co2", ORG_KEY)),
        Err(invalid("Organization switching is not available for this account."))
    );
    assert_eq!(mock.active_organization(), None);
    assert_eq!(mock.scope_stamp(), "");
}

fn ticket_sample() -> Ticket {
    Ticket {
        id: "bind-1".to_owned(),
        ticket_id: "T-100".to_owned(),
        subject: "Delivery question".to_owned(),
        summary: "Where is my parcel?".to_owned(),
        customer_name: "Ada Lovelace".to_owned(),
        version: 2,
        expires_at: 1800000000000,
        response: Some(TicketResponse {
            id: "resp-1".to_owned(),
            version: 3,
            message: "We fixed it.".to_owned(),
            published_at: 1700000000000,
        }),
        acknowledged_at: None,
        shared_files: vec![SharedFile {
            link_id: "link-1".to_owned(),
            label: "Photo".to_owned(),
        }],
    }
}

fn ticket_ack_reply() -> String {
    format!(
        r#"{{"data":{{"id":"support-portal-ack-{ACK_KEY}","bindingId":"bind-1","responseId":"resp-1","responseVersion":3,"status":"acknowledged","createdAt":1700000100000}}}}"#
    )
}

#[test]
fn http_ticket_acknowledge_posts_once_and_replays_same_receipt() {
    let rec = Rec::new(200, &ticket_ack_reply());
    let customer = http(rec.clone());
    let tickets = customer.ticket_port().expect("ticket port");
    let ticket = ticket_sample();
    let first = run(tickets.acknowledge(&ticket, "  Confirmed  ", ACK_KEY)).expect("ticket ack");
    assert_eq!(first.binding_id, "bind-1");
    assert_eq!(first.response_id, "resp-1");
    assert_eq!(first.response_version, 3);
    assert_eq!(first.status, "acknowledged");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/tickets/bind-1/acknowledgements"
    );
    assert_eq!(header_count(&calls[0].2, "idempotency-key"), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(ACK_KEY));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({
            "expectedBindingVersion": 2,
            "responseId": "resp-1",
            "responseVersion": 3,
            "note": "Confirmed"
        })
    );
    let replay = run(tickets.acknowledge(&ticket, "Confirmed", ACK_KEY)).expect("ticket ack replay");
    assert_eq!(first, replay);
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(
        header(&rec.calls()[1].2, "idempotency-key"),
        Some(ACK_KEY)
    );
}

#[test]
fn http_ticket_acknowledge_local_validation_makes_no_call() {
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    let rec = Rec::new(200, "{}");
    let tickets = HttpTicketPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        rec.clone(),
    )
    .with_context(ctx());
    let ticket = ticket_sample();
    assert_eq!(
        run(tickets.acknowledge(&ticket, "Confirmed", "bad key")),
        Err(invalid("Use a valid Idempotency-Key for this action."))
    );
    let mut no_id = ticket_sample();
    no_id.id = String::new();
    assert_eq!(
        run(tickets.acknowledge(&no_id, "Confirmed", ACK_KEY)),
        Err(invalid("Ticket access is missing. Refresh the tickets, then try again."))
    );
    let mut stale = ticket_sample();
    stale.version = 0;
    assert_eq!(
        run(tickets.acknowledge(&stale, "Confirmed", ACK_KEY)),
        Err(invalid(
            "Ticket access version is missing. Refresh the tickets, then try again."
        ))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_ticket_acknowledge_conflict_and_unanswered_make_no_call() {
    let rec = Rec::new(200, "{}");
    let tickets = HttpTicketPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        rec.clone(),
    )
    .with_context(ctx());
    let mut acked = ticket_sample();
    acked.acknowledged_at = Some(1700000200000);
    assert_eq!(
        run(tickets.acknowledge(&acked, "Confirmed", ACK_KEY)),
        Err(CustomerError::Conflict(
            "This response has already been acknowledged.".to_owned()
        ))
    );
    let mut unanswered = ticket_sample();
    unanswered.response = None;
    assert_eq!(
        run(tickets.acknowledge(&unanswered, "Confirmed", ACK_KEY)),
        Err(CustomerError::Invalid(
            "The company has not published a response yet.".to_owned()
        ))
    );
    assert_eq!(
        run(tickets.acknowledge(&ticket_sample(), &"x".repeat(501), ACK_KEY)),
        Err(CustomerError::Invalid(
            "Record a note of at most 500 characters.".to_owned()
        ))
    );
    let unslugged = HttpTicketPort::new(
        "http://127.0.0.1:4100",
        "",
        Vec::new(),
        rec.clone(),
    )
    .with_context(ctx());
    assert_eq!(
        run(unslugged.acknowledge(&ticket_sample(), "Confirmed", ACK_KEY)),
        Err(CustomerError::Invalid("holding slug is required".to_owned()))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_ticket_acknowledge_error_mapping_and_malformed_reply() {
    let ticket = ticket_sample();
    let port = HttpTicketPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        Rec::new(409, &err_body("already acknowledged")),
    )
    .with_context(ctx());
    assert_eq!(
        run(port.acknowledge(&ticket, "Confirmed", ACK_KEY)),
        Err(CustomerError::Conflict("already acknowledged".to_owned()))
    );
    let port = HttpTicketPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        Rec::new(403, &err_body("No access")),
    )
    .with_context(ctx());
    assert_eq!(
        run(port.acknowledge(&ticket, "Confirmed", ACK_KEY)),
        Err(CustomerError::Unauthorized)
    );
    let port = HttpTicketPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        Rec::down("connection refused"),
    )
    .with_context(ctx());
    assert_eq!(
        run(port.acknowledge(&ticket, "Confirmed", ACK_KEY)),
        Err(CustomerError::Unavailable("connection refused".to_owned()))
    );
    let port = HttpTicketPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        Rec::new(
            200,
            r#"{"data":{"id":"ack-other","bindingId":"bind-1","responseId":"resp-1","responseVersion":3,"status":"acknowledged","createdAt":1700000100000}}"#,
        ),
    )
    .with_context(ctx());
    assert_eq!(
        run(port.acknowledge(&ticket, "Confirmed", ACK_KEY)),
        Err(CustomerError::Unavailable(
            "invalid ticket acknowledgement".to_owned()
        ))
    );
}

#[test]
fn http_legal_enroll_posts_to_account_origin_without_credentials() {
    let rec = Rec::new(200, r#"{"data":{"enrolled":true}}"#);
    let port = HttpLegalPortalPort::for_enroll(
        "https://account.example.test",
        "acme",
        vec![
            ("cookie".to_owned(), "session=secret".to_owned()),
            ("authorization".to_owned(), "Bearer secret".to_owned()),
            ("host".to_owned(), "stale.example.test".to_owned()),
            ("origin".to_owned(), "https://evil.example.test".to_owned()),
            ("x-erpx-context-company".to_owned(), "co1".to_owned()),
            ("accept".to_owned(), "application/json".to_owned()),
        ],
        rec.clone(),
    )
    .expect("enroll port");
    let outcome = run(port.enroll(
        "invite-secret",
        "  Ada  ",
        "password-password",
        "lenroll-test-key-0001",
    ))
    .expect("enrolled");
    assert!(outcome.enrolled);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/legal-portal/enroll"
    );
    assert!(!calls[0].1.contains("invite-secret"));
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({
            "token": "invite-secret",
            "name": "Ada",
            "password": "password-password"
        })
    );
    assert_eq!(header(&calls[0].2, "cookie"), None);
    assert_eq!(header(&calls[0].2, "authorization"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("lenroll-test-key-0001")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header_count(&calls[0].2, "origin"), 1);
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://account.example.test")
    );
    assert_eq!(header(&calls[0].2, "host"), Some("account.example.test"));
}

#[test]
fn http_legal_enroll_local_validation_makes_no_call() {
    let invalid = CustomerError::Invalid(
        "Check the invitation link, your name, and your password, then try again.".to_owned(),
    );
    let rec = Rec::new(200, "{}");
    let port = HttpLegalPortalPort::new(
        "https://account.example.test",
        "acme",
        Vec::new(),
        rec.clone(),
    );
    assert_eq!(
        run(port.enroll("", "Ada", "password-password", "lenroll-test-key-0001")),
        Err(invalid.clone())
    );
    assert_eq!(
        run(port.enroll(
            "invite-secret",
            "   ",
            "password-password",
            "lenroll-test-key-0001"
        )),
        Err(invalid.clone())
    );
    assert_eq!(
        run(port.enroll(
            "invite-secret",
            "Ada",
            "short",
            "lenroll-test-key-0001"
        )),
        Err(invalid.clone())
    );
    assert_eq!(
        run(port.enroll(
            "invite-secret",
            &"a".repeat(101),
            "password-password",
            "lenroll-test-key-0001"
        )),
        Err(invalid)
    );
    assert!(rec.calls().is_empty());
    let bare = HttpLegalPortalPort::new("", "acme", Vec::new(), rec.clone());
    assert_eq!(
        run(bare.enroll(
            "invite-secret",
            "Ada",
            "password-password",
            "lenroll-test-key-0001"
        )),
        Err(CustomerError::Invalid("portal address is required".to_owned()))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_legal_enroll_error_mapping_and_malformed_reply() {
    let enroll = |rec: Rec| {
        run(
            HttpLegalPortalPort::new("https://account.example.test", "acme", Vec::new(), rec)
                .enroll(
                    "invite-secret",
                    "Ada",
                    "password-password",
                    "lenroll-test-key-0001",
                ),
        )
    };
    assert_eq!(
        enroll(Rec::new(200, r#"{"data":{"enrolled":false}}"#)),
        Err(CustomerError::Unavailable(
            "invalid enrollment reply".to_owned()
        ))
    );
    assert_eq!(
        enroll(Rec::new(409, &err_body("already enrolled"))),
        Err(CustomerError::Conflict("already enrolled".to_owned()))
    );
    assert_eq!(
        enroll(Rec::new(429, &err_body("too many attempts"))),
        Err(CustomerError::Unavailable("too many attempts".to_owned()))
    );
    assert_eq!(
        enroll(Rec::new(401, &err_body("Sign in"))),
        Err(CustomerError::Unauthorized)
    );
    assert_eq!(
        enroll(Rec::down("connection refused")),
        Err(CustomerError::Unavailable("connection refused".to_owned()))
    );
}

fn booking(rec: Rec) -> HttpBookingPort<Rec> {
    HttpBookingPort::new(
        "https://api.example.test",
        "acme",
        "https://acme.example.test",
        vec![
            ("authorization".to_owned(), "Bearer secret".to_owned()),
            ("cookie".to_owned(), "session=secret".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "co-spoof".to_owned(),
            ),
        ],
        rec,
    )
    .expect("booking port")
}

const QUOTE_JSON: &str = r#"{"propertyId":"hotel-1","currency":"THB","total":321000,"dueNow":0,"dueAtHotel":321000,"lines":[{"typeId":"type-1","rateId":"rate-1","arrival":"2026-11-01","departure":"2026-11-03","adults":2,"childAges":[],"quantity":1,"roomName":"Deluxe","rateName":"Base","inclusions":"","nights":[{"date":"2026-11-01","net":100000,"service":0,"tax":7000,"total":107000},{"date":"2026-11-02","net":200000,"service":0,"tax":14000,"total":214000}],"total":321000,"dueNow":0,"dueAtHotel":321000}]}"#;

fn room_selection(quantity: i64) -> RoomSelection {
    RoomSelection {
        type_id: "type-1".to_owned(),
        rate_id: "rate-1".to_owned(),
        arrival: "2026-11-01".to_owned(),
        departure: "2026-11-03".to_owned(),
        adults: 2,
        child_ages: Vec::new(),
        quantity,
    }
}

#[test]
fn http_booking_quote_posts_selection_without_credentials() {
    let reply = format!(r#"{{"data":{{"quote":{QUOTE_JSON},"token":"tok-1"}}}}"#);
    let rec = Rec::new(200, &reply);
    let port = booking(rec.clone());
    let quoted = run(port.quote("hotel-1", &[room_selection(2)])).expect("quote");
    assert_eq!(quoted.token, "tok-1");
    assert_eq!(quoted.quote.property_id, "hotel-1");
    assert_eq!(quoted.quote.total, 321000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://api.example.test/api/public/booking/acme/quote"
    );
    let body = sent(&calls[0]);
    assert_eq!(body["propertyId"], "hotel-1");
    assert_eq!(body["rooms"][0]["typeId"], "type-1");
    assert_eq!(body["rooms"][0]["rateId"], "rate-1");
    assert_eq!(body["rooms"][0]["quantity"], 2);
    assert_eq!(header(&calls[0].2, "authorization"), None);
    assert_eq!(header(&calls[0].2, "cookie"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://acme.example.test")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
}

#[test]
fn http_booking_quote_validation_makes_no_call() {
    let rec = Rec::new(200, "{}");
    let port = booking(rec.clone());
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    assert_eq!(
        run(port.quote("", &[room_selection(1)])),
        Err(invalid("property id is required"))
    );
    assert_eq!(
        run(port.quote("hotel-1", &[])),
        Err(invalid("Choose between 1 and 10 room selections."))
    );
    assert_eq!(
        run(port.quote("hotel-1", &[room_selection(0)])),
        Err(invalid("Rooms per selection must be between 1 and 20."))
    );
    let mut no_type = room_selection(1);
    no_type.type_id = String::new();
    assert_eq!(
        run(port.quote("hotel-1", &[no_type])),
        Err(invalid("Choose a room and rate to continue."))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_booking_quote_mismatch_and_error_mapping() {
    let other = QUOTE_JSON.replace(r#""propertyId":"hotel-1""#, r#""propertyId":"hotel-2""#);
    let reply = format!(r#"{{"data":{{"quote":{other},"token":"tok-1"}}}}"#);
    let port = booking(Rec::new(200, &reply));
    assert_eq!(
        run(port.quote("hotel-1", &[room_selection(1)])),
        Err(CustomerError::Unavailable("invalid booking response".to_owned()))
    );
    let port = booking(Rec::new(422, &err_body("bad rooms")));
    assert_eq!(
        run(port.quote("hotel-1", &[room_selection(1)])),
        Err(CustomerError::Invalid("bad rooms".to_owned()))
    );
    let port = booking(Rec::new(503, &err_body("booking down")));
    assert_eq!(
        run(port.quote("hotel-1", &[room_selection(1)])),
        Err(CustomerError::Unavailable("booking down".to_owned()))
    );
}

#[test]
fn http_booking_availability_posts_search() {
    let hotel = r#"{"id":"hotel-1","name":"Hotel One","description":"Desc","address":"1 Road","contactEmail":"stay@example.test","contactPhone":"021234567","currency":"THB","checkIn":"14:00","checkOut":"12:00","timezone":"Asia/Bangkok","roomContent":[{"typeId":"type-1","description":"Sea view"}]}"#;
    let reply = format!(r#"{{"data":[{{"hotel":{hotel},"offers":[{QUOTE_JSON}]}}]}}"#);
    let rec = Rec::new(200, &reply);
    let port = booking(rec.clone());
    let search = SearchInput {
        arrival: "2026-11-01".to_owned(),
        departure: "2026-11-03".to_owned(),
        adults: 2,
        child_ages: vec![4],
        quantity: 1,
    };
    let groups = run(port.availability(&search, Some("hotel-1"))).expect("availability");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].hotel.id, "hotel-1");
    assert_eq!(groups[0].offers.len(), 1);
    assert_eq!(groups[0].offers[0].total, 321000);
    let calls = rec.calls();
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://api.example.test/api/public/booking/acme/availability"
    );
    let body = sent(&calls[0]);
    assert_eq!(body["propertyId"], "hotel-1");
    assert_eq!(body["search"]["arrival"], "2026-11-01");
    assert_eq!(body["search"]["childAges"], serde_json::json!([4]));
    assert_eq!(body["search"]["quantity"], 1);
    let rec = Rec::new(200, "{}");
    let port = booking(rec.clone());
    let reversed = SearchInput {
        departure: "2026-11-01".to_owned(),
        ..search
    };
    assert_eq!(
        run(port.availability(&reversed, None)),
        Err(CustomerError::Invalid(
            "Choose a stay between 1 and 365 nights.".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
}

fn guest_input() -> GuestInput {
    GuestInput {
        name: "  Ada  ".to_owned(),
        email: "ada@example.test".to_owned(),
        phone: "021".to_owned(),
    }
}

#[test]
fn http_booking_reserve_posts_guest_with_key_and_parses_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"res-1","number":"BK-1","version":1,"state":"confirmed","hotel":{"id":"hotel-1","name":"Hotel One"},"guest":{"name":"Ada","email":"ada@example.test"},"currency":"THB","total":321000,"paymentState":"pay_at_hotel","managementToken":"tok-1"}}"#,
    );
    let port = booking(rec.clone());
    let receipt = run(port.reserve(
        "hotel-1",
        "quote-tok",
        &guest_input(),
        "  Late arrival  ",
        BOOK_KEY,
    ))
    .expect("reservation");
    assert_eq!(receipt.number, "BK-1");
    assert_eq!(receipt.state, "confirmed");
    assert_eq!(receipt.guest_name, "Ada");
    assert_eq!(receipt.management_token, "tok-1");
    assert_eq!(receipt.total, 321000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://api.example.test/api/public/booking/acme/reservations"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(BOOK_KEY));
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({
            "propertyId": "hotel-1",
            "quoteToken": "quote-tok",
            "guest": {"name": "Ada", "email": "ada@example.test", "phone": "021"},
            "notes": "Late arrival"
        })
    );
}

#[test]
fn http_booking_reserve_validation_makes_no_call() {
    let rec = Rec::new(200, "{}");
    let port = booking(rec.clone());
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    assert_eq!(
        run(port.reserve("hotel-1", "quote-tok", &guest_input(), "", "x")),
        Err(invalid("Use a valid Idempotency-Key for this action."))
    );
    assert_eq!(
        run(port.reserve("hotel-1", "", &guest_input(), "", BOOK_KEY)),
        Err(invalid("Review the original quote before reserving."))
    );
    let mut bad_email = guest_input();
    bad_email.email = "ada@".to_owned();
    assert_eq!(
        run(port.reserve("hotel-1", "quote-tok", &bad_email, "", BOOK_KEY)),
        Err(invalid("Enter a valid guest email address."))
    );
    assert_eq!(
        run(port.reserve(
            "hotel-1",
            "quote-tok",
            &guest_input(),
            &"n".repeat(2001),
            BOOK_KEY
        )),
        Err(invalid("Special requests must be at most 2000 characters."))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_booking_reserve_rejects_mismatched_receipt_and_conflict() {
    let port = booking(Rec::new(
        200,
        r#"{"data":{"id":"res-1","number":"BK-1","version":1,"state":"confirmed","hotel":{"id":"hotel-1","name":"Hotel One"},"guest":{"name":"Ada","email":"other@example.test"},"currency":"THB","total":321000,"paymentState":"pay_at_hotel","managementToken":"tok-1"}}"#,
    ));
    assert_eq!(
        run(port.reserve("hotel-1", "quote-tok", &guest_input(), "", BOOK_KEY)),
        Err(CustomerError::Unavailable("invalid booking response".to_owned()))
    );
    let port = booking(Rec::new(409, &err_body("sold out")));
    assert_eq!(
        run(port.reserve("hotel-1", "quote-tok", &guest_input(), "", BOOK_KEY)),
        Err(CustomerError::Conflict("sold out".to_owned()))
    );
}

#[test]
fn http_booking_recover_posts_number_and_email() {
    let rec = Rec::new(200, "{}");
    let port = booking(rec.clone());
    run(port.recover("  BK-1  ", "  ada@example.test  ")).expect("recover");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://api.example.test/api/public/booking/acme/recover"
    );
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({"number": "BK-1", "email": "ada@example.test"})
    );
    let rec = Rec::new(200, "{}");
    let port = booking(rec.clone());
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    assert_eq!(
        run(port.recover("  ", "ada@example.test")),
        Err(invalid("Enter the confirmation number."))
    );
    assert_eq!(
        run(port.recover("BK-1", "  ")),
        Err(invalid("Enter the booking email address."))
    );
    assert!(rec.calls().is_empty());
    let port = booking(Rec::new(503, &err_body("booking down")));
    assert_eq!(
        run(port.recover("BK-1", "ada@example.test")),
        Err(CustomerError::Unavailable("booking down".to_owned()))
    );
}

#[test]
fn http_booking_manage_posts_bearer_token_and_parses() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"res-1","number":"BK-1","state":"confirmed","hotel":{"name":"Hotel One"},"guest":{"name":"Ada"},"currency":"THB","total":321000,"paymentState":"pay_at_hotel","rooms":[{"id":"room-1","roomName":"Deluxe","arrival":"2026-11-01","departure":"2026-11-03","state":"confirmed"}]}}"#,
    );
    let port = booking(rec.clone());
    let managed = run(port.manage("manage-tok")).expect("managed booking");
    assert_eq!(managed.number, "BK-1");
    assert_eq!(managed.rooms.len(), 1);
    assert_eq!(managed.rooms[0].room_name, "Deluxe");
    let calls = rec.calls();
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://api.example.test/api/public/booking/acme/manage"
    );
    assert_eq!(calls[0].3, "{}");
    assert_eq!(
        header(&calls[0].2, "authorization"),
        Some("Bearer manage-tok")
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    let rec = Rec::new(200, "{}");
    let port = booking(rec.clone());
    let invalid = CustomerError::Invalid("Enter the private booking link token.".to_owned());
    assert_eq!(run(port.manage("")), Err(invalid.clone()));
    assert_eq!(run(port.manage("bad token")), Err(invalid));
    assert!(rec.calls().is_empty());
}

fn form_config() -> PublicFormConfig {
    PublicFormConfig::new("https://acme.example.test", "acme", "form-1")
        .with_origin("https://acme.example.test")
}

fn form_submission() -> PublicFormSubmission {
    PublicFormSubmission {
        contact_name: "  Ada Lovelace  ".to_owned(),
        contact_detail: "ada@example.test".to_owned(),
        brief: "Please help with delivery".to_owned(),
        consent: true,
        source: "Direct web form".to_owned(),
        campaign_id: Some("camp-1".to_owned()),
    }
}

#[test]
fn http_public_form_submit_sends_versioned_body_and_public_headers() {
    let rec = Rec::new(201, r#"{"data":{"id":"cand-1","status":"pending"}}"#);
    let port = HttpPublicFormPort::new(rec.clone());
    let receipt = port
        .submit(&form_config(), 2, &form_submission(), FORM_KEY)
        .expect("form receipt");
    assert_eq!(receipt.id, "cand-1");
    assert_eq!(receipt.status, "pending");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://acme.example.test/api/public/marketing/acme/form-1"
    );
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({
            "formVersion": 2,
            "contactName": "Ada Lovelace",
            "contactDetail": "ada@example.test",
            "brief": "Please help with delivery",
            "consentAccepted": true,
            "source": "Direct web form",
            "campaignId": "camp-1"
        })
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(FORM_KEY));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://acme.example.test")
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.example.test"));
    assert_eq!(header(&calls[0].2, "authorization"), None);
    assert_eq!(header(&calls[0].2, "cookie"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-public-ip"), None);
}

#[test]
fn http_public_form_submit_version_zero_is_rejected_without_call() {
    let rec = Rec::new(201, r#"{"data":{"id":"cand-2","status":"pending"}}"#);
    let port = HttpPublicFormPort::new(rec.clone());
    let mut draft = form_submission();
    draft.campaign_id = None;
    assert_eq!(
        port.submit(&form_config(), 0, &draft, FORM_KEY),
        Err(PublicFormError::Invalid(
            "Reload the approved form before submitting your request.".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_public_form_submit_local_validation_makes_no_call() {
    let rec = Rec::new(201, "{}");
    let port = HttpPublicFormPort::new(rec.clone());
    let invalid = |message: &str| PublicFormError::Invalid(message.to_owned());
    let no_origin = PublicFormConfig::new("https://acme.example.test", "acme", "form-1");
    assert_eq!(
        port.submit(&no_origin, 2, &form_submission(), FORM_KEY),
        Err(invalid(
            "Form origin is unavailable. Reload the page, then try again."
        ))
    );
    let mut no_consent = form_submission();
    no_consent.consent = false;
    assert_eq!(
        port.submit(&form_config(), 2, &no_consent, FORM_KEY),
        Err(invalid("Agree to be contacted about this request."))
    );
    let mut short = form_submission();
    short.contact_name = "A".to_owned();
    assert_eq!(
        port.submit(&form_config(), 2, &short, FORM_KEY),
        Err(invalid("Name must be between 2 and 160 characters."))
    );
    assert_eq!(
        port.submit(&form_config(), 2, &form_submission(), "bad key"),
        Err(invalid("Use a valid Idempotency-Key for this action."))
    );
    assert_eq!(
        port.submit(&form_config(), -1, &form_submission(), FORM_KEY),
        Err(invalid("Reload the approved form before submitting your request."))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_public_form_submit_error_mapping_and_bad_receipts() {
    let submit = |rec: Rec| {
        HttpPublicFormPort::new(rec).submit(&form_config(), 2, &form_submission(), FORM_KEY)
    };
    assert_eq!(
        submit(Rec::new(409, &err_body("Reload before submitting."))),
        Err(PublicFormError::Conflict(
            "Reload before submitting.".to_owned()
        ))
    );
    assert_eq!(
        submit(Rec::new(429, &err_body("slow down"))),
        Err(PublicFormError::RateLimited("slow down".to_owned()))
    );
    assert_eq!(
        submit(Rec::new(404, &err_body("gone"))),
        Err(PublicFormError::NotFound("gone".to_owned()))
    );
    assert_eq!(
        submit(Rec::new(201, r#"{"data":{"id":"cand-1","status":"ok"}}"#)),
        Err(PublicFormError::Unavailable(
            "invalid form acknowledgement".to_owned()
        ))
    );
    assert_eq!(
        submit(Rec::new(
            201,
            r#"{"data":{"id":"cand-1","status":"pending","extra":1}}"#
        )),
        Err(PublicFormError::Unavailable(
            "invalid form acknowledgement".to_owned()
        ))
    );
    assert_eq!(
        submit(Rec::down("connection refused")),
        Err(PublicFormError::Unavailable(
            "Form service is unavailable.".to_owned()
        ))
    );
}

fn evidence_set() -> SupportEvidenceSet {
    SupportEvidenceSet {
        id: "set-1".to_owned(),
        component_ref: "request_support".to_owned(),
        expected_target_version: 1,
        required_count: 1,
        state: "draft".to_owned(),
        links: vec![SupportEvidenceLink {
            id: "link-1".to_owned(),
            filename: "photo.png".to_owned(),
            source_state: "available".to_owned(),
            link_state: "draft".to_owned(),
        }],
    }
}

#[test]
fn ack_and_support_views_follow_intent_results() {
    let doc = portal_doc();
    assert!(acknowledgeable(&doc));
    assert!(supportable(&doc));
    let outcome = AckOutcome {
        id: "ack-1".to_owned(),
        binding_id: "b1".to_owned(),
        order_id: "o1".to_owned(),
        action: "acknowledge_delivery".to_owned(),
        status: "recorded".to_owned(),
        created_at: 1700000000000,
    };
    assert_eq!(ack_view_for(&doc, None, None), AckView::Ready);
    let intent = AckIntent {
        doc: doc.clone(),
        key: ACK_KEY.to_owned(),
    };
    assert_eq!(ack_view_for(&doc, Some(&intent), None), AckView::Sending);
    assert_eq!(
        ack_view_for(&doc, Some(&intent), Some(&Ok(None))),
        AckView::Sending
    );
    assert_eq!(
        ack_view_for(&doc, Some(&intent), Some(&Ok(Some(outcome.clone())))),
        AckView::Recorded(outcome.clone())
    );
    let conflict = CustomerError::Conflict("already recorded".to_owned());
    assert_eq!(
        ack_view_for(&doc, Some(&intent), Some(&Err(conflict.clone()))),
        AckView::Failed(conflict)
    );
    let mut other = portal_doc();
    other.id = "b9".to_owned();
    assert_eq!(ack_view_for(&other, Some(&intent), None), AckView::Hidden);
    let mut recorded = portal_doc();
    recorded.actions = vec!["acknowledge_delivery".to_owned()];
    assert!(!acknowledgeable(&recorded));
    assert_eq!(ack_view_for(&recorded, None, None), AckView::AlreadyRecorded);
    let mut shared = portal_doc();
    shared.state = "shared".to_owned();
    assert!(!acknowledgeable(&shared));
    assert!(!supportable(&shared));
    assert_eq!(ack_view_for(&shared, None, None), AckView::Hidden);
    let support_intent = SupportIntent {
        doc: doc.clone(),
        note: "Need help".to_owned(),
        sets: Vec::new(),
        key: SUPPORT_KEY.to_owned(),
    };
    assert_eq!(support_view_for(&doc, None, None), SupportView::Ready);
    assert_eq!(
        support_view_for(&doc, Some(&support_intent), None),
        SupportView::Sending
    );
    let mut support_outcome = outcome.clone();
    support_outcome.action = "request_support".to_owned();
    assert_eq!(
        support_view_for(
            &doc,
            Some(&support_intent),
            Some(&Ok(Some(support_outcome.clone())))
        ),
        SupportView::Recorded(support_outcome)
    );
    assert_eq!(
        support_view_for(&doc, Some(&support_intent), Some(&Ok(Some(outcome)))),
        SupportView::Failed(CustomerError::Unavailable(
            "invalid support request".to_owned()
        ))
    );
    let mut requested = portal_doc();
    requested.actions = vec!["request_support".to_owned()];
    assert!(!supportable(&requested));
    assert_eq!(
        support_view_for(&requested, None, None),
        SupportView::AlreadyRecorded
    );
}

#[test]
fn evidence_views_follow_intent_and_selection() {
    let doc = portal_doc();
    let set = evidence_set();
    assert_eq!(evidence_view_for(&doc, None, None), EvidenceView::Idle);
    let intent = EvidenceIntent { doc: doc.clone() };
    assert_eq!(
        evidence_view_for(&doc, Some(&intent), None),
        EvidenceView::Loading
    );
    assert_eq!(
        evidence_view_for(&doc, Some(&intent), Some(&Ok(None))),
        EvidenceView::Loading
    );
    let sets = vec![set.clone()];
    assert_eq!(
        evidence_view_for(&doc, Some(&intent), Some(&Ok(Some(sets.clone())))),
        EvidenceView::Ready(sets)
    );
    let down = CustomerError::Unavailable("connection refused".to_owned());
    assert_eq!(
        evidence_view_for(&doc, Some(&intent), Some(&Err(down.clone()))),
        EvidenceView::Failed(down)
    );
    let mut stale_doc = portal_doc();
    stale_doc.binding_version = 2;
    let stale_intent = EvidenceIntent { doc: stale_doc };
    assert_eq!(
        evidence_view_for(&doc, Some(&stale_intent), None),
        EvidenceView::Idle
    );
    assert!(evidence_bindable(&doc, &set));
    assert_eq!(evidence_label(&set), "photo.png");
    let unlinked = SupportEvidenceSet {
        links: Vec::new(),
        ..set.clone()
    };
    assert_eq!(evidence_label(&unlinked), "set-1");
    assert!(!evidence_bindable(&doc, &unlinked));
    let selected = toggle_set(&[], "set-1");
    assert_eq!(selected, vec!["set-1"]);
    assert_eq!(toggle_set(&selected, "set-1"), Vec::<String>::new());
    let ready = EvidenceView::Ready(vec![set]);
    assert_eq!(selected_labels(&ready, &selected), vec!["photo.png"]);
    assert_eq!(
        selected_labels(&EvidenceView::Idle, &selected),
        Vec::<String>::new()
    );
}

#[test]
fn org_and_quick_views_follow_intent_results() {
    let items = vec![OrgChoice {
        id: "co2".to_owned(),
        slug: "north".to_owned(),
        name: "Northstar".to_owned(),
    }];
    let list = OrgList {
        items: items.clone(),
        active_id: Some("co1".to_owned()),
    };
    assert_eq!(org_view_for(None, None, None, None), OrgView::Wait);
    let down = CustomerError::Unavailable("connection refused".to_owned());
    assert_eq!(
        org_view_for(Some(&Err(down.clone())), None, None, None),
        OrgView::Fail(down)
    );
    assert_eq!(
        org_view_for(Some(&Ok(list)), None, None, None),
        OrgView::Ready {
            items,
            active_id: Some("co1".to_owned())
        }
    );
    let intent = OrgIntent {
        org_id: "co2".to_owned(),
        key: ORG_KEY.to_owned(),
    };
    assert_eq!(
        org_view_for(None, Some(&intent), None, None),
        OrgView::Sending("co2".to_owned())
    );
    assert_eq!(
        org_view_for(
            None,
            Some(&intent),
            None,
            Some(&Ok(Some(OrgSwitch {
                organization_id: "co2".to_owned()
            })))
        ),
        OrgView::Switched("co2".to_owned())
    );
    assert_eq!(
        org_view_for(
            None,
            Some(&intent),
            None,
            Some(&Ok(Some(OrgSwitch {
                organization_id: "co1".to_owned()
            })))
        ),
        OrgView::Failed(CustomerError::Unavailable(
            "invalid organization switch".to_owned()
        ))
    );
    assert!(org_changed(&Some("co1".to_owned()), &Some("co2".to_owned())));
    assert!(!org_changed(&Some("co1".to_owned()), &Some("co1".to_owned())));
    let saved = QuickAccess {
        pinned_ids: vec!["order:b1".to_owned()],
        version: 2,
    };
    let quick_intent = QuickIntent {
        pins: saved.pinned_ids.clone(),
        expected_version: 1,
        key: PIN_KEY.to_owned(),
    };
    assert_eq!(quick_view_for(None, None, None), QuickView::Ready);
    let local = CustomerError::Unavailable("down".to_owned());
    assert_eq!(
        quick_view_for(None, Some(&local), None),
        QuickView::Failed(local)
    );
    assert_eq!(
        quick_view_for(Some(&quick_intent), None, None),
        QuickView::Sending
    );
    assert_eq!(
        quick_view_for(Some(&quick_intent), None, Some(&Ok(None))),
        QuickView::Sending
    );
    assert_eq!(
        quick_view_for(Some(&quick_intent), None, Some(&Ok(Some(saved.clone())))),
        QuickView::Saved(saved)
    );
    let other = QuickAccess {
        pinned_ids: vec!["order:b2".to_owned()],
        version: 2,
    };
    assert_eq!(
        quick_view_for(Some(&quick_intent), None, Some(&Ok(Some(other)))),
        QuickView::Failed(CustomerError::Unavailable(
            "invalid quick-access preference".to_owned()
        ))
    );
}

const ENROLL_KEY: &str = "penroll0123456789abcdef0123456789abcdef";
const PORTAL_SIGNUP_REPLY: &str = r#"{"token":null,"user":{"id":"u1","name":"Ada","email":"ada@example.test","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z"}}"#;
const PORTAL_ACCEPT_REPLY: &str = r#"{"data":{"bindingId":"bind-1","holdingSlug":"acme","accepted":true,"portalUrl":"https://account.example.test/customer-portal/acme"}}"#;

fn portal_enroll(rec: Rec) -> HttpPortalEnrollPort<Rec> {
    HttpPortalEnrollPort::for_enroll(
        "https://account.example.test",
        vec![
            (
                "cookie".to_owned(),
                "erpx-account.session_token=session-secret".to_owned(),
            ),
            ("authorization".to_owned(), "Bearer secret".to_owned()),
            ("host".to_owned(), "stale.example.test".to_owned()),
            ("origin".to_owned(), "https://evil.example.test".to_owned()),
            ("x-erpx-context-company".to_owned(), "co1".to_owned()),
            ("accept".to_owned(), "application/json".to_owned()),
        ],
        rec,
    )
    .expect("portal enroll port")
}

#[test]
fn http_portal_enroll_signup_posts_action_and_parses_receipt() {
    let rec = Rec::new(200, PORTAL_SIGNUP_REPLY);
    let port = portal_enroll(rec.clone());
    let created = run(port.signup("invite-secret", "  Ada  ", "password-password", ENROLL_KEY))
        .expect("portal signup");
    assert_eq!(
        created,
        PortalSignup {
            id: "u1".to_owned(),
            email: "ada@example.test".to_owned(),
            email_verified: false,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/customer-portal/enroll"
    );
    assert!(!calls[0].1.contains("invite-secret"));
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({
            "action": "signup",
            "token": "invite-secret",
            "name": "Ada",
            "password": "password-password"
        })
    );
    assert_eq!(header(&calls[0].2, "cookie"), None);
    assert_eq!(header(&calls[0].2, "authorization"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header_count(&calls[0].2, "idempotency-key"), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(ENROLL_KEY));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header_count(&calls[0].2, "origin"), 1);
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://account.example.test")
    );
    assert_eq!(header(&calls[0].2, "host"), Some("account.example.test"));
}

#[test]
fn http_portal_enroll_accept_keeps_cookie_and_parses_receipt() {
    let rec = Rec::new(200, PORTAL_ACCEPT_REPLY);
    let port = portal_enroll(rec.clone());
    let accepted = run(port.accept("invite-secret", ENROLL_KEY)).expect("portal accept");
    assert_eq!(
        accepted,
        PortalAccept {
            binding_id: "bind-1".to_owned(),
            holding_slug: "acme".to_owned(),
            portal_url: Some("https://account.example.test/customer-portal/acme".to_owned()),
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/customer-portal/enroll"
    );
    assert_eq!(
        sent(&calls[0]),
        serde_json::json!({"action": "accept", "token": "invite-secret"})
    );
    assert_eq!(
        header(&calls[0].2, "cookie"),
        Some("erpx-account.session_token=session-secret")
    );
    assert_eq!(header(&calls[0].2, "authorization"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(ENROLL_KEY));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://account.example.test")
    );
}

#[test]
fn http_portal_enroll_accept_replays_same_receipt_with_same_key() {
    let rec = Rec::new(200, PORTAL_ACCEPT_REPLY);
    let port = portal_enroll(rec.clone());
    let first = run(port.accept("invite-secret", ENROLL_KEY)).expect("first accept");
    let replay = run(port.accept("invite-secret", ENROLL_KEY)).expect("accept replay");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(ENROLL_KEY));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some(ENROLL_KEY));
    assert_eq!(sent(&calls[0]), sent(&calls[1]));
}

#[test]
fn http_portal_enroll_signup_replay_reuses_key_and_receipt() {
    let rec = Rec::new(200, PORTAL_SIGNUP_REPLY);
    let port = portal_enroll(rec.clone());
    let first = run(port.signup("invite-secret", "Ada", "password-password", ENROLL_KEY))
        .expect("first signup");
    let replay = run(port.signup("invite-secret", "Ada", "password-password", ENROLL_KEY))
        .expect("signup replay");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some(ENROLL_KEY));
    assert_eq!(sent(&calls[0]), sent(&calls[1]));
}

#[test]
fn http_portal_enroll_local_validation_makes_no_call() {
    let bad_key = CustomerError::Invalid("Use a valid Idempotency-Key for this action.".to_owned());
    let bad_signup = CustomerError::Invalid(
        "Check the invitation link, your name, and your password, then try again.".to_owned(),
    );
    let bad_accept =
        CustomerError::Invalid("Check the invitation link, then try again.".to_owned());
    let rec = Rec::new(200, "{}");
    let port = portal_enroll(rec.clone());
    assert_eq!(
        run(port.signup("invite-secret", "Ada", "password-password", "bad key")),
        Err(bad_key.clone())
    );
    assert_eq!(
        run(port.signup("", "Ada", "password-password", ENROLL_KEY)),
        Err(bad_signup.clone())
    );
    assert_eq!(
        run(port.signup(&"t".repeat(2049), "Ada", "password-password", ENROLL_KEY)),
        Err(bad_signup.clone())
    );
    assert_eq!(
        run(port.signup("invite-secret", "   ", "password-password", ENROLL_KEY)),
        Err(bad_signup.clone())
    );
    assert_eq!(
        run(port.signup("invite-secret", &"a".repeat(101), "password-password", ENROLL_KEY)),
        Err(bad_signup.clone())
    );
    assert_eq!(
        run(port.signup("invite-secret", "Ada", "short", ENROLL_KEY)),
        Err(bad_signup.clone())
    );
    assert_eq!(
        run(port.signup("invite-secret", "Ada", &"p".repeat(201), ENROLL_KEY)),
        Err(bad_signup)
    );
    assert_eq!(run(port.accept("", ENROLL_KEY)), Err(bad_accept.clone()));
    assert_eq!(
        run(port.accept(&"t".repeat(2049), ENROLL_KEY)),
        Err(bad_accept)
    );
    assert_eq!(
        run(port.accept("invite-secret", "bad key")),
        Err(bad_key)
    );
    let bare = HttpPortalEnrollPort::new("", Vec::new(), rec.clone());
    assert_eq!(
        run(bare.signup("invite-secret", "Ada", "password-password", ENROLL_KEY)),
        Err(CustomerError::Invalid("portal address is required".to_owned()))
    );
    assert_eq!(
        run(bare.accept("invite-secret", ENROLL_KEY)),
        Err(CustomerError::Invalid("portal address is required".to_owned()))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_portal_enroll_forbidden_and_error_mapping() {
    let accept = |rec: Rec| run(portal_enroll(rec).accept("invite-secret", ENROLL_KEY));
    assert_eq!(
        accept(Rec::new(401, &err_body("Sign in again to accept this invitation."))),
        Err(CustomerError::Unauthorized)
    );
    assert_eq!(
        accept(Rec::new(403, &err_body("Use the Account application origin."))),
        Err(CustomerError::Unauthorized)
    );
    assert_eq!(
        accept(Rec::new(404, &err_body("Not found."))),
        Err(CustomerError::NotFound)
    );
    let signup = |rec: Rec| {
        run(portal_enroll(rec).signup("invite-secret", "Ada", "password-password", ENROLL_KEY))
    };
    assert_eq!(
        signup(Rec::new(429, &err_body("Too many attempts."))),
        Err(CustomerError::Unavailable(
            "Too many attempts.".to_owned()
        ))
    );
    assert_eq!(
        signup(Rec::new(
            503,
            &err_body("Verification email could not be sent.")
        )),
        Err(CustomerError::Unavailable(
            "Verification email could not be sent.".to_owned()
        ))
    );
    assert_eq!(
        signup(Rec::new(409, &err_body("Invitation already used."))),
        Err(CustomerError::Conflict("Invitation already used.".to_owned()))
    );
    assert_eq!(
        signup(Rec::new(422, &err_body("Provide a complete enrollment request."))),
        Err(CustomerError::Invalid(
            "Provide a complete enrollment request.".to_owned()
        ))
    );
    assert_eq!(
        accept(Rec::down("connection refused")),
        Err(CustomerError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn http_portal_enroll_malformed_and_mismatched_receipts_fail_closed() {
    let bad = CustomerError::Unavailable("invalid enrollment reply".to_owned());
    let signup = |body: &str| {
        run(
            HttpPortalEnrollPort::new("https://account.example.test", Vec::new(), Rec::new(200, body))
                .signup("invite-secret", "Ada", "password-password", ENROLL_KEY),
        )
    };
    assert_eq!(
        signup(
            r#"{"token":"issued","user":{"id":"u1","name":"Ada","email":"ada@example.test","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z"}}"#
        ),
        Err(bad.clone())
    );
    assert_eq!(
        signup(
            r#"{"token":null,"user":{"id":"u1","name":"Ada","email":"Ada@Example.Test","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z"}}"#
        ),
        Err(bad.clone())
    );
    assert_eq!(
        signup(
            r#"{"token":null,"user":{"id":"u1","name":"Ada","email":"ada@example.test","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00.000Z"}}"#
        ),
        Err(bad.clone())
    );
    assert_eq!(
        signup(
            r#"{"token":null,"user":{"id":"u1","name":"Ada","email":"ada@example.test","emailVerified":"no","image":null,"createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z"}}"#
        ),
        Err(bad.clone())
    );
    let accept = |body: &str| {
        run(
            HttpPortalEnrollPort::new("https://account.example.test", Vec::new(), Rec::new(200, body))
                .accept("invite-secret", ENROLL_KEY),
        )
    };
    assert_eq!(
        accept(
            r#"{"data":{"bindingId":"bind-1","holdingSlug":"acme","accepted":false}}"#
        ),
        Err(bad.clone())
    );
    assert_eq!(
        accept(
            r#"{"data":{"bindingId":"bind-1","holdingSlug":"acme","accepted":true,"extra":1}}"#
        ),
        Err(bad.clone())
    );
    assert_eq!(
        accept(
            r#"{"data":{"bindingId":"bind-1","holdingSlug":"acme","accepted":true,"portalUrl":"https://portal.example.test/customer-portal/other"}}"#
        ),
        Err(bad.clone())
    );
    assert_eq!(
        accept(
            r#"{"data":{"bindingId":"bind-1","holdingSlug":"acme","accepted":true,"portalUrl":"http://portal.example.test/customer-portal/acme"}}"#
        ),
        Err(bad)
    );
    let bare = accept(r#"{"data":{"bindingId":"bind-1","holdingSlug":"acme","accepted":true}}"#)
        .expect("accept without portal url");
    assert_eq!(bare.portal_url, None);
    let relative = accept(
        r#"{"data":{"bindingId":"bind-1","holdingSlug":"acme","accepted":true,"portalUrl":"/customer-portal/acme"}}"#,
    )
    .expect("accept with relative portal url");
    assert_eq!(
        relative.portal_url.as_deref(),
        Some("/customer-portal/acme")
    );
}

#[test]
fn portal_enroll_views_follow_intent_results() {
    let signup_intent = SignupIntent {
        token: "invite-secret".to_owned(),
        name: "Ada".to_owned(),
        password: "password-password".to_owned(),
        key: ENROLL_KEY.to_owned(),
    };
    let created = PortalSignup {
        id: "u1".to_owned(),
        email: "ada@example.test".to_owned(),
        email_verified: false,
    };
    assert_eq!(signup_view_for(None, None), SignupView::Idle);
    assert_eq!(
        signup_view_for(Some(&signup_intent), None),
        SignupView::Sending
    );
    assert_eq!(
        signup_view_for(Some(&signup_intent), Some(&Ok(None))),
        SignupView::Sending
    );
    assert_eq!(
        signup_view_for(Some(&signup_intent), Some(&Ok(Some(created.clone())))),
        SignupView::Created(created)
    );
    let failed = CustomerError::Unauthorized;
    assert_eq!(
        signup_view_for(Some(&signup_intent), Some(&Err(failed.clone()))),
        SignupView::Failed(failed)
    );
    let accept_intent = AcceptIntent {
        token: "invite-secret".to_owned(),
        key: ENROLL_KEY.to_owned(),
    };
    let accepted = PortalAccept {
        binding_id: "bind-1".to_owned(),
        holding_slug: "acme".to_owned(),
        portal_url: Some("/customer-portal/acme".to_owned()),
    };
    assert_eq!(accept_view_for(None, None), AcceptView::Idle);
    assert_eq!(
        accept_view_for(Some(&accept_intent), None),
        AcceptView::Sending
    );
    assert_eq!(
        accept_view_for(Some(&accept_intent), Some(&Ok(Some(accepted.clone())))),
        AcceptView::Accepted(accepted)
    );
    assert_eq!(
        accept_view_for(
            Some(&accept_intent),
            Some(&Err(CustomerError::Conflict("used".to_owned())))
        ),
        AcceptView::Failed(CustomerError::Conflict("used".to_owned()))
    );
}

#[test]
fn portal_enroll_route_parses_fragment_token_without_path_leak() {
    let route = PublicRoute::parse("/customer-portal/enroll#token=secret-token").unwrap();
    assert_eq!(
        route,
        PublicRoute::portal_enroll(Some(
            erpx_customer_product_ui::EnrollToken::new("secret-token").unwrap()
        ))
    );
    assert_eq!(
        route.enroll_token().unwrap().as_str(),
        "secret-token"
    );
    assert_eq!(route.path(), "/customer-portal/enroll");
    assert_eq!(route.holding_slug(), None);
    assert!(route.scoped_to("acme"));
    assert!(!format!("{route:?}").contains("secret-token"));
    assert_eq!(
        PublicRoute::parse("/customer-portal/enroll"),
        Ok(PublicRoute::portal_enroll(None))
    );
    assert_eq!(
        PublicRoute::parse("/customer-portal/enroll?token=secret-token"),
        Err(erpx_customer_product_ui::PublicRouteError::InvalidQuery)
    );
    assert_eq!(
        PublicRoute::parse("/customer-portal/enroll#token="),
        Err(erpx_customer_product_ui::PublicRouteError::InvalidToken)
    );
    assert_eq!(
        PublicRoute::parse("/customer-portal/acme/enroll"),
        Err(erpx_customer_product_ui::PublicRouteError::UnknownRoute)
    );
}

#[test]
fn mock_portal_enroll_port_default_fails_closed() {
    let mock = Mock::sample();
    assert!(mock.portal_enroll_port().is_none());
}

#[derive(Clone)]
struct RecBytes {
    log: Arc<Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>>,
    reply: Arc<(u16, String)>,
}

impl RecBytes {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new((status, body.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, Vec<(String, String)>, Vec<u8>)> {
        self.log.lock().expect("bytes log lock").clone()
    }
}

impl BytesTransport for RecBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("bytes log lock").push((
            url.to_owned(),
            headers.to_vec(),
            body.to_vec(),
        ));
        let (status, reply) = self.reply.as_ref();
        Ok(TransportResponse {
            status: *status,
            body: reply.clone(),
        })
    }
}

fn attachment_port(rec: Rec) -> HttpAttachmentPort<Rec> {
    HttpAttachmentPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec,
    )
}

fn attachment_upload_file() -> UploadFile {
    UploadFile {
        name: "photo.png".to_owned(),
        media_type: "image/png".to_owned(),
        bytes: Arc::new(b"png-bytes".to_vec()),
    }
}

fn reservation() -> EvidenceReservation {
    EvidenceReservation {
        upload_intent_id: "up-1".to_owned(),
        attachment_link_id: "link-1".to_owned(),
        upload_url: "/api/customer-portal/acme/attachments/uploads/up-1/content".to_owned(),
        expires_at: 1_700_000_000_000,
    }
}

const CREATED_SET_BODY: &str = r#"{"data":{"id":"set-1","targetType":"customer_access_binding","targetId":"b1","componentKind":"action","componentRef":"request_support","purposeKey":"customer_support_evidence","expectedTargetVersion":1,"requiredCount":0,"state":"draft","links":[]}}"#;
const RESERVE_BODY: &str = r#"{"data":{"uploadIntentId":"up-1","attachmentLinkId":"link-1","uploadUrl":"/api/customer-portal/acme/attachments/uploads/up-1/content","expiresAt":1700000000000}}"#;
const UPLOAD_BODY: &str = r#"{"data":{"uploadIntentId":"up-1","attachmentLinkId":"link-1","sourceId":"src-1","state":"quarantined","status":"scan_pending"}}"#;
const STATUS_BODY: &str = r#"{"data":{"linkId":"link-1","setId":"set-1","sourceState":"available","linkState":"draft","scan":{"attempts":1,"lastResult":"clean"},"previewAvailable":true,"bindable":true,"expiresAt":1700000000000,"boundAt":null,"withdrawnAt":null}}"#;
const WITHDRAW_BODY: &str = r#"{"data":{"linkId":"link-1","setId":"set-1","sourceState":"available","linkState":"withdrawn","scan":{"attempts":1,"lastResult":"clean"},"previewAvailable":false,"bindable":false,"expiresAt":1700000000000,"boundAt":null,"withdrawnAt":1700000001000}}"#;
const ATTACH_KEY: &str = "attach-key-0001";

#[test]
fn http_attachment_create_set_posts_expected_version_and_parses() {
    let rec = Rec::new(201, CREATED_SET_BODY);
    let port = attachment_port(rec.clone());
    let set = run(port.create_set(&portal_doc(), ATTACH_KEY)).expect("created set");
    assert_eq!(set.id, "set-1");
    assert_eq!(set.component_ref, "request_support");
    assert_eq!(set.expected_target_version, 1);
    assert_eq!(set.state, "draft");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/attachment-sets"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(ATTACH_KEY));
    let body: Value = serde_json::from_str(&calls[0].3).expect("create body");
    assert_eq!(body["targetType"], "customer_access_binding");
    assert_eq!(body["targetId"], "b1");
    assert_eq!(body["componentKind"], "action");
    assert_eq!(body["componentRef"], "request_support");
    assert_eq!(body["purposeKey"], "customer_support_evidence");
    assert_eq!(body["expectedTargetVersion"], 1);
}

#[test]
fn http_attachment_create_set_validation_makes_no_call() {
    let rec = Rec::new(201, CREATED_SET_BODY);
    let port = attachment_port(rec.clone());
    let mut stale = portal_doc();
    stale.binding_version = 0;
    assert!(matches!(
        run(port.create_set(&stale, ATTACH_KEY)),
        Err(CustomerError::Invalid(_))
    ));
    assert!(matches!(
        run(port.create_set(&portal_doc(), "short")),
        Err(CustomerError::Invalid(_))
    ));
    let mut blank = portal_doc();
    blank.id = String::new();
    assert!(matches!(
        run(port.create_set(&blank, ATTACH_KEY)),
        Err(CustomerError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_attachment_create_set_forbidden_conflict_and_mismatched_receipt() {
    let denied = attachment_port(Rec::new(403, &err_body("No portal access")));
    assert_eq!(
        run(denied.create_set(&portal_doc(), ATTACH_KEY)),
        Err(CustomerError::Unauthorized)
    );
    let conflict = attachment_port(Rec::new(
        409,
        &err_body("The document changed before commit."),
    ));
    assert!(matches!(
        run(conflict.create_set(&portal_doc(), ATTACH_KEY)),
        Err(CustomerError::Conflict(_))
    ));
    let wrong_target = CREATED_SET_BODY.replace(r#""targetId":"b1""#, r#""targetId":"b9""#);
    let port = attachment_port(Rec::new(201, &wrong_target));
    assert_eq!(
        run(port.create_set(&portal_doc(), ATTACH_KEY)),
        Err(CustomerError::Unavailable(
            "invalid support evidence reply".to_owned()
        ))
    );
    let wrong_state = CREATED_SET_BODY.replace(r#""state":"draft""#, r#""state":"bound""#);
    let port = attachment_port(Rec::new(201, &wrong_state));
    assert!(matches!(
        run(port.create_set(&portal_doc(), ATTACH_KEY)),
        Err(CustomerError::Unavailable(_))
    ));
}

#[test]
fn http_attachment_reserve_posts_file_and_parses_reservation() {
    let rec = Rec::new(201, RESERVE_BODY);
    let port = attachment_port(rec.clone());
    let file = attachment_upload_file();
    let reserved = run(port.reserve_file(
        "set-1",
        " photo.png ",
        &file.media_type,
        file.bytes.len() as i64,
        ATTACH_KEY,
    ))
    .expect("reservation");
    assert_eq!(reserved, reservation());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/attachment-sets/set-1/files"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(ATTACH_KEY));
    let body: Value = serde_json::from_str(&calls[0].3).expect("reserve body");
    assert_eq!(body["filename"], "photo.png");
    assert_eq!(body["mediaType"], "image/png");
    assert_eq!(body["bytes"], 9);
    assert!(body["caption"].is_null());
}

#[test]
fn http_attachment_reserve_validation_makes_no_call() {
    let rec = Rec::new(201, RESERVE_BODY);
    let port = attachment_port(rec.clone());
    assert!(matches!(
        run(port.reserve_file("", "photo.png", "image/png", 9, ATTACH_KEY)),
        Err(CustomerError::Invalid(_))
    ));
    assert!(matches!(
        run(port.reserve_file("set-1", "  ", "image/png", 9, ATTACH_KEY)),
        Err(CustomerError::Invalid(_))
    ));
    assert!(matches!(
        run(port.reserve_file("set-1", "photo.png", "", 9, ATTACH_KEY)),
        Err(CustomerError::Invalid(_))
    ));
    assert!(matches!(
        run(port.reserve_file("set-1", "photo.png", "image/png", 0, ATTACH_KEY)),
        Err(CustomerError::Invalid(_))
    ));
    assert!(matches!(
        run(port.reserve_file(
            "set-1",
            "photo.png",
            "image/png",
            UPLOAD_MAX_BYTES + 1,
            ATTACH_KEY
        )),
        Err(CustomerError::Invalid(_))
    ));
    assert!(matches!(
        run(port.reserve_file("set-1", "photo.png", "image/png", 9, "short")),
        Err(CustomerError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let denied = attachment_port(Rec::new(403, &err_body("No portal access")));
    assert_eq!(
        run(denied.reserve_file("set-1", "photo.png", "image/png", 9, ATTACH_KEY)),
        Err(CustomerError::Unauthorized)
    );
}

#[test]
fn http_attachment_upload_puts_bytes_and_parses_receipt() {
    let bytes = RecBytes::new(202, UPLOAD_BODY);
    let port = attachment_port(Rec::new(200, "{}")).with_upload_transport(Arc::new(bytes.clone()));
    assert!(port.upload_available());
    let file = attachment_upload_file();
    let uploaded = run(port.upload_file(&reservation(), &file.media_type, &file.bytes))
        .expect("upload receipt");
    assert_eq!(uploaded.upload_intent_id, "up-1");
    assert_eq!(uploaded.attachment_link_id, "link-1");
    assert_eq!(uploaded.source_id, "src-1");
    assert_eq!(uploaded.state, "quarantined");
    let calls = bytes.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].0,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/uploads/up-1/content"
    );
    assert_eq!(header(&calls[0].1, "content-type"), Some("image/png"));
    assert_eq!(calls[0].2, b"png-bytes".to_vec());
}

#[test]
fn http_attachment_upload_without_transport_and_bad_reservation_fail_closed() {
    let port = attachment_port(Rec::new(202, UPLOAD_BODY));
    assert!(!port.upload_available());
    assert_eq!(
        run(port.upload_file(&reservation(), "image/png", b"png-bytes")),
        Err(CustomerError::Unavailable(
            "Support evidence uploads are not available in this workspace.".to_owned()
        ))
    );
    let bytes = RecBytes::new(202, UPLOAD_BODY);
    let port = attachment_port(Rec::new(200, "{}")).with_upload_transport(Arc::new(bytes.clone()));
    assert!(matches!(
        run(port.upload_file(&reservation(), "image/png", b"")),
        Err(CustomerError::Invalid(_))
    ));
    let mut evil = reservation();
    evil.upload_url = "https://evil.example.test/steal".to_owned();
    assert_eq!(
        run(port.upload_file(&evil, "image/png", b"png-bytes")),
        Err(CustomerError::Unavailable(
            "invalid support evidence reply".to_owned()
        ))
    );
    assert!(bytes.calls().is_empty());
}

#[test]
fn http_attachment_upload_rejects_mismatched_receipt_and_forbidden() {
    let file = attachment_upload_file();
    let wrong_intent = UPLOAD_BODY.replace(r#""uploadIntentId":"up-1""#, r#""uploadIntentId":"up-9""#);
    let bytes = RecBytes::new(202, &wrong_intent);
    let port = attachment_port(Rec::new(200, "{}")).with_upload_transport(Arc::new(bytes));
    assert!(matches!(
        run(port.upload_file(&reservation(), &file.media_type, &file.bytes)),
        Err(CustomerError::Unavailable(_))
    ));
    let wrong_status = UPLOAD_BODY.replace("scan_pending", "available");
    let bytes = RecBytes::new(202, &wrong_status);
    let port = attachment_port(Rec::new(200, "{}")).with_upload_transport(Arc::new(bytes));
    assert!(matches!(
        run(port.upload_file(&reservation(), &file.media_type, &file.bytes)),
        Err(CustomerError::Unavailable(_))
    ));
    let bytes = RecBytes::new(403, &err_body("No portal access"));
    let port = attachment_port(Rec::new(200, "{}")).with_upload_transport(Arc::new(bytes));
    assert_eq!(
        run(port.upload_file(&reservation(), &file.media_type, &file.bytes)),
        Err(CustomerError::Unauthorized)
    );
}

#[test]
fn http_attachment_withdraw_posts_reason_and_replays_same_key() {
    let rec = Rec::new(200, WITHDRAW_BODY);
    let port = attachment_port(rec.clone());
    let key = evidence_withdraw_key("link-1", " duplicate upload ");
    let first = run(port.withdraw_file("link-1", " duplicate upload ", &key)).expect("withdraw");
    assert_eq!(first.link_state, "withdrawn");
    assert_eq!(first.withdrawn_at, Some(1_700_000_001_000));
    let replay = run(port.withdraw_file("link-1", " duplicate upload ", &key)).expect("replay");
    assert_eq!(replay, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/attachment-links/link-1/withdraw"
    );
    assert_eq!(calls[0].3, r#"{"reason":"duplicate upload"}"#);
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_attachment_withdraw_validation_and_errors_make_no_wrong_call() {
    let rec = Rec::new(200, WITHDRAW_BODY);
    let port = attachment_port(rec.clone());
    assert!(matches!(
        run(port.withdraw_file("link-1", " ab ", ATTACH_KEY)),
        Err(CustomerError::Invalid(_))
    ));
    assert!(matches!(
        run(port.withdraw_file("", "duplicate upload", ATTACH_KEY)),
        Err(CustomerError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let denied = attachment_port(Rec::new(403, &err_body("No portal access")));
    assert_eq!(
        run(denied.withdraw_file("link-1", "duplicate upload", ATTACH_KEY)),
        Err(CustomerError::Unauthorized)
    );
    let still_draft = attachment_port(Rec::new(200, STATUS_BODY));
    assert_eq!(
        run(still_draft.withdraw_file("link-1", "duplicate upload", ATTACH_KEY)),
        Err(CustomerError::Unavailable(
            "malformed support evidence status".to_owned()
        ))
    );
}

#[test]
fn http_attachment_link_status_parses_and_denies() {
    let rec = Rec::new(200, STATUS_BODY);
    let port = attachment_port(rec.clone());
    let status = run(port.link_status("link-1")).expect("link status");
    assert_eq!(status.link_id, "link-1");
    assert_eq!(status.set_id, "set-1");
    assert_eq!(status.source_state.as_deref(), Some("available"));
    assert_eq!(status.link_state, "draft");
    assert_eq!(status.scan_attempts, 1);
    assert_eq!(status.scan_last_result.as_deref(), Some("clean"));
    assert!(status.preview_available);
    assert!(status.bindable);
    assert_eq!(status.bound_at, None);
    assert_eq!(status.withdrawn_at, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/attachment-links/link-1/status"
    );
    let denied = attachment_port(Rec::new(403, &err_body("No portal access")));
    assert_eq!(run(denied.link_status("link-1")), Err(CustomerError::Unauthorized));
    let wrong = STATUS_BODY.replace(r#""linkId":"link-1""#, r#""linkId":"link-9""#);
    let port = attachment_port(Rec::new(200, &wrong));
    assert_eq!(
        run(port.link_status("link-1")),
        Err(CustomerError::Unavailable(
            "malformed support evidence status".to_owned()
        ))
    );
    assert!(matches!(
        run(port.link_status("")),
        Err(CustomerError::Invalid(_))
    ));
}

#[test]
fn upload_view_keys_and_set_reuse_follow_intent() {
    let doc = portal_doc();
    let file = attachment_upload_file();
    let intent = UploadIntent {
        doc: doc.clone(),
        file: file.clone(),
        create_key: evidence_create_key(&doc),
    };
    assert_eq!(upload_view_for(&doc, None, None), UploadView::Idle);
    assert_eq!(
        upload_view_for(&doc, Some(&intent), None),
        UploadView::Sending
    );
    assert_eq!(
        upload_view_for(&doc, Some(&intent), Some(&Ok(None))),
        UploadView::Sending
    );
    let uploaded = erpx_customer_product_ui::EvidenceUpload {
        upload_intent_id: "up-1".to_owned(),
        attachment_link_id: "link-1".to_owned(),
        source_id: "src-1".to_owned(),
        state: "quarantined".to_owned(),
    };
    assert_eq!(
        upload_view_for(
            &doc,
            Some(&intent),
            Some(&Ok(Some(uploaded.clone())))
        ),
        UploadView::Uploaded(uploaded)
    );
    let down = CustomerError::Unavailable("connection refused".to_owned());
    assert_eq!(
        upload_view_for(&doc, Some(&intent), Some(&Err(down.clone()))),
        UploadView::Failed(down)
    );
    let mut stale = portal_doc();
    stale.binding_version = 2;
    assert_eq!(
        upload_view_for(&stale, Some(&intent), None),
        UploadView::Idle
    );
    assert_eq!(evidence_create_key(&doc), evidence_create_key(&doc));
    assert_ne!(evidence_create_key(&doc), evidence_create_key(&stale));
    assert_eq!(
        evidence_reserve_key("set-1", &file),
        evidence_reserve_key("set-1", &file)
    );
    let mut renamed = file.clone();
    renamed.name = "other.png".to_owned();
    assert_ne!(
        evidence_reserve_key("set-1", &file),
        evidence_reserve_key("set-1", &renamed)
    );
    assert_eq!(
        evidence_withdraw_key("link-1", " duplicate "),
        evidence_withdraw_key("link-1", "duplicate")
    );
    let set = evidence_set();
    assert_eq!(evidence_set_for_upload(&[set.clone()], &doc), Some("set-1".to_owned()));
    assert_eq!(evidence_set_for_upload(&[set], &stale), None);
}

#[test]
fn upload_file_and_media_helpers_validate() {
    assert!(upload_file_ok(&attachment_upload_file()));
    let mut empty = attachment_upload_file();
    empty.bytes = Arc::new(Vec::new());
    assert!(!upload_file_ok(&empty));
    let mut exe = attachment_upload_file();
    exe.name = "evil.exe".to_owned();
    exe.media_type = "application/octet-stream".to_owned();
    assert!(!upload_file_ok(&exe));
    assert_eq!(
        upload_media_type("photo.PNG", Some("image/png")),
        Some("image/png".to_owned())
    );
    assert_eq!(
        upload_media_type("notes.txt", None),
        Some("text/plain".to_owned())
    );
    assert_eq!(upload_media_type("archive.rar", None), None);
    assert_eq!(
        upload_media_type("photo.png", Some("IMAGE/PNG")),
        Some("image/png".to_owned())
    );
}

#[test]
fn mock_and_http_ports_without_upload_transport_fail_closed() {
    let mock = Mock::sample();
    assert!(mock.attachment_port().is_none());
    let rec = Rec::new(201, CREATED_SET_BODY);
    let port = http(rec.clone());
    let attachment = port.attachment_port().expect("attachment port");
    assert!(!attachment.upload_available());
    assert_eq!(
        run(attachment.create_set(&portal_doc(), ATTACH_KEY)).map(|set| set.id),
        Ok("set-1".to_owned())
    );
    assert_eq!(
        run(attachment.upload_file(&reservation(), "image/png", b"png-bytes")),
        Err(CustomerError::Unavailable(
            "Support evidence uploads are not available in this workspace.".to_owned()
        ))
    );
}

const DUP_KEY: &str = "dup-test-key-0001";

fn dup_row_json() -> Value {
    serde_json::json!({
        "id": "rev-1",
        "company_id": "co-1",
        "left_customer_id": "c1",
        "right_customer_id": "c2",
        "left_name": "Acme",
        "right_name": "Acme Clone",
        "left_code": "ACM-1",
        "right_code": "ACM-2",
        "left_tax_registration": "010555",
        "right_tax_registration": null,
        "left_status": "active",
        "right_status": "active",
        "left_merged_into_id": null,
        "right_merged_into_id": null,
        "status": "pending",
        "canonical_customer_id": null,
        "evidence": "Same tax registration and phone",
        "created_by": "u-requester",
        "reviewed_by": null,
        "version": 3,
        "created_at": 1700000000000_i64,
        "updated_at": 1700000001000_i64,
        "actor_eligible": true,
        "canReview": true,
        "canReopen": false,
        "canMerge": false,
    })
}

fn dup_workspace_body() -> String {
    serde_json::json!({
        "data": {
            "rows": [dup_row_json()],
            "customers": [
                {"id": "c1", "name": "Acme", "code": "ACM-1", "tax_registration": "010555", "version": 2},
                {"id": "c2", "name": "Acme Clone", "code": "ACM-2", "tax_registration": null, "version": 1},
            ],
            "canCreate": true,
        },
        "context": {},
    })
    .to_string()
}

fn dup_detail_body(row: Value) -> String {
    serde_json::json!({
        "data": {
            "row": row,
            "history": [
                {"id": "ev-1", "version": 1, "action": "request", "actor_id": "u-requester", "reason": "Same tax registration and phone", "canonical_customer_id": null, "created_at": 1700000000000_i64},
                {"id": "ev-2", "version": 2, "action": "duplicate", "actor_id": "u-manager", "reason": "Confirmed same company", "canonical_customer_id": "c1", "created_at": 1700000002000_i64},
            ],
        },
        "context": {},
    })
    .to_string()
}

fn dup_row(
    status: &str,
    can_review: bool,
    can_reopen: bool,
    can_merge: bool,
    canonical: Option<&str>,
) -> DupRow {
    DupRow {
        id: "rev-1".to_owned(),
        company_id: "co-1".to_owned(),
        left_customer_id: "c1".to_owned(),
        right_customer_id: "c2".to_owned(),
        left_name: "Acme".to_owned(),
        right_name: "Acme Clone".to_owned(),
        left_code: "ACM-1".to_owned(),
        right_code: "ACM-2".to_owned(),
        left_tax_registration: Some("010555".to_owned()),
        right_tax_registration: None,
        left_status: "active".to_owned(),
        right_status: "active".to_owned(),
        left_merged_into_id: None,
        right_merged_into_id: None,
        status: status.to_owned(),
        canonical_customer_id: canonical.map(str::to_owned),
        evidence: "Same tax registration and phone".to_owned(),
        created_by: "u-requester".to_owned(),
        reviewed_by: None,
        version: 3,
        created_at: 1700000000000,
        updated_at: 1700000001000,
        actor_eligible: true,
        can_review,
        can_reopen,
        can_merge,
    }
}

fn dup_request_input() -> DupRequestInput {
    DupRequestInput {
        left_customer_id: "c1".to_owned(),
        right_customer_id: "c2".to_owned(),
        evidence: "  Same tax registration and phone  ".to_owned(),
    }
}

#[test]
fn dup_http_list_workspace_populated() {
    let rec = Rec::new(200, &dup_workspace_body());
    let port = http(rec.clone());
    let workspace = run(port.list_duplicates()).expect("duplicate workspace");
    assert!(workspace.can_create);
    assert_eq!(workspace.rows.len(), 1);
    let row = &workspace.rows[0];
    assert_eq!(row.id, "rev-1");
    assert_eq!(row.left_name, "Acme");
    assert_eq!(row.right_name, "Acme Clone");
    assert_eq!(row.status, "pending");
    assert_eq!(row.version, 3);
    assert!(row.can_review);
    assert!(!row.can_reopen);
    assert!(!row.can_merge);
    assert_eq!(workspace.customers.len(), 2);
    assert_eq!(workspace.customers[1].name, "Acme Clone");
    assert_eq!(workspace.customers[1].tax_registration, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-duplicates"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
}

#[test]
fn dup_http_detail_history_and_missing() {
    let mut decided = dup_row_json();
    decided["status"] = Value::String("duplicate".to_owned());
    decided["canonical_customer_id"] = Value::String("c1".to_owned());
    decided["canReview"] = Value::Bool(false);
    decided["canMerge"] = Value::Bool(true);
    decided["version"] = serde_json::json!(4);
    let rec = Rec::new(200, &dup_detail_body(decided));
    let port = http(rec.clone());
    let detail = run(port.get_duplicate("rev-1"))
        .expect("duplicate detail")
        .expect("some detail");
    assert_eq!(detail.row.status, "duplicate");
    assert_eq!(detail.row.canonical_customer_id.as_deref(), Some("c1"));
    assert!(detail.row.can_merge);
    assert_eq!(detail.history.len(), 2);
    assert_eq!(detail.history[0].action, "request");
    assert_eq!(detail.history[1].action, "duplicate");
    assert_eq!(detail.history[1].canonical_customer_id.as_deref(), Some("c1"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-duplicates?id=rev-1"
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"CUSTOMER_DUPLICATE_NOT_FOUND","message":"gone"}}"#,
    );
    let port = http(rec);
    assert_eq!(run(port.get_duplicate("rev-1")), Ok(None));
}

#[test]
fn dup_http_request_exact_replay_and_receipt() {
    let receipt =
        r#"{"data":{"id":"customer-duplicate-dup-test-key-0001","status":"pending","version":1}}"#;
    let rec = Rec::queued(&[(200, receipt), (200, receipt)]);
    let port = http(rec.clone());
    let input = dup_request_input();
    let first = run(port.request_duplicate(&input, DUP_KEY)).expect("duplicate request");
    assert_eq!(first.id, "customer-duplicate-dup-test-key-0001");
    assert_eq!(first.status, "pending");
    assert_eq!(first.version, 1);
    assert_eq!(first.canonical_customer_id, None);
    assert_eq!(first.merged_customer_id, None);
    let replay = run(port.request_duplicate(&input, DUP_KEY)).expect("duplicate replay");
    assert_eq!(replay, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-duplicates"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(DUP_KEY));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body: Value = serde_json::from_str(&calls[0].3).expect("request body json");
    assert_eq!(
        body,
        serde_json::json!({
            "leftCustomerId": "c1",
            "rightCustomerId": "c2",
            "evidence": "Same tax registration and phone",
        })
    );
}

#[test]
fn dup_http_change_bodies_exact_per_action() {
    let cases: [(&str, &str, Option<&str>, &str, i64, Option<&str>); 4] = [
        (
            "distinct",
            r#"{"data":{"id":"rev-1","status":"distinct","version":4}}"#,
            None,
            "distinct",
            4,
            None,
        ),
        (
            "duplicate",
            r#"{"data":{"id":"rev-1","status":"duplicate","version":4}}"#,
            Some("c1"),
            "duplicate",
            4,
            None,
        ),
        (
            "merge",
            r#"{"data":{"id":"rev-1","status":"merged","version":4,"canonicalCustomerId":"c1","mergedCustomerId":"c2"}}"#,
            None,
            "merged",
            4,
            Some("c2"),
        ),
        (
            "reopen",
            r#"{"data":{"id":"rev-1","status":"pending","version":4}}"#,
            None,
            "pending",
            4,
            None,
        ),
    ];
    for (action, reply, canonical, status, _version, merged) in cases {
        let rec = Rec::new(200, reply);
        let port = http(rec.clone());
        let input = DupChangeInput {
            id: "rev-1".to_owned(),
            expected_version: 3,
            action: action.to_owned(),
            canonical_customer_id: canonical.map(str::to_owned),
            reason: "  Manager reviewed both records  ".to_owned(),
        };
        let receipt = run(port.change_duplicate(&input, DUP_KEY))
            .unwrap_or_else(|error| panic!("{action} change must pass: {error}"));
        assert_eq!(receipt.id, "rev-1", "{action}");
        assert_eq!(receipt.status, status, "{action}");
        assert_eq!(receipt.version, 4, "{action}");
        assert_eq!(receipt.merged_customer_id.as_deref(), merged, "{action}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "{action}");
        assert_eq!(calls[0].0, "POST", "{action}");
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(DUP_KEY), "{action}");
        let body: Value = serde_json::from_str(&calls[0].3).expect("change body json");
        let mut want = serde_json::json!({
            "id": "rev-1",
            "action": action,
            "expectedVersion": 3,
            "reason": "Manager reviewed both records",
        });
        if action == "duplicate" {
            want["canonicalCustomerId"] = Value::String("c1".to_owned());
        }
        assert_eq!(body, want, "{action}");
    }
}

#[test]
fn dup_bodies_and_gated_input_reject_invalid() {
    let ok = dup_request_body(&dup_request_input()).expect("valid request body");
    let parsed: Value = serde_json::from_str(&ok).expect("valid request json");
    assert_eq!(parsed["evidence"], "Same tax registration and phone");
    let mut same = dup_request_input();
    same.right_customer_id = "c1".to_owned();
    assert!(matches!(
        dup_request_body(&same),
        Err(CustomerError::Invalid(_))
    ));
    assert!(dup_pair_error("c1", "c1").is_some());
    assert!(dup_pair_error("", "c2").is_some());
    assert!(dup_pair_error("c1", "c2").is_none());
    for evidence in ["", "ab", "  ab  "] {
        let input = DupRequestInput {
            left_customer_id: "c1".to_owned(),
            right_customer_id: "c2".to_owned(),
            evidence: evidence.to_owned(),
        };
        assert!(
            matches!(dup_request_body(&input), Err(CustomerError::Invalid(_))),
            "evidence must fail: {evidence:?}"
        );
        assert!(dup_evidence_error(evidence).is_some());
    }
    let long = DupRequestInput {
        left_customer_id: "c1".to_owned(),
        right_customer_id: "c2".to_owned(),
        evidence: "x".repeat(2001),
    };
    assert!(matches!(
        dup_request_body(&long),
        Err(CustomerError::Invalid(_))
    ));
    let control = DupRequestInput {
        left_customer_id: "c1".to_owned(),
        right_customer_id: "c2".to_owned(),
        evidence: "bad\u{1}evidence".to_owned(),
    };
    assert!(matches!(
        dup_request_body(&control),
        Err(CustomerError::Invalid(_))
    ));
    let pending = dup_row("pending", true, false, false, None);
    let distinct = dup_change_input_for(&pending, "distinct", None, "Different companies")
        .expect("distinct input");
    assert_eq!(distinct.expected_version, 3);
    assert_eq!(distinct.canonical_customer_id, None);
    assert!(dup_change_input_for(&pending, "merge", None, "Merge them now").is_err());
    assert!(dup_change_input_for(&pending, "reopen", None, "Reopen it please").is_err());
    assert!(dup_change_input_for(&pending, "duplicate", Some("c9"), "Same company").is_err());
    assert!(dup_change_input_for(&pending, "duplicate", None, "Same company").is_err());
    assert!(dup_change_input_for(&pending, "distinct", None, "no").is_err());
    let kept = dup_change_input_for(&pending, "duplicate", Some("c2"), "Same company")
        .expect("duplicate input");
    assert_eq!(kept.canonical_customer_id.as_deref(), Some("c2"));
    let decided = dup_row("duplicate", false, true, true, Some("c1"));
    let merge = dup_change_input_for(&decided, "merge", Some("c2"), "Merge the records")
        .expect("merge input");
    assert_eq!(merge.canonical_customer_id, None);
    let base = DupChangeInput {
        id: "rev-1".to_owned(),
        expected_version: 3,
        action: "distinct".to_owned(),
        canonical_customer_id: None,
        reason: "Different companies".to_owned(),
    };
    let mut zero = base.clone();
    zero.expected_version = 0;
    assert!(matches!(dup_change_body(&zero), Err(CustomerError::Invalid(_))));
    let mut bad_action = base.clone();
    bad_action.action = "delete".to_owned();
    assert!(matches!(
        dup_change_body(&bad_action),
        Err(CustomerError::Invalid(_))
    ));
    let mut no_canonical = base;
    no_canonical.action = "duplicate".to_owned();
    assert!(matches!(
        dup_change_body(&no_canonical),
        Err(CustomerError::Invalid(_))
    ));
    assert!(dup_reason_error("no").is_some());
    assert!(dup_reason_error("Recorded after review").is_none());
}

#[test]
fn dup_validation_never_reaches_transport() {
    let rec = Rec::new(200, &dup_workspace_body());
    let port = http(rec.clone());
    let mut same = dup_request_input();
    same.right_customer_id = "c1".to_owned();
    assert!(matches!(
        run(port.request_duplicate(&same, DUP_KEY)),
        Err(CustomerError::Invalid(_))
    ));
    assert!(matches!(
        run(port.request_duplicate(&dup_request_input(), "short")),
        Err(CustomerError::Invalid(_))
    ));
    let bad_change = DupChangeInput {
        id: "rev-1".to_owned(),
        expected_version: 3,
        action: "duplicate".to_owned(),
        canonical_customer_id: None,
        reason: "Same company".to_owned(),
    };
    assert!(matches!(
        run(port.change_duplicate(&bad_change, DUP_KEY)),
        Err(CustomerError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn dup_forbidden_and_role_gates() {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.list_duplicates()),
        Err(CustomerError::Unauthorized)
    );
    let pending_blocked = dup_row("pending", false, false, false, None);
    assert!(dup_allowed_actions(&pending_blocked).is_empty());
    assert_eq!(
        dup_change_view_for(&pending_blocked, None, None),
        DupChangeView::Hidden
    );
    let pending = dup_row("pending", true, false, false, None);
    assert_eq!(dup_allowed_actions(&pending), vec!["distinct", "duplicate"]);
    assert_eq!(dup_change_view_for(&pending, None, None), DupChangeView::Ready);
    let decided = dup_row("duplicate", false, true, true, Some("c1"));
    assert_eq!(dup_allowed_actions(&decided), vec!["merge", "reopen"]);
    let merged = dup_row("merged", false, false, false, Some("c1"));
    assert!(dup_allowed_actions(&merged).is_empty());
    assert_eq!(
        dup_request_view_for(false, None, None),
        DupRequestView::Hidden
    );
    assert_eq!(
        dup_request_view_for(true, None, None),
        DupRequestView::Ready
    );
    let mock = Mock::sample();
    assert_eq!(
        run(mock.list_duplicates()),
        Err(CustomerError::Invalid(
            "Customer duplicate reviews are not available for this account.".to_owned()
        ))
    );
    assert!(matches!(
        run(mock.get_duplicate("rev-1")),
        Err(CustomerError::Invalid(_))
    ));
}

fn dup_workspace_with(row: Value) -> String {
    serde_json::json!({
        "data": {
            "rows": [row],
            "customers": [
                {"id": "c1", "name": "Acme", "code": "ACM-1", "tax_registration": null, "version": 1},
            ],
            "canCreate": true,
        },
        "context": {},
    })
    .to_string()
}

#[test]
fn dup_failclosed_workspace_replies() {
    let bad = CustomerError::Unavailable("invalid customer duplicate review".to_owned());
    let mut same_pair = dup_row_json();
    same_pair["right_customer_id"] = Value::String("c1".to_owned());
    let mut bad_status = dup_row_json();
    bad_status["status"] = Value::String("bogus".to_owned());
    let mut zero_version = dup_row_json();
    zero_version["version"] = serde_json::json!(0);
    let mut missing_flag = dup_row_json();
    missing_flag
        .as_object_mut()
        .expect("row object")
        .remove("canReview");
    let mut merge_pending = dup_row_json();
    merge_pending["canMerge"] = Value::Bool(true);
    let mut canonical_pending = dup_row_json();
    canonical_pending["canonical_customer_id"] = Value::String("c1".to_owned());
    let mut short_evidence = dup_row_json();
    short_evidence["evidence"] = Value::String("ab".to_owned());
    let mut bad_party_status = dup_row_json();
    bad_party_status["left_status"] = Value::String("merged".to_owned());
    for row in [
        same_pair,
        bad_status,
        zero_version,
        missing_flag,
        merge_pending,
        canonical_pending,
        short_evidence,
        bad_party_status,
    ] {
        let rec = Rec::new(200, &dup_workspace_with(row));
        let port = http(rec);
        assert_eq!(run(port.list_duplicates()), Err(bad.clone()));
    }
    let duplicated = serde_json::json!({
        "data": {
            "rows": [dup_row_json(), dup_row_json()],
            "customers": [],
            "canCreate": true,
        },
        "context": {},
    })
    .to_string();
    let rec = Rec::new(200, &duplicated);
    let port = http(rec);
    assert_eq!(run(port.list_duplicates()), Err(bad.clone()));
    let dup_customer = serde_json::json!({
        "data": {
            "rows": [],
            "customers": [
                {"id": "c1", "name": "Acme", "code": "ACM-1", "tax_registration": null, "version": 1},
                {"id": "c1", "name": "Acme Again", "code": "ACM-9", "tax_registration": null, "version": 1},
            ],
            "canCreate": true,
        },
        "context": {},
    })
    .to_string();
    let rec = Rec::new(200, &dup_customer);
    let port = http(rec);
    assert_eq!(run(port.list_duplicates()), Err(bad.clone()));
    let bad_create = serde_json::json!({
        "data": {"rows": [], "customers": [], "canCreate": "true"},
        "context": {},
    })
    .to_string();
    let rec = Rec::new(200, &bad_create);
    let port = http(rec);
    assert_eq!(run(port.list_duplicates()), Err(bad));
}

#[test]
fn dup_failclosed_detail_and_receipts() {
    let bad = CustomerError::Unavailable("invalid customer duplicate review".to_owned());
    let mut wrong_id = dup_row_json();
    wrong_id["id"] = Value::String("rev-9".to_owned());
    let rec = Rec::new(200, &dup_detail_body(wrong_id));
    let port = http(rec);
    assert_eq!(run(port.get_duplicate("rev-1")), Err(bad.clone()));
    let flat_history = serde_json::json!({
        "data": {
            "row": dup_row_json(),
            "history": [
                {"id": "ev-1", "version": 1, "action": "request", "actor_id": "u-1", "reason": "Same tax registration", "canonical_customer_id": null, "created_at": 1},
                {"id": "ev-2", "version": 1, "action": "distinct", "actor_id": "u-2", "reason": "Different companies", "canonical_customer_id": null, "created_at": 2},
            ],
        },
        "context": {},
    })
    .to_string();
    let rec = Rec::new(200, &flat_history);
    let port = http(rec);
    assert_eq!(run(port.get_duplicate("rev-1")), Err(bad));
    let bad_receipt =
        CustomerError::Unavailable("invalid customer duplicate result".to_owned());
    let distinct_input = DupChangeInput {
        id: "rev-1".to_owned(),
        expected_version: 3,
        action: "distinct".to_owned(),
        canonical_customer_id: None,
        reason: "Different companies".to_owned(),
    };
    for reply in [
        r#"{"data":{"id":"rev-9","status":"distinct","version":4}}"#,
        r#"{"data":{"id":"rev-1","status":"pending","version":4}}"#,
        r#"{"data":{"id":"rev-1","status":"distinct","version":99}}"#,
        r#"{"data":{"id":"rev-1","status":"distinct","version":4,"extra":1}}"#,
    ] {
        let rec = Rec::new(200, reply);
        let port = http(rec);
        assert_eq!(
            run(port.change_duplicate(&distinct_input, DUP_KEY)),
            Err(bad_receipt.clone()),
            "reply must fail closed: {reply}"
        );
    }
    let merge_input = DupChangeInput {
        id: "rev-1".to_owned(),
        expected_version: 3,
        action: "merge".to_owned(),
        canonical_customer_id: None,
        reason: "Merge the records".to_owned(),
    };
    for reply in [
        r#"{"data":{"id":"rev-1","status":"merged","version":4,"canonicalCustomerId":"c1"}}"#,
        r#"{"data":{"id":"rev-1","status":"merged","version":4,"canonicalCustomerId":"c1","mergedCustomerId":"c1"}}"#,
    ] {
        let rec = Rec::new(200, reply);
        let port = http(rec);
        assert_eq!(
            run(port.change_duplicate(&merge_input, DUP_KEY)),
            Err(bad_receipt.clone()),
            "reply must fail closed: {reply}"
        );
    }
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.change_duplicate(&distinct_input, DUP_KEY)),
        Err(CustomerError::Unauthorized)
    );
}

#[test]
fn dup_view_transitions_and_receipt_checks() {
    let request_intent = DupRequestIntent {
        input: dup_request_input(),
        key: DUP_KEY.to_owned(),
    };
    let pending_receipt = DupReceipt {
        id: format!("customer-duplicate-{DUP_KEY}"),
        status: "pending".to_owned(),
        version: 1,
        canonical_customer_id: None,
        merged_customer_id: None,
    };
    assert_eq!(
        dup_request_view_for(true, Some(&request_intent), None),
        DupRequestView::Sending
    );
    assert_eq!(
        dup_request_view_for(
            true,
            Some(&request_intent),
            Some(&Ok(Some(pending_receipt.clone()))),
        ),
        DupRequestView::Recorded(pending_receipt.clone())
    );
    let mut wrong_id = pending_receipt.clone();
    wrong_id.id = "customer-duplicate-other".to_owned();
    assert_eq!(
        dup_request_view_for(true, Some(&request_intent), Some(&Ok(Some(wrong_id)))),
        DupRequestView::Failed(CustomerError::Unavailable(
            "invalid customer duplicate result".to_owned()
        ))
    );
    let pending = dup_row("pending", true, false, false, None);
    let distinct_input = dup_change_input_for(&pending, "distinct", None, "Different companies")
        .expect("distinct input");
    let distinct_intent = DupChangeIntent {
        input: distinct_input.clone(),
        key: DUP_KEY.to_owned(),
    };
    let distinct_receipt = DupReceipt {
        id: "rev-1".to_owned(),
        status: "distinct".to_owned(),
        version: 4,
        canonical_customer_id: None,
        merged_customer_id: None,
    };
    assert_eq!(
        dup_change_view_for(&pending, Some(&distinct_intent), None),
        DupChangeView::Sending
    );
    assert_eq!(
        dup_change_view_for(
            &pending,
            Some(&distinct_intent),
            Some(&Ok(Some(distinct_receipt))),
        ),
        DupChangeView::Recorded(DupReceipt {
            id: "rev-1".to_owned(),
            status: "distinct".to_owned(),
            version: 4,
            canonical_customer_id: None,
            merged_customer_id: None,
        })
    );
    let mut merge_on_pending = distinct_intent.clone();
    merge_on_pending.input.action = "merge".to_owned();
    assert_eq!(
        dup_change_view_for(&pending, Some(&merge_on_pending), None),
        DupChangeView::Hidden
    );
    let decided = dup_row("duplicate", false, true, true, Some("c1"));
    let merge_input = dup_change_input_for(&decided, "merge", None, "Merge the records")
        .expect("merge input");
    let merge_intent = DupChangeIntent {
        input: merge_input,
        key: DUP_KEY.to_owned(),
    };
    let merged_receipt = DupReceipt {
        id: "rev-1".to_owned(),
        status: "merged".to_owned(),
        version: 4,
        canonical_customer_id: Some("c1".to_owned()),
        merged_customer_id: Some("c2".to_owned()),
    };
    assert_eq!(
        dup_change_view_for(
            &decided,
            Some(&merge_intent),
            Some(&Ok(Some(merged_receipt.clone()))),
        ),
        DupChangeView::Recorded(merged_receipt)
    );
    let swapped = DupReceipt {
        canonical_customer_id: Some("c2".to_owned()),
        merged_customer_id: Some("c1".to_owned()),
        ..DupReceipt {
            id: "rev-1".to_owned(),
            status: "merged".to_owned(),
            version: 4,
            canonical_customer_id: None,
            merged_customer_id: None,
        }
    };
    assert_eq!(
        dup_change_view_for(&decided, Some(&merge_intent), Some(&Ok(Some(swapped)))),
        DupChangeView::Failed(CustomerError::Unavailable(
            "invalid customer duplicate result".to_owned()
        ))
    );
}


use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Transport, TransportResponse};
use erpx_portal_product_ui::port::{
    HttpPortalPort, PortalError, PortalPage, PortalPort, PortalRecord, QuickAccess,
    TicketProjection,
};
use erpx_portal_product_ui::screens::{
    error_line, record_rows, retryable, thread_rows, ticket_rows,
};

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

type Call = (String, String, Vec<(String, String)>);

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<Call>>>,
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

    fn calls(&self) -> Vec<Call> {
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
        _body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "POST".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("unexpected post".to_owned())
    }
}

fn http(transport: Rec) -> HttpPortalPort<Rec> {
    HttpPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

const RECORD_BODY: &str = r#"{"data":{"items":[{"binding_id":"binding-1","binding_version":3,"order_id":"order-1","number":"SO-1","kind":"sales","state":"confirmed","due_date":"2026-02-01","currency":"THB","updated_at":10,"fulfillments":[{"number":"DN-1","createdAt":9,"recorded":true}],"actions":[{"action":"request_support","createdAt":8}],"sharedFiles":[{"linkId":"link-1","label":"Invoice","previewAvailable":true}],"purchase":{"mode":"enforced"}},{"binding_id":"binding-2","binding_version":1,"order_id":"order-2","number":"SO-2","kind":"quote","state":"converted","due_date":"2026-03-01","currency":"USD","updated_at":11,"fulfillments":[],"actions":[],"sharedFiles":[]}],"projectionVersion":"customer-order-v1"},"context":{}}"#;

const SCOPE_BODY: &str = r#"{"data":{"id":"binding-1","company_id":"co1","branch_id":"bkk","department_id":null,"version":3},"context":{}}"#;

const THREADS_BODY: &str = r#"{"data":[{"requestId":"req-1","requestedAt":100,"note":"help","response":{"id":"resp-1","version":1,"message":"on it","publishedAt":110},"acknowledgedAt":null,"closedAt":null},{"requestId":"req-2","requestedAt":90,"note":"again","response":null,"acknowledgedAt":95,"closedAt":null}],"context":{}}"#;

const QUICK_BODY: &str = r#"{"data":{"pinnedIds":["order:binding-1"],"version":2},"context":{}}"#;

const TICKETS_BODY: &str = r#"{"data":{"schemaAvailable":true,"contextKey":"ctx1","items":[{"id":"tb1","ticketId":"t1","subject":"Help","summary":"Need help","customerName":"Ann","version":2,"expiresAt":999,"response":{"id":"resp-1","version":1,"message":"on it","publishedAt":110},"acknowledgedAt":null,"sharedFiles":[{"linkId":"link-1","label":"Photo","previewAvailable":true}]}]},"context":{}}"#;

fn sample_page() -> PortalPage {
    PortalPage {
        items: vec![PortalRecord {
            binding_id: "binding-1".to_owned(),
            binding_version: 3,
            order_id: "order-1".to_owned(),
            number: "SO-1".to_owned(),
            kind: "sales".to_owned(),
            state: "confirmed".to_owned(),
            due_date: "2026-02-01".to_owned(),
            currency: "THB".to_owned(),
            updated_at: 10,
            fulfillments: Vec::new(),
            actions: Vec::new(),
            shared_files: Vec::new(),
            purchase: None,
            support_threads: None,
        }],
    }
}

#[test]
fn record_rows_and_pins_from_page() {
    let page = sample_page();
    let rows = record_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "binding-1");
    assert_eq!(rows[0].title, "SO-1");
    assert_eq!(rows[0].sub, "sales · confirmed · due 2026-02-01");
    assert_eq!(rows[0].amount, "THB");
    assert_eq!(page.pin_ids(), vec!["order:binding-1".to_owned()]);
    assert!(record_rows(&PortalPage { items: Vec::new() }).is_empty());
    let quick = QuickAccess {
        pinned_ids: None,
        version: 0,
    };
    assert_eq!(quick.pinned_ids, None);
    assert_eq!(quick.version, 0);
}

#[test]
fn ticket_and_thread_rows() {
    let projection = TicketProjection {
        schema_available: true,
        context_key: "ctx1".to_owned(),
        items: Vec::new(),
    };
    assert!(ticket_rows(&projection).is_empty());
    assert!(thread_rows(&[]).is_empty());
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&PortalError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&PortalError::Unauthorized));
    assert_eq!(
        error_line(&PortalError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&PortalError::NotFound));
    assert_eq!(
        error_line(&PortalError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&PortalError::Unavailable("down".to_owned())));
    assert!(!retryable(&PortalError::Invalid("bad".to_owned())));
}

#[test]
fn http_list_records_parse_page_and_url() {
    let rec = Rec::new(200, RECORD_BODY);
    let port = http(rec.clone());
    let page = run(port.list_records()).expect("page");
    assert_eq!(page.items.len(), 2);
    let first = &page.items[0];
    assert_eq!(first.binding_id, "binding-1");
    assert_eq!(first.binding_version, 3);
    assert_eq!(first.order_id, "order-1");
    assert_eq!(first.number, "SO-1");
    assert_eq!(first.kind, "sales");
    assert_eq!(first.state, "confirmed");
    assert_eq!(first.due_date, "2026-02-01");
    assert_eq!(first.currency, "THB");
    assert_eq!(first.updated_at, 10);
    assert_eq!(first.fulfillments.len(), 1);
    assert_eq!(first.fulfillments[0].number, "DN-1");
    assert_eq!(first.fulfillments[0].created_at, 9);
    assert!(first.fulfillments[0].recorded);
    assert_eq!(first.actions[0].action, "request_support");
    assert_eq!(first.shared_files[0].link_id, "link-1");
    assert!(first.shared_files[0].preview_available);
    assert!(first.purchase.is_some());
    assert!(first.support_threads.is_none());
    assert_eq!(page.pin_ids()[1], "order:binding-2");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, "http://127.0.0.1:4100/api/customer-portal/acme");
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
}

#[test]
fn http_get_scope_reads_by_id_not_list() {
    let rec = Rec::new(200, SCOPE_BODY);
    let port = http(rec.clone());
    let got = run(port.get_record_scope("binding-1")).expect("scope");
    let scope = got.expect("some scope");
    assert_eq!(scope.id, "binding-1");
    assert_eq!(scope.company_id, "co1");
    assert_eq!(scope.branch_id.as_deref(), Some("bkk"));
    assert_eq!(scope.department_id, None);
    assert_eq!(scope.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/portals/acme/customer-access/binding/binding-1"
    );
}

#[test]
fn http_get_scope_null_is_none() {
    let rec = Rec::new(200, r#"{"data":null}"#);
    let port = http(rec.clone());
    assert_eq!(run(port.get_record_scope("gone")).expect("read"), None);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_scope_not_found_and_denied_are_errors_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_record_scope("binding-1")).expect_err("404 target"),
        PortalError::NotFound
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"CUSTOMER_PORTAL_BINDING_UNAVAILABLE","message":"denied"}}"#,
    ));
    assert_eq!(
        run(port.get_record_scope("binding-1")).expect_err("denied"),
        PortalError::Unauthorized
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
    ));
    assert_eq!(
        run(port.list_support_threads("binding-1")).expect_err("denied"),
        PortalError::Unauthorized
    );
}

#[test]
fn http_get_scope_id_mismatch_is_unavailable() {
    let port = http(Rec::new(200, SCOPE_BODY));
    let err = run(port.get_record_scope("binding-2")).expect_err("mismatch");
    assert!(matches!(err, PortalError::Unavailable(_)));
}

#[test]
fn http_threads_read_by_id() {
    let rec = Rec::new(200, THREADS_BODY);
    let port = http(rec.clone());
    let got = run(port.list_support_threads("binding-1")).expect("threads");
    let threads = got.expect("some threads");
    assert_eq!(threads.len(), 2);
    assert_eq!(threads[0].request_id, "req-1");
    assert_eq!(threads[0].requested_at, 100);
    assert_eq!(threads[0].note, "help");
    let response = threads[0].response.as_ref().expect("response");
    assert_eq!(response.id, "resp-1");
    assert_eq!(response.version, 1);
    assert_eq!(response.message, "on it");
    assert_eq!(response.published_at, 110);
    assert_eq!(threads[0].acknowledged_at, None);
    assert!(threads[1].response.is_none());
    assert_eq!(threads[1].acknowledged_at, Some(95));
    let rows = thread_rows(&threads);
    assert_eq!(rows[0].title, "help");
    assert_eq!(rows[0].sub, "on it");
    assert_eq!(rows[1].sub, "Awaiting a response");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/portals/acme/customer-access/support/threads/binding-1"
    );
}

#[test]
fn http_threads_not_found_code_is_none_other_404_is_error() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PORTAL_SUPPORT_REQUEST_NOT_FOUND","message":"unavailable"}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(run(port.list_support_threads("gone")).expect("read"), None);
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.list_support_threads("binding-1")).expect_err("target"),
        PortalError::NotFound
    );
}

#[test]
fn http_quick_access_parse_and_url() {
    let rec = Rec::new(200, QUICK_BODY);
    let port = http(rec.clone());
    let quick = run(port.get_quick_access()).expect("quick");
    assert_eq!(quick.pinned_ids, Some(vec!["order:binding-1".to_owned()]));
    assert_eq!(quick.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/quick-access"
    );
    let port = http(Rec::new(200, r#"{"data":{"pinnedIds":null,"version":0}}"#));
    let quick = run(port.get_quick_access()).expect("quick");
    assert_eq!(quick.pinned_ids, None);
    assert_eq!(quick.version, 0);
}

#[test]
fn http_quick_access_malformed_is_unavailable() {
    for body in [
        r#"{"data":{"pinnedIds":["order:a","order:a"],"version":1}}"#,
        r#"{"data":{"pinnedIds":[""],"version":1}}"#,
        r#"{"data":{"pinnedIds":[],"version":-1}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_quick_access()).expect_err("malformed");
        assert!(
            matches!(err, PortalError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_list_tickets_parse_and_url() {
    let rec = Rec::new(200, TICKETS_BODY);
    let port = http(rec.clone());
    let projection = run(port.list_tickets()).expect("tickets");
    assert!(projection.schema_available);
    assert_eq!(projection.context_key, "ctx1");
    assert_eq!(projection.items.len(), 1);
    let item = &projection.items[0];
    assert_eq!(item.id, "tb1");
    assert_eq!(item.ticket_id, "t1");
    assert_eq!(item.subject, "Help");
    assert_eq!(item.summary, "Need help");
    assert_eq!(item.customer_name, "Ann");
    assert_eq!(item.version, 2);
    assert_eq!(item.expires_at, 999);
    assert_eq!(item.response.as_ref().expect("response").message, "on it");
    assert_eq!(item.acknowledged_at, None);
    assert_eq!(item.shared_files.len(), 1);
    assert_eq!(item.shared_files[0].label, "Photo");
    let rows = ticket_rows(&projection);
    assert_eq!(rows[0].title, "Help");
    assert_eq!(rows[0].sub, "Ann · t1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/tickets"
    );
}

#[test]
fn http_get_ticket_has_no_customer_by_id_route_and_makes_no_call() {
    let rec = Rec::new(200, TICKETS_BODY);
    let port = http(rec.clone());
    let err = run(port.get_ticket("tb1")).expect_err("no detail route");
    assert!(matches!(err, PortalError::Unavailable(_)));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_transport_failure_is_unavailable() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_records()).expect_err("down");
    assert_eq!(
        err,
        PortalError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_tickets()).expect_err("down");
    assert!(matches!(err, PortalError::Unavailable(_)));
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_quick_access()).expect_err("down");
    assert!(matches!(err, PortalError::Unavailable(_)));
}

#[test]
fn http_denied_list_reads_are_unauthorized() {
    for status in [401u16, 403] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
        ));
        assert_eq!(
            run(port.list_records()).expect_err("denied"),
            PortalError::Unauthorized
        );
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
        ));
        assert_eq!(
            run(port.list_tickets()).expect_err("denied"),
            PortalError::Unauthorized
        );
    }
}

#[test]
fn http_malformed_rows_are_unavailable_not_partial() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[{"binding_id":"binding-1"}],"projectionVersion":"customer-order-v1"}}"#,
    ));
    let err = run(port.list_records()).expect_err("malformed");
    assert!(matches!(err, PortalError::Unavailable(_)));
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[],"projectionVersion":"other-v9"}}"#,
    ));
    let err = run(port.list_records()).expect_err("version");
    assert!(matches!(err, PortalError::Unavailable(_)));
    let port = http(Rec::new(200, r#"{"data":{"items":[{"id":"tb1"}]}}"#));
    let err = run(port.list_tickets()).expect_err("malformed ticket");
    assert!(matches!(err, PortalError::Unavailable(_)));
    let port = http(Rec::new(200, r#"{"data":[{"requestId":"r1"}]}"#));
    let err = run(port.list_support_threads("binding-1")).expect_err("malformed thread");
    assert!(matches!(err, PortalError::Unavailable(_)));
}

#[test]
fn http_empty_binding_id_is_invalid_without_call() {
    let rec = Rec::new(200, SCOPE_BODY);
    let port = http(rec.clone());
    let err = run(port.get_record_scope("")).expect_err("empty id");
    assert!(matches!(err, PortalError::Invalid(_)));
    let err = run(port.list_support_threads("")).expect_err("empty id");
    assert!(matches!(err, PortalError::Invalid(_)));
    assert!(rec.calls().is_empty());
}

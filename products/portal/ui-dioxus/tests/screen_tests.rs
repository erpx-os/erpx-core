use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Transport, TransportResponse};
use erpx_portal_product_ui::port::{
    BindingScope, BytesTransport, EvidenceLink, EvidenceReservation, EvidenceSet, HttpPortalPort,
    PendingRefund, PortalError, PortalPage, PortalPort, PortalRecord, PurchaseControls,
    QuickAccess, Thread,
    ThreadResponse, TicketItem, TicketProjection, TicketResponse, UploadFile, upload_media_type,
};
use erpx_portal_product_ui::screens::{
    TicketAckArm, TicketAttempt, accept_key, action_done, error_line, evidence_attach,
    evidence_create_key, evidence_pending, evidence_refresh_ids, evidence_refresh_key,
    evidence_reserve_key, evidence_set_for_upload, evidence_tag, find_ticket, fresh, name_ok,
    note_ok, password_ok, quick_access_key, record_action_key, record_open, record_rows,
    record_scope_matches, retryable, selected_record, signup_key, signup_ok, support_ack_key,
    support_ack_ready, support_acked, thread_rows, ticket_ack_arm, ticket_ack_key,
    ticket_ack_ready, ticket_acked, ticket_rows, ticket_scope_matches, upload_file_ok,
    verification_delivery_failed, withdraw_key, withdraw_ok,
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

type Call = (String, String, Vec<(String, String)>, String);

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<Call>>>,
    reply: Arc<Result<(u16, String), String>>,
    post_reply: Arc<Result<(u16, String), String>>,
    put_reply: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            post_reply: Arc::new(Err("unexpected post".to_owned())),
            put_reply: Arc::new(Err("unexpected put".to_owned())),
        }
    }

    fn posting(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((200, String::new()))),
            post_reply: Arc::new(Ok((status, body.to_owned()))),
            put_reply: Arc::new(Err("unexpected put".to_owned())),
        }
    }

    fn putting(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((200, String::new()))),
            post_reply: Arc::new(Err("unexpected post".to_owned())),
            put_reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
            post_reply: Arc::new(Err("unexpected post".to_owned())),
            put_reply: Arc::new(Err("unexpected put".to_owned())),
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
            String::new(),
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
            "POST".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        match self.post_reply.as_ref() {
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
            "PATCH".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        match self.post_reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }
}

impl BytesTransport for Rec {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "PUT".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            String::from_utf8_lossy(body).into_owned(),
        ));
        match self.put_reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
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

fn upload_http(transport: Rec) -> HttpPortalPort<Rec> {
    http(transport.clone()).with_upload_transport(Arc::new(transport))
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

const RECORD_BODY: &str = r#"{"data":{"items":[{"binding_id":"binding-1","binding_version":3,"order_id":"order-1","number":"SO-1","kind":"sales","state":"confirmed","due_date":"2026-02-01","currency":"THB","updated_at":10,"fulfillments":[{"number":"DN-1","createdAt":9,"recorded":true}],"actions":[{"action":"request_support","createdAt":8}],"sharedFiles":[{"linkId":"link-1","label":"Invoice","previewAvailable":true}],"purchase":{"settleExisting":true,"history":true,"revision":"rev-1","identityRevision":"id-1"}},{"binding_id":"binding-2","binding_version":1,"order_id":"order-2","number":"SO-2","kind":"quote","state":"converted","due_date":"2026-03-01","currency":"USD","updated_at":11,"fulfillments":[],"actions":[],"sharedFiles":[]}],"projectionVersion":"customer-order-v1"},"context":{}}"#;

const SCOPE_BODY: &str = r#"{"data":{"id":"binding-1","company_id":"co1","branch_id":"bkk","department_id":null,"version":3},"context":{}}"#;

const THREADS_BODY: &str = r#"{"data":[{"requestId":"req-1","requestedAt":100,"note":"help","response":{"id":"resp-1","version":1,"message":"on it","publishedAt":110},"acknowledgedAt":null,"closedAt":null},{"requestId":"req-2","requestedAt":90,"note":"again","response":null,"acknowledgedAt":95,"closedAt":null}],"context":{}}"#;

const QUICK_BODY: &str = r#"{"data":{"pinnedIds":["order:binding-1"],"version":2},"context":{}}"#;

const TICKETS_BODY: &str = r#"{"data":{"schemaAvailable":true,"contextKey":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","items":[{"id":"tb1","ticketId":"t1","subject":"Help","summary":"Need help","customerName":"Ann","version":2,"expiresAt":999,"response":{"id":"resp-1","version":1,"message":"on it","publishedAt":110},"acknowledgedAt":null,"sharedFiles":[{"linkId":"link-1","label":"Photo","previewAvailable":true}]}]},"context":{}}"#;

const SETS_BODY: &str = r#"{"data":[{"id":"set-ready","targetType":"customer_access_binding","targetId":"binding-1","componentKind":"action","componentRef":"request_support","purposeKey":"customer_support_evidence","expectedTargetVersion":3,"policyVersion":1,"classification":"private","requiredCount":1,"maxFiles":10,"state":"draft","createdAt":10,"updatedAt":11,"links":[{"id":"link-ready","sourceId":"att-1","filename":"photo.jpg","mediaType":"image/jpeg","bytes":1200,"sourceState":"available","linkState":"draft","caption":null,"previewAvailable":true,"createdAt":10,"expiresAt":999,"boundAt":null}]},{"id":"set-waiting","targetType":"customer_access_binding","targetId":"binding-1","componentKind":"action","componentRef":"request_support","purposeKey":"customer_support_evidence","expectedTargetVersion":3,"policyVersion":1,"classification":"private","requiredCount":0,"maxFiles":10,"state":"draft","createdAt":10,"updatedAt":11,"links":[{"id":"link-waiting","sourceId":null,"filename":"scan.pdf","mediaType":"application/pdf","bytes":null,"sourceState":"scanning","linkState":"draft","caption":null,"previewAvailable":false,"createdAt":10,"expiresAt":999,"boundAt":null}]}],"context":{}}"#;

const STATUS_BODY: &str = r#"{"data":{"linkId":"link-ready","setId":"set-ready","sourceId":"att-1","sourceState":"available","linkState":"draft","scan":{"attempts":1,"lastResult":"clean","lastError":null,"signature":null,"definitionUpdatedAt":null,"scannedAt":12},"previewAvailable":true,"bindable":true,"expiresAt":999,"boundAt":null,"withdrawnAt":null},"context":{}}"#;

const WITHDRAWN_BODY: &str = r#"{"data":{"linkId":"link-ready","setId":"set-ready","sourceId":"att-1","sourceState":"available","linkState":"withdrawn","scan":{"attempts":1,"lastResult":"clean","lastError":null,"signature":null,"definitionUpdatedAt":null,"scannedAt":12},"previewAvailable":true,"bindable":false,"expiresAt":999,"boundAt":null,"withdrawnAt":130},"context":{}}"#;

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
            pending_refunds: Vec::new(),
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
    let purchase = first.purchase.as_ref().expect("purchase");
    assert!(purchase.open());
    assert_eq!(purchase.revision, "rev-1");
    assert_eq!(purchase.identity_revision, "id-1");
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
fn http_list_records_parses_scoped_pending_refunds_and_defaults_missing_to_empty() {
    let body = RECORD_BODY.replace(
        "\"sharedFiles\":[{\"linkId\":\"link-1\"",
        "\"pendingRefunds\":[{\"number\":\"RET-1\",\"amountMinor\":10000,\"outstandingMinor\":4000,\"currency\":\"THB\",\"status\":\"pending\",\"createdAt\":1709251200000}],\"sharedFiles\":[{\"linkId\":\"link-1\"",
    );
    let port = http(Rec::new(200, &body));
    let page = run(port.list_records()).expect("page");
    assert_eq!(
        page.items[0].pending_refunds,
        vec![PendingRefund {
            number: "RET-1".to_owned(),
            amount_minor: 10000,
            outstanding_minor: 4000,
            currency: "THB".to_owned(),
            status: "pending".to_owned(),
            created_at: 1709251200000,
        }]
    );
    assert!(page.items[1].pending_refunds.is_empty());
    let bare = run(http(Rec::new(200, RECORD_BODY)).list_records()).expect("bare page");
    assert!(bare.items[0].pending_refunds.is_empty());
}

#[test]
fn http_list_records_rejects_malformed_pending_refunds() {
    let bad = |refunds: &str| {
        let body = RECORD_BODY.replace(
            "\"sharedFiles\":[{\"linkId\":\"link-1\"",
            &format!(
                "\"pendingRefunds\":{refunds},\"sharedFiles\":[{{\"linkId\":\"link-1\""
            ),
        );
        let port = http(Rec::new(200, &body));
        let err = run(port.list_records()).expect_err("malformed refunds");
        assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    };
    bad(r#"[{"number":"RET-1","amountMinor":100,"outstandingMinor":101,"currency":"THB","status":"pending","createdAt":1}]"#);
    bad(r#"[{"number":"RET-1","amountMinor":100,"outstandingMinor":50,"currency":"THB","status":"settled","createdAt":1}]"#);
    bad(r#"[{"number":"RET-1","amountMinor":100,"outstandingMinor":50,"currency":"THB","status":"pending","createdAt":1},{"number":"RET-1","amountMinor":200,"outstandingMinor":50,"currency":"THB","status":"approved","createdAt":2}]"#);
    bad(r#"{"number":"RET-1"}"#);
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
    assert_eq!(
        projection.context_key,
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    );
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
fn http_list_tickets_pins_context_key_and_denies_stale_rows() {
    let key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let rec = Rec::new(200, TICKETS_BODY);
    let port = http(rec.clone());
    let projection = run(port.list_tickets()).expect("tickets");
    assert_eq!(projection.context_key, key);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/tickets"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    let template = r#"{"data":{"schemaAvailable":true,"contextKey":"__KEY__","items":[{"id":"tb1","ticketId":"t1","subject":"Help","summary":"__SUMMARY__","customerName":"Ann","version":2,"expiresAt":999,"response":{"id":"resp-1","version":__VERSION__,"message":"__MESSAGE__","publishedAt":110},"acknowledgedAt":null,"sharedFiles":[]}]},"context":{}}"#;
    let body = |context_key: &str, version: i64, summary: &str, message: &str| {
        template
            .replace("__KEY__", context_key)
            .replace("__VERSION__", &version.to_string())
            .replace("__SUMMARY__", summary)
            .replace("__MESSAGE__", message)
    };
    for stale in [
        body("ctx1", 1, "Need help", "on it"),
        body(&"A".repeat(64), 1, "Need help", "on it"),
        body(key, 0, "Need help", "on it"),
        body(key, 1, "", "on it"),
        body(key, 1, "Need help", ""),
    ] {
        let rec = Rec::new(200, &stale);
        let port = http(rec.clone());
        let err = run(port.list_tickets()).expect_err("stale ticket row");
        assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
        assert_eq!(rec.calls().len(), 1);
    }
}

#[test]
fn http_get_ticket_resolves_inside_own_projection() {
    let rec = Rec::new(200, TICKETS_BODY);
    let port = http(rec.clone());
    let got = run(port.get_ticket("tb1")).expect("ticket read");
    let item = got.expect("approved ticket");
    assert_eq!(item.id, "tb1");
    assert_eq!(item.ticket_id, "t1");
    assert_eq!(item.subject, "Help");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/tickets"
    );
}

#[test]
fn http_get_ticket_unknown_id_is_none() {
    let rec = Rec::new(200, TICKETS_BODY);
    let port = http(rec.clone());
    assert_eq!(run(port.get_ticket("gone")).expect("ticket read"), None);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_ticket_empty_id_is_invalid_without_call() {
    let rec = Rec::new(200, TICKETS_BODY);
    let port = http(rec.clone());
    let err = run(port.get_ticket("")).expect_err("empty id");
    assert!(matches!(err, PortalError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn find_ticket_and_ack_gate_stay_inside_projection() {
    let item = TicketItem {
        id: "tb1".to_owned(),
        ticket_id: "t1".to_owned(),
        subject: "Help".to_owned(),
        summary: "Need help".to_owned(),
        customer_name: "Ann".to_owned(),
        version: 2,
        expires_at: 999,
        response: Some(TicketResponse {
            id: "resp-1".to_owned(),
            version: 1,
            message: "on it".to_owned(),
            published_at: 110,
        }),
        acknowledged_at: None,
        shared_files: Vec::new(),
    };
    let projection = TicketProjection {
        schema_available: true,
        context_key: "ctx1".to_owned(),
        items: vec![item.clone()],
    };
    assert_eq!(find_ticket(&projection, "tb1").map(|found| found.id.as_str()), Some("tb1"));
    assert_eq!(find_ticket(&projection, "gone"), None);
    assert!(ticket_ack_ready(true, &item));
    assert!(!ticket_ack_ready(false, &item));
    let mut acked = item.clone();
    acked.acknowledged_at = Some(120);
    assert!(!ticket_ack_ready(true, &acked));
    let mut pending = item;
    pending.response = None;
    assert!(!ticket_ack_ready(true, &pending));
}

#[test]
fn ticket_ack_unauthorized_failure_holds_retry_without_duplicate_or_selection_loss() {
    let item = TicketItem {
        id: "tb1".to_owned(),
        ticket_id: "t1".to_owned(),
        subject: "Help".to_owned(),
        summary: "Need help".to_owned(),
        customer_name: "Ann".to_owned(),
        version: 2,
        expires_at: 999,
        response: Some(TicketResponse {
            id: "resp-1".to_owned(),
            version: 1,
            message: "on it".to_owned(),
            published_at: 110,
        }),
        acknowledged_at: None,
        shared_files: Vec::new(),
    };
    let held = TicketAttempt {
        item_id: "tb1".to_owned(),
        version: 2,
        response_id: "resp-1".to_owned(),
        response_version: 1,
        note: "thanks".to_owned(),
        key: ticket_ack_key("tb1", "resp-1", 1, "thanks"),
    };
    let denied = PortalError::Unauthorized;
    assert!(retryable(&denied));
    assert_eq!(
        ticket_ack_arm(Some(&held), Some(&denied), Some("tb1"), "tb1"),
        TicketAckArm::RetryHeld
    );
    assert_eq!(
        ticket_ack_arm(Some(&held), None, None, "tb1"),
        TicketAckArm::Blocked
    );
    assert_eq!(
        ticket_ack_arm(Some(&held), Some(&denied), Some("tb2"), "tb1"),
        TicketAckArm::Blocked
    );
    assert_eq!(
        ticket_ack_arm(Some(&held), Some(&denied), Some("tb1"), "tb2"),
        TicketAckArm::Blocked
    );
    assert_eq!(
        ticket_ack_arm(
            Some(&held),
            Some(&PortalError::Conflict("stale response".to_owned())),
            Some("tb1"),
            "tb1",
        ),
        TicketAckArm::Blocked
    );
    assert_eq!(
        ticket_ack_arm(None, Some(&denied), Some("tb1"), "tb1"),
        TicketAckArm::Fresh
    );
    assert_eq!(held.key, ticket_ack_key("tb1", "resp-1", 1, "thanks"));
    assert_ne!(held.key, ticket_ack_key("tb1", "resp-1", 1, "changed"));
    let refreshed = TicketProjection {
        schema_available: true,
        context_key: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
        items: vec![item.clone()],
    };
    assert_eq!(
        find_ticket(&refreshed, "tb1").map(|found| found.id.as_str()),
        Some("tb1")
    );
    assert!(ticket_scope_matches(&refreshed, "tb1", &item));
    assert!(ticket_ack_ready(refreshed.schema_available, &item));
    let revoked = TicketProjection {
        items: Vec::new(),
        ..refreshed.clone()
    };
    assert_eq!(find_ticket(&revoked, "tb1"), None);
    assert!(!ticket_scope_matches(&revoked, "tb1", &item));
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
fn http_submit_record_action_posts_and_parses_receipt() {
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"customer-portal-action-1","bindingId":"binding-1","orderId":"order-1","action":"request_support","status":"recorded","createdAt":42}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.submit_record_action(
        "binding-1",
        3,
        "request_support",
        "  help please  ",
        &[],
        "portal-key-0001",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "customer-portal-action-1");
    assert_eq!(receipt.binding_id, "binding-1");
    assert_eq!(receipt.order_id, "order-1");
    assert_eq!(receipt.action, "request_support");
    assert_eq!(receipt.status, "recorded");
    assert_eq!(receipt.created_at, 42);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, "http://127.0.0.1:4100/api/customer-portal/acme");
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("portal-key-0001"));
    assert!(calls[0].3.contains(r#""bindingId":"binding-1""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""expectedBindingVersion":3"#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""action":"request_support""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""note":"help please""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""attachmentSetIds":[]"#), "{}", calls[0].3);
}

#[test]
fn http_request_cancellation_posts_reason_and_parses_receipt() {
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"customer-portal-action-1","bindingId":"binding-1","orderId":"order-1","action":"request_cancellation","status":"recorded","createdAt":42}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.submit_record_action(
        "binding-1",
        3,
        "request_cancellation",
        "  Changed plans  ",
        &[],
        "portal-key-0001",
    ))
    .expect("receipt");
    assert_eq!(receipt.action, "request_cancellation");
    assert_eq!(receipt.status, "recorded");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, "http://127.0.0.1:4100/api/customer-portal/acme");
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("portal-key-0001"));
    assert!(calls[0].3.contains(r#""action":"request_cancellation""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""note":"Changed plans""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""attachmentSetIds":[]"#), "{}", calls[0].3);
}

#[test]
fn http_submit_record_action_rejects_bad_inputs_without_call() {
    let rec = Rec::posting(200, "{}");
    let port = http(rec.clone());
    let long_note = "x".repeat(501);
    for result in [
        run(port.submit_record_action("binding-1", 3, "delete_everything", "", &[], "portal-key-0001")),
        run(port.submit_record_action("binding-1", 0, "acknowledge_delivery", "", &[], "portal-key-0001")),
        run(port.submit_record_action("binding-1", 3, "acknowledge_delivery", "", &[], "short")),
        run(port.submit_record_action("binding-1", 3, "request_support", &long_note, &[], "portal-key-0001")),
        run(port.submit_record_action("binding-1", 3, "request_support", "", &["set-1".to_owned(), "set-1".to_owned()], "portal-key-0001")),
        run(port.submit_record_action("binding-1", 3, "request_cancellation", "", &[], "portal-key-0001")),
        run(port.submit_record_action("binding-1", 3, "request_cancellation", "   ", &[], "portal-key-0001")),
    ] {
        assert!(matches!(result, Err(PortalError::Invalid(_))), "{result:?}");
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_submit_record_action_conflict_and_mismatch() {
    let port = http(Rec::posting(
        409,
        r#"{"error":{"code":"CUSTOMER_PORTAL_BINDING_CHANGED","message":"Reload this document."}}"#,
    ));
    assert_eq!(
        run(port.submit_record_action("binding-1", 3, "acknowledge_delivery", "", &[], "portal-key-0001"))
            .expect_err("conflict"),
        PortalError::Conflict("Reload this document.".to_owned())
    );
    let port = http(Rec::posting(
        200,
        r#"{"data":{"id":"x1","bindingId":"binding-2","orderId":"order-1","action":"acknowledge_delivery","status":"recorded","createdAt":1}}"#,
    ));
    let err = run(port.submit_record_action("binding-1", 3, "acknowledge_delivery", "", &[], "portal-key-0001"))
        .expect_err("mismatch");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_acknowledge_ticket_posts_and_verifies_receipt() {
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"support-portal-ack-ack-key-0001","bindingId":"tb1","responseId":"resp-1","responseVersion":1,"status":"acknowledged","createdAt":77}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.acknowledge_ticket("tb1", 2, "resp-1", 1, "thanks", "ack-key-0001"))
        .expect("receipt");
    assert_eq!(receipt.binding_id, "tb1");
    assert_eq!(receipt.response_id, "resp-1");
    assert_eq!(receipt.response_version, 1);
    assert_eq!(receipt.status, "acknowledged");
    assert_eq!(receipt.created_at, 77);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/tickets/tb1/acknowledgements"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("ack-key-0001"));
    assert!(calls[0].3.contains(r#""expectedBindingVersion":2"#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""responseId":"resp-1""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""responseVersion":1"#), "{}", calls[0].3);
    let port = http(Rec::posting(
        200,
        r#"{"data":{"id":"support-portal-ack-other","bindingId":"tb1","responseId":"resp-1","responseVersion":1,"status":"acknowledged","createdAt":77}}"#,
    ));
    let err = run(port.acknowledge_ticket("tb1", 2, "resp-1", 1, "", "ack-key-0001")).expect_err("id mismatch");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_save_quick_access_posts_and_validates() {
    let rec = Rec::posting(200, QUICK_BODY);
    let port = http(rec.clone());
    let quick = run(port.save_quick_access(Some(&["order:binding-1".to_owned()]), 2, "quick-key-0001"))
        .expect("quick");
    assert_eq!(quick.pinned_ids, Some(vec!["order:binding-1".to_owned()]));
    assert_eq!(quick.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/quick-access"
    );
    assert!(calls[0].3.contains(r#""pinnedIds":["order:binding-1"]"#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""expectedVersion":2"#), "{}", calls[0].3);
    let rec = Rec::posting(200, QUICK_BODY);
    let port = http(rec.clone());
    let seven: Vec<String> = (0..7).map(|index| format!("order:b{index}")).collect();
    let err = run(port.save_quick_access(Some(&seven), 0, "quick-key-0001")).expect_err("seven pins");
    assert!(matches!(err, PortalError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_enroll_signup_accept_and_validation() {
    let rec = Rec::posting(200, r#"{"token":null,"user":{"id":"user-1","name":"Ada","email":"ada@example.com","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"}}"#);
    let port = http(rec.clone());
    run(port.enroll_signup("invite-token", "  Ada  ", "correct-horse-12"))
        .expect("signup");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, "http://127.0.0.1:4100/api/customer-portal/enroll");
    assert!(calls[0].3.contains(r#""action":"signup""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""name":"Ada""#), "{}", calls[0].3);
    let rec = Rec::posting(
        200,
        r#"{"data":{"bindingId":"binding-1","holdingSlug":"acme","accepted":true,"portalUrl":"/customer-portal/acme"}}"#,
    );
    let port = http(rec.clone());
    let url = run(port.enroll_accept("invite-token")).expect("accept");
    assert_eq!(url, "/customer-portal/acme");
    assert!(rec.calls()[0].3.contains(r#""action":"accept""#));
    let rec = Rec::posting(200, "{}");
    let port = http(rec.clone());
    for result in [
        run(port.enroll_signup("", "Ada", "correct-horse-12")),
        run(port.enroll_signup("tok", "   ", "correct-horse-12")),
        run(port.enroll_signup("tok", "Ada", "short")),
    ] {
        assert!(matches!(result, Err(PortalError::Invalid(_))), "{result:?}");
    }
    assert!(matches!(
        run(port.enroll_accept("")),
        Err(PortalError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn validators_keys_and_purchase_gates() {
    assert!(note_ok(""));
    assert!(note_ok(&"x".repeat(500)));
    assert!(!note_ok(&"x".repeat(501)));
    assert!(!note_ok("a\u{0007}b"));
    assert!(name_ok("Ada"));
    assert!(!name_ok("  "));
    assert!(!name_ok(&"x".repeat(101)));
    assert!(password_ok("correct-horse-12"));
    assert!(!password_ok("short"));
    assert!(signup_ok("tok", "Ada", "correct-horse-12"));
    assert!(!signup_ok("", "Ada", "correct-horse-12"));
    let first = record_action_key("binding-1", 3, "request_support", "help", &[]);
    assert_eq!(first, record_action_key("binding-1", 3, "request_support", " help ", &[]));
    assert_ne!(first, record_action_key("binding-1", 3, "request_support", "other", &[]));
    assert_ne!(
        first,
        record_action_key("binding-1", 3, "request_support", "help", &["set-ready".to_owned()])
    );
    assert_eq!(
        record_action_key("binding-1", 3, "request_support", "help", &["set-ready".to_owned()]),
        record_action_key("binding-1", 3, "request_support", "help", &["set-ready".to_owned()])
    );
    assert!(erpx_client::wire::valid_command_key(&first));
    assert!(erpx_client::wire::valid_command_key(&ticket_ack_key("tb1", "resp-1", 1, "")));
    assert!(erpx_client::wire::valid_command_key(&quick_access_key(Some(&["order:a".to_owned()]), 0)));
    assert!(erpx_client::wire::valid_command_key(&quick_access_key(None, 0)));
    let mut record = sample_page().items[0].clone();
    assert!(record_open(&record));
    assert!(!action_done(&record, "acknowledge_delivery"));
    record.purchase = Some(PurchaseControls {
        settle_existing: true,
        history: false,
        revision: "rev".to_owned(),
        identity_revision: "id".to_owned(),
    });
    assert!(!record_open(&record));
    record.purchase = Some(PurchaseControls {
        settle_existing: false,
        history: true,
        revision: "rev".to_owned(),
        identity_revision: "id".to_owned(),
    });
    assert!(!record_open(&record));
    assert_eq!(
        error_line(&PortalError::Conflict("changed".to_owned())),
        "changed"
    );
    assert!(!retryable(&PortalError::Conflict("changed".to_owned())));
}

#[test]
fn http_malformed_purchase_is_unavailable_not_partial() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[{"binding_id":"binding-1","binding_version":1,"order_id":"order-1","number":"SO-1","kind":"sales","state":"confirmed","due_date":"2026-02-01","currency":"THB","updated_at":10,"fulfillments":[],"actions":[],"sharedFiles":[],"purchase":{"mode":"enforced"}}],"projectionVersion":"customer-order-v1"}}"#,
    ));
    let err = run(port.list_records()).expect_err("malformed purchase");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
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

#[test]
fn http_record_receipt_requires_recorded_status_and_safe_instant() {
    let port = http(Rec::posting(
        200,
        r#"{"data":{"id":"x1","bindingId":"binding-1","orderId":"order-1","action":"acknowledge_delivery","status":"pending","createdAt":1}}"#,
    ));
    let err = run(port.submit_record_action("binding-1", 3, "acknowledge_delivery", "", &[], "portal-key-0001"))
        .expect_err("unrecorded status");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    let port = http(Rec::posting(
        200,
        r#"{"data":{"id":"x1","bindingId":"binding-1","orderId":"order-1","action":"acknowledge_delivery","status":"recorded","createdAt":9007199254740992}}"#,
    ));
    let err = run(port.submit_record_action("binding-1", 3, "acknowledge_delivery", "", &[], "portal-key-0001"))
        .expect_err("unsafe instant");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    let port = http(Rec::posting(
        200,
        r#"{"data":{"id":"support-portal-ack-ack-key-0001","bindingId":"tb1","responseId":"resp-1","responseVersion":1,"status":"acknowledged","createdAt":9007199254740992}}"#,
    ));
    let err = run(port.acknowledge_ticket("tb1", 2, "resp-1", 1, "", "ack-key-0001"))
        .expect_err("unsafe ack instant");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
}

#[test]
fn ticket_ack_mark_binds_exact_response_revision() {
    let item = TicketItem {
        id: "tb1".to_owned(),
        ticket_id: "t1".to_owned(),
        subject: "Help".to_owned(),
        summary: "Need help".to_owned(),
        customer_name: "Ann".to_owned(),
        version: 2,
        expires_at: 999,
        response: Some(TicketResponse {
            id: "resp-1".to_owned(),
            version: 1,
            message: "on it".to_owned(),
            published_at: 110,
        }),
        acknowledged_at: None,
        shared_files: Vec::new(),
    };
    let mark = Some(("tb1".to_owned(), "resp-1".to_owned(), 1));
    assert!(ticket_acked(&item, mark.as_ref()));
    assert!(!ticket_acked(&item, None));
    let mut newer = item.clone();
    newer.response = Some(TicketResponse {
        id: "resp-2".to_owned(),
        version: 2,
        message: "updated".to_owned(),
        published_at: 120,
    });
    assert!(!ticket_acked(&newer, mark.as_ref()));
    assert!(ticket_ack_ready(true, &newer));
    let other = Some(("tb2".to_owned(), "resp-1".to_owned(), 1));
    assert!(!ticket_acked(&item, other.as_ref()));
    let mut acked = item;
    acked.acknowledged_at = Some(130);
    assert!(ticket_acked(&acked, None));
}

#[test]
fn http_enroll_verification_delivery_failure_keeps_code() {
    let port = http(Rec::posting(
        503,
        r#"{"error":{"code":"VERIFICATION_EMAIL_DELIVERY_FAILED","message":"Account created. Verify your email."}}"#,
    ));
    let err = run(port.enroll_signup("invite-token", "Ada", "correct-horse-12"))
        .expect_err("delivery failed");
    assert_eq!(
        err,
        PortalError::VerificationDeliveryFailed("Account created. Verify your email.".to_owned())
    );
    assert!(verification_delivery_failed(&err));
    assert!(retryable(&err));
    assert_eq!(
        error_line(&err),
        "Account created. Verify your email."
    );
    let port = http(Rec::posting(
        503,
        r#"{"error":{"code":"NATIVE_PORTAL_ENROLLMENT_UNAVAILABLE","message":"down"}}"#,
    ));
    let err = run(port.enroll_signup("invite-token", "Ada", "correct-horse-12"))
        .expect_err("plain unavailable");
    assert_eq!(err, PortalError::Unavailable("down".to_owned()));
    assert!(!verification_delivery_failed(&err));
}

#[test]
fn http_enroll_accept_rejects_wrong_holding_and_unaccepted_replies() {
    let port = http(Rec::posting(
        200,
        r#"{"data":{"bindingId":"binding-1","holdingSlug":"acme","accepted":true,"portalUrl":"/customer-portal/northstar"}}"#,
    ));
    let err = run(port.enroll_accept("invite-token")).expect_err("other holding");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    let port = http(Rec::posting(
        200,
        r#"{"data":{"bindingId":"binding-1","holdingSlug":"acme","accepted":false,"portalUrl":"/customer-portal/acme"}}"#,
    ));
    let err = run(port.enroll_accept("invite-token")).expect_err("not accepted");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    let port = http(Rec::posting(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
    ));
    assert_eq!(
        run(port.enroll_accept("stale-token")).expect_err("stale token"),
        PortalError::Unauthorized
    );
    let absolute = "https://acme.jesadakorn.com/customer-portal/acme";
    let port = http(Rec::posting(
        200,
        r#"{"data":{"bindingId":"binding-1","holdingSlug":"acme","accepted":true,"portalUrl":"https://acme.jesadakorn.com/customer-portal/acme"}}"#,
    ));
    assert_eq!(run(port.enroll_accept("invite-token")).expect("same holding"), absolute);
}

#[test]
fn http_enroll_signup_rejects_token_reply_and_stale_token_without_call() {
    let port = http(Rec::posting(
        200,
        r#"{"token":"session-secret","user":{"id":"user-1","name":"Ada","email":"ada@example.com","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"}}"#,
    ));
    let err = run(port.enroll_signup("invite-token", "Ada", "correct-horse-12"))
        .expect_err("token reply");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    let port = http(Rec::posting(
        200,
        r#"{"token":null,"user":{"id":"user-1","name":"Ada","email":"ada@example.com","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"}}"#,
    ));
    run(port.enroll_signup("invite-token", "Ada", "correct-horse-12")).expect("full signup reply");
    let rec = Rec::posting(200, "{}");
    let port = http(rec.clone());
    let long_token = "t".repeat(2049);
    for result in [
        run(port.enroll_signup("tok\u{0007}en", "Ada", "correct-horse-12")),
        run(port.enroll_signup(&long_token, "Ada", "correct-horse-12")),
    ] {
        assert!(matches!(result, Err(PortalError::Invalid(_))), "{result:?}");
    }
    for result in [
        run(port.enroll_accept("tok\u{0007}en")),
        run(port.enroll_accept(&long_token)),
    ] {
        assert!(matches!(result, Err(PortalError::Invalid(_))), "{result:?}");
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn enroll_keys_bind_exact_token_against_stale_intents() {
    assert_eq!(accept_key("token-a"), accept_key("token-a"));
    assert_ne!(accept_key("token-a"), accept_key("token-b"));
    assert!(erpx_client::wire::valid_command_key(&accept_key("token-a")));
    assert_eq!(
        signup_key("token-a", "Ada", "correct-horse-12"),
        signup_key("token-a", " Ada ", "correct-horse-12")
    );
    assert_ne!(
        signup_key("token-a", "Ada", "correct-horse-12"),
        signup_key("token-b", "Ada", "correct-horse-12")
    );
    assert_ne!(
        signup_key("token-a", "Ada", "correct-horse-12"),
        signup_key("token-a", "Ada", "correct-horse-13")
    );
    assert!(erpx_client::wire::valid_command_key(&signup_key(
        "token-a",
        "Ada",
        "correct-horse-12"
    )));
}

#[test]
fn portal_css_covers_link_focus_and_reduced_motion() {
    let css = include_str!("../src/portal.css");
    assert!(css.contains("a:focus-visible"), "{css}");
    assert!(css.contains("--ui-focus-ring-color"), "{css}");
    assert!(css.contains("@media (prefers-reduced-motion: reduce)"), "{css}");
    assert!(css.contains("transition:none"), "{css}");
}

fn sample_link(id: &str, source_state: Option<&str>, link_state: &str) -> EvidenceLink {
    EvidenceLink {
        id: id.to_owned(),
        filename: "photo.jpg".to_owned(),
        media_type: "image/jpeg".to_owned(),
        bytes: Some(1200),
        source_state: source_state.map(str::to_owned),
        link_state: link_state.to_owned(),
        preview_available: true,
        created_at: 10,
        expires_at: 999,
        bound_at: None,
    }
}

fn sample_set(state: &str, component_ref: Option<&str>, required: i64, links: Vec<EvidenceLink>) -> EvidenceSet {
    EvidenceSet {
        id: "set-1".to_owned(),
        component_ref: component_ref.map(str::to_owned),
        state: state.to_owned(),
        required_count: required,
        expected_target_version: 3,
        links,
    }
}

#[test]
fn evidence_gates_attach_only_bindable_draft_support_sets() {
    let ready = sample_set("draft", Some("request_support"), 1, vec![sample_link("l1", Some("available"), "draft")]);
    assert!(ready.bindable());
    assert!(!ready.pending());
    assert_eq!(ready.ready_count(), 1);
    assert_eq!(evidence_attach(&[ready.clone()]), vec!["set-1".to_owned()]);
    assert!(!evidence_pending(&[ready]));

    let waiting = sample_set("draft", Some("request_support"), 0, vec![sample_link("l2", Some("scanning"), "draft")]);
    assert!(!waiting.bindable());
    assert!(waiting.pending());
    assert!(evidence_attach(&[waiting.clone()]).is_empty());
    assert!(evidence_pending(&[waiting]));

    let bound = sample_set("bound", Some("request_support"), 1, vec![sample_link("l3", Some("available"), "bound")]);
    assert!(evidence_attach(&[bound.clone()]).is_empty());
    assert!(!evidence_pending(&[bound]));

    let other_ref = sample_set("draft", None, 1, vec![sample_link("l4", Some("available"), "draft")]);
    assert!(evidence_attach(&[other_ref.clone()]).is_empty());
    assert!(!evidence_pending(&[other_ref]));

    let short = sample_set("draft", Some("request_support"), 2, vec![sample_link("l5", Some("available"), "draft")]);
    assert!(!short.bindable());
    assert!(evidence_attach(&[short.clone()]).is_empty());
    assert!(evidence_pending(&[short]));

    let withdrawn = sample_set("draft", Some("request_support"), 0, vec![sample_link("l6", Some("available"), "withdrawn")]);
    assert_eq!(withdrawn.ready_count(), 0);
    assert!(!withdrawn.pending());
    assert!(evidence_attach(&[withdrawn]).is_empty());
    assert!(evidence_attach(&[]).is_empty());
    assert!(!evidence_pending(&[]));
}

#[test]
fn evidence_refresh_ids_only_pending_active_support_links() {
    let scanning = sample_set("draft", Some("request_support"), 0, vec![sample_link("l2", Some("scanning"), "draft")]);
    assert_eq!(evidence_refresh_ids(&[scanning]), vec!["l2".to_owned()]);

    let ready = sample_set("draft", Some("request_support"), 1, vec![sample_link("l1", Some("available"), "draft")]);
    assert!(evidence_refresh_ids(&[ready]).is_empty());

    let no_source = sample_set("draft", Some("request_support"), 0, vec![sample_link("l7", None, "draft")]);
    assert_eq!(evidence_refresh_ids(&[no_source]), vec!["l7".to_owned()]);

    let withdrawn = sample_set("draft", Some("request_support"), 0, vec![sample_link("l6", Some("available"), "withdrawn")]);
    assert!(evidence_refresh_ids(&[withdrawn]).is_empty());

    let expired = sample_set("draft", Some("request_support"), 0, vec![sample_link("l8", Some("scanning"), "expired")]);
    assert!(evidence_refresh_ids(&[expired]).is_empty());

    let bound = sample_set("bound", Some("request_support"), 0, vec![sample_link("l3", Some("scanning"), "draft")]);
    assert!(evidence_refresh_ids(&[bound]).is_empty());

    let other_ref = sample_set("draft", None, 0, vec![sample_link("l4", Some("scanning"), "draft")]);
    assert!(evidence_refresh_ids(&[other_ref]).is_empty());

    let first = sample_set("draft", Some("request_support"), 0, vec![sample_link("la", Some("scanning"), "draft"), sample_link("lb", Some("available"), "draft")]);
    let second = sample_set("draft", Some("request_support"), 0, vec![sample_link("la", Some("scanning"), "draft"), sample_link("lc", None, "draft")]);
    assert_eq!(
        evidence_refresh_ids(&[first, second]),
        vec!["la".to_owned(), "lc".to_owned()]
    );
    assert!(evidence_refresh_ids(&[]).is_empty());
}

#[test]
fn evidence_refresh_key_is_deterministic_per_snapshot() {
    let ids = vec!["la".to_owned(), "lc".to_owned()];
    let key = evidence_refresh_key("binding-1", 3, &ids);
    assert_eq!(key, evidence_refresh_key("binding-1", 3, &ids));
    assert_ne!(key, evidence_refresh_key("binding-2", 3, &ids));
    assert_ne!(key, evidence_refresh_key("binding-1", 4, &ids));
    assert_ne!(key, evidence_refresh_key("binding-1", 3, &["la".to_owned()]));
    assert_ne!(
        evidence_refresh_key("binding-1", 3, &["la".to_owned()]),
        evidence_refresh_key("binding-1", 3, &["lb".to_owned()])
    );
}

#[test]
fn withdraw_reason_and_key_gates() {
    assert!(withdraw_ok("wrong file"));
    assert!(withdraw_ok("  abc  "));
    assert!(withdraw_ok(&"x".repeat(1000)));
    assert!(!withdraw_ok(" ab "));
    assert!(!withdraw_ok("   "));
    assert!(!withdraw_ok(&"x".repeat(1001)));
    assert!(!withdraw_ok("a\u{0007}bc"));
    let first = withdraw_key("link-ready", "wrong file");
    assert_eq!(first, withdraw_key("link-ready", " wrong file "));
    assert_ne!(first, withdraw_key("link-ready", "duplicate"));
    assert_ne!(first, withdraw_key("link-other", "wrong file"));
    assert!(erpx_client::wire::valid_command_key(&first));
}

#[test]
fn http_list_evidence_sets_parse_url_and_gates() {
    let rec = Rec::new(200, SETS_BODY);
    let port = http(rec.clone());
    let sets = run(port.list_evidence_sets("binding-1", 3)).expect("sets");
    assert_eq!(sets.len(), 2);
    let ready = &sets[0];
    assert_eq!(ready.id, "set-ready");
    assert_eq!(ready.component_ref.as_deref(), Some("request_support"));
    assert_eq!(ready.state, "draft");
    assert_eq!(ready.required_count, 1);
    assert_eq!(ready.expected_target_version, 3);
    assert_eq!(ready.links.len(), 1);
    let link = &ready.links[0];
    assert_eq!(link.id, "link-ready");
    assert_eq!(link.filename, "photo.jpg");
    assert_eq!(link.media_type, "image/jpeg");
    assert_eq!(link.bytes, Some(1200));
    assert_eq!(link.source_state.as_deref(), Some("available"));
    assert_eq!(link.link_state, "draft");
    assert!(link.ready());
    assert_eq!(sets[1].links[0].source_state.as_deref(), Some("scanning"));
    assert!(!sets[1].links[0].ready());
    assert_eq!(evidence_attach(&sets), vec!["set-ready".to_owned()]);
    assert!(evidence_pending(&sets));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/attachment-sets?targetType=customer_access_binding&purposeKey=customer_support_evidence&componentKind=action&targetId=binding-1&expectedTargetVersion=3"
    );
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
}

#[test]
fn http_list_evidence_sets_reject_other_binding_purpose_and_version_without_call() {
    let wrong_target = SETS_BODY.replace("binding-1", "binding-2");
    let port = http(Rec::new(200, &wrong_target));
    let err = run(port.list_evidence_sets("binding-1", 3)).expect_err("other binding");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    let wrong_purpose = SETS_BODY.replace("customer_support_evidence", "other_purpose");
    let port = http(Rec::new(200, &wrong_purpose));
    let err = run(port.list_evidence_sets("binding-1", 3)).expect_err("other purpose");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    let rec = Rec::new(200, SETS_BODY);
    let port = http(rec.clone());
    let err = run(port.list_evidence_sets("binding-1", 0)).expect_err("bad version");
    assert!(matches!(err, PortalError::Invalid(_)), "{err:?}");
    let err = run(port.list_evidence_sets("", 3)).expect_err("empty binding");
    assert!(matches!(err, PortalError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_evidence_status_parse_url_and_mismatch() {
    let rec = Rec::new(200, STATUS_BODY);
    let port = http(rec.clone());
    let status = run(port.get_evidence_status("link-ready")).expect("status");
    assert_eq!(status.link_id, "link-ready");
    assert_eq!(status.set_id, "set-ready");
    assert_eq!(status.source_state.as_deref(), Some("available"));
    assert_eq!(status.link_state, "draft");
    assert_eq!(status.scan_attempts, 1);
    assert_eq!(status.scan_last_result.as_deref(), Some("clean"));
    assert!(status.preview_available);
    assert!(status.bindable);
    assert_eq!(status.expires_at, 999);
    assert_eq!(status.bound_at, None);
    assert_eq!(status.withdrawn_at, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/attachment-links/link-ready/status"
    );
    let port = http(Rec::new(200, STATUS_BODY));
    let err = run(port.get_evidence_status("link-other")).expect_err("mismatch");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    let rec = Rec::new(200, STATUS_BODY);
    let port = http(rec.clone());
    let err = run(port.get_evidence_status("")).expect_err("empty link");
    assert!(matches!(err, PortalError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_withdraw_evidence_posts_reason_and_verifies_withdrawn() {
    let rec = Rec::posting(200, WITHDRAWN_BODY);
    let port = http(rec.clone());
    let status = run(port.withdraw_evidence("link-ready", "  wrong file  ", "withdraw-key-0001")).expect("withdrawn");
    assert_eq!(status.link_id, "link-ready");
    assert_eq!(status.set_id, "set-ready");
    assert_eq!(status.link_state, "withdrawn");
    assert_eq!(status.withdrawn_at, Some(130));
    assert!(!status.bindable);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/attachment-links/link-ready/withdraw"
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("withdraw-key-0001"));
    assert!(calls[0].3.contains(r#""reason":"wrong file""#), "{}", calls[0].3);

    let port = http(Rec::posting(200, STATUS_BODY));
    let err = run(port.withdraw_evidence("link-ready", "wrong file", "withdraw-key-0001")).expect_err("still draft");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");

    let rec = Rec::posting(200, WITHDRAWN_BODY);
    let port = http(rec.clone());
    for result in [
        run(port.withdraw_evidence("link-ready", "ab", "withdraw-key-0001")),
        run(port.withdraw_evidence("link-ready", "wrong file", "short")),
        run(port.withdraw_evidence("", "wrong file", "withdraw-key-0001")),
    ] {
        assert!(matches!(result, Err(PortalError::Invalid(_))), "{result:?}");
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_submit_record_action_attaches_evidence_set_ids() {
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"customer-portal-action-1","bindingId":"binding-1","orderId":"order-1","action":"request_support","status":"recorded","createdAt":42}}"#,
    );
    let port = http(rec.clone());
    run(port.submit_record_action(
        "binding-1",
        3,
        "request_support",
        "help please",
        &["set-ready".to_owned()],
        "portal-key-0001",
    ))
    .expect("receipt");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].3.contains(r#""attachmentSetIds":["set-ready"]"#),
        "{}",
        calls[0].3
    );
}

const CREATE_SET_BODY: &str = r#"{"data":{"id":"set-ready","targetType":"customer_access_binding","targetId":"binding-1","componentKind":"action","componentRef":"request_support","purposeKey":"customer_support_evidence","expectedTargetVersion":3,"policyVersion":1,"classification":"private","requiredCount":1,"maxFiles":10,"state":"draft","createdAt":10,"updatedAt":11,"links":[]},"context":{}}"#;

const RESERVE_BODY: &str = r#"{"data":{"uploadIntentId":"up-1","attachmentLinkId":"link-new","uploadUrl":"/api/customer-portal/acme/attachments/uploads/up-1/content","expiresAt":999},"context":{}}"#;

const UPLOAD_BODY: &str = r#"{"data":{"uploadIntentId":"up-1","attachmentLinkId":"link-new","sourceId":"attachment-up-1","state":"quarantined","status":"scan_pending"},"context":{}}"#;

fn sample_reservation() -> EvidenceReservation {
    EvidenceReservation {
        upload_intent_id: "up-1".to_owned(),
        attachment_link_id: "link-new".to_owned(),
        upload_url: "/api/customer-portal/acme/attachments/uploads/up-1/content".to_owned(),
        expires_at: 999,
    }
}

fn sample_file(name: &str, media_type: &str, bytes: Vec<u8>) -> UploadFile {
    UploadFile {
        name: name.to_owned(),
        media_type: media_type.to_owned(),
        bytes: Arc::new(bytes),
    }
}

#[test]
fn http_create_evidence_set_posts_and_parses() {
    let rec = Rec::posting(201, CREATE_SET_BODY);
    let port = upload_http(rec.clone());
    assert!(port.upload_available());
    let set = run(port.create_evidence_set("binding-1", 3, "create-key-0001")).expect("set");
    assert_eq!(set.id, "set-ready");
    assert_eq!(set.component_ref.as_deref(), Some("request_support"));
    assert_eq!(set.state, "draft");
    assert_eq!(set.expected_target_version, 3);
    assert!(set.links.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/attachment-sets"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("create-key-0001"));
    assert!(calls[0].3.contains(r#""targetType":"customer_access_binding""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""targetId":"binding-1""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""componentRef":"request_support""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""purposeKey":"customer_support_evidence""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""expectedTargetVersion":3"#), "{}", calls[0].3);
}

#[test]
fn http_create_evidence_set_rejects_mismatch_and_bad_inputs() {
    let wrong_ref = CREATE_SET_BODY.replace("request_support", "other_action");
    let port = upload_http(Rec::posting(201, &wrong_ref));
    let err = run(port.create_evidence_set("binding-1", 3, "create-key-0001")).expect_err("other ref");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    let wrong_version = CREATE_SET_BODY.replace("\"expectedTargetVersion\":3", "\"expectedTargetVersion\":9");
    let port = upload_http(Rec::posting(201, &wrong_version));
    let err = run(port.create_evidence_set("binding-1", 3, "create-key-0001")).expect_err("version drift");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    let rec = Rec::posting(201, CREATE_SET_BODY);
    let port = upload_http(rec.clone());
    for result in [
        run(port.create_evidence_set("", 3, "create-key-0001")),
        run(port.create_evidence_set("binding-1", 0, "create-key-0001")),
        run(port.create_evidence_set("binding-1", 3, "short")),
    ] {
        assert!(matches!(result, Err(PortalError::Invalid(_))), "{result:?}");
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_reserve_evidence_file_posts_and_parses() {
    let rec = Rec::posting(201, RESERVE_BODY);
    let port = upload_http(rec.clone());
    let reservation = run(port.reserve_evidence_file(
        "set-ready",
        "  photo.jpg  ",
        "image/jpeg",
        1200,
        "reserve-key-001",
    ))
    .expect("reservation");
    assert_eq!(reservation.upload_intent_id, "up-1");
    assert_eq!(reservation.attachment_link_id, "link-new");
    assert_eq!(
        reservation.upload_url,
        "/api/customer-portal/acme/attachments/uploads/up-1/content"
    );
    assert_eq!(reservation.expires_at, 999);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/attachment-sets/set-ready/files"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("reserve-key-001"));
    assert!(calls[0].3.contains(r#""filename":"photo.jpg""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""mediaType":"image/jpeg""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""bytes":1200"#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""caption":null"#), "{}", calls[0].3);
}

#[test]
fn http_reserve_evidence_file_rejects_bad_inputs_and_bad_reply() {
    let rec = Rec::posting(201, RESERVE_BODY);
    let port = upload_http(rec.clone());
    for result in [
        run(port.reserve_evidence_file("", "photo.jpg", "image/jpeg", 10, "reserve-key-001")),
        run(port.reserve_evidence_file("set-ready", "   ", "image/jpeg", 10, "reserve-key-001")),
        run(port.reserve_evidence_file("set-ready", "photo.jpg", "", 10, "reserve-key-001")),
        run(port.reserve_evidence_file("set-ready", "photo.jpg", "image/jpeg", 0, "reserve-key-001")),
        run(port.reserve_evidence_file("set-ready", "photo.jpg", "image/jpeg", 10 * 1024 * 1024 + 1, "reserve-key-001")),
        run(port.reserve_evidence_file("set-ready", "photo.jpg", "image/jpeg", 10, "short")),
    ] {
        assert!(matches!(result, Err(PortalError::Invalid(_))), "{result:?}");
    }
    assert!(rec.calls().is_empty());
    let port = upload_http(Rec::posting(
        201,
        r#"{"data":{"uploadIntentId":"up-1","attachmentLinkId":"link-new","expiresAt":999}}"#,
    ));
    let err = run(port.reserve_evidence_file("set-ready", "photo.jpg", "image/jpeg", 10, "reserve-key-001"))
        .expect_err("missing upload url");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_reserve_evidence_file_rejects_foreign_upload_url() {
    let reply = |url: &str| {
        format!(
            r#"{{"data":{{"uploadIntentId":"up-1","attachmentLinkId":"link-new","uploadUrl":"{url}","expiresAt":999}},"context":{{}}}}"#
        )
    };
    for url in [
        "/api/customer-portal/northstar/attachments/uploads/up-1/content",
        "/api/customer-portal/acme/attachments/uploads/up-2/content",
        "https://evil.example/api/customer-portal/acme/attachments/uploads/up-1/content",
    ] {
        let rec = Rec::posting(201, &reply(url));
        let port = upload_http(rec.clone());
        let err = run(port.reserve_evidence_file("set-ready", "photo.jpg", "image/jpeg", 10, "reserve-key-001"))
            .expect_err("foreign upload url");
        assert!(matches!(err, PortalError::Unavailable(_)), "{url} gave {err:?}");
        assert_eq!(rec.calls().len(), 1);
        assert_eq!(rec.calls()[0].0, "POST");
    }
    let absolute = "http://127.0.0.1:4100/api/customer-portal/acme/attachments/uploads/up-1/content";
    let port = upload_http(Rec::posting(201, &reply(absolute)));
    let reservation = run(port.reserve_evidence_file("set-ready", "photo.jpg", "image/jpeg", 10, "reserve-key-001"))
        .expect("same-base absolute upload url");
    assert_eq!(reservation.upload_url, absolute);
}

#[test]
fn http_upload_evidence_file_puts_bytes_and_verifies_reply() {
    let rec = Rec::putting(200, UPLOAD_BODY);
    let port = upload_http(rec.clone());
    let uploaded = run(port.upload_evidence_file(&sample_reservation(), "image/jpeg", b"fake-jpeg-bytes"))
        .expect("uploaded");
    assert_eq!(uploaded.upload_intent_id, "up-1");
    assert_eq!(uploaded.attachment_link_id, "link-new");
    assert_eq!(uploaded.source_id, "attachment-up-1");
    assert_eq!(uploaded.state, "quarantined");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "PUT");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/uploads/up-1/content"
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("image/jpeg"));
    assert_eq!(calls[0].3, "fake-jpeg-bytes");
}

#[test]
fn http_upload_evidence_file_accepts_absolute_same_base_url() {
    let rec = Rec::putting(200, UPLOAD_BODY);
    let port = upload_http(rec.clone());
    let mut reservation = sample_reservation();
    reservation.upload_url =
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/uploads/up-1/content".to_owned();
    run(port.upload_evidence_file(&reservation, "image/jpeg", b"bytes")).expect("uploaded");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/attachments/uploads/up-1/content"
    );
}

#[test]
fn http_upload_evidence_file_without_transport_is_unavailable_without_call() {
    let rec = Rec::putting(200, UPLOAD_BODY);
    let port = http(rec.clone());
    assert!(!port.upload_available());
    let err = run(port.upload_evidence_file(&sample_reservation(), "image/jpeg", b"bytes"))
        .expect_err("no transport");
    assert_eq!(
        err,
        PortalError::Unavailable(
            "Support evidence uploads are not available in this workspace.".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_upload_evidence_file_rejects_foreign_url_mismatch_and_bad_inputs() {
    let rec = Rec::putting(200, UPLOAD_BODY);
    let port = upload_http(rec.clone());
    let mut foreign = sample_reservation();
    foreign.upload_url = "https://evil.example.test/steal".to_owned();
    let err = run(port.upload_evidence_file(&foreign, "image/jpeg", b"bytes")).expect_err("foreign url");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
    assert!(rec.calls().is_empty());

    let wrong_link = UPLOAD_BODY.replace("link-new", "link-other");
    let port = upload_http(Rec::putting(200, &wrong_link));
    let err = run(port.upload_evidence_file(&sample_reservation(), "image/jpeg", b"bytes"))
        .expect_err("link mismatch");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");

    let wrong_status = UPLOAD_BODY.replace("scan_pending", "complete");
    let port = upload_http(Rec::putting(200, &wrong_status));
    let err = run(port.upload_evidence_file(&sample_reservation(), "image/jpeg", b"bytes"))
        .expect_err("status mismatch");
    assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");

    for state in ["malware_rejected", "scan_error", "destroyed"] {
        let terminal = UPLOAD_BODY.replace(
            r#""state":"quarantined""#,
            &format!(r#""state":"{state}""#),
        );
        let port = upload_http(Rec::putting(200, &terminal));
        let err = run(port.upload_evidence_file(&sample_reservation(), "image/jpeg", b"bytes"))
            .expect_err("terminal scan state");
        assert!(matches!(err, PortalError::Unavailable(_)), "{state} gave {err:?}");
    }

    let rec = Rec::putting(200, UPLOAD_BODY);
    let port = upload_http(rec.clone());
    for result in [
        run(port.upload_evidence_file(&sample_reservation(), "", b"bytes")),
        run(port.upload_evidence_file(&sample_reservation(), "image/jpeg", b"")),
    ] {
        assert!(matches!(result, Err(PortalError::Invalid(_))), "{result:?}");
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn upload_media_type_and_file_gates() {
    assert_eq!(
        upload_media_type("photo.JPG", None).as_deref(),
        Some("image/jpeg")
    );
    assert_eq!(
        upload_media_type("scan.PDF", Some("Application/PDF")).as_deref(),
        Some("application/pdf")
    );
    assert_eq!(
        upload_media_type("notes.txt", None).as_deref(),
        Some("text/plain")
    );
    assert_eq!(
        upload_media_type("sheet.xlsx", None).as_deref(),
        Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")
    );
    assert_eq!(upload_media_type("archive.rar", None), None);
    assert_eq!(upload_media_type("photo", Some("application/x-msdownload")), None);

    assert!(upload_file_ok(&sample_file("photo.jpg", "image/jpeg", b"bytes".to_vec())));
    assert!(!upload_file_ok(&sample_file("photo.jpg", "application/x-unknown", b"bytes".to_vec())));
    assert!(!upload_file_ok(&sample_file("photo.jpg", "image/jpeg", Vec::new())));
    assert!(!upload_file_ok(&sample_file("photo.jpg", "image/jpeg", vec![0u8; 10 * 1024 * 1024 + 1])));
    assert!(!upload_file_ok(&sample_file("bad\u{0007}.jpg", "image/jpeg", b"bytes".to_vec())));
    assert!(!upload_file_ok(&sample_file("", "image/jpeg", b"bytes".to_vec())));
}

#[test]
fn evidence_upload_keys_and_set_reuse_gates() {
    let file = sample_file("photo.jpg", "image/jpeg", b"bytes".to_vec());
    let create = evidence_create_key("binding-1", 3);
    assert_eq!(create, evidence_create_key("binding-1", 3));
    assert_ne!(create, evidence_create_key("binding-1", 4));
    assert_ne!(create, evidence_create_key("binding-2", 3));
    assert!(erpx_client::wire::valid_command_key(&create));
    let reserve = evidence_reserve_key("set-ready", &file);
    assert_eq!(reserve, evidence_reserve_key("set-ready", &file));
    assert_ne!(reserve, evidence_reserve_key("set-other", &file));
    let other = sample_file("scan.pdf", "application/pdf", b"bytes".to_vec());
    assert_ne!(reserve, evidence_reserve_key("set-ready", &other));
    assert!(erpx_client::wire::valid_command_key(&reserve));

    let draft_link = sample_link("l1", Some("available"), "draft");
    let draft = sample_set("draft", Some("request_support"), 1, vec![draft_link]);
    assert_eq!(evidence_set_for_upload(&[draft.clone()], 3), Some("set-1".to_owned()));
    assert_eq!(evidence_set_for_upload(&[draft.clone()], 9), None);
    let bound = sample_set("bound", Some("request_support"), 1, Vec::new());
    assert_eq!(evidence_set_for_upload(&[bound], 3), None);
    let other_ref = sample_set("draft", None, 1, Vec::new());
    assert_eq!(evidence_set_for_upload(&[other_ref], 3), None);
    assert_eq!(evidence_set_for_upload(&[], 3), None);
    let mut drifted = draft;
    drifted.expected_target_version = 9;
    assert_eq!(evidence_set_for_upload(&[drifted.clone()], 3), None);
    assert_eq!(evidence_set_for_upload(&[drifted], 9), Some("set-1".to_owned()));
}

struct BarePort;

impl PortalPort for BarePort {
    fn list_records<'a>(&'a self) -> erpx_portal_product_ui::port::Fut<'a, PortalPage> {
        Box::pin(async { Err(PortalError::Unavailable("bare".to_owned())) })
    }

    fn get_record_scope<'a>(
        &'a self,
        _binding_id: &'a str,
    ) -> erpx_portal_product_ui::port::Fut<'a, Option<erpx_portal_product_ui::port::BindingScope>>
    {
        Box::pin(async { Err(PortalError::Unavailable("bare".to_owned())) })
    }

    fn list_support_threads<'a>(
        &'a self,
        _binding_id: &'a str,
    ) -> erpx_portal_product_ui::port::Fut<'a, Option<Vec<erpx_portal_product_ui::port::Thread>>>
    {
        Box::pin(async { Err(PortalError::Unavailable("bare".to_owned())) })
    }

    fn get_quick_access<'a>(&'a self) -> erpx_portal_product_ui::port::Fut<'a, QuickAccess> {
        Box::pin(async { Err(PortalError::Unavailable("bare".to_owned())) })
    }

    fn list_tickets<'a>(&'a self) -> erpx_portal_product_ui::port::Fut<'a, TicketProjection> {
        Box::pin(async { Err(PortalError::Unavailable("bare".to_owned())) })
    }

    fn get_ticket<'a>(
        &'a self,
        _id: &'a str,
    ) -> erpx_portal_product_ui::port::Fut<'a, Option<TicketItem>> {
        Box::pin(async { Err(PortalError::Unavailable("bare".to_owned())) })
    }
}

#[test]
fn bare_port_upload_defaults_are_unavailable() {
    let port = BarePort;
    assert!(!port.upload_available());
    let file = sample_file("photo.jpg", "image/jpeg", b"bytes".to_vec());
    let created = run(port.create_evidence_set("binding-1", 3, "create-key-0001"));
    assert!(matches!(created, Err(PortalError::Unavailable(_))), "{created:?}");
    let reserved = run(port.reserve_evidence_file("set-1", &file.name, &file.media_type, 5, "reserve-key-001"));
    assert!(matches!(reserved, Err(PortalError::Unavailable(_))), "{reserved:?}");
    let uploaded = run(port.upload_evidence_file(&sample_reservation(), "image/jpeg", &file.bytes));
    assert!(matches!(uploaded, Err(PortalError::Unavailable(_))), "{uploaded:?}");
    let acked = run(port.acknowledge_support("binding-1", 3, "req-1", "resp-1", 1, "", "support-ack-key-01"));
    assert!(matches!(acked, Err(PortalError::Unavailable(_))), "{acked:?}");
}

const SUPPORT_ACK_BODY: &str = r#"{"data":{"id":"portal-support-ack-1","requestId":"req-1","bindingId":"binding-1","responseId":"resp-1","responseVersion":1,"status":"acknowledged","createdAt":130},"context":{}}"#;

#[test]
fn http_acknowledge_support_posts_and_verifies_receipt() {
    let rec = Rec::posting(200, SUPPORT_ACK_BODY);
    let port = http(rec.clone());
    let receipt = run(port.acknowledge_support(
        "binding-1",
        3,
        "req-1",
        "resp-1",
        1,
        "",
        "support-ack-key-01",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "portal-support-ack-1");
    assert_eq!(receipt.request_id, "req-1");
    assert_eq!(receipt.binding_id, "binding-1");
    assert_eq!(receipt.response_id, "resp-1");
    assert_eq!(receipt.response_version, 1);
    assert_eq!(receipt.status, "acknowledged");
    assert_eq!(receipt.created_at, 130);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/portals/acme/customer-access/support/req-1/acknowledge"
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("support-ack-key-01"));
    assert!(calls[0].3.contains(r#""action":"acknowledge_support""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""requestId":"req-1""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""bindingId":"binding-1""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""expectedBindingVersion":3"#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""responseId":"resp-1""#), "{}", calls[0].3);
    assert!(calls[0].3.contains(r#""responseVersion":1"#), "{}", calls[0].3);
}

#[test]
fn http_acknowledge_support_rejects_bad_inputs_without_call() {
    let rec = Rec::posting(200, SUPPORT_ACK_BODY);
    let port = http(rec.clone());
    let long_note = "x".repeat(501);
    for result in [
        run(port.acknowledge_support("", 3, "req-1", "resp-1", 1, "", "support-ack-key-01")),
        run(port.acknowledge_support("binding-1", 3, "", "resp-1", 1, "", "support-ack-key-01")),
        run(port.acknowledge_support("binding-1", 3, "req-1", "", 1, "", "support-ack-key-01")),
        run(port.acknowledge_support("binding-1", 0, "req-1", "resp-1", 1, "", "support-ack-key-01")),
        run(port.acknowledge_support("binding-1", 3, "req-1", "resp-1", 0, "", "support-ack-key-01")),
        run(port.acknowledge_support("binding-1", 3, "req-1", "resp-1", 1, "", "short")),
        run(port.acknowledge_support("binding-1", 3, "req-1", "resp-1", 1, &long_note, "support-ack-key-01")),
    ] {
        assert!(matches!(result, Err(PortalError::Invalid(_))), "{result:?}");
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_acknowledge_support_forbidden_conflict_and_not_found() {
    for status in [401u16, 403] {
        let port = http(Rec::posting(
            status,
            r#"{"error":{"code":"CUSTOMER_PORTAL_BINDING_UNAVAILABLE","message":"denied"}}"#,
        ));
        assert_eq!(
            run(port.acknowledge_support("binding-1", 3, "req-1", "resp-1", 1, "", "support-ack-key-01"))
                .expect_err("denied"),
            PortalError::Unauthorized
        );
    }
    let port = http(Rec::posting(
        409,
        r#"{"error":{"code":"PORTAL_SUPPORT_RESPONSE_CHANGED","message":"Reload this response."}}"#,
    ));
    assert_eq!(
        run(port.acknowledge_support("binding-1", 3, "req-1", "resp-1", 1, "", "support-ack-key-01"))
            .expect_err("conflict"),
        PortalError::Conflict("Reload this response.".to_owned())
    );
    let port = http(Rec::posting(
        404,
        r#"{"error":{"code":"PORTAL_SUPPORT_REQUEST_NOT_FOUND","message":"unavailable"}}"#,
    ));
    assert_eq!(
        run(port.acknowledge_support("binding-1", 3, "req-1", "resp-1", 1, "", "support-ack-key-01"))
            .expect_err("missing"),
        PortalError::NotFound
    );
}

#[test]
fn http_acknowledge_support_replay_reuses_exact_key_and_receipt() {
    let rec = Rec::posting(200, SUPPORT_ACK_BODY);
    let port = http(rec.clone());
    let first = run(port.acknowledge_support(
        "binding-1",
        3,
        "req-1",
        "resp-1",
        1,
        "",
        "support-ack-key-01",
    ))
    .expect("first receipt");
    let second = run(port.acknowledge_support(
        "binding-1",
        3,
        "req-1",
        "resp-1",
        1,
        "",
        "support-ack-key-01",
    ))
    .expect("replayed receipt");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
}

#[test]
fn http_acknowledge_support_malformed_receipt_is_unavailable() {
    for body in [
        r#"{"data":{"id":"portal-support-ack-1","requestId":"req-2","bindingId":"binding-1","responseId":"resp-1","responseVersion":1,"status":"acknowledged","createdAt":130}}"#,
        r#"{"data":{"id":"portal-support-ack-1","requestId":"req-1","bindingId":"binding-1","responseId":"resp-1","responseVersion":1,"status":"published","createdAt":130}}"#,
        r#"{"data":{"id":"","requestId":"req-1","bindingId":"binding-1","responseId":"resp-1","responseVersion":1,"status":"acknowledged","createdAt":130}}"#,
        r#"{"data":{"id":"portal-support-ack-1","requestId":"req-1","bindingId":"binding-1","responseId":"resp-1","responseVersion":1,"status":"acknowledged","createdAt":9007199254740992}}"#,
    ] {
        let port = http(Rec::posting(200, body));
        let err = run(port.acknowledge_support("binding-1", 3, "req-1", "resp-1", 1, "", "support-ack-key-01"))
            .expect_err("malformed receipt");
        assert!(matches!(err, PortalError::Unavailable(_)), "body {body} gave {err:?}");
    }
}

#[test]
fn support_ack_gate_and_mark_bind_exact_response() {
    let pending = Thread {
        request_id: "req-1".to_owned(),
        requested_at: 100,
        note: "help".to_owned(),
        response: Some(ThreadResponse {
            id: "resp-1".to_owned(),
            version: 1,
            message: "on it".to_owned(),
            published_at: 110,
        }),
        acknowledged_at: None,
        closed_at: None,
    };
    assert!(support_ack_ready(true, true, &pending));
    assert!(!support_ack_ready(false, true, &pending));
    assert!(!support_ack_ready(true, false, &pending));
    let mut unanswered = pending.clone();
    unanswered.response = None;
    assert!(!support_ack_ready(true, true, &unanswered));
    let mut acked = pending.clone();
    acked.acknowledged_at = Some(120);
    assert!(!support_ack_ready(true, true, &acked));
    let mut closed = pending.clone();
    closed.closed_at = Some(121);
    assert!(!support_ack_ready(true, true, &closed));
    assert!(support_acked(&acked, None));
    assert!(!support_acked(&pending, None));
    let mark = ("req-1".to_owned(), "resp-1".to_owned(), 1);
    assert!(support_acked(&pending, Some(&mark)));
    let other = ("req-1".to_owned(), "resp-1".to_owned(), 2);
    assert!(!support_acked(&pending, Some(&other)));
    let key = support_ack_key("req-1", "resp-1", 1);
    assert_eq!(key, support_ack_key("req-1", "resp-1", 1));
    assert_ne!(key, support_ack_key("req-1", "resp-1", 2));
    assert_ne!(key, support_ack_key("req-2", "resp-1", 1));
    assert!(erpx_client::wire::valid_command_key(&key));
}

#[test]
fn http_stale_window_authority_headers_are_stripped_from_port_calls() {
    let stale = [
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
        "x-erpx-context-user",
        "x-erpx-context-role",
        "x-erpx-requested-company",
    ];
    let window_headers = |company: &str, branch: &str, assignment: &str| {
        let mut headers = vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("cookie".to_owned(), "session=keep".to_owned()),
            ("X-ERPX-Context-Company".to_owned(), company.to_owned()),
            ("x-erpx-workspace-branch".to_owned(), branch.to_owned()),
            ("x-erpx-context-assignment".to_owned(), assignment.to_owned()),
        ];
        for name in stale {
            if !headers.iter().any(|(key, _)| key.eq_ignore_ascii_case(name)) {
                headers.push((name.to_owned(), "stale".to_owned()));
            }
        }
        headers
    };
    let rec = Rec::new(200, SCOPE_BODY);
    let authorized = HttpPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        window_headers("co1", "bkk", "asg1"),
        rec.clone(),
    );
    let scope = run(authorized.get_record_scope("binding-1"))
        .expect("scope")
        .expect("some scope");
    assert_eq!(scope.company_id, "co1");
    assert_eq!(scope.branch_id.as_deref(), Some("bkk"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/portals/acme/customer-access/binding/binding-1"
    );
    for name in stale {
        assert_eq!(header(&calls[0].2, name), None, "{name}");
    }
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=keep"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));

    let post_rec = Rec::posting(
        200,
        r#"{"data":{"id":"customer-portal-action-1","bindingId":"binding-1","orderId":"order-1","action":"acknowledge_delivery","status":"recorded","createdAt":42}}"#,
    );
    let posting = HttpPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        window_headers("co1", "bkk", "asg1"),
        post_rec.clone(),
    );
    run(posting.submit_record_action("binding-1", 3, "acknowledge_delivery", "", &[], "portal-key-0001"))
        .expect("receipt");
    let post_calls = post_rec.calls();
    assert_eq!(post_calls.len(), 1);
    for name in stale {
        assert_eq!(header(&post_calls[0].2, name), None, "{name}");
    }
    assert_eq!(header(&post_calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&post_calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&post_calls[0].2, "idempotency-key"), Some("portal-key-0001"));

    let denied_rec = Rec::new(
        403,
        r#"{"error":{"code":"CUSTOMER_PORTAL_BINDING_UNAVAILABLE","message":"denied"}}"#,
    );
    let denied = HttpPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        window_headers("co2", "hkt", "asg2"),
        denied_rec.clone(),
    );
    assert_eq!(
        run(denied.get_record_scope("binding-1")).expect_err("cross-window authority"),
        PortalError::Unauthorized
    );
    let denied_calls = denied_rec.calls();
    assert_eq!(denied_calls.len(), 1);
    for name in stale {
        assert_eq!(header(&denied_calls[0].2, name), None, "{name}");
    }

    let invalid_rec = Rec::new(200, SCOPE_BODY);
    let invalid = HttpPortalPort::new(
        "http://127.0.0.1:4100",
        "",
        window_headers("co1", "bkk", "asg1"),
        invalid_rec.clone(),
    );
    assert_eq!(
        run(invalid.get_record_scope("binding-1")).expect_err("invalid window"),
        PortalError::Invalid("holding slug is required".to_owned())
    );
    assert!(invalid_rec.calls().is_empty());
}

#[test]
fn evidence_scope_tag_rejects_stale_binding_and_version() {
    let sets = vec![sample_set(
        "draft",
        Some("request_support"),
        1,
        vec![sample_link("l1", Some("available"), "draft")],
    )];
    let current = evidence_tag("binding-1", Some(3));
    let tagged = Some((current.clone(), sets.clone()));
    assert_eq!(fresh(Some(current.as_str()), &tagged), Some(&sets));
    let stale_version = evidence_tag("binding-1", Some(4));
    assert_ne!(stale_version, current);
    assert_eq!(fresh(Some(stale_version.as_str()), &tagged), None);
    let stale_binding = evidence_tag("binding-2", Some(3));
    assert_ne!(stale_binding, current);
    assert_eq!(fresh(Some(stale_binding.as_str()), &tagged), None);
    let unversioned = evidence_tag("binding-1", None);
    assert_ne!(unversioned, current);
    assert_eq!(fresh(Some(unversioned.as_str()), &tagged), None);
    assert_eq!(fresh(None, &tagged), None);
    assert_eq!(fresh::<Vec<EvidenceSet>>(Some(current.as_str()), &None), None);
    let mut refreshed = sets.clone();
    refreshed[0].id = "set-fresh".to_owned();
    let retagged = Some((current.clone(), refreshed.clone()));
    assert_eq!(fresh(Some(current.as_str()), &retagged), Some(&refreshed));
    assert_eq!(
        fresh(Some(current.as_str()), &retagged)
            .map(|live| live.iter().map(|set| set.id.as_str()).collect::<Vec<_>>()),
        Some(vec!["set-fresh"])
    );
}

#[test]
fn stale_selection_and_scopes_resolve_only_current_ids() {
    let page = sample_page();
    assert_eq!(
        selected_record(&page, Some("binding-1")).map(|record| record.number.as_str()),
        Some("SO-1")
    );
    assert_eq!(selected_record(&page, Some("binding-unknown")), None);
    assert_eq!(selected_record(&page, None), None);
    let mut other = page.items[0].clone();
    other.binding_id = "binding-2".to_owned();
    let refreshed = PortalPage {
        items: vec![other],
    };
    assert_eq!(selected_record(&refreshed, Some("binding-1")), None);
    assert_eq!(
        selected_record(&refreshed, Some("binding-2")).map(|record| record.binding_id.as_str()),
        Some("binding-2")
    );
    assert_eq!(
        selected_record(&PortalPage { items: Vec::new() }, Some("binding-1")),
        None
    );
    let record = &page.items[0];
    let scope = BindingScope {
        id: "binding-1".to_owned(),
        company_id: "co1".to_owned(),
        branch_id: Some("bkk".to_owned()),
        department_id: None,
        version: 3,
    };
    assert!(record_scope_matches(record, &scope));
    let foreign = BindingScope {
        id: "binding-2".to_owned(),
        ..scope.clone()
    };
    assert!(!record_scope_matches(record, &foreign));
    let item = TicketItem {
        id: "tb1".to_owned(),
        ticket_id: "t1".to_owned(),
        subject: "Help".to_owned(),
        summary: "Need help".to_owned(),
        customer_name: "Ann".to_owned(),
        version: 2,
        expires_at: 999,
        response: None,
        acknowledged_at: None,
        shared_files: Vec::new(),
    };
    let projection = TicketProjection {
        schema_available: true,
        context_key: "ctx1".to_owned(),
        items: vec![item.clone()],
    };
    assert!(ticket_scope_matches(&projection, "tb1", &item));
    assert!(!ticket_scope_matches(&projection, "tb2", &item));
    let mut foreign_item = item.clone();
    foreign_item.id = "tb2".to_owned();
    assert!(!ticket_scope_matches(&projection, "tb1", &foreign_item));
    let empty = TicketProjection {
        schema_available: true,
        context_key: "ctx1".to_owned(),
        items: Vec::new(),
    };
    assert!(!ticket_scope_matches(&empty, "tb1", &item));
}

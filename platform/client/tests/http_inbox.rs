use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::net::{SocketAddr, TcpListener, TcpStream};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{mpsc, Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

use erpx_client::{
    ClientProbe, Context, Counts, HttpError, HttpInbox, InboxPort, Preference, Section,
    Transport, TransportResponse, WorkContext,
};

struct Call {
    method: &'static str,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
}

struct Mock {
    get: RefCell<Vec<Result<TransportResponse, String>>>,
    post: RefCell<Vec<Result<TransportResponse, String>>>,
    patch: RefCell<Vec<Result<TransportResponse, String>>>,
    calls: RefCell<Vec<Call>>,
    health: RefCell<Vec<Result<TransportResponse, String>>>,
    probes: RefCell<Vec<Call>>,
}

impl Mock {
    fn new(
        get: Vec<Result<TransportResponse, String>>,
        post: Vec<Result<TransportResponse, String>>,
    ) -> Self {
        Self {
            get: RefCell::new(get),
            post: RefCell::new(post),
            patch: RefCell::new(Vec::new()),
            calls: RefCell::new(Vec::new()),
            health: RefCell::new(Vec::new()),
            probes: RefCell::new(Vec::new()),
        }
    }

    fn with_health(self, health: Vec<Result<TransportResponse, String>>) -> Self {
        *self.health.borrow_mut() = health;
        self
    }

    fn with_patch(self, patch: Vec<Result<TransportResponse, String>>) -> Self {
        *self.patch.borrow_mut() = patch;
        self
    }
}

impl Transport for Mock {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        if url.ends_with("/api/health") {
            self.probes.borrow_mut().push(Call {
                method: "GET",
                url: url.to_owned(),
                headers: headers.to_vec(),
                body: String::new(),
            });
            let mut queue = self.health.borrow_mut();
            if queue.is_empty() {
                return ok(HEALTH_OK);
            }
            return queue.remove(0);
        }
        self.calls.borrow_mut().push(Call {
            method: "GET",
            url: url.to_owned(),
            headers: headers.to_vec(),
            body: String::new(),
        });
        let mut queue = self.get.borrow_mut();
        if queue.is_empty() {
            return Err("no canned GET response".into());
        }
        queue.remove(0)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.calls.borrow_mut().push(Call {
            method: "POST",
            url: url.to_owned(),
            headers: headers.to_vec(),
            body: body.to_owned(),
        });
        let mut queue = self.post.borrow_mut();
        if queue.is_empty() {
            return Err("no canned POST response".into());
        }
        queue.remove(0)
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.calls.borrow_mut().push(Call {
            method: "PATCH",
            url: url.to_owned(),
            headers: headers.to_vec(),
            body: body.to_owned(),
        });
        let mut queue = self.patch.borrow_mut();
        if queue.is_empty() {
            return Err("no canned PATCH response".into());
        }
        queue.remove(0)
    }
}

fn ok(body: &str) -> Result<TransportResponse, String> {
    Ok(TransportResponse {
        status: 200,
        body: body.to_owned(),
    })
}

fn status(status: u16, code: &str, message: &str) -> Result<TransportResponse, String> {
    Ok(TransportResponse {
        status,
        body: format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#),
    })
}

fn receipt(wire_id: &str) -> Result<TransportResponse, String> {
    ok(&format!(
        r#"{{"data":{{"id":"{wire_id}","readAt":1710000200,"archivedAt":null}}}}"#
    ))
}

fn key_of(call: &Call) -> String {
    call.headers
        .iter()
        .find(|(name, _)| name == "idempotency-key")
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

const OPEN_PAGE: &str = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;

const READ_PAGE: &str = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":1710000200,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":1710000201,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;

const PAGE: &str = r#"{"data":{"items":[{"id":"n-1","eventId":"e-1","category":"work","message":"Approve the March payroll run","href":null,"createdAt":1710000000,"readAt":null,"archivedAt":null,"sourceType":"payroll_run","sourceId":"pr-9","source":null},{"id":"n-2","eventId":"e-2","category":"finance","message":"Issue invoice INV-1","href":"/x","createdAt":1710000001,"readAt":1710000100,"archivedAt":null,"sourceType":"invoice","sourceId":"inv-1","source":null}],"nextCursor":"cur-2","hasMore":true}}"#;

const HEALTH_OK: &str = r#"{"status":"ok","client":{"apiMin":1,"apiMax":1,"schemaVersion":1,"schemaMin":1,"schemaMax":1,"writesAllowed":true},"attachments":{}}"#;

fn health_client(
    api_min: i64,
    api_max: i64,
    schema_version: i64,
    schema_min: i64,
    schema_max: i64,
    writes_allowed: bool,
) -> Result<TransportResponse, String> {
    ok(&format!(
        r#"{{"status":"ok","client":{{"apiMin":{api_min},"apiMax":{api_max},"schemaVersion":{schema_version},"schemaMin":{schema_min},"schemaMax":{schema_max},"writesAllowed":{writes_allowed}}},"attachments":{{}}}}"#
    ))
}

fn health_status(
    status: u16,
    api_min: i64,
    api_max: i64,
    schema_version: i64,
    schema_min: i64,
    schema_max: i64,
    writes_allowed: bool,
) -> Result<TransportResponse, String> {
    let mut response = health_client(
        api_min,
        api_max,
        schema_version,
        schema_min,
        schema_max,
        writes_allowed,
    )?;
    response.status = status;
    Ok(response)
}

fn posts(mock: &Mock) -> usize {
    mock.calls
        .borrow()
        .iter()
        .filter(|call| call.method == "POST")
        .count()
}

fn inbox(mock: Mock) -> HttpInbox<Mock> {
    HttpInbox::new(
        "https://acme.example.test/",
        "acme",
        vec![("cookie".into(), "session=test".into())],
        mock,
    )
}

fn context() -> Context {
    Context::new(
        "co-acme",
        "as-7",
        42,
        3,
        Some("bangkok".to_owned()),
        Some("payroll".to_owned()),
    )
    .unwrap()
}

fn inbox_with_context(mock: Mock) -> HttpInbox<Mock> {
    inbox(mock).with_context(context())
}

fn stamped() -> Vec<(String, String)> {
    vec![
        ("x-erpx-context-company".to_owned(), "co-acme".to_owned()),
        ("x-erpx-context-assignment".to_owned(), "as-7".to_owned()),
        ("x-erpx-context-revision".to_owned(), "42".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "3".to_owned(),
        ),
        (
            "x-erpx-workspace-branch".to_owned(),
            "bangkok".to_owned(),
        ),
        (
            "x-erpx-workspace-department".to_owned(),
            "payroll".to_owned(),
        ),
    ]
}

fn context_headers(call: &Call) -> Vec<(String, String)> {
    call.headers
        .iter()
        .filter(|(name, _)| name.starts_with("x-erpx-"))
        .cloned()
        .collect()
}

#[test]
fn refresh_maps_wire_items_and_derives_counts() {
    let mut inbox = inbox(Mock::new(vec![ok(PAGE)], vec![]));

    inbox.refresh().unwrap();

    let items = inbox.items();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, 1);
    assert_eq!(items[0].title, "Approve the March payroll run");
    assert_eq!(items[0].context, "work · payroll_run");
    assert!(!items[0].done);
    assert_eq!(items[0].href, None);
    assert_eq!(items[0].source_id.as_deref(), Some("pr-9"));
    assert_eq!(items[0].created_at, Some(1710000000));
    assert_eq!(items[1].title, "Issue invoice INV-1");
    assert_eq!(items[1].context, "finance · invoice");
    assert!(items[1].done);
    assert_eq!(items[1].href.as_deref(), Some("/x"));
    assert_eq!(items[1].source_id.as_deref(), Some("inv-1"));
    assert_eq!(items[1].created_at, Some(1710000001));
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 1,
            done: 1,
            total_known: None,
        }
    );
    assert!(!inbox.counts().complete());
    assert_eq!(inbox.wire_id(1), Some("n-1"));
    assert_eq!(inbox.wire_id(2), Some("n-2"));
    assert_eq!(inbox.next_cursor(), Some("cur-2"));
    assert!(inbox.has_more());

    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(
        calls[0].url,
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100&view=all"
    );
    assert_eq!(
        calls[0].headers,
        vec![("cookie".to_owned(), "session=test".to_owned())]
    );
}

#[test]
fn refresh_missing_optional_wire_fields_stay_none() {
    let page = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"Approve the March payroll run","readAt":null,"archivedAt":null,"sourceType":"payroll_run"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox(Mock::new(vec![ok(page)], vec![]));

    inbox.refresh().unwrap();

    assert_eq!(inbox.items()[0].href, None);
    assert_eq!(inbox.items()[0].source_id, None);
    assert_eq!(inbox.items()[0].created_at, None);
    assert!(!inbox.items()[0].done);
}

#[test]
fn refresh_retains_a_present_href_without_completing_the_item() {
    let page = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"Approve the March payroll run","href":"https://example.test/tasks/1","createdAt":1710000000,"readAt":null,"archivedAt":null,"sourceType":"payroll_run","sourceId":"pr-9"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox(Mock::new(vec![ok(page)], vec![]));

    inbox.refresh().unwrap();

    assert_eq!(
        inbox.items()[0].href.as_deref(),
        Some("https://example.test/tasks/1")
    );
    assert!(!inbox.items()[0].done);
}

#[test]
fn refresh_status_error_surfaces_code_and_message() {
    let mut inbox = inbox(Mock::new(
        vec![Ok(TransportResponse {
            status: 500,
            body: r#"{"error":{"code":"INTERNAL","message":"boom"}}"#.to_owned(),
        })],
        vec![],
    ));

    assert_eq!(
        inbox.refresh(),
        Err(HttpError::Status {
            status: 500,
            code: "INTERNAL".into(),
            message: "boom".into(),
        })
    );
    assert!(inbox.items().is_empty());
}

#[test]
fn refresh_malformed_json_is_a_typed_error() {
    let mut inbox = inbox(Mock::new(vec![ok("not json")], vec![]));

    let error = inbox.refresh().unwrap_err();
    assert!(matches!(error, HttpError::Malformed(_)), "{error:?}");
    assert!(inbox.items().is_empty());
}

#[test]
fn refresh_missing_envelope_is_malformed() {
    let mut inbox = inbox(Mock::new(vec![ok(r#"{"items":[]}"#)], vec![]));

    let error = inbox.refresh().unwrap_err();
    assert_eq!(error, HttpError::Malformed("missing data envelope".into()));
    assert!(inbox.items().is_empty());
}

#[test]
fn refresh_transport_failure_propagates_without_sample_fallback() {
    let mut inbox = inbox(Mock::new(
        vec![ok(PAGE), Err("connection refused".into())],
        vec![],
    ));
    inbox.refresh().unwrap();
    assert_eq!(inbox.items().len(), 2);

    assert_eq!(
        inbox.refresh(),
        Err(HttpError::Transport("connection refused".into()))
    );
    assert_eq!(inbox.items().len(), 2);
    assert_eq!(inbox.items()[0].title, "Approve the March payroll run");
}

#[test]
fn complete_posts_read_state_with_idempotency_key_then_marks_done() {
    let receipt = r#"{"data":{"id":"n-1","readAt":1710000200,"archivedAt":null}}"#;
    let mut inbox = inbox_with_context(Mock::new(vec![ok(PAGE)], vec![ok(receipt)]));
    inbox.refresh().unwrap();

    assert_eq!(inbox.complete(1), Ok(()));

    assert!(inbox.items()[0].done);
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 0,
            done: 2,
            total_known: None,
        }
    );
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].method, "POST");
    assert_eq!(
        calls[1].url,
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications/n-1/state"
    );
    assert_eq!(calls[1].body, "{\"read\":true}");
    assert!(
        calls[1]
            .headers
            .iter()
            .any(|(name, value)| name == "idempotency-key" && !value.is_empty())
    );
    assert!(
        calls[1]
            .headers
            .iter()
            .any(|(name, value)| name == "cookie" && value == "session=test")
    );
}

#[test]
fn complete_failure_leaves_item_open() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(PAGE)],
        vec![Err("connection refused".into())],
    ));
    inbox.refresh().unwrap();

    assert_eq!(
        inbox.complete(1),
        Err("transport: connection refused".to_string())
    );
    assert!(!inbox.items()[0].done);
}

#[test]
fn complete_status_error_leaves_item_open() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(PAGE)],
        vec![Ok(TransportResponse {
            status: 403,
            body:
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
                    .to_owned(),
        })],
    ));
    inbox.refresh().unwrap();

    assert_eq!(
        inbox.complete(1),
        Err("http 403 ORIGIN_FORBIDDEN: Use the application origin.".to_string())
    );
    assert!(!inbox.items()[0].done);
}

#[test]
fn owner_rejected_completion_after_load_never_appears_accepted() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE)],
        vec![
            status(404, "NOT_FOUND", "notification not found"),
            receipt("n-1"),
        ],
    ));
    inbox.refresh().unwrap();
    assert_eq!(inbox.items().len(), 2);
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 2,
            done: 0,
            total_known: Some(2),
        }
    );

    assert_eq!(
        inbox.complete(1),
        Err("http 404 NOT_FOUND: notification not found".to_string())
    );

    assert!(!inbox.items()[0].done);
    assert!(!inbox.items()[1].done);
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 2,
            done: 0,
            total_known: Some(2),
        }
    );
    assert_eq!(inbox.pending_completions(), vec![1]);
    assert!(inbox.is_pending(1));
    assert!(!inbox.is_pending(2));

    assert_eq!(inbox.retry_pending(1), Ok(()));

    assert!(inbox.items()[0].done);
    assert!(!inbox.items()[1].done);
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 1,
            done: 1,
            total_known: Some(2),
        }
    );
    assert!(inbox.pending_completions().is_empty());
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 3);
    assert_eq!(key_of(&calls[1]), "erpx-client-n-1");
    assert_eq!(key_of(&calls[2]), "erpx-client-n-1");
}

#[test]
fn mismatched_completion_receipt_after_load_never_appears_accepted() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE)],
        vec![receipt("n-2"), receipt("n-1")],
    ));
    inbox.refresh().unwrap();
    assert_eq!(inbox.items().len(), 2);

    assert_eq!(
        inbox.complete(1),
        Err("malformed response: state receipt id n-2 does not match n-1".to_string())
    );

    assert!(!inbox.items()[0].done);
    assert!(!inbox.items()[1].done);
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 2,
            done: 0,
            total_known: Some(2),
        }
    );
    assert_eq!(inbox.pending_completions(), vec![1]);
    assert!(inbox.is_pending(1));
    assert!(!inbox.is_pending(2));

    assert_eq!(inbox.retry_pending(1), Ok(()));

    assert!(inbox.items()[0].done);
    assert!(!inbox.items()[1].done);
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 1,
            done: 1,
            total_known: Some(2),
        }
    );
    assert!(inbox.pending_completions().is_empty());
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 3);
    assert_eq!(key_of(&calls[1]), "erpx-client-n-1");
    assert_eq!(key_of(&calls[2]), "erpx-client-n-1");
}

#[cfg(target_arch = "wasm32")]
#[test]
fn browser_is_a_transport() {
    fn check<T: Transport>(_: &T) {}

    check(&erpx_client::Browser);
}

#[test]
fn complete_unknown_or_done_id_errors_without_transport_call() {
    let mut inbox = inbox_with_context(Mock::new(vec![ok(PAGE)], vec![]));
    inbox.refresh().unwrap();

    assert_eq!(
        inbox.complete(99),
        Err("inbox item 99 was not found".to_string())
    );
    assert_eq!(
        inbox.complete(2),
        Err("inbox item 2 is already completed".to_string())
    );
    assert_eq!(inbox.transport().calls.borrow().len(), 1);
}

#[test]
fn unstamped_inbox_rejects_completion_but_allows_personal_preferences() {
    let mut inbox = inbox(Mock::new(
        vec![ok(OPEN_PAGE)],
        vec![ok(r#"{"data":{"sectionId":"finance","revision":1}}"#)],
    ));
    inbox.refresh().unwrap();

    assert_eq!(
        inbox.complete(1),
        Err("writes blocked: work context stamp is missing: reload before writing".to_string())
    );
    assert!(!inbox.items()[0].done);
    assert!(inbox.pending_completions().is_empty());
    assert_eq!(posts(inbox.transport()), 0);
    let saved = inbox.save_preference(Some("finance"), 0).unwrap();
    assert_eq!(saved, Preference::new(Some("finance".to_owned()), 1));
    assert_eq!(posts(inbox.transport()), 1);
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].url, PREF_URL);
    assert!(context_headers(&calls[1]).is_empty());
    assert_eq!(calls[1].body, r#"{"sectionId":"finance","expectedRevision":0}"#);
}

#[test]
fn load_more_appends_pages_with_stable_ids_and_escaped_cursor() {
    let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":1710000100,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur 2&x","hasMore":true}}"#;
    let second = r#"{"data":{"items":[{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-3","hasMore":true}}"#;
    let third = r#"{"data":{"items":[{"id":"n-4","category":"work","message":"Four","readAt":1710000100,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox(Mock::new(vec![ok(first), ok(second), ok(third)], vec![]));
    inbox.refresh().unwrap();

    assert_eq!(inbox.load_more(), Ok(1));

    assert_eq!(
        inbox.items().iter().map(|item| item.id).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(inbox.wire_id(3), Some("n-3"));
    assert_eq!(inbox.items()[2].title, "Three");
    assert!(inbox.has_more());
    assert_eq!(inbox.next_cursor(), Some("cur-3"));
    assert_eq!(inbox.counts().loaded, 3);
    assert_eq!(inbox.counts().total_known, None);
    assert_eq!(
        inbox.transport().calls.borrow()[1].url,
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100&view=all&cursor=cur%202%26x"
    );

    assert_eq!(inbox.load_more(), Ok(1));

    assert_eq!(
        inbox.items().iter().map(|item| item.id).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
    assert_eq!(inbox.wire_id(4), Some("n-4"));
    assert!(!inbox.has_more());
    assert_eq!(inbox.next_cursor(), None);
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 4,
            open: 2,
            done: 2,
            total_known: Some(4),
        }
    );
    assert!(inbox.counts().complete());
    assert_eq!(
        inbox.transport().calls.borrow()[2].url,
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100&view=all&cursor=cur-3"
    );
}

#[test]
fn load_more_dedupes_seen_and_repeated_wire_ids() {
    let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
    let second = r#"{"data":{"items":[{"id":"n-2","category":"work","message":"Two","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-4","category":"work","message":"Four","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox(Mock::new(vec![ok(first), ok(second)], vec![]));
    inbox.refresh().unwrap();

    assert_eq!(inbox.load_more(), Ok(2));

    assert_eq!(
        inbox.items().iter().map(|item| item.id).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
    assert_eq!(inbox.items()[1].title, "Two");
    assert_eq!(inbox.wire_id(2), Some("n-2"));
    assert_eq!(inbox.wire_id(3), Some("n-3"));
    assert_eq!(inbox.wire_id(4), Some("n-4"));
    assert_eq!(inbox.counts().total_known, Some(4));
}

#[test]
fn refresh_keeps_single_copy_of_identical_duplicate_in_page() {
    let page = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":1710000100,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox(Mock::new(vec![ok(page)], vec![]));

    inbox.refresh().unwrap();

    assert_eq!(
        inbox.items().iter().map(|item| item.id).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(inbox.items()[0].title, "One");
    assert_eq!(inbox.wire_id(1), Some("n-1"));
    assert_eq!(inbox.wire_id(2), Some("n-2"));
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 1,
            done: 1,
            total_known: Some(2),
        }
    );
}

#[test]
fn refresh_rejects_contradictory_duplicate_in_page_and_keeps_loaded_items() {
    let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
    let conflicting = r#"{"data":{"items":[{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-3","category":"work","message":"Three copy","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-3","hasMore":true}}"#;
    let mut inbox = inbox(Mock::new(vec![ok(first), ok(conflicting)], vec![]));
    inbox.refresh().unwrap();

    let error = inbox.refresh().unwrap_err();

    assert!(matches!(error, HttpError::Malformed(_)), "{error:?}");
    assert_eq!(
        inbox.items().iter().map(|item| item.id).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(inbox.items()[0].title, "One");
    assert_eq!(inbox.items()[1].title, "Two");
    assert_eq!(inbox.wire_id(1), Some("n-1"));
    assert_eq!(inbox.wire_id(2), Some("n-2"));
    assert_eq!(inbox.wire_id(3), None);
    assert_eq!(inbox.next_cursor(), Some("cur-2"));
    assert!(inbox.has_more());
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 2,
            done: 0,
            total_known: None,
        }
    );
}

#[test]
fn load_more_rejects_contradictory_duplicate_in_page_without_mutating_loaded_items() {
    let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
    let conflicting = r#"{"data":{"items":[{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-3","category":"work","message":"Three","readAt":1710000100,"archivedAt":null,"sourceType":"work"},{"id":"n-4","category":"work","message":"Four","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox(Mock::new(vec![ok(first), ok(conflicting)], vec![]));
    inbox.refresh().unwrap();

    let error = inbox.load_more().unwrap_err();

    assert!(matches!(error, HttpError::Malformed(_)), "{error:?}");
    assert_eq!(
        inbox.items().iter().map(|item| item.id).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(inbox.items()[0].title, "One");
    assert_eq!(inbox.items()[1].title, "Two");
    assert!(!inbox.items()[1].done);
    assert_eq!(inbox.wire_id(3), None);
    assert_eq!(inbox.wire_id(4), None);
    assert_eq!(inbox.next_cursor(), Some("cur-2"));
    assert!(inbox.has_more());
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 2,
            done: 0,
            total_known: None,
        }
    );
}

#[test]
fn load_more_rejects_contradictory_duplicate_across_pages_without_mutating_loaded_items() {
    let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
    let conflicting = r#"{"data":{"items":[{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two changed","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-4","category":"work","message":"Four","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox(Mock::new(vec![ok(first), ok(conflicting)], vec![]));
    inbox.refresh().unwrap();

    let error = inbox.load_more().unwrap_err();

    assert!(matches!(error, HttpError::Malformed(_)), "{error:?}");
    assert_eq!(
        inbox.items().iter().map(|item| item.id).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(inbox.items()[0].title, "One");
    assert_eq!(inbox.items()[1].title, "Two");
    assert_eq!(inbox.wire_id(2), Some("n-2"));
    assert_eq!(inbox.wire_id(3), None);
    assert_eq!(inbox.wire_id(4), None);
    assert_eq!(inbox.next_cursor(), Some("cur-2"));
    assert!(inbox.has_more());
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 2,
            open: 2,
            done: 0,
            total_known: None,
        }
    );
}

#[test]
fn load_more_before_refresh_and_at_end_never_calls_transport() {
    let only = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox(Mock::new(vec![ok(only)], vec![]));

    assert_eq!(inbox.load_more(), Ok(0));
    assert_eq!(inbox.transport().calls.borrow().len(), 0);
    assert_eq!(inbox.counts().total_known, None);

    inbox.refresh().unwrap();

    assert_eq!(inbox.load_more(), Ok(0));
    assert_eq!(inbox.transport().calls.borrow().len(), 1);
    assert_eq!(inbox.counts().total_known, Some(1));
}

#[test]
fn load_more_error_keeps_loaded_items_and_cursor() {
    let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
    let mut inbox = inbox(Mock::new(
        vec![ok(first), Err("connection refused".into()), ok("not json")],
        vec![],
    ));
    inbox.refresh().unwrap();

    assert_eq!(
        inbox.load_more(),
        Err(HttpError::Transport("connection refused".into()))
    );
    assert_eq!(inbox.items().len(), 1);
    assert_eq!(inbox.items()[0].title, "One");
    assert_eq!(inbox.next_cursor(), Some("cur-2"));
    assert!(inbox.has_more());

    let error = inbox.load_more().unwrap_err();
    assert!(matches!(error, HttpError::Malformed(_)), "{error:?}");
    assert_eq!(inbox.items().len(), 1);
    assert_eq!(inbox.next_cursor(), Some("cur-2"));
    assert!(inbox.has_more());
    assert_eq!(inbox.counts().total_known, None);
}

#[test]
fn refresh_after_load_more_replaces_loaded_pages_with_the_first_page() {
    let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
    let second = r#"{"data":{"items":[{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox(Mock::new(vec![ok(first), ok(second), ok(first)], vec![]));
    inbox.refresh().unwrap();
    assert_eq!(inbox.load_more(), Ok(1));
    assert_eq!(inbox.items().len(), 3);

    inbox.refresh().unwrap();

    assert_eq!(
        inbox.items().iter().map(|item| item.id).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(inbox.next_cursor(), Some("cur-2"));
    assert!(inbox.has_more());
    assert_eq!(inbox.counts().total_known, None);
    assert_eq!(
        inbox.transport().calls.borrow()[2].url,
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100&view=all"
    );
}

#[test]
fn failed_complete_stays_pending_open_until_a_receipt() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE)],
        vec![Err("connection refused".into()), receipt("n-1")],
    ));
    inbox.refresh().unwrap();

    assert_eq!(
        inbox.complete(1),
        Err("transport: connection refused".to_string())
    );

    assert!(!inbox.items()[0].done);
    assert_eq!(inbox.pending_completions(), vec![1]);
    assert!(inbox.is_pending(1));
    assert!(!inbox.is_pending(2));

    assert_eq!(inbox.retry_pending(1), Ok(()));

    assert!(inbox.items()[0].done);
    assert!(inbox.pending_completions().is_empty());
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 3);
    assert_eq!(key_of(&calls[1]), "erpx-client-n-1");
    assert_eq!(key_of(&calls[2]), "erpx-client-n-1");
}

#[test]
fn refresh_flushes_pending_in_order_with_the_same_keys() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE), ok(READ_PAGE)],
        vec![
            Err("connection refused".into()),
            status(503, "UNAVAILABLE", "try later"),
            receipt("n-1"),
            receipt("n-2"),
        ],
    ));
    inbox.refresh().unwrap();
    assert!(inbox.complete(1).is_err());
    assert!(inbox.complete(2).is_err());
    assert_eq!(inbox.pending_completions(), vec![1, 2]);

    inbox.refresh().unwrap();

    assert!(inbox.items().iter().all(|item| item.done));
    assert!(inbox.pending_completions().is_empty());
    assert!(inbox.last_checked().is_some());
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 6);
    assert_eq!(calls[3].method, "POST");
    assert!(calls[3].url.ends_with("/notifications/n-1/state"));
    assert_eq!(calls[4].method, "POST");
    assert!(calls[4].url.ends_with("/notifications/n-2/state"));
    assert_eq!(calls[5].method, "GET");
    assert_eq!(key_of(&calls[3]), key_of(&calls[1]));
    assert_eq!(key_of(&calls[4]), key_of(&calls[2]));
    assert_eq!(key_of(&calls[3]), "erpx-client-n-1");
    assert_eq!(key_of(&calls[4]), "erpx-client-n-2");
}

#[test]
fn repeated_complete_and_flush_dedupe_without_extra_posts() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE), ok(READ_PAGE)],
        vec![status(503, "UNAVAILABLE", "try later"), receipt("n-1")],
    ));
    inbox.refresh().unwrap();

    assert_eq!(
        inbox.complete(1),
        Err("http 503 UNAVAILABLE: try later".to_string())
    );
    assert_eq!(
        inbox.complete(1),
        Err("inbox item 1 completion is already pending".to_string())
    );
    assert_eq!(inbox.pending_completions(), vec![1]);
    assert_eq!(inbox.transport().calls.borrow().len(), 2);

    assert_eq!(inbox.flush_pending(), Ok(()));
    assert_eq!(inbox.flush_pending(), Ok(()));
    assert!(inbox.items()[0].done);
    assert!(inbox.pending_completions().is_empty());

    inbox.refresh().unwrap();

    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 4);
    assert_eq!(
        calls.iter().filter(|call| call.method == "POST").count(),
        2
    );
    assert_eq!(key_of(&calls[2]), key_of(&calls[1]));
}

#[test]
fn flush_failure_stops_at_the_head_and_keeps_the_queue() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE)],
        vec![
            Err("connection refused".into()),
            Err("connection refused".into()),
            Err("still down".into()),
            receipt("n-1"),
            receipt("n-2"),
        ],
    ));
    inbox.refresh().unwrap();
    assert!(inbox.complete(1).is_err());
    assert!(inbox.complete(2).is_err());

    assert_eq!(
        inbox.flush_pending(),
        Err(HttpError::Transport("still down".into()))
    );

    assert_eq!(inbox.pending_completions(), vec![1, 2]);
    assert!(inbox.items().iter().all(|item| !item.done));
    assert_eq!(inbox.transport().calls.borrow().len(), 4);

    assert_eq!(inbox.flush_pending(), Ok(()));

    assert_eq!(inbox.pending_completions(), Vec::<u64>::new());
    assert!(inbox.items().iter().all(|item| item.done));
    let calls = inbox.transport().calls.borrow();
    assert!(calls[4].url.ends_with("/notifications/n-1/state"));
    assert!(calls[5].url.ends_with("/notifications/n-2/state"));
}

#[test]
fn refresh_flush_failure_keeps_rows_last_checked_and_skips_fetch() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE), ok(READ_PAGE)],
        vec![Err("connection refused".into()), Err("still down".into())],
    ));
    inbox.refresh().unwrap();
    let checked = inbox.last_checked();
    assert!(checked.is_some());
    assert!(inbox.complete(1).is_err());

    assert_eq!(
        inbox.refresh(),
        Err(HttpError::Transport("still down".into()))
    );

    assert_eq!(inbox.last_checked(), checked);
    assert_eq!(inbox.pending_completions(), vec![1]);
    assert_eq!(inbox.items().len(), 2);
    assert_eq!(inbox.items()[0].title, "One");
    assert!(!inbox.items()[0].done);
    assert_eq!(inbox.transport().calls.borrow().len(), 3);
    assert_eq!(
        inbox.transport().calls.borrow()[2].method,
        "POST"
    );
}

#[test]
fn load_more_flushes_pending_before_fetching_the_next_page() {
    let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
    let second = r#"{"data":{"items":[{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(first), ok(second)],
        vec![Err("connection refused".into()), receipt("n-1")],
    ));
    inbox.refresh().unwrap();
    assert!(inbox.complete(1).is_err());

    assert_eq!(inbox.load_more(), Ok(1));

    assert!(inbox.items()[0].done);
    assert_eq!(inbox.items().len(), 2);
    assert_eq!(inbox.items()[1].title, "Three");
    assert!(inbox.pending_completions().is_empty());
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[2].method, "POST");
    assert_eq!(calls[3].method, "GET");
    assert!(calls[3].url.contains("cursor=cur-2"));
}

#[test]
fn load_more_at_end_still_flushes_pending_without_fetching() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE)],
        vec![Err("connection refused".into()), receipt("n-2")],
    ));
    inbox.refresh().unwrap();
    assert!(inbox.complete(2).is_err());

    assert_eq!(inbox.load_more(), Ok(0));

    assert!(inbox.items()[1].done);
    assert!(inbox.pending_completions().is_empty());
    assert_eq!(inbox.transport().calls.borrow().len(), 3);
}

#[test]
fn expired_refresh_is_typed_and_keeps_rows_and_last_checked() {
    let mut inbox = inbox(Mock::new(
        vec![
            ok(OPEN_PAGE),
            status(401, "SESSION_EXPIRED", "sign in again"),
            ok(&VALID_CONTEXT.replace("1893456000", "1893456000000")),
            ok(READ_PAGE),
        ],
        vec![],
    ));
    inbox.refresh().unwrap();
    let checked = inbox.last_checked();
    assert!(checked.is_some());

    assert_eq!(
        inbox.refresh(),
        Err(HttpError::SessionExpired {
            status: 401,
            code: "SESSION_EXPIRED".into(),
            message: "sign in again".into(),
        })
    );

    assert!(inbox.session_expired());
    assert_eq!(inbox.last_checked(), checked);
    assert_eq!(inbox.items().len(), 2);
    assert_eq!(inbox.items()[0].title, "One");

    assert!(matches!(inbox.refresh(), Err(HttpError::Blocked(_))));
    assert!(inbox.session_expired());
    assert_eq!(inbox.last_checked(), checked);
    assert!(inbox.fetch_work_context().unwrap().valid());
    inbox.refresh().unwrap();

    assert!(!inbox.session_expired());
    assert!(inbox.last_checked().is_some_and(|value| value >= checked.unwrap()));
}

#[test]
fn any_401_is_typed_as_session_expired() {
    let mut inbox = inbox(Mock::new(
        vec![status(401, "UNAUTHORIZED", "no session")],
        vec![],
    ));

    let error = inbox.refresh().unwrap_err();

    assert!(error.is_session_expired(), "{error:?}");
    assert_eq!(
        error,
        HttpError::SessionExpired {
            status: 401,
            code: "UNAUTHORIZED".into(),
            message: "no session".into(),
        }
    );
    assert!(inbox.session_expired());
}

#[test]
fn expired_complete_queues_and_a_successful_retry_clears_expiry() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(PAGE), ok(VALID_CONTEXT_REV43)],
        vec![
            status(401, "SESSION_EXPIRED", "sign in again"),
            receipt("n-1"),
        ],
    ));
    inbox.refresh().unwrap();

    assert_eq!(
        inbox.complete(1),
        Err("http 401 SESSION_EXPIRED: sign in again".to_string())
    );

    assert!(!inbox.items()[0].done);
    assert_eq!(inbox.pending_completions(), vec![1]);
    assert!(inbox.session_expired());

    let work = inbox.fetch_work_context().unwrap();

    assert!(work.valid());
    assert!(!inbox.session_expired());
    assert_eq!(inbox.retry_pending(1), Ok(()));

    assert!(inbox.items()[0].done);
    assert!(inbox.pending_completions().is_empty());
    assert!(!inbox.session_expired());
}

#[test]
fn last_checked_updates_only_on_successful_refresh() {
    let second_page = r#"{"data":{"items":[{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox(Mock::new(
        vec![
            Err("connection refused".into()),
            ok(PAGE),
            Err("connection refused".into()),
            ok(second_page),
            ok(PAGE),
        ],
        vec![],
    ));

    assert_eq!(inbox.last_checked(), None);
    assert!(inbox.refresh().is_err());
    assert_eq!(inbox.last_checked(), None);

    inbox.refresh().unwrap();
    let first = inbox.last_checked();
    assert!(first.is_some());

    assert!(inbox.refresh().is_err());
    assert_eq!(inbox.last_checked(), first);

    assert_eq!(inbox.load_more(), Ok(1));
    assert_eq!(inbox.last_checked(), first);

    inbox.refresh().unwrap();
    assert!(inbox.last_checked().is_some_and(|value| value >= first.unwrap()));
}

#[test]
fn refresh_read_retries_under_changed_permission_and_never_returns_previous_window() {
    let changed_page = r#"{"data":{"items":[{"id":"n-9","category":"work","message":"Records only row","readAt":null,"archivedAt":null,"sourceType":"records"}],"nextCursor":null,"hasMore":false}}"#;
    let mut inbox = inbox_with_context(Mock::new(
        vec![
            ok(PAGE),
            status(409, "WORK_CONTEXT_CHANGED", "work context changed"),
            ok(CHANGED_PERMISSION_CONTEXT),
            ok(changed_page),
        ],
        vec![],
    ));
    inbox.refresh().unwrap();
    assert_eq!(inbox.items().len(), 2);
    assert_eq!(inbox.wire_id(1), Some("n-1"));
    assert_eq!(inbox.wire_id(2), Some("n-2"));
    assert!(inbox.has_more());

    inbox.refresh().unwrap();

    assert!(!inbox.context_conflict());
    assert_eq!(
        inbox.work_context().map(|work| work.permissions()),
        Some(["records.read".to_owned()].as_slice())
    );
    assert_eq!(inbox.items().len(), 1);
    assert_eq!(inbox.items()[0].title, "Records only row");
    assert_eq!(inbox.wire_id(1), Some("n-9"));
    assert_eq!(inbox.wire_id(2), None);
    assert!(!inbox.has_more());
    assert_eq!(inbox.counts().loaded, 1);
    assert_eq!(posts(inbox.transport()), 0);
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 4);
    assert!(calls.iter().all(|call| call.method == "GET"));
    assert_eq!(
        context_headers(&calls[1])
            .iter()
            .find(|(name, _)| name == "x-erpx-context-revision")
            .map(|(_, value)| value.as_str()),
        Some("42")
    );
    assert_eq!(
        calls[3].url,
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100&view=all"
    );
    assert_eq!(
        context_headers(&calls[3])
            .iter()
            .find(|(name, _)| name == "x-erpx-context-revision")
            .map(|(_, value)| value.as_str()),
        Some("43")
    );
}

#[test]
fn held_context_stamps_the_complete_set_on_refresh() {
    let mut inbox = inbox_with_context(Mock::new(vec![ok(PAGE)], vec![]));

    inbox.refresh().unwrap();

    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 1);
    let mut expected = vec![("cookie".to_owned(), "session=test".to_owned())];
    expected.extend(stamped());
    assert_eq!(calls[0].headers, expected);
}

#[test]
fn held_context_without_slugs_stamps_no_workspace_headers() {
    let mut inbox = inbox(Mock::new(vec![ok(PAGE)], vec![])).with_context(
        Context::new("co-acme", "as-7", 42, 3, None, None).unwrap(),
    );

    inbox.refresh().unwrap();

    let calls = inbox.transport().calls.borrow();
    assert_eq!(context_headers(&calls[0]), stamped()[..4].to_vec());
}

#[test]
fn held_context_replaces_stale_context_headers_from_the_base_list() {
    let mut inbox = HttpInbox::new(
        "https://acme.example.test/",
        "acme",
        vec![
            ("cookie".to_owned(), "session=test".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("X-Erpx-Context-Revision".to_owned(), "9".to_owned()),
        ],
        Mock::new(vec![ok(PAGE)], vec![]),
    )
    .with_context(context());

    inbox.refresh().unwrap();

    let calls = inbox.transport().calls.borrow();
    assert_eq!(context_headers(&calls[0]), stamped());
}

#[test]
fn completion_post_inherits_the_held_context_headers() {
    let mut inbox = inbox_with_context(Mock::new(vec![ok(PAGE)], vec![receipt("n-1")]));
    inbox.refresh().unwrap();

    assert_eq!(inbox.complete(1), Ok(()));

    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].method, "POST");
    assert_eq!(context_headers(&calls[1]), stamped());
    assert_eq!(context_headers(&calls[0]), stamped());
}

#[test]
fn work_context_changed_on_completion_is_typed_and_never_retried_headerless() {
    let changed = || status(409, "WORK_CONTEXT_CHANGED", "work context changed");
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE)],
        vec![changed(), changed()],
    ));
    inbox.refresh().unwrap();

    assert_eq!(
        inbox.complete(1),
        Err("http 409 WORK_CONTEXT_CHANGED: work context changed".to_string())
    );

    assert_eq!(inbox.transport().calls.borrow().len(), 2);
    assert!(inbox.context_conflict());
    assert_eq!(inbox.context(), None);
    assert!(inbox.items().is_empty());
    assert_eq!(inbox.wire_id(1), None);
    assert_eq!(inbox.pending_wire_ids(), vec!["n-1".to_owned()]);

    assert_eq!(
        inbox.retry_pending(1),
        Err(HttpError::Invalid("inbox item 1 was not found".into()))
    );
    assert_eq!(
        inbox.flush_pending(),
        Err(HttpError::Blocked(
            "pending write belongs to a changed work context".into()
        ))
    );

    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 2);
    assert_eq!(key_of(&calls[1]), "erpx-client-n-1");
    assert_eq!(inbox.pending_wire_ids(), vec!["n-1".to_owned()]);
}

#[test]
fn swapping_the_held_context_restamps_the_complete_set() {
    let mut inbox = inbox(Mock::new(
        vec![ok(OPEN_PAGE), ok(OPEN_PAGE), ok(OPEN_PAGE)],
        vec![],
    ));
    assert_eq!(inbox.context(), None);

    inbox.refresh().unwrap();
    assert!(context_headers(&inbox.transport().calls.borrow()[0]).is_empty());

    inbox.set_context(Some(context()));
    assert_eq!(inbox.context(), Some(&context()));
    inbox.refresh().unwrap();
    assert_eq!(
        context_headers(&inbox.transport().calls.borrow()[1]),
        stamped()
    );

    inbox.set_context(None);
    assert_eq!(inbox.context(), None);
    inbox.refresh().unwrap();
    assert!(context_headers(&inbox.transport().calls.borrow()[2]).is_empty());
}

#[test]
fn no_context_strips_context_headers_from_the_base_list() {
    let mut inbox = HttpInbox::new(
        "https://acme.example.test/",
        "acme",
        vec![
            ("cookie".to_owned(), "session=test".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "stale".to_owned()),
        ],
        Mock::new(vec![ok(PAGE)], vec![]),
    );

    inbox.refresh().unwrap();

    let calls = inbox.transport().calls.borrow();
    assert!(context_headers(&calls[0]).is_empty());
    assert_eq!(
        calls[0].headers,
        vec![("cookie".to_owned(), "session=test".to_owned())]
    );
}

#[test]
fn slugless_context_strips_stale_workspace_headers_from_the_base_list() {
    let mut inbox = HttpInbox::new(
        "https://acme.example.test/",
        "acme",
        vec![
            ("cookie".to_owned(), "session=test".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "stale".to_owned()),
            ("x-erpx-workspace-department".to_owned(), "stale".to_owned()),
        ],
        Mock::new(vec![ok(PAGE)], vec![]),
    )
    .with_context(Context::new("co-acme", "as-7", 42, 3, None, None).unwrap());

    inbox.refresh().unwrap();

    let calls = inbox.transport().calls.borrow();
    assert_eq!(context_headers(&calls[0]), stamped()[..4].to_vec());
}

const VALID_CONTEXT: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll","collaboration"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000,"branchSlug":"bangkok","departmentSlug":"payroll"}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["payroll.read","records.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[],"hrAppointmentVersion":null,"emergencyUntil":null,"freshUntil":null},"modules":["people_payroll","collaboration"],"beta":false,"expiresAt":1893456000,"sections":[{"id":"payroll","label":"Payroll","permission":"payroll.read"},{"id":"records","label":"Records"},{"id":"finance","label":"Finance","permission":"finance.read"},{"label":"No id"},"plain"]}}}"#;

const INVALID_CONTEXT: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":false,"branchSlug":"bangkok","departmentSlug":"payroll","expiresAt":1893456000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll","collaboration"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000,"branchSlug":"bangkok","departmentSlug":"payroll"}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000},"context":null}}"#;

const ABSENT_CONTEXT: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","valid":false,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000,"options":[],"selection":null}}"#;

const ZERO_PERMITTED_CONTEXT: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":[],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000,"branchSlug":"bangkok","departmentSlug":"payroll"}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":[],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[]},"modules":[],"beta":false,"expiresAt":1893456000}}}"#;

const CURRENT_CONTEXT: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000,"branchSlug":"bangkok","departmentSlug":"payroll"}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000},"context":null}}"#;

#[test]
fn fetch_valid_context_parses_presentation_and_stamps_following_reads() {
    let mut inbox = inbox(Mock::new(vec![ok(VALID_CONTEXT), ok(PAGE)], vec![]));

    let work = inbox.fetch_work_context().unwrap();

    assert_eq!(
        work,
        WorkContext::new(
            true,
            vec!["payroll.read".to_owned(), "records.read".to_owned()],
            vec!["people_payroll".to_owned(), "collaboration".to_owned()],
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            Some("payroll".to_owned()),
            Some(1893456000),
        )
        .with_sections(vec![
            Section::new("payroll", "Payroll", Some("payroll.read".to_owned())),
            Section::new("records", "Records", None),
            Section::new("finance", "Finance", Some("finance.read".to_owned())),
            Section::new("plain", "plain", None),
        ])
        .with_company(Some("co-acme".to_owned()), Some("acme".to_owned()), None,)
        .with_user_id(Some("us-1".to_owned()))
    );
    assert_eq!(inbox.work_context(), Some(&work));
    assert_eq!(inbox.work_error(), None);
    assert_eq!(inbox.context(), Some(&context()));
    {
        let calls = inbox.transport().calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "GET");
        assert_eq!(
            calls[0].url,
            "https://acme.example.test/api/v1/holdings/acme/field-service/work-roles/context"
        );
        assert!(context_headers(&calls[0]).is_empty());
    }

    inbox.refresh().unwrap();

    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[1].url,
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100&view=all"
    );
    assert_eq!(context_headers(&calls[1]), stamped());
}

#[test]
fn fetch_invalid_context_holds_no_presentation_and_clears_stamped_context() {
    let mut inbox = inbox_with_context(Mock::new(vec![ok(INVALID_CONTEXT)], vec![]));

    let work = inbox.fetch_work_context().unwrap();

    assert!(!work.valid());
    assert!(work.permissions().is_empty());
    assert_eq!(work.role(), Some("payroll_approver"));
    assert_eq!(work.modules(), ["people_payroll", "collaboration"]);
    assert_eq!(work.branch_slug(), Some("bangkok"));
    assert_eq!(work.department_slug(), Some("payroll"));
    assert_eq!(work.expires_at(), Some(1893456000));
    assert_eq!(inbox.work_context(), Some(&work));
    assert_eq!(inbox.context(), None);
    assert_eq!(inbox.work_error(), None);
    assert_eq!(inbox.transport().calls.borrow().len(), 1);
}

#[test]
fn fetch_absent_presentation_parses_as_invalid() {
    let mut inbox = inbox(Mock::new(vec![ok(ABSENT_CONTEXT)], vec![]));

    let work = inbox.fetch_work_context().unwrap();

    assert!(!work.valid());
    assert!(work.permissions().is_empty());
    assert!(work.modules().is_empty());
    assert_eq!(work.role(), None);
    assert_eq!(work.branch_slug(), None);
    assert_eq!(work.department_slug(), None);
    assert_eq!(work.expires_at(), Some(1893456000));
    assert_eq!(inbox.context(), None);
}

#[test]
fn fetch_valid_zero_permitted_context_still_stamps_context() {
    let mut inbox = inbox(Mock::new(vec![ok(ZERO_PERMITTED_CONTEXT)], vec![]));

    let work = inbox.fetch_work_context().unwrap();

    assert!(work.valid());
    assert!(work.permissions().is_empty());
    assert!(work.modules().is_empty());
    assert_eq!(inbox.context(), Some(&context()));
}

#[test]
fn fetch_context_404_falls_back_to_current() {
    let mut inbox = inbox(Mock::new(
        vec![status(404, "NOT_FOUND", "Not found."), ok(CURRENT_CONTEXT)],
        vec![],
    ));

    let work = inbox.fetch_work_context().unwrap();

    assert!(work.valid());
    assert!(work.permissions().is_empty());
    assert_eq!(work.modules(), ["people_payroll"]);
    assert_eq!(work.role(), Some("payroll_approver"));
    assert_eq!(work.branch_slug(), Some("bangkok"));
    assert_eq!(work.department_slug(), Some("payroll"));
    assert_eq!(inbox.context(), Some(&context()));
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].url,
        "https://acme.example.test/api/v1/holdings/acme/field-service/work-roles/context"
    );
    assert_eq!(
        calls[1].url,
        "https://acme.example.test/api/v1/holdings/acme/field-service/work-roles/current"
    );
}

const VALID_CONTEXT_REV43: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll","collaboration"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000000,"branchSlug":"bangkok","departmentSlug":"payroll"}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":43,"expiresAt":1893456000000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["payroll.read","records.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[],"hrAppointmentVersion":null,"emergencyUntil":null,"freshUntil":null},"modules":["people_payroll","collaboration"],"beta":false,"expiresAt":1893456000000,"sections":[{"id":"payroll","label":"Payroll","permission":"payroll.read"},{"id":"records","label":"Records"}]}}}"#;

const CHANGED_PERMISSION_CONTEXT: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["records"],"scopeKind":"holding","scopeNodeId":null,"label":"Records","validUntil":1893456000,"branchSlug":"bangkok","departmentSlug":"payroll"}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":43,"expiresAt":1893456000},"context":{"iam":{"roleRevision":10,"identityVersion":4,"permissions":["records.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[]},"modules":["records"],"beta":false,"expiresAt":1893456000}}}"#;

#[test]
fn refresh_context_fetch_sends_no_stale_stamp_and_held_updates() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(VALID_CONTEXT_REV43), ok(PAGE)],
        vec![],
    ));

    let work = inbox.fetch_work_context().unwrap();

    assert!(work.valid());
    let fresh = Context::new(
        "co-acme",
        "as-7",
        43,
        3,
        Some("bangkok".to_owned()),
        Some("payroll".to_owned()),
    )
    .unwrap();
    assert_eq!(inbox.context(), Some(&fresh));
    assert!(!inbox.context_conflict());
    {
        let calls = inbox.transport().calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].url,
            "https://acme.example.test/api/v1/holdings/acme/field-service/work-roles/context"
        );
        assert!(context_headers(&calls[0]).is_empty());
    }

    inbox.refresh().unwrap();

    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[1].url,
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100&view=all"
    );
    let sent = context_headers(&calls[1]);
    assert_eq!(
        sent.iter()
            .find(|(name, _)| name == "x-erpx-context-revision")
            .map(|(_, value)| value.as_str()),
        Some("43")
    );
}

#[test]
fn context_fetch_conflict_poisons_held_context_denies_io_until_refetch() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![
            ok(r#"{"data":{"sectionId":"finance","revision":3}}"#),
            ok(PAGE),
            status(409, "WORK_CONTEXT_CHANGED", "changed"),
            ok(VALID_CONTEXT_REV43),
            ok(PAGE),
        ],
        vec![Err("connection refused".into()), receipt("n-1")],
    ));
    assert_eq!(
        inbox.fetch_preference().unwrap(),
        Some(Preference::new(Some("finance".to_owned()), 3))
    );
    inbox.refresh().unwrap();
    assert_eq!(
        inbox.complete(1),
        Err("transport: connection refused".to_string())
    );
    assert_eq!(inbox.pending_completions(), vec![1]);

    let error = inbox.fetch_work_context().unwrap_err();

    assert!(error.to_string().contains("WORK_CONTEXT_CHANGED"));
    assert!(error.is_context_conflict());
    assert!(inbox.context_conflict());
    assert_eq!(inbox.context(), None);
    assert_eq!(inbox.work_context(), None);
    assert_eq!(inbox.preference(), None);
    assert!(inbox.items().is_empty());
    assert_eq!(inbox.wire_id(1), None);
    assert_eq!(inbox.next_cursor(), None);
    assert!(!inbox.has_more());
    assert_eq!(
        inbox.work_error(),
        Some("http 409 WORK_CONTEXT_CHANGED: changed")
    );
    assert_eq!(inbox.pending_wire_ids(), vec!["n-1".to_owned()]);
    {
        let calls = inbox.transport().calls.borrow();
        assert_eq!(calls.len(), 4);
        assert_eq!(
            calls[3].url,
            "https://acme.example.test/api/v1/holdings/acme/field-service/work-roles/context"
        );
        assert!(context_headers(&calls[3]).is_empty());
    }

    let blocked = HttpError::Blocked(
        "work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing".into(),
    );
    let calls_before = inbox.transport().calls.borrow().len();
    let probes_before = inbox.transport().probes.borrow().len();
    assert_eq!(inbox.refresh(), Err(blocked.clone()));
    assert_eq!(inbox.load_more(), Err(blocked.clone()));
    assert_eq!(inbox.fetch_preference(), Err(blocked.clone()));
    assert_eq!(inbox.save_preference(Some("finance"), 3), Err(blocked));
    assert_eq!(
        inbox.flush_pending(),
        Err(HttpError::Blocked(
            "pending write belongs to a changed work context".into()
        ))
    );
    assert_eq!(
        inbox.complete(1),
        Err("inbox item 1 was not found".to_string())
    );
    assert_eq!(
        inbox.retry_pending(1),
        Err(HttpError::Invalid(
            "inbox item 1 was not found".to_owned()
        ))
    );
    assert_eq!(inbox.transport().calls.borrow().len(), calls_before);
    assert_eq!(inbox.transport().probes.borrow().len(), probes_before);
    assert_eq!(posts(inbox.transport()), 1);
    assert_eq!(inbox.pending_wire_ids(), vec!["n-1".to_owned()]);

    let work = inbox.fetch_work_context().unwrap();

    assert!(work.valid());
    assert!(!inbox.context_conflict());
    assert_eq!(inbox.work_error(), None);
    assert_eq!(inbox.discard_stale_pending(), Vec::<String>::new());
    assert_eq!(inbox.pending_wire_ids(), vec!["n-1".to_owned()]);
    {
        let calls = inbox.transport().calls.borrow();
        assert_eq!(calls.len(), 5);
        assert!(context_headers(&calls[4]).is_empty());
    }

    inbox.refresh().unwrap();

    assert_eq!(inbox.items().len(), 2);
    assert!(inbox.pending_completions().is_empty());
    assert_eq!(posts(inbox.transport()), 2);
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 7);
    assert_eq!(
        context_headers(&calls[6])
            .iter()
            .find(|(name, _)| name == "x-erpx-context-revision")
            .map(|(_, value)| value.as_str()),
        Some("43")
    );
}

#[test]
fn fetch_context_401_is_session_expired_without_fallback() {
    let mut inbox = inbox(Mock::new(
        vec![status(401, "UNAUTHENTICATED", "Sign in to continue.")],
        vec![],
    ));

    let error = inbox.fetch_work_context().unwrap_err();

    assert_eq!(
        error,
        HttpError::SessionExpired {
            status: 401,
            code: "UNAUTHENTICATED".into(),
            message: "Sign in to continue.".into(),
        }
    );
    assert!(error.is_session_expired());
    assert!(inbox.session_expired());
    assert_eq!(
        inbox.work_error(),
        Some("http 401 UNAUTHENTICATED: Sign in to continue.")
    );
    assert_eq!(inbox.work_context(), None);
    assert_eq!(inbox.transport().calls.borrow().len(), 1);
}

#[test]
fn fetch_context_403_origin_forbidden_surfaces_without_fallback() {
    let mut inbox = inbox(Mock::new(
        vec![status(403, "ORIGIN_FORBIDDEN", "Use the application origin.")],
        vec![],
    ));

    let error = inbox.fetch_work_context().unwrap_err();

    assert_eq!(
        error,
        HttpError::Status {
            status: 403,
            code: "ORIGIN_FORBIDDEN".into(),
            message: "Use the application origin.".into(),
        }
    );
    assert!(!inbox.session_expired());
    assert_eq!(
        inbox.work_error(),
        Some("http 403 ORIGIN_FORBIDDEN: Use the application origin.")
    );
    assert_eq!(inbox.work_context(), None);
    assert_eq!(inbox.transport().calls.borrow().len(), 1);
}

#[test]
fn fetch_context_missing_envelope_is_malformed_without_fallback() {
    let mut inbox = inbox(Mock::new(vec![ok(r#"{"valid":true}"#)], vec![]));

    let error = inbox.fetch_work_context().unwrap_err();

    assert_eq!(error, HttpError::Malformed("missing data envelope".into()));
    assert_eq!(
        inbox.work_error(),
        Some("malformed response: missing data envelope")
    );
    assert_eq!(inbox.work_context(), None);
    assert_eq!(inbox.transport().calls.borrow().len(), 1);
}

#[test]
fn probe_pass_lets_refresh_fetch_and_complete_post() {
    let mut inbox = inbox_with_context(Mock::new(vec![ok(PAGE)], vec![receipt("n-1")]));
    assert_eq!(inbox.probe(), None);
    assert!(!inbox.writes_allowed());

    inbox.refresh().unwrap();

    assert_eq!(
        inbox.probe(),
        Some(&ClientProbe {
            compatible: true,
            writes_allowed: true,
            reason: String::new(),
        })
    );
    assert!(inbox.writes_allowed());
    let probes = inbox.transport().probes.borrow();
    assert_eq!(probes.len(), 1);
    assert_eq!(probes[0].method, "GET");
    assert_eq!(probes[0].url, "https://acme.example.test/api/health");
    let mut expected = vec![("cookie".to_owned(), "session=test".to_owned())];
    expected.extend(stamped());
    assert_eq!(probes[0].headers, expected);
    drop(probes);

    assert_eq!(inbox.complete(1), Ok(()));
    assert_eq!(posts(inbox.transport()), 1);
}

#[test]
fn probe_overlap_boundaries_decide_compatibility() {
    for (api_min, api_max, compatible) in [
        (1, 1, true),
        (0, 1, true),
        (1, 9, true),
        (0, 9, true),
        (2, 2, false),
        (0, 0, false),
        (3, 5, false),
    ] {
        let mut inbox = inbox(Mock::new(vec![ok(PAGE)], vec![]).with_health(vec![
            health_client(api_min, api_max, 1, 1, 1, true),
        ]));

        let result = inbox.refresh();

        assert_eq!(
            inbox.probe().map(|probe| probe.compatible),
            Some(compatible),
            "server api {api_min}..{api_max}"
        );
        assert_eq!(result.is_ok(), compatible, "server api {api_min}..{api_max}");
    }
}

#[test]
fn probe_schema_boundaries_decide_compatibility() {
    for (schema_version, schema_min, schema_max, compatible) in [
        (1, 1, 1, true),
        (2, 2, 5, true),
        (5, 2, 5, true),
        (1, 2, 5, false),
        (6, 2, 5, false),
    ] {
        let mut inbox = inbox(Mock::new(vec![ok(PAGE)], vec![]).with_health(vec![
            health_client(1, 1, schema_version, schema_min, schema_max, true),
        ]));

        let result = inbox.refresh();

        assert_eq!(
            inbox.probe().map(|probe| probe.compatible),
            Some(compatible),
            "schema {schema_version} in {schema_min}..{schema_max}"
        );
        assert_eq!(result.is_ok(), compatible);
    }
}

#[test]
fn no_overlap_refresh_keeps_rows_and_blocks_complete_with_zero_posts() {
    let mut inbox = inbox_with_context(Mock::new(vec![ok(OPEN_PAGE)], vec![]).with_health(vec![
        health_client(1, 1, 1, 1, 1, true),
        health_client(2, 3, 1, 1, 1, true),
    ]));
    inbox.refresh().unwrap();
    let checked = inbox.last_checked();

    assert_eq!(
        inbox.refresh(),
        Err(HttpError::Blocked(
            "client api 1..1 does not overlap server api 2..3".into()
        ))
    );

    assert_eq!(inbox.items().len(), 2);
    assert_eq!(inbox.last_checked(), checked);
    assert_eq!(
        inbox.complete(1),
        Err("writes blocked: client api 1..1 does not overlap server api 2..3".to_string())
    );
    assert!(!inbox.items()[0].done);
    assert!(inbox.pending_completions().is_empty());
    assert_eq!(posts(inbox.transport()), 0);
    assert_eq!(inbox.transport().probes.borrow().len(), 2);
}

#[test]
fn writes_not_allowed_blocks_refresh_and_complete_with_zero_posts() {
    let mut inbox = inbox_with_context(Mock::new(vec![ok(OPEN_PAGE)], vec![]).with_health(vec![
        health_client(1, 1, 1, 1, 1, true),
        health_client(1, 1, 1, 1, 1, false),
    ]));
    inbox.refresh().unwrap();

    assert_eq!(
        inbox.refresh(),
        Err(HttpError::Blocked(
            "server reports writes are not allowed".into()
        ))
    );
    assert_eq!(
        inbox.probe(),
        Some(&ClientProbe {
            compatible: true,
            writes_allowed: false,
            reason: "server reports writes are not allowed".into(),
        })
    );
    assert_eq!(inbox.items().len(), 2);

    assert_eq!(
        inbox.complete(2),
        Err("writes blocked: server reports writes are not allowed".to_string())
    );
    assert_eq!(posts(inbox.transport()), 0);
    assert!(inbox.pending_completions().is_empty());
}

#[test]
fn schema_out_of_range_blocks_complete_with_zero_posts() {
    let mut inbox = inbox_with_context(Mock::new(vec![ok(OPEN_PAGE)], vec![]).with_health(vec![
        health_client(1, 1, 1, 1, 1, true),
        health_client(1, 1, 9, 1, 3, true),
    ]));
    inbox.refresh().unwrap();

    assert!(matches!(inbox.refresh(), Err(HttpError::Blocked(_))));
    assert_eq!(
        inbox.complete(1),
        Err("writes blocked: server schema 9 outside supported range 1..3".to_string())
    );
    assert_eq!(posts(inbox.transport()), 0);
    assert!(!inbox.items()[0].done);
}

#[test]
fn degraded_503_with_valid_client_object_passes_the_gate() {
    let mut inbox = inbox_with_context(Mock::new(vec![ok(OPEN_PAGE)], vec![receipt("n-1")]).with_health(vec![
        health_status(503, 1, 1, 1, 1, 1, true),
    ]));

    inbox.refresh().unwrap();

    assert_eq!(
        inbox.probe(),
        Some(&ClientProbe {
            compatible: true,
            writes_allowed: true,
            reason: "server degraded".into(),
        })
    );
    assert_eq!(inbox.items().len(), 2);
    assert_eq!(inbox.complete(1), Ok(()));
    assert_eq!(posts(inbox.transport()), 1);
}

#[test]
fn degraded_503_without_writes_allowed_blocks_writes() {
    let mut inbox = inbox(Mock::new(vec![ok(OPEN_PAGE)], vec![]).with_health(vec![
        health_status(503, 1, 1, 1, 1, 1, false),
    ]));

    assert_eq!(
        inbox.refresh(),
        Err(HttpError::Blocked(
            "server reports writes are not allowed".into()
        ))
    );
    assert!(inbox.items().is_empty());
    assert_eq!(posts(inbox.transport()), 0);
}

#[test]
fn malformed_or_incomplete_probe_is_unverified_and_issues_no_business_fetch() {
    let bodies: Vec<Result<TransportResponse, String>> = vec![
        ok("not json"),
        ok(r#"{"status":"ok","attachments":{}}"#),
        ok(r#"{"status":"ok","client":{"apiMin":1,"apiMax":1,"schemaVersion":1,"schemaMin":1,"writesAllowed":true}}"#),
        ok(r#"{"status":"ok","client":{"apiMin":-1,"apiMax":1,"schemaVersion":1,"schemaMin":1,"schemaMax":1,"writesAllowed":true}}"#),
        ok(r#"{"status":"ok","client":{"apiMin":1.5,"apiMax":1,"schemaVersion":1,"schemaMin":1,"schemaMax":1,"writesAllowed":true}}"#),
        ok(r#"{"status":"ok","client":{"apiMin":3,"apiMax":1,"schemaVersion":1,"schemaMin":1,"schemaMax":1,"writesAllowed":true}}"#),
        ok(r#"{"status":"ok","client":{"apiMin":1,"apiMax":1,"schemaVersion":1,"schemaMin":4,"schemaMax":2,"writesAllowed":true}}"#),
        ok(r#"{"status":"ok","client":{"apiMin":1,"apiMax":1,"schemaVersion":1,"schemaMin":1,"schemaMax":1}}"#),
    ];
    for body in bodies {
        let mut inbox = inbox(Mock::new(vec![ok(PAGE)], vec![]).with_health(vec![body]));

        let error = inbox.refresh().unwrap_err();

        assert!(matches!(error, HttpError::Blocked(_)), "{error:?}");
        let reason = inbox
            .probe()
            .map(|probe| probe.reason.clone())
            .unwrap_or_default();
        assert!(reason.starts_with("version unverified"), "{reason}");
        assert!(inbox.items().is_empty());
        assert_eq!(inbox.transport().calls.borrow().len(), 0);
        assert_eq!(posts(inbox.transport()), 0);
    }
}

#[test]
fn unreachable_or_non_2xx_probe_blocks_writes() {
    let mut down = inbox(
        Mock::new(vec![ok(PAGE)], vec![]).with_health(vec![Err("connection refused".into())]),
    );

    assert_eq!(
        down.refresh(),
        Err(HttpError::Blocked(
            "server unavailable: connection refused".into()
        ))
    );
    assert!(!down.writes_allowed());
    assert_eq!(down.transport().calls.borrow().len(), 0);

    let mut failed = inbox(
        Mock::new(vec![ok(PAGE)], vec![]).with_health(vec![health_status(500, 1, 1, 1, 1, 1, true)]),
    );

    assert_eq!(
        failed.refresh(),
        Err(HttpError::Blocked("server unavailable: http 500".into()))
    );
    assert_eq!(failed.transport().calls.borrow().len(), 0);
    assert_eq!(posts(failed.transport()), 0);
}

#[test]
fn blocked_gate_keeps_pending_flush_and_retry_from_posting() {
    let mut inbox = inbox_with_context(
        Mock::new(vec![ok(OPEN_PAGE)], vec![Err("connection refused".into())]).with_health(vec![
            health_client(1, 1, 1, 1, 1, true),
            health_client(1, 1, 1, 1, 1, true),
            health_client(1, 1, 1, 1, 1, false),
        ]),
    );
    inbox.refresh().unwrap();
    assert!(inbox.complete(1).is_err());
    assert_eq!(inbox.pending_completions(), vec![1]);
    assert_eq!(posts(inbox.transport()), 1);

    assert_eq!(
        inbox.refresh(),
        Err(HttpError::Blocked(
            "server reports writes are not allowed".into()
        ))
    );
    assert_eq!(
        inbox.flush_pending(),
        Err(HttpError::Blocked(
            "server reports writes are not allowed".into()
        ))
    );
    assert_eq!(
        inbox.retry_pending(1),
        Err(HttpError::Blocked(
            "server reports writes are not allowed".into()
        ))
    );

    assert_eq!(inbox.pending_completions(), vec![1]);
    assert!(!inbox.items()[0].done);
    assert_eq!(posts(inbox.transport()), 1);
}

#[test]
fn probe_rechecked_on_every_refresh_episode() {
    let mut inbox = inbox(Mock::new(vec![ok(OPEN_PAGE), ok(READ_PAGE)], vec![]).with_health(vec![
        health_client(1, 1, 1, 1, 1, true),
        health_client(1, 1, 1, 1, 1, true),
        health_client(0, 0, 1, 1, 1, true),
    ]));
    inbox.refresh().unwrap();
    inbox.refresh().unwrap();

    assert!(inbox.refresh().is_err());

    assert_eq!(inbox.transport().probes.borrow().len(), 3);
    assert_eq!(inbox.items()[0].title, "One");
    assert!(!inbox.writes_allowed());
}

const PREF_URL: &str = "https://acme.example.test/api/v1/holdings/acme/workspace-preference";

#[test]
fn fetch_preference_parses_the_saved_choice_and_stamps_context_headers() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(r#"{"data":{"sectionId":"finance","revision":3}}"#)],
        vec![],
    ));

    let preference = inbox.fetch_preference().unwrap();

    assert_eq!(
        preference,
        Some(Preference::new(Some("finance".to_owned()), 3))
    );
    assert_eq!(inbox.preference(), preference.as_ref());
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, PREF_URL);
    assert_eq!(context_headers(&calls[0]), stamped());
}

#[test]
fn fetch_preference_treats_an_absent_choice_as_none_never_an_error() {
    let mut missing = inbox(Mock::new(
        vec![status(404, "NOT_FOUND", "Not found.")],
        vec![],
    ));
    assert_eq!(missing.fetch_preference(), Ok(None));
    assert_eq!(missing.preference(), None);

    let mut empty = inbox(Mock::new(
        vec![ok(r#"{"data":{"sectionId":null,"revision":2}}"#)],
        vec![],
    ));
    assert_eq!(
        empty.fetch_preference(),
        Ok(Some(Preference::new(None, 2)))
    );
    assert_eq!(
        empty.preference(),
        Some(&Preference::new(None, 2))
    );
}

#[test]
fn save_preference_posts_the_choice_with_cas_and_holds_the_new_revision() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![],
        vec![ok(r#"{"data":{"sectionId":"finance","revision":4}}"#)],
    ));

    let saved = inbox.save_preference(Some("finance"), 3).unwrap();

    assert_eq!(saved, Preference::new(Some("finance".to_owned()), 4));
    assert_eq!(inbox.preference(), Some(&saved));
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "POST");
    assert_eq!(calls[0].url, PREF_URL);
    assert_eq!(
        calls[0].body,
        r#"{"sectionId":"finance","expectedRevision":3}"#
    );
    assert_eq!(context_headers(&calls[0]), stamped());
}

#[test]
fn save_preference_none_posts_a_null_choice() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![],
        vec![ok(r#"{"data":{"sectionId":null,"revision":5}}"#)],
    ));

    let saved = inbox.save_preference(None, 4).unwrap();

    assert_eq!(saved, Preference::new(None, 5));
    let calls = inbox.transport().calls.borrow();
    assert_eq!(
        calls[0].body,
        r#"{"sectionId":null,"expectedRevision":4}"#
    );
}

#[test]
fn save_preference_conflict_reloads_the_saved_preference() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(r#"{"data":{"sectionId":"inventory","revision":5}}"#)],
        vec![status(
            409,
            "WORKSPACE_PREFERENCE_CHANGED",
            "Review your current workspace preference.",
        )],
    ));

    let error = inbox.save_preference(Some("finance"), 3).unwrap_err();

    assert_eq!(
        error,
        HttpError::Status {
            status: 409,
            code: "WORKSPACE_PREFERENCE_CHANGED".to_owned(),
            message: "Review your current workspace preference.".to_owned(),
        }
    );
    assert_eq!(
        inbox.preference(),
        Some(&Preference::new(Some("inventory".to_owned()), 5))
    );
    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].method, "POST");
    assert_eq!(calls[1].method, "GET");
    assert_eq!(calls[1].url, PREF_URL);
}

#[test]
fn save_preference_401_marks_the_session_expired() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![],
        vec![status(401, "UNAUTHENTICATED", "Sign in to continue.")],
    ));

    let error = inbox.save_preference(Some("finance"), 0).unwrap_err();

    assert!(error.is_session_expired());
    assert!(inbox.session_expired());
    assert_eq!(inbox.preference(), None);
}

#[test]
fn patch_passes_method_url_headers_and_body_through_unchanged() {
    let mock = Mock::new(vec![], vec![]).with_patch(vec![ok(
        r#"{"data":{"displayName":"ภาษาไทย"}}"#,
    )]);
    let mut headers = vec![("cookie".to_owned(), "session=test".to_owned())];
    headers.extend(stamped());
    headers.push(("content-type".to_owned(), "application/json".to_owned()));
    let body = r#"{"displayName":"ภาษาไทย \"Q\" & <tag>","expectedRevision":7}"#;

    let response = mock
        .patch(
            "https://acme.example.test/api/v1/holdings/acme/account/profile?from=inbox%20link",
            &headers,
            body,
        )
        .unwrap();

    assert_eq!(response.status, 200);
    assert_eq!(
        response.body,
        r#"{"data":{"displayName":"ภาษาไทย"}}"#
    );
    let calls = mock.calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "PATCH");
    assert_eq!(
        calls[0].url,
        "https://acme.example.test/api/v1/holdings/acme/account/profile?from=inbox%20link"
    );
    assert_eq!(calls[0].headers, headers);
    assert_eq!(calls[0].body, body);
}

#[test]
fn patch_transport_failure_surfaces_unchanged() {
    let mock = Mock::new(vec![], vec![]).with_patch(vec![Err("connection refused".into())]);
    let headers = vec![
        ("cookie".to_owned(), "session=test".to_owned()),
        ("content-type".to_owned(), "application/json".to_owned()),
    ];
    let body = r#"{"displayName":"Ada"}"#;

    match mock.patch(
        "https://acme.example.test/api/v1/holdings/acme/account/profile",
        &headers,
        body,
    ) {
        Ok(response) => panic!("patch succeeded with status {}", response.status),
        Err(error) => assert_eq!(error, "connection refused".to_string()),
    }
    let calls = mock.calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "PATCH");
    assert_eq!(
        calls[0].url,
        "https://acme.example.test/api/v1/holdings/acme/account/profile"
    );
    assert_eq!(calls[0].headers, headers);
    assert_eq!(calls[0].body, body);
}

const ROLLED_CONTEXT_B: &str = r#"{"data":{"holdingId":"ho-2","companyId":"co-b","companySlug":"b","userId":"us-2","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":100,"options":[{"id":"as-b","version":2,"role":"reviewer","companyId":"co-b","branchId":null,"modules":["people_payroll"],"scopeKind":"holding","scopeNodeId":null,"label":"Reviewer","validUntil":100,"branchSlug":"north","departmentSlug":"ops"}],"selection":{"assignmentId":"as-b","assignmentVersion":2,"revision":11,"expiresAt":100},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["bravo.read"],"grantablePermissions":[],"principalId":"pr-2","personId":null,"personUserIds":[]},"modules":["people_payroll"],"beta":false,"expiresAt":100}}}"#;

#[test]
fn rollover_to_expired_context_blocks_stale_writes_and_isolates_parallel_inbox() {
    let mut inbox = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE), ok(ROLLED_CONTEXT_B)],
        vec![Err("connection refused".into())],
    ));
    let mut parallel = inbox_with_context(Mock::new(
        vec![ok(OPEN_PAGE)],
        vec![receipt("n-1")],
    ));
    inbox.refresh().unwrap();
    parallel.refresh().unwrap();
    let trusted = inbox.last_checked();
    let parallel_checked = parallel.last_checked();
    assert!(trusted.is_some());
    assert!(parallel_checked.is_some());
    assert_eq!(
        inbox.complete(1),
        Err("transport: connection refused".to_string())
    );
    assert_eq!(inbox.pending_wire_ids(), vec!["n-1".to_owned()]);
    {
        let calls = inbox.transport().calls.borrow();
        assert_eq!(context_headers(&calls[1]), stamped());
    }

    let fetched = inbox.fetch_work_context().unwrap();

    assert!(fetched.valid());
    assert_eq!(fetched.company_id(), Some("co-b"));
    assert_eq!(fetched.expires_at(), Some(100));
    assert_eq!(fetched.last_checked(), trusted);
    assert!(fetched.lease_expired(Some(0)));
    assert!(fetched.lease_expired(None));
    assert_eq!(inbox.work_context(), Some(&fetched));
    assert_eq!(inbox.last_checked(), trusted);
    assert!(inbox.session_expired());
    assert!(!inbox.writes_allowed());
    let rolled = Context::new(
        "co-b",
        "as-b",
        11,
        2,
        Some("north".to_owned()),
        Some("ops".to_owned()),
    )
    .unwrap();
    assert_eq!(inbox.context(), Some(&rolled));
    assert!(inbox.items().is_empty());
    assert_eq!(inbox.wire_id(1), None);
    assert_eq!(inbox.pending_wire_ids(), vec!["n-1".to_owned()]);

    let calls_before = inbox.transport().calls.borrow().len();
    let probes_before = inbox.transport().probes.borrow().len();
    assert_eq!(
        inbox.complete(1),
        Err("inbox item 1 was not found".to_string())
    );
    assert_eq!(
        inbox.retry_pending(1),
        Err(HttpError::Invalid("inbox item 1 was not found".into()))
    );
    assert_eq!(
        inbox.flush_pending(),
        Err(HttpError::Blocked(
            "pending write belongs to a changed work context".into()
        ))
    );
    assert_eq!(
        inbox.save_preference(Some("finance"), 0),
        Err(HttpError::Blocked(
            "work context expired: reload before writing".into()
        ))
    );
    assert_eq!(inbox.transport().calls.borrow().len(), calls_before);
    assert_eq!(inbox.transport().probes.borrow().len(), probes_before);
    assert_eq!(posts(inbox.transport()), 1);
    assert_eq!(inbox.pending_wire_ids(), vec!["n-1".to_owned()]);

    assert_eq!(parallel.complete(1), Ok(()));
    assert!(parallel.items()[0].done);
    assert_eq!(parallel.wire_id(1), Some("n-1"));
    assert_eq!(parallel.context(), Some(&context()));
    assert_eq!(parallel.work_context(), None);
    assert_eq!(parallel.last_checked(), parallel_checked);
    assert_eq!(posts(parallel.transport()), 1);
    {
        let calls = parallel.transport().calls.borrow();
        assert_eq!(context_headers(&calls[1]), stamped());
    }
    assert!(inbox.items().is_empty());
    assert_eq!(posts(inbox.transport()), 1);
}

#[cfg(not(target_arch = "wasm32"))]
const LOOP_OK: u8 = 0;

#[cfg(not(target_arch = "wasm32"))]
const LOOP_STALE: u8 = 1;

#[cfg(not(target_arch = "wasm32"))]
const LOOP_STALL: u8 = 2;

#[cfg(not(target_arch = "wasm32"))]
const LOOP_REFUND: u8 = 3;

#[cfg(not(target_arch = "wasm32"))]
const REFUND_PAGE: &str = r#"{"data":{"items":[{"id":"n-refund","eventId":"e-refund","category":"work","message":"Refund obligation ref-1 awaits payment","href":"/finance/refunds/ref-1","createdAt":1710000002,"readAt":null,"archivedAt":null,"sourceType":"refund","sourceId":"ref-1","source":{"kind":"refund","id":"ref-1","href":"/finance/refunds/ref-1","label":"Refund"}}],"nextCursor":null,"hasMore":false}}"#;

#[cfg(not(target_arch = "wasm32"))]
struct Loopback {
    timeout: Duration,
}

#[cfg(not(target_arch = "wasm32"))]
fn unchunk(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    loop {
        let Some(split) = rest.find("\r\n") else {
            break;
        };
        let size = usize::from_str_radix(rest[..split].trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        let Some(chunk) = rest.get(split + 2..split + 2 + size) else {
            break;
        };
        out.push_str(chunk);
        rest = &rest[split + 2 + size..];
        if let Some(stripped) = rest.strip_prefix("\r\n") {
            rest = stripped;
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
impl Loopback {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<TransportResponse, String> {
        let rest = url
            .strip_prefix("http://")
            .ok_or_else(|| "loopback transport requires http".to_owned())?;
        let (authority, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        let port: u16 = authority
            .strip_prefix("127.0.0.1:")
            .ok_or_else(|| "loopback transport requires 127.0.0.1".to_owned())?
            .parse()
            .map_err(|_| "loopback transport port is invalid".to_owned())?;
        let addr: SocketAddr = format!("127.0.0.1:{port}")
            .parse::<SocketAddr>()
            .map_err(|error| error.to_string())?;
        let mut stream =
            TcpStream::connect_timeout(&addr, self.timeout).map_err(|error| error.to_string())?;
        stream
            .set_read_timeout(Some(self.timeout))
            .map_err(|error| error.to_string())?;
        stream
            .set_write_timeout(Some(self.timeout))
            .map_err(|error| error.to_string())?;
        let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n");
        for (name, value) in headers {
            if name.contains(['\r', '\n', ':']) || value.contains(['\r', '\n']) {
                return Err("loopback transport header is invalid".into());
            }
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        if let Some(body) = body {
            request.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        request.push_str("\r\n");
        if let Some(body) = body {
            request.push_str(body);
        }
        stream
            .write_all(request.as_bytes())
            .map_err(|error| error.to_string())?;
        let mut raw = Vec::new();
        Read::by_ref(&mut stream)
            .take(1_048_576)
            .read_to_end(&mut raw)
            .map_err(|error| error.to_string())?;
        let text = String::from_utf8_lossy(&raw).into_owned();
        let Some(split) = text.find("\r\n\r\n") else {
            return Err("loopback transport response is malformed".into());
        };
        let head = &text[..split];
        let Some(status) = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse::<u16>().ok())
        else {
            return Err("loopback transport response is malformed".into());
        };
        let mut decoded = text[split + 4..].to_owned();
        if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
            decoded = unchunk(&decoded);
        }
        Ok(TransportResponse {
            status,
            body: decoded,
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Transport for Loopback {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.send("GET", url, headers, None)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.send("POST", url, headers, Some(body))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.send("PATCH", url, headers, Some(body))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_head(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
                buf.extend_from_slice(&chunk[..count]);
                if buf.windows(4).any(|window| window == b"\r\n\r\n") || buf.len() > 65_536 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

#[cfg(not(target_arch = "wasm32"))]
fn serve(stream: &mut TcpStream, mode: &Arc<AtomicU8>, seen: &Arc<Mutex<Vec<String>>>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let head = read_head(stream);
    let mut parts = head.lines().next().unwrap_or_default().split_whitespace();
    let (method, target) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    if method.is_empty() || target.is_empty() {
        return;
    }
    seen.lock().unwrap().push(format!("{method} {target}"));
    if mode.load(Ordering::SeqCst) == LOOP_STALL {
        std::thread::sleep(Duration::from_millis(1_500));
        return;
    }
    let path = target.split('?').next().unwrap_or_default();
    let (status, body) = if method == "POST" || method == "PATCH" {
        (
            500,
            r#"{"error":{"code":"UNEXPECTED_MUTATION","message":"mutation reached loopback listener"}}"#
                .to_owned(),
        )
    } else if path == "/api/health" {
        let body = if mode.load(Ordering::SeqCst) == LOOP_STALE {
            health_client(1, 1, 9, 1, 3, true).unwrap().body
        } else {
            HEALTH_OK.to_owned()
        };
        (200, body)
    } else if path == "/api/v1/holdings/acme/inbox/notifications"
        && mode.load(Ordering::SeqCst) == LOOP_REFUND
    {
        (200, REFUND_PAGE.to_owned())
    } else if path.ends_with("/inbox/notifications")
        && mode.load(Ordering::SeqCst) != LOOP_REFUND
    {
        (200, OPEN_PAGE.to_owned())
    } else {
        (
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.to_owned(),
        )
    };
    let reason = if status == 200 { "OK" } else { "Error" };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

#[cfg(not(target_arch = "wasm32"))]
struct Srv {
    port: u16,
    mode: Arc<AtomicU8>,
    seen: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    done: mpsc::Receiver<()>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Srv {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mode = Arc::new(AtomicU8::new(LOOP_OK));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, done) = mpsc::channel();
        let thread_mode = Arc::clone(&mode);
        let thread_seen = Arc::clone(&seen);
        let thread_stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(15);
            while !thread_stop.load(Ordering::SeqCst) && Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut stream, _)) => serve(&mut stream, &thread_mode, &thread_seen),
                    Err(_) => std::thread::sleep(Duration::from_millis(2)),
                }
            }
            let _ = sender.send(());
        });
        Self {
            port,
            mode,
            seen,
            stop,
            done,
        }
    }

    fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn set(&self, mode: u8) {
        self.mode.store(mode, Ordering::SeqCst);
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }

    fn halt(self) {
        self.stop.store(true, Ordering::SeqCst);
        self.done
            .recv_timeout(Duration::from_secs(5))
            .expect("loopback server shutdown timed out");
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn mutations(seen: &[String]) -> usize {
    seen.iter()
        .filter(|line| line.starts_with("POST ") || line.starts_with("PATCH "))
        .count()
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn loopback_unsupported_schema_blocks_complete_and_preference_without_mutations() {
    let srv = Srv::start();
    let mut inbox = HttpInbox::new(
        srv.base(),
        "local",
        Vec::new(),
        Loopback {
            timeout: Duration::from_secs(2),
        },
    )
    .with_context(context());
    inbox.refresh().unwrap();
    assert_eq!(inbox.items().len(), 2);
    assert!(inbox.writes_allowed());
    let checked = inbox.last_checked();

    srv.set(LOOP_STALE);

    assert_eq!(
        inbox.refresh(),
        Err(HttpError::Blocked(
            "server schema 9 outside supported range 1..3".into()
        ))
    );
    assert_eq!(
        inbox.probe().map(|probe| probe.reason.as_str()),
        Some("server schema 9 outside supported range 1..3")
    );
    assert!(!inbox.writes_allowed());
    assert_eq!(inbox.items().len(), 2);
    assert_eq!(inbox.last_checked(), checked);
    assert_eq!(
        inbox.complete(1),
        Err("writes blocked: server schema 9 outside supported range 1..3".to_string())
    );
    assert_eq!(
        inbox.save_preference(Some("finance"), 0),
        Err(HttpError::Blocked(
            "server schema 9 outside supported range 1..3".into()
        ))
    );
    assert!(!inbox.items()[0].done);
    assert!(inbox.pending_completions().is_empty());
    assert_eq!(inbox.preference(), None);

    let seen = srv.seen();
    assert_eq!(mutations(&seen), 0, "{seen:?}");
    assert_eq!(
        seen.iter().filter(|line| line.contains("/inbox/notifications")).count(),
        1,
        "{seen:?}"
    );
    assert!(
        seen.iter().all(|line| line.starts_with("GET ")),
        "{seen:?}"
    );

    let port = srv.port;
    srv.halt();
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn loopback_stalling_health_probe_times_out_without_business_fetch() {
    let srv = Srv::start();
    srv.set(LOOP_STALL);
    let mut inbox = HttpInbox::new(
        srv.base(),
        "local",
        Vec::new(),
        Loopback {
            timeout: Duration::from_millis(300),
        },
    )
    .with_context(context());

    let start = Instant::now();
    let error = inbox.refresh().unwrap_err();

    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
    assert!(
        matches!(&error, HttpError::Blocked(reason) if reason.starts_with("server unavailable:")),
        "{error:?}"
    );
    assert!(inbox.items().is_empty());
    assert!(!inbox.writes_allowed());

    let seen = srv.seen();
    assert_eq!(mutations(&seen), 0, "{seen:?}");
    assert!(
        seen.iter().all(|line| line.starts_with("GET /api/health")),
        "{seen:?}"
    );

    let port = srv.port;
    srv.halt();
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn loopback_refund_without_source_version_loads_for_allowed_holding_only() {
    let srv = Srv::start();
    srv.set(LOOP_REFUND);
    let mut inbox = HttpInbox::new(
        srv.base(),
        "acme",
        Vec::new(),
        Loopback {
            timeout: Duration::from_secs(2),
        },
    );

    inbox.refresh().unwrap();

    assert_eq!(inbox.items().len(), 1);
    assert_eq!(inbox.items()[0].title, "Refund obligation ref-1 awaits payment");
    assert_eq!(inbox.items()[0].context, "work · refund");
    assert!(!inbox.items()[0].done);
    assert_eq!(inbox.items()[0].href.as_deref(), Some("/finance/refunds/ref-1"));
    assert_eq!(inbox.items()[0].source_id.as_deref(), Some("ref-1"));
    assert_eq!(inbox.items()[0].created_at, Some(1710000002));
    assert_eq!(inbox.wire_id(1), Some("n-refund"));
    assert_eq!(
        inbox.counts(),
        Counts {
            loaded: 1,
            open: 1,
            done: 0,
            total_known: Some(1),
        }
    );

    let mut wrong = HttpInbox::new(
        srv.base(),
        "northstar",
        Vec::new(),
        Loopback {
            timeout: Duration::from_secs(2),
        },
    );
    assert_eq!(
        wrong.refresh(),
        Err(HttpError::Status {
            status: 404,
            code: "NOT_FOUND".into(),
            message: "Not found.".into(),
        })
    );
    assert!(wrong.items().is_empty());

    let seen = srv.seen();
    assert_eq!(mutations(&seen), 0, "{seen:?}");
    assert!(
        seen.iter()
            .any(|line| line == "GET /api/v1/holdings/acme/inbox/notifications?limit=100&view=all"),
        "{seen:?}"
    );
    assert!(
        seen.iter()
            .any(|line| line
                == "GET /api/v1/holdings/northstar/inbox/notifications?limit=100&view=all"),
        "{seen:?}"
    );

    let port = srv.port;
    srv.halt();
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

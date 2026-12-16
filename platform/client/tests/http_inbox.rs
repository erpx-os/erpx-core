use std::cell::RefCell;

use erpx_client::{
    Context, Counts, HttpError, HttpInbox, InboxPort, Transport, TransportResponse, WorkContext,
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
    calls: RefCell<Vec<Call>>,
}

impl Mock {
    fn new(
        get: Vec<Result<TransportResponse, String>>,
        post: Vec<Result<TransportResponse, String>>,
    ) -> Self {
        Self {
            get: RefCell::new(get),
            post: RefCell::new(post),
            calls: RefCell::new(Vec::new()),
        }
    }
}

impl Transport for Mock {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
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
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100"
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
    let mut inbox = inbox(Mock::new(vec![ok(PAGE)], vec![ok(receipt)]));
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
    let mut inbox = inbox(Mock::new(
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
    let mut inbox = inbox(Mock::new(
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

#[cfg(target_arch = "wasm32")]
#[test]
fn browser_is_a_transport() {
    fn check<T: Transport>(_: &T) {}

    check(&erpx_client::Browser);
}

#[test]
fn complete_unknown_or_done_id_errors_without_transport_call() {
    let mut inbox = inbox(Mock::new(vec![ok(PAGE)], vec![]));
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
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100&cursor=cur%202%26x"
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
}

#[test]
fn load_more_dedupes_seen_and_repeated_wire_ids() {
    let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
    let second = r#"{"data":{"items":[{"id":"n-2","category":"work","message":"Two stale copy","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-3","category":"work","message":"Three copy","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-4","category":"work","message":"Four","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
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
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100"
    );
}

#[test]
fn failed_complete_stays_pending_open_until_a_receipt() {
    let mut inbox = inbox(Mock::new(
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
    let mut inbox = inbox(Mock::new(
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
    let mut inbox = inbox(Mock::new(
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
    let mut inbox = inbox(Mock::new(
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
    let mut inbox = inbox(Mock::new(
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
    let mut inbox = inbox(Mock::new(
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
    let mut inbox = inbox(Mock::new(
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
    let mut inbox = inbox(Mock::new(
        vec![ok(PAGE)],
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
    assert!(!inbox.items()[0].done);
    assert_eq!(inbox.pending_completions(), vec![1]);

    assert_eq!(
        inbox.retry_pending(1),
        Err(HttpError::Status {
            status: 409,
            code: "WORK_CONTEXT_CHANGED".into(),
            message: "work context changed".into(),
        })
    );

    let calls = inbox.transport().calls.borrow();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].method, "POST");
    assert_eq!(context_headers(&calls[2]), stamped());
    assert_eq!(key_of(&calls[2]), key_of(&calls[1]));
    assert!(!inbox.items()[0].done);
    assert_eq!(inbox.pending_completions(), vec![1]);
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

const VALID_CONTEXT: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll","collaboration"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000,"branchSlug":"bangkok","departmentSlug":"payroll"}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["payroll.read","records.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[],"hrAppointmentVersion":null,"emergencyUntil":null,"freshUntil":null},"modules":["people_payroll","collaboration"],"beta":false,"expiresAt":1893456000}}}"#;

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
        "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100"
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

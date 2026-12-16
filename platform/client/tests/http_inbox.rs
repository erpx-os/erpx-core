use std::cell::RefCell;

use erpx_client::{HttpError, HttpInbox, InboxPort, Transport, TransportResponse};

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

const PAGE: &str = r#"{"data":{"items":[{"id":"n-1","eventId":"e-1","category":"work","message":"Approve the March payroll run","href":null,"createdAt":1710000000,"readAt":null,"archivedAt":null,"sourceType":"payroll_run","sourceId":"pr-9","source":null},{"id":"n-2","eventId":"e-2","category":"finance","message":"Issue invoice INV-1","href":"/x","createdAt":1710000001,"readAt":1710000100,"archivedAt":null,"sourceType":"invoice","sourceId":"inv-1","source":null}],"nextCursor":"cur-2","hasMore":true}}"#;

fn inbox(mock: Mock) -> HttpInbox<Mock> {
    HttpInbox::new(
        "https://acme.example.test/",
        "acme",
        vec![("cookie".into(), "session=test".into())],
        mock,
    )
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
    assert_eq!(inbox.counts(), (2, 1, 1));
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
    assert_eq!(inbox.counts(), (2, 0, 2));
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

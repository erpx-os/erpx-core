use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_it_product_ui::port::{
    Assignment, AssignmentPage, Entry, EntryDetail, EntryPage, Fut, HttpItPort, ItError, ItPort,
};
use erpx_it_product_ui::screens::{
    Pick, assignment_rows, entry_rows, error_line, find_assignment, find_entry, pick_assignment,
    pick_entry, retryable, state_line,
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
        Err("post is not used by reads".to_owned())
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
        Err("patch is not used by reads".to_owned())
    }
}

fn sample_entry() -> Entry {
    Entry {
        id: "person:p-1".to_owned(),
        kind: "person".to_owned(),
        label: "Ada".to_owned(),
        email: "ada@example.test".to_owned(),
        user_id: "u-1".to_owned(),
        person_id: "p-1".to_owned(),
        connection_id: String::new(),
        external_id: String::new(),
        source: "ERPX".to_owned(),
        status: "active".to_owned(),
        account: "ERPX account".to_owned(),
        sync: "Local record".to_owned(),
        access_status: String::new(),
    }
}

fn sample_assignment() -> Assignment {
    Assignment {
        id: "as-1".to_owned(),
        user_id: "u-1".to_owned(),
        role: "role-admin".to_owned(),
        scope_kind: "company".to_owned(),
        source: "manual".to_owned(),
        version: 3,
        active: true,
    }
}

struct Mock {
    entries: Vec<Entry>,
    assignments: Vec<Assignment>,
    fail: Option<ItError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            entries: vec![
                sample_entry(),
                Entry {
                    id: "group:c-1:g-1".to_owned(),
                    kind: "group".to_owned(),
                    label: "Ops".to_owned(),
                    email: String::new(),
                    user_id: String::new(),
                    person_id: String::new(),
                    connection_id: "c-1".to_owned(),
                    external_id: "g-1".to_owned(),
                    source: "Directory".to_owned(),
                    status: "Read-only directory group".to_owned(),
                    account: "Scoped ERPX mappings".to_owned(),
                    sync: "Synced".to_owned(),
                    access_status: String::new(),
                },
            ],
            assignments: vec![
                sample_assignment(),
                Assignment {
                    id: "as-2".to_owned(),
                    user_id: "u-2".to_owned(),
                    role: "role-viewer".to_owned(),
                    scope_kind: "branch".to_owned(),
                    source: "directory".to_owned(),
                    version: 1,
                    active: false,
                },
            ],
            fail: None,
        }
    }
}

impl ItPort for Mock {
    fn list_entries<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        let page = EntryPage {
            items: self.entries.clone(),
            total: self.entries.len() as i64,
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

    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        let found = self.entries.iter().find(|entry| entry.id == id).cloned();
        let assignment = sample_assignment();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found.map(|entry| EntryDetail {
                    entry,
                    assignments: vec![assignment],
                    linked: Vec::new(),
                })),
            }
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        let page = AssignmentPage {
            items: self.assignments.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        let found = self.assignments.iter().find(|item| item.id == id).cloned();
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
fn mock_entry_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_entries(None)).expect("entry page");
    let rows = entry_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Ada");
    assert_eq!(rows[0].sub, "person · active");
    assert_eq!(rows[0].tag, "Local record");
    assert_eq!(
        pick_entry(&page, "group:c-1:g-1"),
        Pick::Show("group:c-1:g-1".to_owned())
    );
    assert_eq!(pick_entry(&page, "gone"), Pick::Missing("gone".to_owned()));
    assert!(find_entry(&page, "person:p-1").is_some());
    let found = run(mock.get_entry("person:p-1")).expect("entry read");
    let detail = found.expect("some detail");
    assert_eq!(detail.entry.label, "Ada");
    assert_eq!(detail.assignments.len(), 1);
    let absent = run(mock.get_entry("gone")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn mock_assignment_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_assignments()).expect("assignment page");
    let rows = assignment_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "role-admin");
    assert_eq!(rows[0].sub, "u-1 · company");
    assert_eq!(rows[0].tag, "active");
    assert_eq!(rows[1].tag, "inactive");
    assert_eq!(
        pick_assignment(&page, "as-2"),
        Pick::Show("as-2".to_owned())
    );
    assert_eq!(pick_assignment(&page, "gone"), Pick::Missing("gone".to_owned()));
    assert!(find_assignment(&page, "as-1").is_some());
    let found = run(mock.get_assignment("as-1")).expect("assignment read");
    assert_eq!(found.map(|item| item.role), Some("role-admin".to_owned()));
    assert_eq!(state_line(true), "active");
    assert_eq!(state_line(false), "inactive");
}

#[test]
fn empty_pages_have_no_rows() {
    let entries = EntryPage {
        items: Vec::new(),
        total: 0,
        next_cursor: None,
    };
    let assignments = AssignmentPage { items: Vec::new() };
    assert!(entry_rows(&entries).is_empty());
    assert!(assignment_rows(&assignments).is_empty());
    assert_eq!(pick_entry(&entries, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(
        pick_assignment(&assignments, "x"),
        Pick::Missing("x".to_owned())
    );
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&ItError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&ItError::Unauthorized));
    assert_eq!(
        error_line(&ItError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&ItError::NotFound));
    assert_eq!(
        error_line(&ItError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&ItError::Unavailable("down".to_owned())));
    assert!(!retryable(&ItError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(ItError::Unavailable("down".to_owned()));
    let err = run(mock.list_entries(None)).expect_err("page must fail");
    assert_eq!(err, ItError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpItPort<Rec> {
    HttpItPort::new(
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
fn http_list_entries_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"total":0,"nextCursor":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_entries(Some("cur/1"))).expect("page");
    assert!(page.items.is_empty());
    assert_eq!(page.total, 0);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access/entries?cursor=cur%2F1"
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
fn http_list_entries_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"person:p-1","kind":"person","label":"Ada","email":"ada@example.test","userId":"u-1","personId":"p-1","connectionId":null,"externalId":null,"source":"ERPX","status":"active","account":"ERPX account","sync":"Local record","nodes":["root"]}],"total":41,"nextCursor":"cur2"},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_entries(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.total, 41);
    assert_eq!(page.items.len(), 1);
    let entry = &page.items[0];
    assert_eq!(entry.id, "person:p-1");
    assert_eq!(entry.label, "Ada");
    assert_eq!(entry.user_id, "u-1");
    assert_eq!(entry.person_id, "p-1");
    assert_eq!(entry.email, "ada@example.test");
    assert_eq!(entry.status, "active");
    assert_eq!(entry.sync, "Local record");
}

#[test]
fn http_get_entry_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"entry":{"id":"person:p-1","kind":"person","label":"Ada","userId":"u-1","personId":"p-1","status":"active","accessStatus":"granted"},"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","scope_kind":"company","source":"manual","version":3,"active":true}],"linked":[{"id":"identity:i-1","kind":"identity","label":"Ada AD","userId":"u-1"}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_entry("person:p-1")).expect("entry");
    let detail = got.expect("some detail");
    assert_eq!(detail.entry.label, "Ada");
    assert_eq!(detail.entry.access_status, "granted");
    assert_eq!(detail.assignments.len(), 1);
    assert_eq!(detail.assignments[0].role, "role-admin");
    assert!(detail.assignments[0].active);
    assert_eq!(detail.linked.len(), 1);
    assert_eq!(detail.linked[0].kind, "identity");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access/objects/person%3Ap-1"
    );
}

#[test]
fn http_list_assignments_parse_workspace() {
    let rec = Rec::new(
        200,
        r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co1","scope_kind":"company","source":"manual","version":3,"active":true},{"id":"as-2","user_id":"u-2","role":"role-viewer","scope_kind":"branch","source":"directory","version":1,"active":false}],"roles":[{"id":"role-admin","name":"Admin"}],"evaluatedAt":99},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_assignments()).expect("page");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "as-1");
    assert_eq!(page.items[0].user_id, "u-1");
    assert_eq!(page.items[0].role, "role-admin");
    assert_eq!(page.items[0].scope_kind, "company");
    assert_eq!(page.items[0].version, 3);
    assert!(page.items[0].active);
    assert!(!page.items[1].active);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    );
}

#[test]
fn http_get_assignment_derives_picked_row_from_list() {
    let rec = Rec::new(
        200,
        r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","company_id":"co1","scope_kind":"company","source":"manual","version":3,"active":true},{"id":"as-2","user_id":"u-2","role":"role-viewer","scope_kind":"branch","source":"directory","version":1,"active":false}],"roles":[{"id":"role-admin","name":"Admin"}],"evaluatedAt":99},"context":{}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_assignment("as-2")).expect("assignment read");
    let assignment = found.expect("some assignment");
    assert_eq!(assignment.id, "as-2");
    assert_eq!(assignment.user_id, "u-2");
    assert_eq!(assignment.role, "role-viewer");
    assert_eq!(assignment.scope_kind, "branch");
    assert_eq!(assignment.source, "directory");
    assert_eq!(assignment.version, 1);
    assert!(!assignment.active);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
}

#[test]
fn http_get_assignment_missing_id_is_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"assignments":[{"id":"as-1","user_id":"u-1","role":"role-admin","scope_kind":"company","source":"manual","version":3,"active":true}],"roles":[],"evaluatedAt":99},"context":{}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_assignment("gone")).expect("missing read"),
        None
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    );
}

#[test]
fn http_get_assignment_transport_failure_is_unavailable() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.get_assignment("as-1")).expect_err("must be unavailable");
    assert_eq!(err, ItError::Unavailable("connection refused".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_entries(None)).expect_err("must be unauthorized");
    assert_eq!(err, ItError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_entry("person:p-1")).expect_err("must be unauthorized");
    assert_eq!(err, ItError::Unauthorized);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ACCESS_OBJECT_NOT_FOUND","message":"This object is unavailable in your selected work context."}}"#,
    ));
    assert_eq!(run(port.get_entry("person:gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_assignments()).expect_err("list 404 must fail");
    assert_eq!(err, ItError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_assignments()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ItError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PEOPLE_PAYROLL_ACCESS_UNAVAILABLE","message":"The access service is unavailable."}}"#,
    ));
    let err = run(port.list_entries(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        ItError::Unavailable("The access service is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpItPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_entries(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        ItError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_entry("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ItError::Invalid("entry id is required".to_owned())
    );
    let err = run(port.get_assignment("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ItError::Invalid("assignment id is required".to_owned())
    );
}

#[test]
fn http_list_entries_missing_items_is_unavailable() {
    let rec = Rec::new(200, r#"{"data":{"total":0,"nextCursor":null},"context":{}}"#);
    let port = http(rec.clone());
    let err = run(port.list_entries(None)).expect_err("missing items must fail");
    assert_eq!(err, ItError::Unavailable("missing items list".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_assignments_missing_assignments_is_unavailable() {
    let rec = Rec::new(200, r#"{"data":{"roles":[],"evaluatedAt":99},"context":{}}"#);
    let port = http(rec.clone());
    let err = run(port.list_assignments()).expect_err("missing assignments must fail");
    assert_eq!(
        err,
        ItError::Unavailable("missing assignments list".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_assignment_missing_assignments_is_unavailable() {
    let rec = Rec::new(200, r#"{"data":{"roles":[],"evaluatedAt":99},"context":{}}"#);
    let port = http(rec.clone());
    let err = run(port.get_assignment("as-1")).expect_err("missing assignments must fail");
    assert_eq!(
        err,
        ItError::Unavailable("missing assignments list".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_assignment_list_not_found_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(run(port.get_assignment("as-1")).expect("read"), None);
}

#[test]
fn http_assignment_reads_denied_are_unauthorized() {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_assignments()).expect_err("denied list must fail");
    assert_eq!(err, ItError::Unauthorized);
    let err = run(port.get_assignment("as-1")).expect_err("denied read must fail");
    assert_eq!(err, ItError::Unauthorized);
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_get_entry_malformed_entry_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"entry":{"kind":"person"},"assignments":[],"linked":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_entry("person:p-1")).expect_err("malformed entry must fail");
    assert_eq!(
        err,
        ItError::Unavailable("malformed entry record".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_entry_missing_detail_lists_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"entry":{"id":"person:p-1","kind":"person","label":"Ada"}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_entry("person:p-1")).expect_err("missing lists must fail");
    assert_eq!(
        err,
        ItError::Unavailable("missing assignments list".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_entry_transport_failure_is_unavailable() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.get_entry("person:p-1")).expect_err("must be unavailable");
    assert_eq!(err, ItError::Unavailable("connection refused".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn standalone_port_without_context_uses_slug_url_and_no_context_headers() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"total":0,"nextCursor":null},"context":{}}"#,
    );
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    assert_eq!(port.scope_stamp(), "acme");
    let page = run(port.list_entries(None)).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access/entries"
    );
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn context_sends_branch_and_department_on_assignments() {
    let rec = Rec::new(
        200,
        r#"{"data":{"assignments":[],"roles":[],"evaluatedAt":99},"context":{}}"#,
    );
    let both = Context::new(
        "co1",
        "asg1",
        7,
        3,
        Some("bkk".to_owned()),
        Some("ops".to_owned()),
    )
    .expect("context");
    let port = HttpItPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(both);
    let page = run(port.list_assignments()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("ops")
    );
}

#[test]
fn server_only_and_stale_context_headers_are_never_sent() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"total":0,"nextCursor":null},"context":{}}"#,
    );
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "u-9".to_owned()),
            (
                "x-erpx-context-permissions".to_owned(),
                "iam.read".to_owned(),
            ),
            ("x-erpx-context-scope-kind".to_owned(), "holding".to_owned()),
            ("x-erpx-context-scope-node".to_owned(), "node-9".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            (
                "x-erpx-workspace-branch".to_owned(),
                "stale-branch".to_owned(),
            ),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    run(port.list_entries(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-permissions"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-scope-kind"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-scope-node"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

fn stamp_for(company: &str, branch: Option<&str>, department: Option<&str>) -> String {
    let context = Context::new(
        company,
        "asg1",
        7,
        3,
        branch.map(str::to_owned),
        department.map(str::to_owned),
    )
    .expect("context");
    HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        Rec::new(200, "{}"),
    )
    .with_context(context)
    .scope_stamp()
}

#[test]
fn scope_stamp_tracks_company_branch_and_department() {
    let base = stamp_for("co1", Some("bkk"), None);
    assert_eq!(base, stamp_for("co1", Some("bkk"), None));
    assert_ne!(base, stamp_for("co2", Some("bkk"), None));
    assert_ne!(base, stamp_for("co1", Some("hkt"), None));
    assert_ne!(base, stamp_for("co1", None, None));
    assert_ne!(base, stamp_for("co1", Some("bkk"), Some("ops")));
}

fn denied_http() -> (HttpItPort<Rec>, Rec) {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    (http(rec.clone()), rec)
}

#[test]
fn agents_and_snapshot_surfaces_carry_context() {
    let (port, rec) = denied_http();
    let err = run(port.list_agents()).expect_err("must be denied");
    assert_eq!(err, ItError::Unauthorized);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));

    let (port, rec) = denied_http();
    let err = run(port.get_access_snapshot()).expect_err("must be denied");
    assert_eq!(err, ItError::Unauthorized);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/people-access"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
}

#[test]
fn adapter_surfaces_carry_company_context() {
    let (port, rec) = denied_http();
    assert!(run(port.ai_overview()).is_err());
    let calls = rec.calls();
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));

    let (port, rec) = denied_http();
    assert!(run(port.get_usage("2026-12")).is_err());
    let calls = rec.calls();
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));

    let (port, rec) = denied_http();
    assert!(run(port.get_readiness()).is_err());
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/business-readiness"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), None);
}

#[test]
fn css_fallbacks_are_canonical_horizon_pulse_values() {
    let css = format!(
        "{}{}",
        include_str!("../src/it.css"),
        include_str!("../src/administration.css")
    );
    for want in [
        "var(--ui-ink-strong,#182534)",
        "var(--ui-muted,#586577)",
        "var(--ui-card,#fff)",
        "var(--ui-line,#dce2e9)",
        "var(--ui-line-strong,#b9c4d1)",
        "var(--ui-brand,#2f69f5)",
        "var(--ui-brand-strong,#2457d6)",
        "var(--ui-brand-soft,#eaf0ff)",
        "var(--ui-on-brand,#fff)",
        "var(--ui-red,#a43f39)",
        "var(--ui-green,#306746)",
        "var(--ui-control-height,44px)",
        "var(--ui-motion-fast,140ms)",
        "var(--ui-ease-standard,cubic-bezier(0.2,0,0,1))",
        "var(--ui-radius-md,9px)",
        "var(--ui-radius-lg,12px)",
    ] {
        assert!(css.contains(want), "{want}");
    }
    for legacy in [
        "#1d5fb8",
        "#17202b",
        "#62748a",
        "#d8e0ea",
        "#e6ecf2",
        "#b9cbdf",
        "#eef4fc",
        "#b3261e",
        "#137333",
        "var(--ui-ease-standard,ease)",
    ] {
        assert!(!css.contains(legacy), "{legacy}");
    }
    assert!(css.contains("@media (prefers-reduced-motion:reduce)"));
    assert!(css.contains(":focus-visible"));
}

#[derive(Clone)]
struct PostRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    status: u16,
    body: String,
}

impl PostRec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            status,
            body: body.to_owned(),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for PostRec {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            String::new(),
        ));
        Err("get is not used by revoke".to_owned())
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
        Ok(TransportResponse {
            status: self.status,
            body: self.body.clone(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by revoke".to_owned())
    }
}

#[test]
fn http_it_port_revoke_executive_share_delegates() {
    use erpx_it_product_ui::executive::share_revoke_key;
    let rec = PostRec::new(200, r#"{"data":{"id":"share-9"},"context":{}}"#);
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    let key = share_revoke_key("report-9", "share-9");
    let got = run(port.revoke_executive_share("report-9", "share-9", &key)).expect("revoke");
    assert_eq!(got, "share-9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-9/revoke"
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(body, serde_json::json!({ "shareId": "share-9" }));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
}

#[test]
fn http_it_port_revoke_executive_share_denied_is_unauthorized() {
    use erpx_it_product_ui::executive::share_revoke_key;
    let rec = PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec,
    )
    .with_context(ctx());
    let err = run(port.revoke_executive_share(
        "report-9",
        "share-9",
        &share_revoke_key("report-9", "share-9"),
    ))
    .expect_err("denied must fail");
    assert_eq!(err, ItError::Unauthorized);
}

fn agent_assign() -> erpx_it_product_ui::port::AgentAssign {
    erpx_it_product_ui::port::AgentAssign {
        id: "aga-1".to_owned(),
        agent_version_id: "av-1".to_owned(),
        version_number: 2,
        agent_name: "Support agent".to_owned(),
        pool_id: "pool-1".to_owned(),
        user_id: "u-1".to_owned(),
        scope_path: "/work".to_owned(),
        status: "active".to_owned(),
        effective_status: "active".to_owned(),
        version: 3,
        created_at: 100,
        updated_at: 200,
    }
}

fn agent_revoke_port(rec: PostRec) -> HttpItPort<PostRec> {
    HttpItPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec,
    )
    .with_context(ctx())
}

#[test]
fn http_revoke_agent_assignment_sends_assignment_revoke() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"aga-1","status":"revoked","version":4},"context":{}}"#,
    );
    let port = agent_revoke_port(rec.clone());
    let key = agent_revoke_key(&assign, "No longer needed");
    run(port.revoke_agent_assignment(&assign, "No longer needed", &key)).expect("revoke");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("body");
    assert_eq!(
        body,
        serde_json::json!({
            "id": "aga-1",
            "entity": "assignment",
            "action": "revoke",
            "expectedVersion": 3,
            "reason": "No longer needed",
        })
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
}

#[test]
fn http_revoke_agent_assignment_receipt_mismatch_is_uncertain() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"aga-1","status":"revoked","version":9},"context":{}}"#,
    );
    let port = agent_revoke_port(rec);
    let key = agent_revoke_key(&assign, "No longer needed");
    let err = run(port.revoke_agent_assignment(&assign, "No longer needed", &key))
        .expect_err("mismatched receipt must fail");
    assert!(matches!(err, ItError::Uncertain(_)));
}

#[test]
fn http_revoke_agent_assignment_transport_failure_is_uncertain() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let key = agent_revoke_key(&assign, "No longer needed");
    let err = run(port.revoke_agent_assignment(&assign, "No longer needed", &key))
        .expect_err("transport failure must fail");
    assert!(matches!(err, ItError::Uncertain(_)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_revoke_agent_assignment_denied_is_unauthorized() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"ai.manage required"}}"#,
    );
    let port = agent_revoke_port(rec);
    let key = agent_revoke_key(&assign, "No longer needed");
    let err = run(port.revoke_agent_assignment(&assign, "No longer needed", &key))
        .expect_err("denied must fail");
    assert_eq!(err, ItError::Unauthorized);
}

#[test]
fn http_revoke_agent_assignment_stale_version_is_conflict() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(
        409,
        r#"{"error":{"code":"CONFLICT","message":"Record changed"}}"#,
    );
    let port = agent_revoke_port(rec);
    let key = agent_revoke_key(&assign, "No longer needed");
    let err = run(port.revoke_agent_assignment(&assign, "No longer needed", &key))
        .expect_err("stale version must fail");
    assert_eq!(err, ItError::Conflict("Record changed".to_owned()));
}

#[test]
fn http_revoke_agent_assignment_invalid_inputs_never_send() {
    use erpx_it_product_ui::port::agent_revoke_key;
    let assign = agent_assign();
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"aga-1","status":"revoked","version":4},"context":{}}"#,
    );
    let port = agent_revoke_port(rec.clone());
    let key = agent_revoke_key(&assign, "No longer needed");
    let short_reason =
        run(port.revoke_agent_assignment(&assign, "ab", &key)).expect_err("short reason");
    assert!(matches!(short_reason, ItError::Invalid(_)));
    let bad_key =
        run(port.revoke_agent_assignment(&assign, "No longer needed", "short"))
            .expect_err("bad key");
    assert!(matches!(bad_key, ItError::Invalid(_)));
    let mut stale = agent_assign();
    stale.version = 0;
    let bad_version = run(port.revoke_agent_assignment(
        &stale,
        "No longer needed",
        &agent_revoke_key(&stale, "No longer needed"),
    ))
    .expect_err("bad version");
    assert!(matches!(bad_version, ItError::Invalid(_)));
    let mut blank = agent_assign();
    blank.id = String::new();
    let blank_id = run(port.revoke_agent_assignment(
        &blank,
        "No longer needed",
        &agent_revoke_key(&blank, "No longer needed"),
    ))
    .expect_err("blank id");
    assert!(matches!(blank_id, ItError::Invalid(_)));
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_agent_revoke_uses_default_unavailable_path() {
    let mock = Mock::sample();
    let assign = agent_assign();
    let err = run(mock.revoke_agent_assignment(&assign, "No longer needed", "valid-key-123"))
        .expect_err("default path must fail");
    assert_eq!(
        err,
        ItError::Invalid("agents are not available on this access path".to_owned())
    );
}

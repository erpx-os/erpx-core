use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_support_product_ui::port::{
    Fut, HttpSupportPort, Incident, IncidentPage, SupportError, SupportPort, Ticket, TicketPage,
};
use erpx_support_product_ui::screens::{
    Pick, error_line, find_incident, find_ticket, incident_rows, pick_incident, pick_ticket,
    retryable, ticket_rows,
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
}

fn ticket(id: &str, title: &str) -> Ticket {
    Ticket {
        id: id.to_owned(),
        title: title.to_owned(),
        issue: "Printer down".to_owned(),
        status: "open".to_owned(),
        due_date: "2026-12-20".to_owned(),
        owner_id: "u1".to_owned(),
        owner_name: "Nok".to_owned(),
        customer_name: String::new(),
        order_number: String::new(),
        resolution: String::new(),
        source_kind: "general".to_owned(),
        version: 2,
        managed: false,
    }
}

fn incident(id: &str, title: &str) -> Incident {
    Incident {
        id: id.to_owned(),
        title: title.to_owned(),
        impact: "Branch offline".to_owned(),
        severity: "high".to_owned(),
        status: "investigating".to_owned(),
        owner_id: "u2".to_owned(),
        due_date: "2026-12-21".to_owned(),
        version: 3,
    }
}

struct Mock {
    tickets: Vec<Ticket>,
    incidents: Vec<Incident>,
    fail: Option<SupportError>,
}

impl Mock {
    fn sample() -> Self {
        let mut first = ticket("t1", "Cannot print");
        first.owner_name = String::new();
        first.status = "in_progress".to_owned();
        Self {
            tickets: vec![first, ticket("t2", "VPN slow")],
            incidents: vec![incident("i1", "Branch outage")],
            fail: None,
        }
    }
}

impl SupportPort for Mock {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        let page = TicketPage {
            items: self.tickets.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        let found = self.tickets.iter().find(|item| item.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        let page = IncidentPage {
            items: self.incidents.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>> {
        let found = self.incidents.iter().find(|item| item.id == id).cloned();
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
fn mock_ticket_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_tickets()).expect("ticket page");
    let rows = ticket_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Cannot print");
    assert_eq!(rows[0].sub, "in_progress · u1");
    assert_eq!(rows[0].tag, "general");
    assert_eq!(pick_ticket(&page, "t2"), Pick::Show("t2".to_owned()));
    assert_eq!(
        pick_ticket(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    let found = run(mock.get_ticket("t2")).expect("ticket read");
    assert_eq!(
        found.map(|item| item.title),
        Some("VPN slow".to_owned())
    );
    let absent = run(mock.get_ticket("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_ticket(&page, "t1").is_some());
}

#[test]
fn mock_incident_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_incidents()).expect("incident page");
    let rows = incident_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Branch outage");
    assert_eq!(rows[0].sub, "high · investigating");
    assert_eq!(rows[0].tag, "2026-12-21");
    assert_eq!(pick_incident(&page, "i1"), Pick::Show("i1".to_owned()));
    assert_eq!(
        pick_incident(&page, "nope"),
        Pick::Missing("nope".to_owned())
    );
    assert!(find_incident(&page, "i1").is_some());
    let found = run(mock.get_incident("i1")).expect("incident read");
    assert_eq!(found.map(|item| item.severity), Some("high".to_owned()));
}

#[test]
fn empty_pages_have_no_rows() {
    let tickets = TicketPage { items: Vec::new() };
    let incidents = IncidentPage { items: Vec::new() };
    assert!(ticket_rows(&tickets).is_empty());
    assert!(incident_rows(&incidents).is_empty());
    assert_eq!(pick_ticket(&tickets, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(
        pick_incident(&incidents, "x"),
        Pick::Missing("x".to_owned())
    );
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&SupportError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&SupportError::Unauthorized));
    assert_eq!(
        error_line(&SupportError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&SupportError::NotFound));
    assert_eq!(
        error_line(&SupportError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&SupportError::Unavailable("down".to_owned())));
    assert!(!retryable(&SupportError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(SupportError::Unavailable("down".to_owned()));
    let err = run(mock.list_tickets()).expect_err("page must fail");
    assert_eq!(err, SupportError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpSupportPort<Rec> {
    HttpSupportPort::new(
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
fn http_list_tickets_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"sources":[],"canCreate":false,"canCreateOrder":false,"ownReportsOnly":false}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_tickets()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support"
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
fn http_list_tickets_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"t1","title":"Cannot print","status":"in_progress","due_date":"2026-12-20","owner_id":"u1","version":2,"updated_at":10,"source_kind":"general","source_record_json":null}],"sources":[]}}"#,
    );
    let port = http(rec);
    let page = run(port.list_tickets()).expect("page");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.id, "t1");
    assert_eq!(item.title, "Cannot print");
    assert_eq!(item.status, "in_progress");
    assert_eq!(item.owner_id, "u1");
    assert_eq!(item.version, 2);
    assert_eq!(item.source_kind, "general");
    assert!(!item.managed);
}

#[test]
fn http_list_incidents_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"i1","title":"Branch outage","impact":"Branch offline","severity":"high","status":"investigating","owner_id":"u2","due_date":"2026-12-21","version":3}],"tickets":[],"canManage":true}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_incidents()).expect("page");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.id, "i1");
    assert_eq!(item.severity, "high");
    assert_eq!(item.impact, "Branch offline");
    assert_eq!(item.version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/incidents"
    );
}

#[test]
fn http_get_ticket_parse_row() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"t1","title":"Cannot print","issue":"Printer down","status":"open","due_date":"2026-12-20","owner_id":"u1","owner_name":"Nok","customer_name":"Acme Co","order_number":"SO-9","resolution":"","source_kind":"sales_order","version":4},"managedInFieldService":false,"canWork":true}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_ticket("t/1")).expect("ticket");
    let item = got.expect("some ticket");
    assert_eq!(item.owner_name, "Nok");
    assert_eq!(item.customer_name, "Acme Co");
    assert_eq!(item.order_number, "SO-9");
    assert_eq!(item.version, 4);
    assert!(!item.managed);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support?id=t%2F1"
    );
}

#[test]
fn http_get_ticket_field_service_is_managed() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"t9","title":"Field visit","status":"open","source_kind":"field_service","version":1},"managedInFieldService":true}}"#,
    );
    let port = http(rec);
    let got = run(port.get_ticket("t9")).expect("ticket");
    let item = got.expect("some ticket");
    assert!(item.managed);
    assert_eq!(item.source_kind, "field_service");
}

#[test]
fn http_get_incident_parse_row() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"i1","title":"Branch outage","impact":"Branch offline","severity":"critical","status":"open","owner_id":"u2","due_date":"2026-12-21","version":5},"canManage":false}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_incident("i1")).expect("incident");
    let item = got.expect("some incident");
    assert_eq!(item.severity, "critical");
    assert_eq!(item.version, 5);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/incidents?id=i1"
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_tickets()).expect_err("must be unauthorized");
    assert_eq!(err, SupportError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_incident("i1")).expect_err("must be unauthorized");
    assert_eq!(err, SupportError::Unauthorized);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_ticket("t9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPORT_INCIDENT_NOT_FOUND","message":"Incident is not available in this scope."}}"#,
    ));
    assert_eq!(run(port.get_incident("i9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_incidents()).expect_err("list 404 must fail");
    assert_eq!(err, SupportError::NotFound);
}

#[test]
fn http_generic_not_found_detail_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_ticket("t9")).expect_err("generic 404 must fail");
    assert_eq!(err, SupportError::NotFound);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_incident("i9")).expect_err("generic 404 must fail");
    assert_eq!(err, SupportError::NotFound);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
    ));
    let err = run(port.get_incident("i9")).expect_err("ticket code on incident route must fail");
    assert_eq!(err, SupportError::NotFound);
}

#[test]
fn http_malformed_ticket_lists_are_unavailable() {
    for body in [
        r#"{"data":{"sources":[]}}"#,
        r#"{"data":{"items":{}}}"#,
        r#"{"data":{"items":"none"}}"#,
        r#"{"data":{"items":[{"title":"no id","status":"open","source_kind":"general","version":1}]}}"#,
        r#"{"data":{"items":[{"id":"","title":"Blank","status":"open","source_kind":"general","version":1}]}}"#,
        r#"{"data":{"items":[{"id":"t1","status":"open","source_kind":"general","version":1}]}}"#,
        r#"{"data":{"items":[{"id":"t1","title":"No status","source_kind":"general","version":1}]}}"#,
        r#"{"data":{"items":[{"id":"t1","title":"No kind","status":"open","version":1}]}}"#,
        r#"{"data":{"items":[{"id":"t1","title":"No version","status":"open","source_kind":"general"}]}}"#,
        r#"{"data":{"items":[{"id":"t1","title":"Bad version","status":"open","source_kind":"general","version":"2"}]}}"#,
        r#"{"data":{"items":[{"id":"t1","title":"Bad owner","status":"open","source_kind":"general","version":1,"owner_id":7}]}}"#,
        r#"{"data":{"items":[{"id":"t1","title":"Good","status":"open","source_kind":"general","version":1},{"title":"no id"}]}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.list_tickets()).expect_err("malformed list must fail");
        assert!(
            matches!(err, SupportError::Unavailable(_)),
            "{body}: {err:?}"
        );
    }
}

#[test]
fn http_malformed_incident_lists_are_unavailable() {
    for body in [
        r#"{"data":{"tickets":[]}}"#,
        r#"{"data":{"items":[{"id":"i1","title":"Outage","status":"open","owner_id":"u2","due_date":"2026-12-21","version":1}]}}"#,
        r#"{"data":{"items":[{"id":"i1","title":"Outage","impact":"Offline","severity":"high","status":"open","owner_id":"u2","version":1}]}}"#,
        r#"{"data":{"items":[{"id":"i1","title":"Outage","impact":"Offline","severity":"high","status":"open","owner_id":"u2","due_date":"2026-12-21"}]}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.list_incidents()).expect_err("malformed list must fail");
        assert!(
            matches!(err, SupportError::Unavailable(_)),
            "{body}: {err:?}"
        );
    }
}

#[test]
fn http_malformed_ticket_detail_is_unavailable_not_none() {
    for body in [
        r#"{"data":{"managedInFieldService":false}}"#,
        r#"{"data":{"row":null,"managedInFieldService":false}}"#,
        r#"{"data":{"row":[],"managedInFieldService":false}}"#,
        r#"{"data":{"row":{"id":"t1","status":"open","source_kind":"general","version":1},"managedInFieldService":false}}"#,
        r#"{"data":{"row":{"id":"t1","title":"X","status":"open","source_kind":"general","version":1}}}"#,
        r#"{"data":{"row":{"id":"t1","title":"X","status":"open","source_kind":"general","version":1},"managedInFieldService":"no"}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_ticket("t1")).expect_err("malformed detail must fail");
        assert!(
            matches!(err, SupportError::Unavailable(_)),
            "{body}: {err:?}"
        );
    }
}

#[test]
fn http_malformed_incident_detail_is_unavailable_not_none() {
    for body in [
        r#"{"data":{"canManage":true}}"#,
        r#"{"data":{"row":"i1"}}"#,
        r#"{"data":{"row":{"id":"i1","title":"Outage","impact":"Offline","severity":"high","status":"open","owner_id":"u2","due_date":"2026-12-21"}}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_incident("i1")).expect_err("malformed detail must fail");
        assert!(
            matches!(err, SupportError::Unavailable(_)),
            "{body}: {err:?}"
        );
    }
}

#[test]
fn http_nullable_ticket_fields_stay_empty_not_malformed() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[{"id":"t1","title":"Triage report","status":"triage","due_date":null,"owner_id":null,"version":1,"source_kind":"general","source_record_json":null}]}}"#,
    ));
    let page = run(port.list_tickets()).expect("page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].due_date, "");
    assert_eq!(page.items[0].owner_id, "");
    let port = http(Rec::new(
        200,
        r#"{"data":{"row":{"id":"t1","title":"Triage report","issue":"Help","status":"triage","due_date":null,"owner_id":null,"owner_name":null,"customer_name":null,"order_number":null,"resolution":null,"source_kind":"general","version":1},"managedInFieldService":false}}"#,
    ));
    let got = run(port.get_ticket("t1")).expect("ticket");
    let item = got.expect("some ticket");
    assert_eq!(item.owner_name, "");
    assert!(!item.managed);
}

#[test]
fn http_denied_and_transport_failures_stay_errors_on_details() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.get_ticket("t1")).expect_err("denied detail must fail");
    assert_eq!(err, SupportError::Unauthorized);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_incident("i1")).expect_err("transport detail must fail");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        500,
        r#"{"error":{"code":"INTERNAL","message":"boom"}}"#,
    ));
    let err = run(port.list_tickets()).expect_err("server error must fail");
    assert_eq!(err, SupportError::Unavailable("boom".to_owned()));
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_incidents()).expect_err("must be unavailable");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"SUPPORT_READ_UNAVAILABLE","message":"The ticket list is unavailable."}}"#,
    ));
    let err = run(port.list_tickets()).expect_err("must be unavailable");
    assert_eq!(
        err,
        SupportError::Unavailable("The ticket list is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpSupportPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_tickets()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        SupportError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_ticket("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        SupportError::Invalid("ticket id is required".to_owned())
    );
    let err = run(port.get_incident("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        SupportError::Invalid("incident id is required".to_owned())
    );
}

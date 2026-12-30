use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_support_product_ui::port::{
    BindEvidence, CreateDeskRequest, CreateIncident, CreatePortalBinding, CreateSession,
    CreateSlaPolicy, CreateTicket, DeskHandler, DeskRequestDetail, DeskRequestItem,
    DeskRequestResult,
    EvidenceItem,
    EvidenceWorkspace, Fut,
    HttpSupportPort, Incident,
    IncidentCandidate, IncidentChangeInput, IncidentDetail, IncidentEvent, IncidentLink,
    IncidentPage, PortalBinding, PortalDecisionInput, PortalRespond, PortalResponse,
    PortalTicket, PortalWorkspace, RevokeEvidence, ServiceTeamCategoryChoice, ServiceTeamInput,
    ServiceTeamMemberChoice, ServiceTeamNodeChoice, ServiceTeamOptions, SessionCapability,
    SessionChangeInput, SessionDetail, SessionHistoryEvent, SlaAcknowledge, SlaAttach,
    SlaCalendar, SlaPolicyChangeInput, SlaPolicySpec, SupportError, SupportPort, SupportSession,
    TeamCoverageRow, TeamHandler, Ticket, TicketChangeInput, TicketDetail, TicketEvent,
    TicketPage, TicketWorkspace,
};
use erpx_support_product_ui::screens::{
    build_bind_evidence, build_desk_request_action, build_portal_decision, build_portal_prepare,
    build_portal_respond,
    build_create_general, build_revoke_evidence, build_service_team_input, case_tickets,
    CASE_DENIED_TEXT, CaseRecord, DESK_CONFLICT_TEXT, DeskRecord, IncidentRecord, PortalList,
    PortalRecord, SessionRecord,
    customer_portal_href, desk_fallback_request, desk_purchase_progress_href,
    desk_request_action_label,
    desk_request_actions, desk_request_conflict,
    desk_request_mutating, desk_tickets, error_line,
    evidence_ready, incident_actions, incident_event_row, incident_rows, is_case_ticket,
    is_desk_ticket, key_plan, portal_actions, portal_ready, portal_row, retryable,
    same_create_desk_request, same_create_sla_policy, same_incident_create, same_portal_decision,
    same_portal_prepare, same_portal_respond, same_service_team_input, same_session_create,
    service_team_ready, service_team_row, ticket_actions, ticket_event_row, ticket_key_plan,
    KeyPlan, TicketKeyPlan, ticket_rows,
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

fn kind_ticket(id: &str, title: &str, source_kind: &str) -> Ticket {
    let mut found = ticket(id, title);
    found.source_kind = source_kind.to_owned();
    found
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

    fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
        let workspace = TicketWorkspace {
            items: self.tickets.clone(),
            can_create: false,
            can_create_order: false,
            own_reports_only: false,
            sources: Vec::new(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(workspace),
            }
        })
    }
}

struct Bare;

impl SupportPort for Bare {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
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
    let found = run(mock.get_ticket("t2")).expect("ticket read");
    assert_eq!(
        found.map(|item| item.title),
        Some("VPN slow".to_owned())
    );
    let absent = run(mock.get_ticket("gone")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn desk_and_case_partition_is_disjoint_and_exhaustive() {
    let items = vec![
        kind_ticket("t1", "Printer down", "general"),
        kind_ticket("t2", "Order broken", "sales_order"),
        kind_ticket("t3", "POS offline", "pos_sale"),
        kind_ticket("t4", "VPN slow", "general"),
        kind_ticket("t5", "Visit done", "field_service"),
    ];
    let desk = desk_tickets(&items);
    let cases = case_tickets(&items);
    let desk_ids: Vec<&str> = desk.iter().map(|ticket| ticket.id.as_str()).collect();
    let case_ids: Vec<&str> = cases.iter().map(|ticket| ticket.id.as_str()).collect();
    assert_eq!(desk_ids, vec!["t1", "t4"]);
    assert_eq!(case_ids, vec!["t2", "t3", "t5"]);
    assert_eq!(desk.len() + cases.len(), items.len());
    assert!(desk.iter().all(is_desk_ticket));
    assert!(cases.iter().all(is_case_ticket));
    assert!(is_desk_ticket(&items[0]));
    assert!(!is_case_ticket(&items[0]));
    assert!(is_case_ticket(&items[1]));
    assert!(!is_desk_ticket(&items[1]));
}

#[test]
fn desk_workspace_read_returns_only_general_tickets() {
    let mock = Mock {
        tickets: vec![
            kind_ticket("t1", "Printer down", "general"),
            kind_ticket("t2", "Order broken", "sales_order"),
        ],
        incidents: Vec::new(),
        fail: None,
    };
    let workspace = run(mock.ticket_workspace()).expect("ticket workspace");
    let desk = desk_tickets(&workspace.items);
    assert_eq!(desk.len(), 1);
    assert_eq!(desk[0].id, "t1");
    assert_eq!(desk[0].source_kind, "general");
}

#[test]
fn case_workspace_read_returns_only_customer_cases() {
    let mock = Mock {
        tickets: vec![
            kind_ticket("t1", "Printer down", "general"),
            kind_ticket("t2", "Order broken", "sales_order"),
            kind_ticket("t3", "Till offline", "pos_sale"),
        ],
        incidents: Vec::new(),
        fail: None,
    };
    let workspace = run(mock.ticket_workspace()).expect("ticket workspace");
    let cases = case_tickets(&workspace.items);
    let ids: Vec<&str> = cases.iter().map(|ticket| ticket.id.as_str()).collect();
    assert_eq!(ids, vec!["t2", "t3"]);
    assert!(cases.iter().all(|ticket| ticket.source_kind != "general"));
}

#[test]
fn empty_workspace_partitions_to_empty_desk_and_cases() {
    let mock = Mock {
        tickets: Vec::new(),
        incidents: Vec::new(),
        fail: None,
    };
    let workspace = run(mock.ticket_workspace()).expect("ticket workspace");
    assert!(desk_tickets(&workspace.items).is_empty());
    assert!(case_tickets(&workspace.items).is_empty());
    assert!(ticket_rows(&TicketPage { items: desk_tickets(&workspace.items) }).is_empty());
}

#[test]
fn denied_workspace_stays_denied_for_both_destinations() {
    let denied = Mock {
        tickets: vec![ticket("t1", "Cannot print")],
        incidents: Vec::new(),
        fail: Some(SupportError::Denied("No access".to_owned())),
    };
    let error = run(denied.ticket_workspace()).expect_err("denied workspace");
    assert_eq!(error_line(&error), "No access");
    assert!(!retryable(&error));
    let anonymous = Mock {
        tickets: vec![ticket("t1", "Cannot print")],
        incidents: Vec::new(),
        fail: Some(SupportError::Unauthorized),
    };
    let error = run(anonymous.ticket_workspace()).expect_err("unauthorized workspace");
    assert!(error_line(&error).contains("Sign-in required"));
    assert!(retryable(&error));
}

#[test]
fn http_workspace_mixed_source_kinds_partition_by_destination() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"t1","title":"Printer down","issue":"No paper","status":"triage","due_date":"","owner_id":"","owner_name":"","customer_name":"","order_number":"","resolution":"","source_kind":"general","version":1,"updated_at":10,"source_record_json":null},{"id":"t2","title":"Order broken","issue":"Item damaged","status":"open","due_date":"2026-12-20","owner_id":"u1","owner_name":"Nok","customer_name":"Acme Co","order_number":"SO-9","resolution":"","source_kind":"sales_order","version":2,"updated_at":11,"source_record_json":null}],"sources":[],"canCreate":true,"canCreateOrder":true,"ownReportsOnly":false}}"#,
    );
    let port = http(rec.clone());
    let workspace = run(port.ticket_workspace()).expect("ticket workspace");
    assert_eq!(workspace.items.len(), 2);
    let desk = desk_tickets(&workspace.items);
    let cases = case_tickets(&workspace.items);
    assert_eq!(desk.len(), 1);
    assert_eq!(desk[0].id, "t1");
    assert_eq!(cases.len(), 1);
    assert_eq!(cases[0].id, "t2");
    assert!(workspace.can_create);
    assert!(workspace.can_create_order);
    assert!(!workspace.own_reports_only);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support"
    );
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
    let found = run(mock.get_incident("i1")).expect("incident read");
    assert_eq!(found.map(|item| item.severity), Some("high".to_owned()));
    let absent = run(mock.get_incident("nope")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn empty_pages_have_no_rows() {
    let tickets = TicketPage { items: Vec::new() };
    let incidents = IncidentPage { items: Vec::new() };
    assert!(ticket_rows(&tickets).is_empty());
    assert!(incident_rows(&incidents).is_empty());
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
    assert_eq!(
        error_line(&SupportError::Denied(
            "Your selected role does not grant this permission.".to_owned()
        )),
        "Your selected role does not grant this permission."
    );
    assert_eq!(
        error_line(&SupportError::Denied(String::new())),
        "Permission denied."
    );
    assert!(!retryable(&SupportError::Denied("no".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(SupportError::Unavailable("down".to_owned()));
    let err = run(mock.list_tickets()).expect_err("page must fail");
    assert_eq!(err, SupportError::Unavailable("down".to_owned()));
}

#[test]
fn port_defaults_fail_closed_without_fabricated_detail() {
    let mock = Bare;
    let err = run(mock.ticket_workspace()).expect_err("workspace must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("ticket workspace is unavailable in this port".to_owned())
    );
    let err = run(mock.get_ticket_detail("t1")).expect_err("detail must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("ticket detail is unavailable in this port".to_owned())
    );
    let err = run(mock.incident_workspace()).expect_err("workspace must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("incident workspace is unavailable in this port".to_owned())
    );
    let err = run(mock.get_incident_detail("i1")).expect_err("detail must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("incident detail is unavailable in this port".to_owned())
    );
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
    let body = r#"{"data":{"row":{"id":"t/1","title":"Cannot print","issue":"Printer down","status":"open","due_date":"2026-12-20","owner_id":"u1","owner_name":"Nok","customer_name":"Acme Co","order_number":"SO-9","resolution":"","source_kind":"sales_order","version":4},"managedInFieldService":false,"canWork":true}}"#;
    let rec = Rec::new(200, body);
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
    let foreign = body.replace(r#""id":"t/1""#, r#""id":"t2""#);
    let err = run(http(Rec::new(200, &foreign)).get_ticket("t/1"))
        .expect_err("reply for another ticket must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "foreign ticket reply: {err:?}"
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
fn http_unauthorized_and_denied_map_distinctly() {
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
    let err = run(port.get_incident("i1")).expect_err("must be denied");
    assert_eq!(err, SupportError::Denied("No access".to_owned()));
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
    assert_eq!(
        err,
        SupportError::Denied(
            "Your selected role does not grant this permission.".to_owned()
        )
    );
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

#[test]
fn http_get_ticket_detail_parse_row_and_request() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"t/1","title":"Cannot print","issue":"Printer down","status":"open","due_date":"2026-12-20","owner_id":"u1","owner_name":"Nok","customer_name":"Acme Co","order_number":"SO-9","resolution":"","source_kind":"sales_order","version":4},"managedInFieldService":false,"canWork":true,"canManage":true,"canReport":false,"canConfirm":true,"canReopen":true,"slaClock":{"state":"running"},"slaPolicies":[{"id":"p1","name":"Standard","version":2}],"recipients":[{"id":"u2","name":"Mali"}],"notes":[{"id":"n1","version":1,"channel":"phone","occurred_at":10,"body":"Customer called"}],"history":[{"id":"h1","version":4,"action":"start","status":"in_progress","reason":"Accepted"}]}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_ticket_detail("t/1")).expect("ticket detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.ticket.id, "t/1");
    assert_eq!(detail.ticket.version, 4);
    assert!(detail.can_work);
    assert!(detail.can_manage);
    assert!(!detail.can_report);
    assert!(detail.can_confirm);
    assert!(detail.can_reopen);
    assert!(detail.has_sla_clock);
    assert_eq!(detail.sla_policies.len(), 1);
    assert_eq!(detail.sla_policies[0].id, "p1");
    assert_eq!(detail.recipients.len(), 1);
    assert_eq!(detail.recipients[0].name, "Mali");
    assert_eq!(detail.notes.len(), 1);
    assert_eq!(detail.notes[0].id, "n1");
    assert_eq!(detail.notes[0].body, "Customer called");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support?id=t%2F1"
    );
}

#[test]
fn http_ticket_detail_error_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_ticket_detail("t9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_ticket_detail("t9")).expect_err("generic 404 must fail");
    assert_eq!(err, SupportError::NotFound);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.get_ticket_detail("t1")).expect_err("denied detail must fail");
    assert_eq!(
        err,
        SupportError::Denied(
            "Your selected role does not grant this permission.".to_owned()
        )
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_ticket_detail("t1")).expect_err("transport detail must fail");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"managedInFieldService":false}}"#));
    let err = run(port.get_ticket_detail("t1")).expect_err("malformed detail must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "malformed detail: {err:?}"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"t1","title":"Printer down","issue":"Branch printer is down","status":"in_progress","source_kind":"general","version":3},"managedInFieldService":false,"canWork":true,"canManage":false,"canReport":false,"canConfirm":false,"canReopen":false,"recipients":[],"notes":[],"slaPolicies":[]}}"#,
    );
    let err = run(http(rec.clone()).get_ticket_detail("t/1"))
        .expect_err("reply for another ticket must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "mismatched ticket reply: {err:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support?id=t%2F1"
    );
}

#[test]
fn http_get_incident_detail_parse_row_and_request() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"i/1","title":"Branch outage","impact":"Branch offline","severity":"critical","status":"investigating","owner_id":"u2","due_date":"2026-12-21","version":5,"root_cause":"Power cut","mitigation":"Generator started","mitigated_by":"u2"},"links":[{"id":"t1","title":"Cannot print","status":"open","version":4}],"recipients":[{"id":"u3","name":"Ana"}],"candidates":[{"id":"t2","title":"VPN slow","version":1}],"history":[{"id":"h1","version":5,"action":"mitigate","reason":"Generator on"}],"canManage":true,"canWork":true,"canReview":false,"canReopen":true}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_incident_detail("i/1")).expect("incident detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.incident.id, "i/1");
    assert_eq!(detail.incident.severity, "critical");
    assert_eq!(detail.root_cause, "Power cut");
    assert_eq!(detail.mitigation, "Generator started");
    assert_eq!(detail.mitigated_by, "u2");
    assert_eq!(detail.links.len(), 1);
    assert_eq!(detail.links[0].id, "t1");
    assert_eq!(detail.recipients.len(), 1);
    assert_eq!(detail.candidates.len(), 1);
    assert_eq!(detail.candidates[0].id, "t2");
    assert!(detail.can_manage);
    assert!(detail.can_work);
    assert!(!detail.can_review);
    assert!(detail.can_reopen);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/incidents?id=i%2F1"
    );
}

#[test]
fn http_incident_detail_error_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPORT_INCIDENT_NOT_FOUND","message":"Incident is not available in this scope."}}"#,
    ));
    assert_eq!(run(port.get_incident_detail("i9")).expect("read"), None);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.get_incident_detail("i1")).expect_err("denied detail must fail");
    assert_eq!(
        err,
        SupportError::Denied(
            "Your selected role does not grant this permission.".to_owned()
        )
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_incident_detail("i1")).expect_err("transport detail must fail");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"canManage":true}}"#));
    let err = run(port.get_incident_detail("i1")).expect_err("malformed detail must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "malformed detail: {err:?}"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"i1","title":"Branch outage","impact":"Branch offline","severity":"critical","status":"investigating","owner_id":"u2","due_date":"2026-12-21","version":5,"root_cause":"Power cut","mitigation":"Generator started","mitigated_by":"u2"},"links":[{"id":"t1","title":"Cannot print","status":"open","version":4}],"recipients":[{"id":"u3","name":"Ana"}],"candidates":[{"id":"t2","title":"VPN slow","version":1}],"history":[{"id":"h1","version":5,"action":"mitigate","reason":"Generator on"}],"canManage":true,"canWork":true,"canReview":false,"canReopen":true}}"#,
    );
    let err = run(http(rec.clone()).get_incident_detail("i/1"))
        .expect_err("reply for another incident must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "mismatched incident reply: {err:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/incidents?id=i%2F1"
    );
}

#[test]
fn http_ticket_workspace_parse_and_request() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"t1","title":"Cannot print","issue":"Printer down","status":"open","due_date":"2026-12-20","owner_id":"u1","owner_name":"Nok","customer_name":"Acme Co","order_number":"SO-9","resolution":"","source_kind":"general","version":2,"updated_at":10,"source_record_json":null}],"sources":[{"id":"o1","number":"SO-9","version":3,"customer_name":"Acme Co"}],"canCreate":true,"canCreateOrder":false,"ownReportsOnly":true}}"#,
    );
    let port = http(rec.clone());
    let workspace = run(port.ticket_workspace()).expect("ticket workspace");
    assert_eq!(workspace.items.len(), 1);
    assert_eq!(workspace.items[0].id, "t1");
    assert_eq!(workspace.sources.len(), 1);
    assert_eq!(workspace.sources[0].number, "SO-9");
    assert_eq!(workspace.sources[0].version, 3);
    assert!(workspace.can_create);
    assert!(!workspace.can_create_order);
    assert!(workspace.own_reports_only);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support"
    );
}

#[test]
fn http_incident_workspace_parse_and_request() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"i1","title":"Branch outage","impact":"Branch offline","severity":"high","status":"investigating","owner_id":"u2","due_date":"2026-12-21","version":3}],"tickets":[{"id":"t1","title":"Cannot print","version":4,"status":"open"}],"canManage":true}}"#,
    );
    let port = http(rec.clone());
    let workspace = run(port.incident_workspace()).expect("incident workspace");
    assert_eq!(workspace.items.len(), 1);
    assert_eq!(workspace.items[0].id, "i1");
    assert_eq!(workspace.tickets.len(), 1);
    assert_eq!(workspace.tickets[0].id, "t1");
    assert!(workspace.can_manage);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/incidents"
    );
}

const SESSION_ROW: &str = r#"{"id":"s1","ticket_id":"t1","ticket_version":4,"title":"Cannot print","order_number":"SO-9","customer_name":"Acme Co","requested_for":"u2","requested_for_name":"Mali","reason":"Diagnose printer","status":"pending","effective_status":"pending","created_by":"u1","reviewed_by":"","expires_at":999,"version":2,"canReview":true,"canManage":false,"canApprove":true,"canIssueCapability":false}"#;

#[test]
fn http_session_workspace_parse_and_request() {
    let body = format!(
        r#"{{"data":{{"actorId":"u9","rows":[{SESSION_ROW}],"tickets":[{{"id":"t1","title":"Cannot print","version":4}}]}}}}"#
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let workspace = run(port.session_workspace()).expect("session workspace");
    assert_eq!(workspace.actor_id, "u9");
    assert_eq!(workspace.items.len(), 1);
    assert_eq!(workspace.items[0].id, "s1");
    assert_eq!(workspace.items[0].ticket_id, "t1");
    assert_eq!(workspace.items[0].status, "pending");
    assert!(workspace.items[0].can_review);
    assert!(workspace.items[0].can_approve);
    assert_eq!(workspace.tickets.len(), 1);
    assert_eq!(workspace.tickets[0].id, "t1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/sessions"
    );
}

#[test]
fn http_get_session_detail_parse_row_and_request() {
    let row = SESSION_ROW.replace("\"id\":\"s1\"", "\"id\":\"s/1\"");
    let body = format!(
        r#"{{"data":{{"row":{row},"capabilities":[{{"id":"c1","code":"customer_order_context","status":"active","reason":"View order","issued_by":"u1","version":1}}],"history":[{{"id":"h1","version":2,"action":"approve","reason":"Confirmed","status":"approved"}}]}}}}"#
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let got = run(port.get_session_detail("s/1")).expect("session detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.session.id, "s/1");
    assert_eq!(detail.session.version, 2);
    assert_eq!(detail.capabilities.len(), 1);
    assert_eq!(detail.capabilities[0].code, "customer_order_context");
    assert_eq!(detail.capabilities[0].status, "active");
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.history[0].action, "approve");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/sessions?id=s%2F1"
    );
}

#[test]
fn http_session_detail_error_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPORT_SESSION_NOT_FOUND","message":"Support session not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_session_detail("s9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_session_detail("s9")).expect_err("generic 404 must fail");
    assert_eq!(err, SupportError::NotFound);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.get_session_detail("s1")).expect_err("denied detail must fail");
    assert_eq!(
        err,
        SupportError::Denied(
            "Your selected role does not grant this permission.".to_owned()
        )
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_session_detail("s1")).expect_err("transport detail must fail");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_session_detail("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        SupportError::Invalid("session id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, r#"{"data":{"capabilities":[],"history":[]}}"#));
    let err = run(port.get_session_detail("s1")).expect_err("malformed detail must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "malformed detail: {err:?}"
    );
    let body = format!(
        r#"{{"data":{{"row":{SESSION_ROW},"capabilities":[{{"id":"c1","code":"customer_order_context","status":"active","reason":"View order","issued_by":"u1","version":1}}],"history":[{{"id":"h1","version":2,"action":"approve","reason":"Confirmed","status":"approved"}}]}}}}"#
    );
    let rec = Rec::new(200, &body);
    let err = run(http(rec.clone()).get_session_detail("s/1"))
        .expect_err("reply for another session must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "mismatched session reply: {err:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/sessions?id=s%2F1"
    );
}

#[test]
fn http_sla_workspace_parse_and_request() {
    let rec = Rec::new(
        200,
        r#"{"data":{"canManage":true,"canCreate":false,"now":123,"policies":[{"id":"p1","name":"Standard","version":2,"status":"draft","createdBy":"u1","canApprove":true,"policy":{"targetMinutes":60,"pauseWhileWaiting":true,"calendar":{"timezone":"Asia/Bangkok","weekdays":[1,2,3,4,5],"opensAtMinute":540,"closesAtMinute":1020,"holidays":["2026-12-25"]}}}],"alerts":[{"id":"a1","ticket_id":"t1","title":"Cannot print","breached_at":77,"version":1,"acknowledged_by":"","reason":"","recipients":2,"can_ack":1}],"items":[{"id":"t1","title":"Cannot print","status":"open","ownerId":"u1","policyId":"p1","policyVersion":2,"clock":{"state":"running","dueAt":555,"breachedAt":null}}]}}"#,
    );
    let port = http(rec.clone());
    let workspace = run(port.sla_workspace()).expect("sla workspace");
    assert!(workspace.can_manage);
    assert!(!workspace.can_create);
    assert_eq!(workspace.now, 123);
    assert_eq!(workspace.policies.len(), 1);
    assert_eq!(workspace.policies[0].id, "p1");
    assert_eq!(workspace.policies[0].status, "draft");
    assert!(workspace.policies[0].can_approve);
    assert_eq!(workspace.policies[0].spec.target_minutes, 60);
    assert!(workspace.policies[0].spec.pause_while_waiting);
    assert_eq!(workspace.policies[0].spec.calendar.timezone, "Asia/Bangkok");
    assert_eq!(workspace.policies[0].spec.calendar.weekdays.len(), 5);
    assert_eq!(workspace.policies[0].spec.calendar.holidays.len(), 1);
    assert_eq!(workspace.alerts.len(), 1);
    assert_eq!(workspace.alerts[0].ticket_id, "t1");
    assert!(workspace.alerts[0].can_ack);
    assert_eq!(workspace.alerts[0].recipients, 2);
    assert_eq!(workspace.items.len(), 1);
    assert_eq!(workspace.items[0].policy_id, "p1");
    assert_eq!(workspace.items[0].clock_state, "running");
    assert_eq!(workspace.items[0].due_at, Some(555));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/sla"
    );
}

#[test]
fn http_sla_workspace_error_semantics() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.sla_workspace()).expect_err("denied workspace must fail");
    assert_eq!(
        err,
        SupportError::Denied(
            "Your selected role does not grant this permission.".to_owned()
        )
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.sla_workspace()).expect_err("transport workspace must fail");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_desk_request_options_parse_and_scoped_request() {
    let rec = Rec::new(
        200,
        r#"{"data":{"kind":"service_request","options":{"nodes":[{"id":"b1","kind":"branch","display_name":"Bangkok","branch_id":null},{"id":"b2","kind":"branch","display_name":"Chiang Mai","branch_id":null},{"id":"d1","kind":"department","display_name":"Engineering","branch_id":"b2"}],"branchId":"b2","departmentId":"d1","companyId":"co1","currency":"THB"}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let options = run(port.desk_request_options()).expect("desk options");
    assert_eq!(options.nodes.len(), 3);
    assert_eq!(options.nodes[0].id, "b1");
    assert_eq!(options.nodes[0].kind, "branch");
    assert_eq!(options.nodes[0].display_name, "Bangkok");
    assert!(options.nodes[0].branch_id.is_none());
    assert!(options.nodes[1].branch_id.is_none());
    assert_eq!(options.nodes[2].id, "d1");
    assert_eq!(options.nodes[2].kind, "department");
    assert_eq!(options.nodes[2].branch_id.as_deref(), Some("b2"));
    assert_eq!(options.branch_id.as_deref(), Some("b2"));
    assert_eq!(options.department_id.as_deref(), Some("d1"));
    assert_eq!(options.currency, "THB");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/work/intake?kind=service_request"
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
fn http_desk_request_options_error_semantics() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.desk_request_options()).expect_err("denied options must fail");
    assert_eq!(
        err,
        SupportError::Denied(
            "Your selected role does not grant this permission.".to_owned()
        )
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.desk_request_options()).expect_err("missing intake must fail");
    assert_eq!(err, SupportError::NotFound);
    let port = http(Rec::down("connection refused"));
    let err = run(port.desk_request_options()).expect_err("transport options must fail");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    for body in [
        r#"{"data":{"kind":"service_request","options":{"nodes":{},"branchId":"b2","departmentId":"d1","currency":"THB"}}}"#,
        r#"{"data":{"kind":"service_request","options":{"nodes":[{"id":"","kind":"branch","display_name":"Bangkok","branch_id":null}],"currency":"THB"}}}"#,
        r#"{"data":{"kind":"service_request","options":{"nodes":[],"branchId":7,"currency":"THB"}}}"#,
        r#"{"data":{"kind":"service_request","options":{"nodes":[],"branchId":"b2","currency":7}}}"#,
        r#"{"data":{"kind":"service_request","options":[]}}"#,
    ] {
        let err = run(http(Rec::new(200, body)).desk_request_options())
            .expect_err("malformed options must fail");
        assert!(
            matches!(err, SupportError::Unavailable(_)),
            "malformed options: {err:?}"
        );
    }
}

#[test]
fn http_list_order_recipients_parse_and_request() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"u2","name":"Mali"},{"id":"u3","name":"Ana"}]}"#,
    );
    let port = http(rec.clone());
    let recipients = run(port.list_order_recipients("o/1")).expect("recipients");
    assert_eq!(recipients.len(), 2);
    assert_eq!(recipients[0].id, "u2");
    assert_eq!(recipients[1].name, "Ana");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support?order_id=o%2F1"
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.list_order_recipients("")).expect_err("empty order must fail");
    assert_eq!(
        err,
        SupportError::Invalid("order id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_order_recipients("o1")).expect_err("transport must fail");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn css_uses_horizon_pulse_tokens() {
    let css = include_str!("../src/support.css");
    for token in [
        "--ui-font-sans",
        "--ui-ink-strong",
        "--ui-muted",
        "--ui-card",
        "--ui-line",
        "--ui-line-strong",
        "--ui-brand",
        "--ui-brand-strong",
        "--ui-brand-soft",
        "--ui-on-brand",
        "--ui-red",
        "--ui-radius-lg",
        "--ui-radius-md",
        "--ui-control-height",
        "--ui-motion-fast",
        "--ui-ease-standard",
    ] {
        assert!(css.contains(token), "missing token {token}");
    }
    for hex in [
        "#17202b", "#62748a", "#d8e0ea", "#e6ecf2", "#b9cbdf", "#1d5fb8", "#b3261e",
        "#eef4fc",
    ] {
        assert!(
            css.contains("var(--ui-"),
            "hex {hex} has no token fallback context"
        );
        assert!(!css.contains(&format!(":{hex}")), "bare hex {hex} after colon");
        assert!(!css.contains(&format!(" {hex}")), "bare hex {hex} after space");
    }
}

#[test]
fn css_keyboard_focus_and_reduced_motion_hold() {
    let css = include_str!("../src/support.css");
    assert!(css.contains(":focus-visible"));
    assert!(css.contains(".sup-input:focus-visible"));
    assert!(css.contains(".sup-row:focus-visible"));
    assert!(css.contains(".sup-btn:focus-visible"));
    assert!(css.contains(".sup-action:focus-visible"));
    assert!(css.contains(".sup-check:focus-visible"));
    assert!(css.contains("@media (prefers-reduced-motion: reduce)"));
    assert!(css.contains("transition:none"));
    assert!(css.contains("animation:none"));
}

fn ticket_detail(status: &str) -> TicketDetail {
    let mut item = ticket("t1", "Cannot print");
    item.status = status.to_owned();
    TicketDetail {
        ticket: item,
        can_work: true,
        can_manage: true,
        can_report: false,
        can_confirm: true,
        can_reopen: true,
        has_sla_clock: false,
        sla_policies: Vec::new(),
        recipients: Vec::new(),
        notes: Vec::new(),
    }
}

#[test]
fn ticket_cancel_only_offered_where_server_allows_it() {
    for status in ["triage", "open"] {
        let actions = ticket_actions(&ticket_detail(status));
        let cancel = actions
            .iter()
            .find(|act| act.action == "cancel")
            .expect("cancel offered");
        assert!(cancel.ready, "{status} cancel must be ready for a manager");
    }
    for status in ["in_progress", "waiting_customer", "resolved", "closed", "cancelled"] {
        let actions = ticket_actions(&ticket_detail(status));
        assert!(
            actions.iter().all(|act| act.action != "cancel"),
            "{status} must not offer cancel"
        );
    }
}

fn incident_detail(status: &str) -> IncidentDetail {
    let mut item = incident("i1", "Branch outage");
    item.status = status.to_owned();
    IncidentDetail {
        incident: item,
        root_cause: String::new(),
        mitigation: String::new(),
        mitigated_by: String::new(),
        links: vec![
            IncidentLink {
                id: "t1".to_owned(),
                title: "Cannot print".to_owned(),
                status: "open".to_owned(),
                version: 2,
            },
            IncidentLink {
                id: "t2".to_owned(),
                title: "VPN slow".to_owned(),
                status: "open".to_owned(),
                version: 1,
            },
        ],
        recipients: Vec::new(),
        candidates: vec![IncidentCandidate {
            id: "t3".to_owned(),
            title: "Card payments delayed".to_owned(),
            version: 1,
        }],
        can_manage: true,
        can_work: true,
        can_review: true,
        can_reopen: true,
    }
}

#[test]
fn incident_link_actions_follow_server_non_terminal_states() {
    for status in ["open", "investigating", "mitigated"] {
        let actions = incident_actions(&incident_detail(status));
        for wanted in ["link", "unlink"] {
            let act = actions
                .iter()
                .find(|item| item.action == wanted)
                .unwrap_or_else(|| panic!("{status} must offer {wanted}"));
            assert!(act.ready, "{status} {wanted} must be ready for a manager");
        }
    }
    for status in ["closed", "cancelled"] {
        let actions = incident_actions(&incident_detail(status));
        assert!(
            actions
                .iter()
                .all(|act| act.action != "link" && act.action != "unlink"),
            "{status} must not offer link or unlink"
        );
    }
}

const EVIDENCE_BODY: &str = r#"{"data":{"items":[{"id":"a1","original_name":"printer.jpg","media_type":"image/jpeg","bytes":2048,"checksum_sha256":"abc","created_at":10,"created_by":"u1","revoked_at":null,"legal_hold":0},{"id":"a2","original_name":"receipt.pdf","media_type":"application/pdf","bytes":99,"checksum_sha256":"def","created_at":11,"created_by":"u1","revoked_at":55,"legal_hold":1}],"canChange":true,"canShare":false}}"#;

#[test]
fn http_evidence_workspace_parse_and_request() {
    let rec = Rec::new(200, EVIDENCE_BODY);
    let port = http(rec.clone());
    let workspace = run(port.evidence_workspace("t/1")).expect("evidence workspace");
    assert!(workspace.can_change);
    assert!(!workspace.can_share);
    assert_eq!(workspace.items.len(), 2);
    let first = &workspace.items[0];
    assert_eq!(first.id, "a1");
    assert_eq!(first.original_name, "printer.jpg");
    assert_eq!(first.bytes, 2048);
    assert_eq!(first.revoked_at, None);
    assert!(!first.legal_hold);
    let second = &workspace.items[1];
    assert_eq!(second.revoked_at, Some(55));
    assert!(second.legal_hold);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/evidence?id=t%2F1"
    );
}

#[test]
fn http_evidence_workspace_error_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
    ));
    let err = run(port.evidence_workspace("t9")).expect_err("missing ticket must fail");
    assert_eq!(err, SupportError::NotFound);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.evidence_workspace("t1")).expect_err("denied evidence must fail");
    assert_eq!(err, SupportError::Denied("No access".to_owned()));
    let port = http(Rec::down("connection refused"));
    let err = run(port.evidence_workspace("t1")).expect_err("transport evidence must fail");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    let rec = Rec::new(200, EVIDENCE_BODY);
    let port = http(rec.clone());
    let err = run(port.evidence_workspace("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        SupportError::Invalid("ticket id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    for body in [
        r#"{"data":{"canChange":true,"canShare":false}}"#,
        r#"{"data":{"items":{},"canChange":true,"canShare":false}}"#,
        r#"{"data":{"items":[{"original_name":"x"}],"canChange":true,"canShare":false}}"#,
        r#"{"data":{"items":[{"id":"","original_name":"x"}],"canChange":true,"canShare":false}}"#,
        r#"{"data":{"items":[{"id":"a1","legal_hold":"yes"}],"canChange":true,"canShare":false}}"#,
        r#"{"data":{"items":[{"id":"a1","revoked_at":"soon"}],"canChange":true,"canShare":false}}"#,
        r#"{"data":{"items":[],"canChange":"yes","canShare":false}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.evidence_workspace("t1")).expect_err("malformed evidence must fail");
        assert!(
            matches!(err, SupportError::Unavailable(_)),
            "{body}: {err:?}"
        );
    }
}

#[test]
fn http_bind_evidence_request_and_result() {
    let rec = Rec::new(200, r#"{"data":{"id":"t1","version":5}}"#);
    let port = http(rec.clone());
    let input = BindEvidence {
        expected_version: 4,
        attachment_set_ids: vec!["set1".to_owned()],
        reason: "Printer photo evidence".to_owned(),
    };
    let done = run(port.bind_evidence_with_key("t1", &input, "support-evidence-bind-001"))
        .expect("bind evidence");
    assert_eq!(done.id, "t1");
    assert_eq!(done.version, 5);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST {"), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""action":"bind-evidence""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""id":"t1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""expectedVersion":4"#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""attachmentSetIds":["set1"]"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""reason":"Printer photo evidence""#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/evidence"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("support-evidence-bind-001")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_revoke_evidence_request_and_result() {
    let rec = Rec::new(200, r#"{"data":{"id":"t1","version":5}}"#);
    let port = http(rec.clone());
    let input = RevokeEvidence {
        expected_version: 4,
        attachment_id: "a1".to_owned(),
        reason: "Wrong file attached".to_owned(),
    };
    let done = run(port.revoke_evidence_with_key("t1", &input, "support-evidence-revoke-001"))
        .expect("revoke evidence");
    assert_eq!(done.id, "t1");
    assert_eq!(done.version, 5);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"revoke-evidence""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""attachmentId":"a1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""expectedVersion":4"#), "{}", calls[0].0);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("support-evidence-revoke-001")
    );
}

#[test]
fn http_evidence_write_validation_and_conflicts_stay_local() {
    let rec = Rec::new(200, r#"{"data":{"id":"t1","version":5}}"#);
    let port = http(rec.clone());
    let bind = BindEvidence {
        expected_version: 4,
        attachment_set_ids: vec!["set1".to_owned()],
        reason: "Printer photo evidence".to_owned(),
    };
    let err = run(port.bind_evidence_with_key("t1", &bind, "short"))
        .expect_err("bad key must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let no_set = BindEvidence {
        attachment_set_ids: Vec::new(),
        ..bind.clone()
    };
    let err = run(port.bind_evidence_with_key("t1", &no_set, "support-evidence-bind-001"))
        .expect_err("missing set must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let two_sets = BindEvidence {
        attachment_set_ids: vec!["set1".to_owned(), "set2".to_owned()],
        ..bind.clone()
    };
    let err = run(port.bind_evidence_with_key("t1", &two_sets, "support-evidence-bind-001"))
        .expect_err("two sets must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let short_reason = BindEvidence {
        reason: "no".to_owned(),
        ..bind
    };
    let err = run(port.bind_evidence_with_key("t1", &short_reason, "support-evidence-bind-001"))
        .expect_err("short reason must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let revoke = RevokeEvidence {
        expected_version: 4,
        attachment_id: String::new(),
        reason: "Wrong file attached".to_owned(),
    };
    let err = run(port.revoke_evidence_with_key("t1", &revoke, "support-evidence-revoke-001"))
        .expect_err("empty attachment must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid writes must not be sent");
    let port = http(Rec::new(200, r#"{"data":{"id":"t1","version":9}}"#));
    let input = BindEvidence {
        expected_version: 4,
        attachment_set_ids: vec!["set1".to_owned()],
        reason: "Printer photo evidence".to_owned(),
    };
    let err = run(port.bind_evidence_with_key("t1", &input, "support-evidence-bind-001"))
        .expect_err("unbound result must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "mismatched result: {err:?}"
    );
    let port = http(Rec::new(
        409,
        r#"{"error":{"code":"SUPPORT_EVIDENCE_CHANGED","message":"The case changed before evidence was bound."}}"#,
    ));
    let err = run(port.bind_evidence_with_key("t1", &input, "support-evidence-bind-001"))
        .expect_err("conflict must fail");
    assert_eq!(
        err,
        SupportError::Conflict("The case changed before evidence was bound.".to_owned())
    );
}

fn evidence_item(id: &str, revoked_at: Option<i64>, legal_hold: bool) -> EvidenceItem {
    EvidenceItem {
        id: id.to_owned(),
        original_name: format!("{id}.jpg"),
        media_type: "image/jpeg".to_owned(),
        bytes: 10,
        checksum_sha256: String::new(),
        created_at: 1,
        created_by: "u1".to_owned(),
        revoked_at,
        legal_hold,
    }
}

fn evidence_workspace(can_change: bool) -> EvidenceWorkspace {
    EvidenceWorkspace {
        items: vec![
            evidence_item("a1", None, false),
            evidence_item("a2", Some(55), false),
            evidence_item("a3", None, true),
        ],
        can_change,
        can_share: false,
    }
}

#[test]
fn evidence_builders_follow_role_and_state_gates() {
    let mut case = ticket("t1", "Cannot print");
    case.version = 4;
    let allowed = evidence_workspace(true);
    assert!(evidence_ready(&case, &allowed));
    let bound = build_bind_evidence(&case, &allowed, " set1 ", " Printer photo evidence ")
        .expect("bind for the assigned colleague");
    assert_eq!(bound.expected_version, 4);
    assert_eq!(bound.attachment_set_ids, vec!["set1".to_owned()]);
    assert_eq!(bound.reason, "Printer photo evidence");
    let withdrawn =
        build_revoke_evidence(&case, &allowed, "a1", "Wrong file attached").expect("revoke bound");
    assert_eq!(withdrawn.attachment_id, "a1");
    assert_eq!(withdrawn.expected_version, 4);
    for status in ["waiting_customer", "in_progress"] {
        let mut active = case.clone();
        active.status = status.to_owned();
        assert!(evidence_ready(&active, &allowed), "{status} must stay mutable");
    }
    let denied = evidence_workspace(false);
    assert!(!evidence_ready(&case, &denied));
    let err = build_bind_evidence(&case, &denied, "set1", "Printer photo evidence")
        .expect_err("role gate must hold");
    assert!(err.contains("assigned colleague"), "{err}");
    let mut managed = case.clone();
    managed.managed = true;
    managed.source_kind = "field_service".to_owned();
    assert!(!evidence_ready(&managed, &allowed));
    let err = build_revoke_evidence(&managed, &allowed, "a1", "Wrong file attached")
        .expect_err("field-service gate must hold");
    assert!(err.contains("Field Service"), "{err}");
    for status in ["triage", "resolved", "closed", "cancelled"] {
        let mut frozen = case.clone();
        frozen.status = status.to_owned();
        assert!(!evidence_ready(&frozen, &allowed), "{status} must be frozen");
        let err = build_bind_evidence(&frozen, &allowed, "set1", "Printer photo evidence")
            .expect_err("frozen gate must hold");
        assert!(err.contains("frozen"), "{status}: {err}");
    }
    let err = build_revoke_evidence(&case, &allowed, "a2", "Wrong file attached")
        .expect_err("withdrawn item must hold");
    assert!(err.contains("already withdrawn"), "{err}");
    let err = build_revoke_evidence(&case, &allowed, "a3", "Wrong file attached")
        .expect_err("held item must hold");
    assert!(err.contains("legal hold"), "{err}");
    let err = build_revoke_evidence(&case, &allowed, "gone", "Wrong file attached")
        .expect_err("unknown item must hold");
    assert!(err.contains("Choose the evidence"), "{err}");
    let err = build_bind_evidence(&case, &allowed, "", "Printer photo evidence")
        .expect_err("empty set must hold");
    assert!(err.contains("exactly one reviewed file set"), "{err}");
    let err = build_bind_evidence(&case, &allowed, "set1", "no").expect_err("short reason holds");
    assert!(err.contains("at least 3 characters"), "{err}");
}

#[test]
fn evidence_defaults_fail_closed_without_http_port() {
    let mock = Mock::sample();
    let err = run(mock.evidence_workspace("t1")).expect_err("evidence must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("evidence is unavailable in this port".to_owned())
    );
    let bind = BindEvidence {
        expected_version: 4,
        attachment_set_ids: vec!["set1".to_owned()],
        reason: "Printer photo evidence".to_owned(),
    };
    let err = run(mock.bind_evidence_with_key("t1", &bind, "support-evidence-bind-001"))
        .expect_err("bind must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable(
            "evidence binding with a held key is unavailable in this port".to_owned()
        )
    );
    let revoke = RevokeEvidence {
        expected_version: 4,
        attachment_id: "a1".to_owned(),
        reason: "Wrong file attached".to_owned(),
    };
    let err = run(mock.revoke_evidence_with_key("t1", &revoke, "short"))
        .expect_err("bad key must fail before the port default");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
}

fn portal_binding(id: &str, status: &str) -> PortalBinding {
    PortalBinding {
        id: id.to_owned(),
        ticket_id: "t1".to_owned(),
        ticket_version: 2,
        customer_name: "Acme Co".to_owned(),
        email: "buyer@acme.test".to_owned(),
        subject: "Printer update".to_owned(),
        summary: "We are reviewing the printer issue.".to_owned(),
        expires_at: 1_800_000_000_000,
        status: status.to_owned(),
        version: 1,
        can_approve: false,
        can_reject: false,
        can_revoke: false,
        can_respond: false,
        response: None,
        acknowledged_at: None,
    }
}

fn portal_workspace(can_prepare: bool) -> PortalWorkspace {
    PortalWorkspace {
        schema_available: true,
        available: true,
        can_prepare,
        ticket: Some(PortalTicket {
            id: "t1".to_owned(),
            version: 2,
            title: "Cannot print".to_owned(),
            status: "open".to_owned(),
            source_kind: "general".to_owned(),
        }),
        bindings: Vec::new(),
    }
}

fn prepare_input() -> CreatePortalBinding {
    CreatePortalBinding {
        ticket_id: "t1".to_owned(),
        ticket_version: 2,
        customer_name: "Acme Co".to_owned(),
        email: "Buyer@Acme.Test".to_owned(),
        subject: "Printer update".to_owned(),
        summary: "We are reviewing the printer issue.".to_owned(),
        expires_at: 1_800_000_000_000,
        reason: "Customer asked for an update".to_owned(),
    }
}

const PORTAL_WORKSPACE_BODY: &str = r#"{"data":{"companyId":"co1","schemaAvailable":true,"available":true,"contextKey":null,"canPrepare":true,"ticket":{"id":"t1","version":2,"title":"Cannot print","status":"open","sourceKind":"general"},"bindings":[{"id":"b1","ticketId":"t1","ticketVersion":2,"customerName":"Acme Co","email":"buyer@acme.test","subject":"Printer update","summary":"We are reviewing the printer issue.","expiresAt":1800000000000,"status":"draft","version":1,"canApprove":true,"canReject":true,"canRevoke":false,"canRespond":false,"response":null,"acknowledgedAt":null}]}}"#;

#[test]
fn http_portal_workspace_parse_and_request() {
    let rec = Rec::new(200, PORTAL_WORKSPACE_BODY);
    let port = http(rec.clone());
    let page = run(port.portal_workspace(Some("t1"))).expect("workspace");
    assert!(page.schema_available);
    assert!(page.available);
    assert!(page.can_prepare);
    let ticket = page.ticket.expect("ticket");
    assert_eq!(ticket.id, "t1");
    assert_eq!(ticket.version, 2);
    assert_eq!(ticket.source_kind, "general");
    assert_eq!(page.bindings.len(), 1);
    let binding = &page.bindings[0];
    assert_eq!(binding.id, "b1");
    assert_eq!(binding.status, "draft");
    assert_eq!(binding.version, 1);
    assert_eq!(binding.expires_at, 1_800_000_000_000);
    assert!(binding.can_approve);
    assert!(binding.can_reject);
    assert!(!binding.can_revoke);
    assert!(!binding.can_respond);
    assert_eq!(binding.response, None);
    assert_eq!(binding.acknowledged_at, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/ticket-portal?ticketId=t1"
    );
}

#[test]
fn http_portal_workspace_unavailable_shapes_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"companyId":"co1","schemaAvailable":false,"available":false,"contextKey":null,"canPrepare":false,"ticket":null,"bindings":[]}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.portal_workspace(None)).expect("workspace");
    assert!(!page.schema_available);
    assert!(!page.available);
    assert!(!portal_ready(&page));
    assert_eq!(page.ticket, None);
    assert!(page.bindings.is_empty());
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/ticket-portal"
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"companyId":"co1","schemaAvailable":true,"available":false,"contextKey":null,"canPrepare":false,"ticket":null,"bindings":[]}}"#,
    ));
    let page = run(port.portal_workspace(None)).expect("workspace");
    assert!(page.schema_available);
    assert!(!page.available);
    assert!(!portal_ready(&page));
}

#[test]
fn http_portal_binding_detail_request_and_not_found() {
    let body = PORTAL_WORKSPACE_BODY.replace(r#""id":"b1""#, r#""id":"b/1""#);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let got = run(port.get_portal_binding("b/1")).expect("binding workspace");
    let page = got.expect("some workspace");
    assert_eq!(page.bindings.len(), 1);
    assert_eq!(page.bindings[0].id, "b/1");
    let err = run(http(Rec::new(200, &body)).get_portal_binding("b9"))
        .expect_err("reply for another binding must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "foreign binding reply: {err:?}"
    );
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/ticket-portal/b%2F1"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPORT_PORTAL_NOT_FOUND","message":"Support customer access is unavailable."}}"#,
    ));
    assert_eq!(run(port.get_portal_binding("gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.get_portal_binding("b1")).expect_err("generic 404 must fail");
    assert_eq!(err, SupportError::NotFound);
}

#[test]
fn http_portal_prepare_request_and_result() {
    let rec = Rec::new(
        201,
        r#"{"data":{"id":"support-portal-support-portal-prepare-001","status":"draft","version":1}}"#,
    );
    let port = http(rec.clone());
    let input = prepare_input();
    let done = run(port.prepare_portal_with_key(&input, "support-portal-prepare-001"))
        .expect("prepare result");
    assert_eq!(done.id, "support-portal-support-portal-prepare-001");
    assert_eq!(done.status, "draft");
    assert_eq!(done.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "), "{:?}", calls[0].0);
    assert!(calls[0].0.contains(r#""ticketId":"t1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""ticketVersion":2"#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""email":"buyer@acme.test""#),
        "{}",
        calls[0].0
    );
    assert!(calls[0].0.contains(r#""expiresAt":1800000000000"#), "{}", calls[0].0);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/ticket-portal"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("support-portal-prepare-001")
    );
}

#[test]
fn http_portal_decision_request_and_result() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"b1","status":"approved","version":2}}"#,
    );
    let port = http(rec.clone());
    let input = PortalDecisionInput::Approve {
        expected_version: 1,
        reason: "Reviewed the summary".to_owned(),
    };
    let done = run(port.decide_portal_with_key("b1", &input, "support-portal-decision-001"))
        .expect("decision result");
    assert_eq!(done.id, "b1");
    assert_eq!(done.status, "approved");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""action":"approve""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""expectedVersion":1"#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/ticket-portal/b1/decisions"
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"b1","status":"approved","version":5}}"#,
    ));
    let err = run(port.decide_portal_with_key("b1", &input, "support-portal-decision-001"))
        .expect_err("wrong version must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_portal_respond_request_and_result() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"support-portal-response-support-portal-respond-01","bindingId":"b1","version":2,"status":"published","message":"The printer is repaired.","publishedAt":1800000000001}}"#,
    );
    let port = http(rec.clone());
    let input = PortalRespond {
        expected_binding_version: 2,
        expected_response_version: 1,
        message: "The printer is repaired.".to_owned(),
        reason: "Engineer confirmed repair".to_owned(),
    };
    let done = run(port.respond_portal_with_key("b1", &input, "support-portal-respond-01"))
        .expect("respond result");
    assert_eq!(done.status, "published");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert!(
        calls[0].0.contains(r#""expectedResponseVersion":1"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""expectedBindingVersion":2"#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/ticket-portal/b1/responses"
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"r1","bindingId":"other","version":2,"status":"published","message":"The printer is repaired.","publishedAt":1}}"#,
    ));
    let err = run(port.respond_portal_with_key("b1", &input, "support-portal-respond-01"))
        .expect_err("wrong binding must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    for body in [
        r#"{"data":{"id":"r1","bindingId":"b1","version":2,"status":"published","message":"The printer is repaired.","publishedAt":1}}"#,
        r#"{"data":{"id":"support-portal-response-support-portal-respond-01","bindingId":"b1","version":2,"status":"draft","message":"The printer is repaired.","publishedAt":1}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.respond_portal_with_key("b1", &input, "support-portal-respond-01"))
            .expect_err("mismatched reply success must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }
}

#[test]
fn http_portal_write_validation_stays_local() {
    let rec = Rec::new(200, r#"{"data":{"id":"x","status":"draft","version":1}}"#);
    let port = http(rec.clone());
    let mut bad_email = prepare_input();
    bad_email.email = "not-an-email".to_owned();
    let err = run(port.prepare_portal_with_key(&bad_email, "support-portal-prepare-001"))
        .expect_err("bad email must fail locally");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut bad_expiry = prepare_input();
    bad_expiry.expires_at = 0;
    let err = run(port.prepare_portal_with_key(&bad_expiry, "support-portal-prepare-001"))
        .expect_err("zero expiry must fail locally");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut short_subject = prepare_input();
    short_subject.subject = "Hi".to_owned();
    let err = run(port.prepare_portal_with_key(&short_subject, "support-portal-prepare-001"))
        .expect_err("short subject must fail locally");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let decision = PortalDecisionInput::Revoke {
        expected_version: 2,
        reason: "no".to_owned(),
    };
    let err = run(port.decide_portal_with_key("b1", &decision, "support-portal-decision-001"))
        .expect_err("short reason must fail locally");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.decide_portal_with_key(" ", &decision, "support-portal-decision-001"))
        .expect_err("blank binding id must fail locally");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let respond = PortalRespond {
        expected_binding_version: 2,
        expected_response_version: -1,
        message: "The printer is repaired.".to_owned(),
        reason: "Engineer confirmed repair".to_owned(),
    };
    let err = run(port.respond_portal_with_key("b1", &respond, "support-portal-respond-01"))
        .expect_err("negative response version must fail locally");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.prepare_portal_with_key(&prepare_input(), "short"))
        .expect_err("bad key must fail locally");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_portal_malformed_rows_are_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"schemaAvailable":true,"available":true,"canPrepare":false,"ticket":null}}"#,
    ));
    let err = run(port.portal_workspace(None)).expect_err("missing bindings must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    let port = http(Rec::new(
        200,
        r#"{"data":{"schemaAvailable":true,"available":true,"canPrepare":false,"ticket":null,"bindings":[{"id":"b1","ticketId":"t1","ticketVersion":2,"customerName":"Acme Co","email":"buyer@acme.test","subject":"Printer update","summary":"We are reviewing it.","expiresAt":1800000000000,"status":"pending","version":1,"canApprove":false,"canReject":false,"canRevoke":false,"canRespond":false,"response":null,"acknowledgedAt":null}]}}"#,
    ));
    let err = run(port.portal_workspace(None)).expect_err("bad status must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    let port = http(Rec::new(
        200,
        r#"{"data":{"schemaAvailable":true,"available":true,"canPrepare":false,"ticket":null,"bindings":[{"id":"b1","ticketId":"t1","ticketVersion":2,"customerName":"Acme Co","email":"buyer@acme.test","subject":"Printer update","summary":"We are reviewing it.","expiresAt":1800000000000,"status":"approved","version":2,"canApprove":false,"canReject":false,"canRevoke":true,"canRespond":true,"response":{"id":"r1","version":1},"acknowledgedAt":null}]}}"#,
    ));
    let err = run(port.portal_workspace(None)).expect_err("bad response must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_portal_error_semantics() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.portal_workspace(None)).expect_err("must be unauthorized");
    assert_eq!(err, SupportError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_portal_binding("b1")).expect_err("must be denied");
    assert_eq!(err, SupportError::Denied("No access".to_owned()));
    let port = http(Rec::down("connection refused"));
    let err = run(port.portal_workspace(Some("t1"))).expect_err("transport must fail");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn portal_builders_follow_role_and_state_gates() {
    let mut not_ready = portal_workspace(false);
    not_ready.schema_available = false;
    not_ready.available = false;
    let err = build_portal_prepare(
        &not_ready,
        "Acme Co",
        "buyer@acme.test",
        "Printer update",
        "We are reviewing the printer issue.",
        1_800_000_000_000,
        "Customer asked for an update",
    )
    .expect_err("schema gate must fail");
    assert!(err.contains("not ready"), "{err}");
    let mut unavailable = portal_workspace(false);
    unavailable.available = false;
    let err = build_portal_prepare(
        &unavailable,
        "Acme Co",
        "buyer@acme.test",
        "Printer update",
        "We are reviewing the printer issue.",
        1_800_000_000_000,
        "Customer asked for an update",
    )
    .expect_err("available gate must fail");
    assert!(err.contains("authorized Helpdesk colleague"), "{err}");
    let no_prepare = portal_workspace(false);
    let err = build_portal_prepare(
        &no_prepare,
        "Acme Co",
        "buyer@acme.test",
        "Printer update",
        "We are reviewing the printer issue.",
        1_800_000_000_000,
        "Customer asked for an update",
    )
    .expect_err("can_prepare gate must fail");
    assert!(err.contains("can prepare"), "{err}");
    let mut cancelled = portal_workspace(true);
    cancelled.ticket.as_mut().expect("ticket").status = "cancelled".to_owned();
    let err = build_portal_prepare(
        &cancelled,
        "Acme Co",
        "buyer@acme.test",
        "Printer update",
        "We are reviewing the printer issue.",
        1_800_000_000_000,
        "Customer asked for an update",
    )
    .expect_err("cancelled gate must fail");
    assert!(err.contains("cancelled"), "{err}");
    let ready = portal_workspace(true);
    let err = build_portal_prepare(
        &ready,
        "Acme Co",
        "nope",
        "Printer update",
        "We are reviewing the printer issue.",
        1_800_000_000_000,
        "Customer asked for an update",
    )
    .expect_err("email gate must fail");
    assert!(err.contains("email"), "{err}");
    let err = build_portal_prepare(
        &ready,
        "Acme Co",
        "buyer@acme.test",
        "Printer update",
        "We are reviewing the printer issue.",
        0,
        "Customer asked for an update",
    )
    .expect_err("expiry gate must fail");
    assert!(err.contains("expiry"), "{err}");
    let built = build_portal_prepare(
        &ready,
        " Acme Co ",
        "Buyer@Acme.Test",
        "Printer update",
        "We are reviewing the printer issue.",
        1_800_000_000_000,
        "Customer asked for an update",
    )
    .expect("prepare builds");
    assert_eq!(built.ticket_id, "t1");
    assert_eq!(built.ticket_version, 2);
    assert_eq!(built.customer_name, "Acme Co");
    assert_eq!(built.email, "buyer@acme.test");
    let mut binding = portal_binding("b1", "draft");
    for action in ["approve", "reject", "revoke"] {
        let err = build_portal_decision(&binding, action, "Reviewed the summary")
            .expect_err("flag gate must fail");
        assert!(!err.is_empty(), "{action}");
    }
    let err = build_portal_decision(&binding, "publish", "Reviewed the summary")
        .expect_err("unknown action must fail");
    assert!(err.contains("available"), "{err}");
    binding.can_approve = true;
    let decision = build_portal_decision(&binding, "approve", "Reviewed the summary")
        .expect("approve builds");
    assert_eq!(decision.action(), "approve");
    assert_eq!(decision.expected_version(), 1);
    let err = build_portal_decision(&binding, "approve", "no")
        .expect_err("short reason must fail");
    assert!(err.contains("at least 3 characters"), "{err}");
    let err = build_portal_respond(&binding, "The printer is repaired.", "Repair confirmed")
        .expect_err("respond flag gate must fail");
    assert!(err.contains("different authorized colleague"), "{err}");
    binding.can_respond = true;
    binding.status = "approved".to_owned();
    binding.version = 2;
    let respond = build_portal_respond(&binding, "The printer is repaired.", "Repair confirmed")
        .expect("respond builds");
    assert_eq!(respond.expected_binding_version, 2);
    assert_eq!(respond.expected_response_version, 0);
    binding.response = Some(PortalResponse {
        id: "r1".to_owned(),
        version: 3,
        message: "Earlier answer".to_owned(),
        published_at: 1_700_000_000_000,
    });
    let respond = build_portal_respond(&binding, "The printer is repaired.", "Repair confirmed")
        .expect("respond builds on current response");
    assert_eq!(respond.expected_response_version, 3);
}

#[test]
fn portal_actions_and_row_follow_flags() {
    let mut binding = portal_binding("b1", "approved");
    assert!(portal_actions(&binding).is_empty());
    binding.can_approve = true;
    binding.can_reject = true;
    binding.can_revoke = true;
    binding.can_respond = true;
    let actions = portal_actions(&binding);
    let names: Vec<&str> = actions.iter().map(|item| item.action.as_str()).collect();
    assert_eq!(names, ["approve", "reject", "revoke", "respond"]);
    let row = portal_row(&binding);
    assert_eq!(row.id, "b1");
    assert_eq!(row.title, "Printer update");
    assert_eq!(row.sub, "approved · Acme Co");
    assert_eq!(row.tag, "buyer@acme.test");
}

#[test]
fn portal_same_input_comparisons() {
    let first = prepare_input();
    let mut second = prepare_input();
    assert!(same_portal_prepare(&first, &second));
    second.summary = "Different summary text".to_owned();
    assert!(!same_portal_prepare(&first, &second));
    let approve = PortalDecisionInput::Approve {
        expected_version: 1,
        reason: "Reviewed the summary".to_owned(),
    };
    let approve_again = PortalDecisionInput::Approve {
        expected_version: 1,
        reason: "Reviewed the summary".to_owned(),
    };
    let reject = PortalDecisionInput::Reject {
        expected_version: 1,
        reason: "Reviewed the summary".to_owned(),
    };
    assert!(same_portal_decision(&approve, &approve_again));
    assert!(!same_portal_decision(&approve, &reject));
    let respond = PortalRespond {
        expected_binding_version: 2,
        expected_response_version: 0,
        message: "The printer is repaired.".to_owned(),
        reason: "Repair confirmed".to_owned(),
    };
    let mut respond_next = respond.clone();
    assert!(same_portal_respond(&respond, &respond_next));
    respond_next.expected_response_version = 1;
    assert!(!same_portal_respond(&respond, &respond_next));
}

#[test]
fn portal_defaults_fail_closed_without_http_port() {
    let mock = Mock::sample();
    let err = run(mock.portal_workspace(None)).expect_err("workspace must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("customer access is unavailable in this port".to_owned())
    );
    let err = run(mock.get_portal_binding("b1")).expect_err("detail must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable(
            "customer access detail is unavailable in this port".to_owned()
        )
    );
    let err = run(mock.prepare_portal_with_key(&prepare_input(), "support-portal-prepare-001"))
        .expect_err("prepare must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable(
            "customer access requests with a held key are unavailable in this port".to_owned()
        )
    );
    let decision = PortalDecisionInput::Approve {
        expected_version: 1,
        reason: "Reviewed the summary".to_owned(),
    };
    let err = run(mock.decide_portal_with_key("b1", &decision, "short"))
        .expect_err("bad key must fail before the port default");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
}

const TEAM_KEY: &str = "support-service-team-001";

fn team_options(owner: bool) -> ServiceTeamOptions {
    ServiceTeamOptions {
        owner,
        categories: vec![
            ServiceTeamCategoryChoice {
                id: "it".to_owned(),
                label: "IT support".to_owned(),
            },
            ServiceTeamCategoryChoice {
                id: "sales".to_owned(),
                label: "Sales & Customer Support".to_owned(),
            },
        ],
        nodes: vec![
            ServiceTeamNodeChoice {
                id: "co1".to_owned(),
                kind: "company".to_owned(),
                display_name: "Acme Co".to_owned(),
                branch_id: String::new(),
            },
            ServiceTeamNodeChoice {
                id: "br1".to_owned(),
                kind: "branch".to_owned(),
                display_name: "Bangkok".to_owned(),
                branch_id: "br1".to_owned(),
            },
        ],
        members: vec![
            ServiceTeamMemberChoice {
                id: "u1".to_owned(),
                name: "Nok".to_owned(),
            },
            ServiceTeamMemberChoice {
                id: "u2".to_owned(),
                name: "Art".to_owned(),
            },
        ],
        teams: Vec::new(),
    }
}

fn team_input() -> ServiceTeamInput {
    ServiceTeamInput {
        name: "Helpdesk".to_owned(),
        active: true,
        expected_version: 3,
        members: vec![TeamHandler {
            user_id: "u1".to_owned(),
            responsibility: "lead".to_owned(),
        }],
        coverage: vec![TeamCoverageRow {
            category: "it".to_owned(),
            scope_kind: "holding".to_owned(),
            scope_node_id: "co1".to_owned(),
        }],
    }
}

#[test]
fn http_service_team_options_parse_and_request() {
    let rec = Rec::new(
        200,
        r#"{"data":{"owner":true,"categories":[["it","IT support"],["sales","Sales & Customer Support"]],"nodes":[{"id":"co1","kind":"company","display_name":"Acme Co","branch_id":null},{"id":"br1","kind":"branch","display_name":"Bangkok","branch_id":"br1"}],"members":[{"id":"u1","name":"Nok","legalName":"Nok L"}],"teams":[{"id":"team1","company_id":"co1","name":"Helpdesk","active":1,"version":3,"configuration_json":"{}","members":[{"user_id":"u1","responsibility":"lead"}],"coverage":[{"category":"it","scope_kind":"holding","scope_node_id":"co1"}]}]}}"#,
    );
    let port = http(rec.clone());
    let options = run(port.service_team_options()).expect("options");
    assert!(options.owner);
    assert_eq!(options.categories.len(), 2);
    assert_eq!(options.categories[1].label, "Sales & Customer Support");
    assert_eq!(options.nodes[0].branch_id, "");
    assert_eq!(options.nodes[1].branch_id, "br1");
    assert_eq!(options.members.len(), 1);
    assert_eq!(options.teams.len(), 1);
    let team = &options.teams[0];
    assert_eq!(team.name, "Helpdesk");
    assert!(team.active);
    assert_eq!(team.version, 3);
    assert_eq!(team.members[0].responsibility, "lead");
    assert_eq!(team.coverage[0].scope_kind, "holding");
    let row = service_team_row(team);
    assert_eq!(row.title, "Helpdesk");
    assert_eq!(row.sub, "active");
    assert_eq!(row.tag, "v3");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/service-teams"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_service_team_list_parse_and_request() {
    let rec = Rec::new(
        200,
        r#"{"data":{"teams":[{"id":"team1","name":"Helpdesk","active":true,"version":3,"configuration_json":"{}"},{"id":"team2","name":"Field crew","active":false,"version":1,"configuration_json":"{}"}]}}"#,
    );
    let port = http(rec.clone());
    let teams = run(port.list_service_teams()).expect("teams");
    assert_eq!(teams.len(), 2);
    assert!(teams[0].active);
    assert!(!teams[1].active);
    assert_eq!(teams[1].name, "Field crew");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/service-teams/list"
    );
}

#[test]
fn http_service_team_preview_create_and_update_requests() {
    let rec = Rec::new(
        200,
        r#"{"data":{"previousVersion":0,"newVersion":1,"previous":null,"proposed":{},"warnings":["Sales already covers it at this scope."],"effect":"New intake uses current coverage."}}"#,
    );
    let port = http(rec.clone());
    let preview = run(port.preview_service_team(None, &team_input())).expect("create preview");
    assert_eq!(preview.previous_version, 0);
    assert_eq!(preview.new_version, 1);
    assert_eq!(preview.warnings.len(), 1);
    assert!(preview.effect.contains("New intake"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/service-teams/preview"
    );
    assert!(calls[0].0.contains("\"expectedVersion\":3"), "{}", calls[0].0);
    assert!(calls[0].0.contains("\"scopeKind\":\"holding\""), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    let rec = Rec::new(
        200,
        r#"{"data":{"previousVersion":3,"newVersion":4,"previous":null,"proposed":{},"warnings":[],"effect":"New intake uses current coverage."}}"#,
    );
    let port = http(rec.clone());
    let preview = run(port.preview_service_team(Some("team/1"), &team_input())).expect("update preview");
    assert!(preview.warnings.is_empty());
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/service-teams/team%2F1/preview"
    );
}

#[test]
fn http_service_team_save_create_and_update_requests() {
    let rec = Rec::new(200, r#"{"data":{"id":"team-support-service-team-001","version":1}}"#);
    let port = http(rec.clone());
    let mut create = team_input();
    create.expected_version = 1;
    let done = run(port.save_service_team_with_key(None, &create, TEAM_KEY)).expect("create save");
    assert_eq!(done.id, "team-support-service-team-001");
    assert_eq!(done.version, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/service-teams"
    );
    assert!(calls[0].0.starts_with("POST "), "{}", calls[0].0);
    assert!(calls[0].0.contains("\"name\":\"Helpdesk\""), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(TEAM_KEY));
    let rec = Rec::new(200, r#"{"data":{"id":"team1","version":4}}"#);
    let port = http(rec.clone());
    let done = run(port.save_service_team_with_key(Some("team1"), &team_input(), TEAM_KEY))
        .expect("update save");
    assert_eq!(done.id, "team1");
    assert_eq!(done.version, 4);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/service-teams/team1"
    );
}

#[test]
fn http_service_team_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let mut short_name = team_input();
    short_name.name = "x".to_owned();
    let err = run(port.preview_service_team(None, &short_name)).expect_err("short name");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut no_lead = team_input();
    no_lead.members[0].responsibility = "member".to_owned();
    let err = run(port.save_service_team_with_key(None, &no_lead, TEAM_KEY)).expect_err("no lead");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut dup = team_input();
    dup.members.push(dup.members[0].clone());
    let err = run(port.save_service_team_with_key(None, &dup, TEAM_KEY)).expect_err("dup member");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.save_service_team_with_key(None, &team_input(), "short"))
        .expect_err("bad key");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "validation must stay local");
}

#[test]
fn http_service_team_error_semantics() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"OWNER_REQUIRED","message":"A company owner must configure service teams."}}"#,
    ));
    let err = run(port.service_team_options()).expect_err("owner gate");
    assert!(matches!(err, SupportError::Denied(_)), "{err:?}");
    let port = http(Rec::new(
        409,
        r#"{"error":{"code":"VERSION_CONFLICT","message":"Team setup changed. Refresh before saving."}}"#,
    ));
    let err = run(port.save_service_team_with_key(Some("team1"), &team_input(), TEAM_KEY))
        .expect_err("conflict");
    assert!(matches!(err, SupportError::Conflict(_)), "{err:?}");
    let port = http(Rec::new(
        200,
        r#"{"data":{"owner":true,"categories":[],"nodes":[],"members":[{"id":"u1"}],"teams":[]}}"#,
    ));
    let err = run(port.service_team_options()).expect_err("malformed member");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_service_teams()).expect_err("transport down");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
}

#[test]
fn service_team_builders_follow_role_and_state_gates() {
    let options = team_options(true);
    assert!(service_team_ready(&options));
    let members = vec![TeamHandler {
        user_id: "u1".to_owned(),
        responsibility: "lead".to_owned(),
    }];
    let coverage = vec![TeamCoverageRow {
        category: "it".to_owned(),
        scope_kind: "holding".to_owned(),
        scope_node_id: "co1".to_owned(),
    }];
    let built = build_service_team_input(&options, "Helpdesk", true, 1, &members, &coverage)
        .expect("valid team");
    assert_eq!(built.expected_version, 1);
    let not_owner = team_options(false);
    assert!(!service_team_ready(&not_owner));
    let err = build_service_team_input(&not_owner, "Helpdesk", true, 1, &members, &coverage)
        .expect_err("owner gate");
    assert!(err.contains("company owner"), "{err}");
    let stranger = vec![TeamHandler {
        user_id: "u9".to_owned(),
        responsibility: "lead".to_owned(),
    }];
    let err = build_service_team_input(&options, "Helpdesk", true, 1, &stranger, &coverage)
        .expect_err("unknown member");
    assert!(err.contains("current company list"), "{err}");
    let member_only = vec![TeamHandler {
        user_id: "u1".to_owned(),
        responsibility: "member".to_owned(),
    }];
    let err = build_service_team_input(&options, "Helpdesk", true, 1, &member_only, &coverage)
        .expect_err("active needs lead");
    assert!(err.contains("lead"), "{err}");
    assert!(build_service_team_input(&options, "Helpdesk", false, 1, &member_only, &coverage)
        .is_ok());
    let wrong_node = vec![TeamCoverageRow {
        category: "it".to_owned(),
        scope_kind: "branch".to_owned(),
        scope_node_id: "co1".to_owned(),
    }];
    let err = build_service_team_input(&options, "Helpdesk", true, 1, &members, &wrong_node)
        .expect_err("node kind mismatch");
    assert!(err.contains("current location"), "{err}");
    let dup_coverage = vec![coverage[0].clone(), coverage[0].clone()];
    let err = build_service_team_input(&options, "Helpdesk", true, 1, &members, &dup_coverage)
        .expect_err("dup coverage");
    assert!(err.contains("each coverage once"), "{err}");
    let bad_category = vec![TeamCoverageRow {
        category: "unknown".to_owned(),
        scope_kind: "holding".to_owned(),
        scope_node_id: "co1".to_owned(),
    }];
    let err = build_service_team_input(&options, "Helpdesk", true, 1, &members, &bad_category)
        .expect_err("bad category");
    assert!(err.contains("current service category"), "{err}");
}

#[test]
fn service_team_same_input_comparisons() {
    let first = team_input();
    let second = team_input();
    assert!(same_service_team_input(&first, &second));
    let mut changed = team_input();
    changed.active = false;
    assert!(!same_service_team_input(&first, &changed));
}

#[test]
fn service_team_defaults_fail_closed_without_http_port() {
    let mock = Mock::sample();
    let err = run(mock.service_team_options()).expect_err("options must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("service team options are unavailable in this port".to_owned())
    );
    let err = run(mock.list_service_teams()).expect_err("list must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("service team list is unavailable in this port".to_owned())
    );
    let err = run(mock.preview_service_team(None, &team_input()))
        .expect_err("preview must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("service team preview is unavailable in this port".to_owned())
    );
    let err = run(mock.save_service_team_with_key(None, &team_input(), TEAM_KEY))
        .expect_err("save must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable(
            "service team saves with a held key are unavailable in this port".to_owned()
        )
    );
    let err = run(mock.save_service_team_with_key(None, &team_input(), "short"))
        .expect_err("bad key must fail first");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
}

const TICKET_EVENTS_BODY: &str = r#"{"data":[{"id":"t/1:2","ticket_id":"t/1","version":2,"action":"start","actor_id":"u1","reason":"Accepted","owner_id":"u1","due_date":"2026-12-20","status":"in_progress","created_at":1793757000000,"evidence_json":{"kind":"note"}},{"id":"t/1:1","ticket_id":"t/1","version":1,"action":"create","actor_id":"u2","reason":"Reported","owner_id":null,"due_date":null,"status":"open","created_at":1793750000000,"evidence_json":null}]}"#;

const INCIDENT_EVENTS_BODY: &str = r#"{"data":[{"id":"i1:1","incident_id":"i1","version":1,"action":"create","actor_id":"u2","reason":"Reported","created_at":1793750000000,"evidence_json":null}]}"#;

#[test]
fn http_ticket_history_parse_and_request() {
    let rec = Rec::new(200, TICKET_EVENTS_BODY);
    let port = http(rec.clone());
    let events = run(port.ticket_history("t/1")).expect("ticket events");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].id, "t/1:2");
    assert_eq!(events[0].ticket_id, "t/1");
    assert_eq!(events[0].version, 2);
    assert_eq!(events[0].action, "start");
    assert_eq!(events[0].actor_id, "u1");
    assert_eq!(events[0].reason, "Accepted");
    assert_eq!(events[0].owner_id.as_deref(), Some("u1"));
    assert_eq!(events[0].due_date.as_deref(), Some("2026-12-20"));
    assert_eq!(events[0].status, "in_progress");
    assert_eq!(events[0].created_at, 1793757000000);
    assert!(events[0].has_evidence);
    assert_eq!(events[1].version, 1);
    assert_eq!(events[1].owner_id, None);
    assert_eq!(events[1].due_date, None);
    assert!(!events[1].has_evidence);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/tickets/t%2F1/events"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_incident_history_parse_and_request() {
    let rec = Rec::new(200, INCIDENT_EVENTS_BODY);
    let port = http(rec.clone());
    let events = run(port.incident_history("i1")).expect("incident events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].incident_id, "i1");
    assert_eq!(events[0].action, "create");
    assert_eq!(events[0].actor_id, "u2");
    assert!(!events[0].has_evidence);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/incidents/i1/events"
    );
}

#[test]
fn http_history_empty_page_is_empty() {
    let port = http(Rec::new(200, r#"{"data":[]}"#));
    assert!(run(port.ticket_history("t1"))
        .expect("empty ticket events")
        .is_empty());
    let port = http(Rec::new(200, r#"{"data":[]}"#));
    assert!(run(port.incident_history("i1"))
        .expect("empty incident events")
        .is_empty());
}

#[test]
fn http_history_malformed_rows_are_unavailable() {
    let bodies = [
        r#"{"data":[{"id":"","ticket_id":"t1","version":1,"action":"create","actor_id":"u1","reason":"r","status":"open","created_at":1,"evidence_json":null}]}"#,
        r#"{"data":[{"id":"t1:1","ticket_id":"t1","version":0,"action":"create","actor_id":"u1","reason":"r","status":"open","created_at":1,"evidence_json":null}]}"#,
        r#"{"data":[{"id":"t1:1","ticket_id":"t1","version":1,"action":"","actor_id":"u1","reason":"r","status":"open","created_at":1,"evidence_json":null}]}"#,
        r#"{"data":[{"id":"t1:1","ticket_id":"other","version":1,"action":"create","actor_id":"u1","reason":"r","status":"open","created_at":1,"evidence_json":null}]}"#,
        r#"{"data":[{"id":"t1:1","ticket_id":"t1","version":1,"action":"create","actor_id":"u1","reason":"r","status":"open","created_at":1}]}"#,
        r#"{"data":[{"id":"t1:1","ticket_id":"t1","version":1,"action":"create","actor_id":"u1","reason":"r","owner_id":7,"status":"open","created_at":1,"evidence_json":null}]}"#,
        r#"{"data":{"items":[]}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.ticket_history("t1")).expect_err("malformed ticket events must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?} for {body}");
    }
    let port = http(Rec::new(
        200,
        r#"{"data":[{"id":"i1:1","incident_id":"","version":1,"action":"create","actor_id":"u1","reason":"r","created_at":1,"evidence_json":null}]}"#,
    ));
    let err = run(port.incident_history("i1")).expect_err("malformed incident events must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    let port = http(Rec::new(
        200,
        r#"{"data":[{"id":"i1:1","incident_id":"other","version":1,"action":"create","actor_id":"u1","reason":"r","created_at":1,"evidence_json":null}]}"#,
    ));
    let err = run(port.incident_history("i1")).expect_err("foreign incident events must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_history_validation_stays_local() {
    let rec = Rec::new(200, TICKET_EVENTS_BODY);
    let port = http(rec.clone());
    for id in ["", "a\nb", "a\tb"] {
        let err = run(port.ticket_history(id)).expect_err("bad ticket id must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?} for {id:?}");
        let err = run(port.incident_history(id)).expect_err("bad incident id must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?} for {id:?}");
    }
    let long = "x".repeat(201);
    let err = run(port.ticket_history(&long)).expect_err("long ticket id must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_history_error_semantics() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.ticket_history("t1")).expect_err("must be unauthorized"),
        SupportError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"A current Support read assignment is required."}}"#,
    ));
    assert_eq!(
        run(port.incident_history("i1")).expect_err("must be denied"),
        SupportError::Denied("A current Support read assignment is required.".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.ticket_history("t1")).expect_err("must be not found"),
        SupportError::NotFound
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.incident_history("i1")).expect_err("must be unavailable"),
        SupportError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        500,
        r#"{"error":{"code":"INTERNAL","message":"boom"}}"#,
    ));
    assert_eq!(
        run(port.ticket_history("t1")).expect_err("must be unavailable"),
        SupportError::Unavailable("boom".to_owned())
    );
}

#[test]
fn history_defaults_fail_closed_without_http_port() {
    let mock = Mock::sample();
    let err = run(mock.ticket_history("t1")).expect_err("ticket history must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("ticket event history is unavailable in this port".to_owned())
    );
    let err = run(mock.incident_history("i1")).expect_err("incident history must fail closed");
    assert_eq!(
        err,
        SupportError::Unavailable("incident event history is unavailable in this port".to_owned())
    );
}

#[test]
fn history_rows_follow_event_facts() {
    let ticket_event = TicketEvent {
        id: "t1:2".to_owned(),
        ticket_id: "t1".to_owned(),
        version: 2,
        action: "start".to_owned(),
        actor_id: "u1".to_owned(),
        reason: "Accepted".to_owned(),
        owner_id: Some("u1".to_owned()),
        due_date: Some("2026-12-20".to_owned()),
        status: "in_progress".to_owned(),
        created_at: 1793757000000,
        has_evidence: true,
    };
    let row = ticket_event_row(&ticket_event);
    assert_eq!(row.id, "t1:2");
    assert_eq!(row.title, "start · in_progress");
    assert!(row.sub.contains("Accepted"), "{}", row.sub);
    assert!(row.sub.contains("u1"), "{}", row.sub);
    assert!(row.sub.contains("Evidence recorded"), "{}", row.sub);
    assert_eq!(row.tag, "v2");
    let incident_event = IncidentEvent {
        id: "i1:1".to_owned(),
        incident_id: "i1".to_owned(),
        version: 1,
        action: "create".to_owned(),
        actor_id: "u2".to_owned(),
        reason: "Reported".to_owned(),
        created_at: 1793750000000,
        has_evidence: false,
    };
    let row = incident_event_row(&incident_event);
    assert_eq!(row.title, "create");
    assert!(row.sub.contains("Reported"), "{}", row.sub);
    assert!(row.sub.contains("u2"), "{}", row.sub);
    assert!(!row.sub.contains("Evidence recorded"), "{}", row.sub);
    assert_eq!(row.tag, "v1");
}

#[test]
fn screens_source_has_no_mock_rows() {
    let src = include_str!("../src/screens.rs");
    let port = include_str!("../src/port.rs");
    let src = src.split("#[cfg(test)]").next().expect("screens source");
    let port = port.split("#[cfg(test)]").next().expect("port source");
    for banned in ["Mock::", "sample()", "Cannot print", "Branch outage"] {
        assert!(!src.contains(banned), "screens.rs contains {banned}");
        assert!(!port.contains(banned), "port.rs contains {banned}");
    }
}

const TICKET_CREATE_KEY: &str = "support-ticket-create-001";
const INCIDENT_CREATE_KEY: &str = "support-incident-create-001";
const SESSION_CREATE_KEY: &str = "support-session-create-001";
const SESSION_CHANGE_KEY: &str = "support-session-change-001";
const SLA_ATTACH_KEY: &str = "support-sla-attach-001";
const SLA_POLICY_CREATE_KEY: &str = "support-sla-policy-create-001";
const SLA_POLICY_CHANGE_KEY: &str = "support-sla-policy-change-001";
const SLA_ACK_KEY: &str = "support-sla-acknowledge-001";
const DENIED_MESSAGE: &str = "Your selected role does not grant this permission.";

fn general_ticket() -> CreateTicket {
    CreateTicket::General {
        title: "Cannot print".to_owned(),
        issue: "Printer down in branch".to_owned(),
    }
}

fn order_ticket() -> CreateTicket {
    CreateTicket::Order {
        order_id: "o1".to_owned(),
        source_version: 3,
        title: "Delivery damaged".to_owned(),
        issue: "Box arrived crushed".to_owned(),
        owner_id: "u1".to_owned(),
        due_date: "2026-12-20".to_owned(),
    }
}

fn ticket_receipt() -> &'static str {
    r#"{"data":{"id":"t1","status":"open","version":1}}"#
}

#[test]
fn http_create_ticket_general_request_and_result() {
    let rec = Rec::new(201, ticket_receipt());
    let port = http(rec.clone());
    let done = run(port.create_ticket(&general_ticket())).expect("create result");
    assert_eq!(done.id, "t1");
    assert_eq!(done.status, "open");
    assert_eq!(done.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST {"), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""kind":"general""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""title":"Cannot print""#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""issue":"Printer down in branch""#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support"
    );
    let key = header(&calls[0].2, "idempotency-key").expect("minted key sent");
    assert!(key.starts_with("support-ticket-"), "{key}");
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_create_ticket_order_with_key_request_and_result() {
    let want_id = format!("ticket-{TICKET_CREATE_KEY}");
    let rec = Rec::new(
        201,
        &format!(r#"{{"data":{{"id":{want_id:?},"status":"open","version":1}}}}"#),
    );
    let port = http(rec.clone());
    let done = run(port.create_ticket_with_key(&order_ticket(), TICKET_CREATE_KEY))
        .expect("order create result");
    assert_eq!(done.id, want_id);
    assert_eq!(done.version, 1);
    let err = run(
        http(Rec::new(201, ticket_receipt()))
            .create_ticket_with_key(&order_ticket(), TICKET_CREATE_KEY),
    )
    .expect_err("foreign ticket ack must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "foreign ticket ack: {err:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].0.contains(r#""orderId":"o1""#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""sourceVersion":3"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""ownerId":"u1""#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""dueDate":"2026-12-20""#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(TICKET_CREATE_KEY)
    );
}

#[test]
fn http_create_ticket_write_validation_stays_local() {
    let rec = Rec::new(201, ticket_receipt());
    let port = http(rec.clone());
    let short_title = CreateTicket::General {
        title: "No".to_owned(),
        issue: "Printer down in branch".to_owned(),
    };
    let err = run(port.create_ticket(&short_title)).expect_err("short title must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let short_issue = CreateTicket::General {
        title: "Cannot print".to_owned(),
        issue: "x".to_owned(),
    };
    let err = run(port.create_ticket(&short_issue)).expect_err("short issue must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut no_owner = order_ticket();
    if let CreateTicket::Order { owner_id, .. } = &mut no_owner {
        *owner_id = String::new();
    }
    let err = run(port.create_ticket_with_key(&no_owner, TICKET_CREATE_KEY))
        .expect_err("missing owner must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut stale = order_ticket();
    if let CreateTicket::Order { source_version, .. } = &mut stale {
        *source_version = 0;
    }
    let err = run(port.create_ticket_with_key(&stale, TICKET_CREATE_KEY))
        .expect_err("stale source version must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut no_due = order_ticket();
    if let CreateTicket::Order { due_date, .. } = &mut no_due {
        *due_date = "  ".to_owned();
    }
    let err = run(port.create_ticket_with_key(&no_due, TICKET_CREATE_KEY))
        .expect_err("missing due date must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.create_ticket_with_key(&general_ticket(), "short"))
        .expect_err("bad key must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid creates must not be sent");
}

#[test]
fn http_create_ticket_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let port = http(Rec::new(403, &denied));
    let err = run(port.create_ticket(&general_ticket())).expect_err("forbidden create");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let port = http(Rec::new(403, &denied));
    let err = run(port.create_ticket_with_key(&order_ticket(), TICKET_CREATE_KEY))
        .expect_err("forbidden order create");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_ticket(&general_ticket())).expect_err("transport create");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_ticket_with_key(&general_ticket(), TICKET_CREATE_KEY))
        .expect_err("transport create with key");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(200, r#"{"data":{}}"#));
    let err = run(port.create_ticket_with_key(&general_ticket(), TICKET_CREATE_KEY))
        .expect_err("malformed receipt must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_change_ticket_request_and_result() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"t1","status":"in_progress","version":3}}"#,
    );
    let port = http(rec.clone());
    let change = TicketChangeInput::Start {
        expected_version: 2,
        reason: "Accepted and starting work".to_owned(),
    };
    let done = run(port.change_ticket("t1", &change)).expect("change result");
    assert_eq!(done.id, "t1");
    assert_eq!(done.status, "in_progress");
    assert_eq!(done.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""id":"t1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""action":"start""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""expectedVersion":2"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""reason":"Accepted and starting work""#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support"
    );
    let first_key = header(&calls[0].2, "idempotency-key").expect("derived key sent");
    assert!(first_key.starts_with("erpx-v1-"), "{first_key}");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"t1","status":"in_progress","version":3}}"#,
    );
    let port = http(rec.clone());
    run(port.change_ticket("t1", &change)).expect("resend result");
    let resent_calls = rec.calls();
    let resent_key = header(&resent_calls[0].2, "idempotency-key").expect("resent key");
    assert_eq!(resent_key, first_key, "exact resend must reuse the held key");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"t1","status":"open","version":3}}"#,
    );
    let port = http(rec.clone());
    let triage = TicketChangeInput::Triage {
        expected_version: 2,
        reason: "Branch queue owns printing".to_owned(),
        owner_id: "u2".to_owned(),
        due_date: "2026-12-21".to_owned(),
    };
    run(port.change_ticket("t1", &triage)).expect("triage result");
    let body = &rec.calls()[0].0;
    assert!(body.contains(r#""action":"triage""#), "{body}");
    assert!(body.contains(r#""ownerId":"u2""#), "{body}");
    assert!(body.contains(r#""dueDate":"2026-12-21""#), "{body}");
    let resolve = TicketChangeInput::Resolve {
        expected_version: 2,
        reason: "Fixed and verified".to_owned(),
    };
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"t1","status":"in_progress","version":3}}"#,
    ));
    let err = run(port.change_ticket("t1", &resolve)).expect_err("unresolved success must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"t1","status":"resolved","version":3}}"#,
    ));
    let done = run(port.change_ticket("t1", &resolve)).expect("bound resolve result");
    assert_eq!(done.status, "resolved");
}

#[test]
fn http_change_ticket_write_validation_stays_local() {
    let rec = Rec::new(200, ticket_receipt());
    let port = http(rec.clone());
    let change = TicketChangeInput::Start {
        expected_version: 2,
        reason: "Accepted and starting work".to_owned(),
    };
    let err = run(port.change_ticket("", &change)).expect_err("empty id must fail");
    assert_eq!(
        err,
        SupportError::Invalid("ticket id is required".to_owned())
    );
    let stale = TicketChangeInput::Start {
        expected_version: 0,
        reason: "Accepted and starting work".to_owned(),
    };
    let err = run(port.change_ticket("t1", &stale)).expect_err("stale version must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let short_reason = TicketChangeInput::Start {
        expected_version: 2,
        reason: "no".to_owned(),
    };
    let err = run(port.change_ticket("t1", &short_reason)).expect_err("short reason");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let no_owner = TicketChangeInput::Triage {
        expected_version: 2,
        reason: "Branch queue owns printing".to_owned(),
        owner_id: String::new(),
        due_date: "2026-12-21".to_owned(),
    };
    let err = run(port.change_ticket("t1", &no_owner)).expect_err("missing owner");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let no_note = TicketChangeInput::Confirm {
        expected_version: 2,
        reason: "Customer confirmed by phone".to_owned(),
        note_id: String::new(),
        note_version: 1,
    };
    let err = run(port.change_ticket("t1", &no_note)).expect_err("missing note");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid changes must not be sent");
}

#[test]
fn http_change_ticket_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let change = TicketChangeInput::Resolve {
        expected_version: 2,
        reason: "Printer replaced and tested".to_owned(),
    };
    let port = http(Rec::new(403, &denied));
    let err = run(port.change_ticket("t1", &change)).expect_err("forbidden change");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_ticket("t1", &change)).expect_err("transport change");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
}

fn incident_create_input() -> CreateIncident {
    CreateIncident {
        ticket_id: "t1".to_owned(),
        ticket_version: 2,
        title: "Branch outage".to_owned(),
        impact: "Branch offline during trading".to_owned(),
        severity: "high".to_owned(),
        owner_id: "u2".to_owned(),
        due_date: "2026-12-21".to_owned(),
    }
}

fn incident_receipt() -> &'static str {
    r#"{"data":{"id":"i1","status":"investigating","version":1}}"#
}

#[test]
fn http_create_incident_request_and_result() {
    let rec = Rec::new(201, incident_receipt());
    let port = http(rec.clone());
    let done = run(port.create_incident(&incident_create_input())).expect("incident result");
    assert_eq!(done.id, "i1");
    assert_eq!(done.status, "investigating");
    assert_eq!(done.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"create""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""ticketId":"t1""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""ticketVersion":2"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""title":"Branch outage""#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""severity":"high""#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/incidents"
    );
    let key = header(&calls[0].2, "idempotency-key").expect("minted key sent");
    assert!(key.starts_with("support-incident-"), "{key}");
    let want_id = format!("incident-{INCIDENT_CREATE_KEY}");
    let rec = Rec::new(
        201,
        &format!(
            r#"{{"data":{{"id":{want_id:?},"status":"investigating","version":1}}}}"#
        ),
    );
    let port = http(rec.clone());
    let done = run(
        port.create_incident_with_key(&incident_create_input(), INCIDENT_CREATE_KEY),
    )
    .expect("incident result with key");
    assert_eq!(done.id, want_id);
    let err = run(
        http(Rec::new(201, incident_receipt()))
            .create_incident_with_key(&incident_create_input(), INCIDENT_CREATE_KEY),
    )
    .expect_err("foreign incident ack must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "foreign incident ack: {err:?}"
    );
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(INCIDENT_CREATE_KEY)
    );
}

#[test]
fn http_create_incident_write_validation_stays_local() {
    let rec = Rec::new(201, incident_receipt());
    let port = http(rec.clone());
    let mut no_ticket = incident_create_input();
    no_ticket.ticket_id = String::new();
    let err = run(port.create_incident_with_key(&no_ticket, INCIDENT_CREATE_KEY))
        .expect_err("missing ticket must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut stale = incident_create_input();
    stale.ticket_version = 0;
    let err = run(port.create_incident(&stale)).expect_err("stale ticket must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut short_title = incident_create_input();
    short_title.title = "No".to_owned();
    let err = run(port.create_incident(&short_title)).expect_err("short title must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut short_impact = incident_create_input();
    short_impact.impact = "x".to_owned();
    let err = run(port.create_incident(&short_impact)).expect_err("short impact must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut bad_severity = incident_create_input();
    bad_severity.severity = "urgent".to_owned();
    let err = run(port.create_incident(&bad_severity)).expect_err("bad severity must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut no_owner = incident_create_input();
    no_owner.owner_id = String::new();
    let err = run(port.create_incident(&no_owner)).expect_err("missing owner must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut no_due = incident_create_input();
    no_due.due_date = String::new();
    let err = run(port.create_incident(&no_due)).expect_err("missing due date must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.create_incident_with_key(&incident_create_input(), "short"))
        .expect_err("bad key must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid incidents must not be sent");
}

#[test]
fn http_create_incident_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let port = http(Rec::new(403, &denied));
    let err = run(port.create_incident_with_key(&incident_create_input(), INCIDENT_CREATE_KEY))
        .expect_err("forbidden incident");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_incident(&incident_create_input())).expect_err("transport incident");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_incident_with_key(&incident_create_input(), INCIDENT_CREATE_KEY))
        .expect_err("transport incident with key");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_change_incident_request_and_result() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"i1","status":"investigating","version":4}}"#,
    );
    let port = http(rec.clone());
    let change = IncidentChangeInput::Start {
        expected_version: 3,
        reason: "Investigation started".to_owned(),
    };
    let done = run(port.change_incident("i1", &change)).expect("incident change result");
    assert_eq!(done.id, "i1");
    assert_eq!(done.version, 4);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""id":"i1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""action":"start""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""expectedVersion":3"#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/incidents"
    );
    let key = header(&calls[0].2, "idempotency-key").expect("derived key sent");
    assert!(key.starts_with("erpx-v1-"), "{key}");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"i1","status":"mitigated","version":4}}"#,
    );
    let port = http(rec.clone());
    let mitigate = IncidentChangeInput::Mitigate {
        expected_version: 3,
        reason: "Workaround published".to_owned(),
        root_cause: "Upstream fibre cut".to_owned(),
        mitigation: "Failover link enabled".to_owned(),
    };
    run(port.change_incident("i1", &mitigate)).expect("mitigate result");
    let body = &rec.calls()[0].0;
    assert!(body.contains(r#""action":"mitigate""#), "{body}");
    assert!(body.contains(r#""rootCause":"Upstream fibre cut""#), "{body}");
    assert!(body.contains(r#""mitigation":"Failover link enabled""#), "{body}");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"i1","status":"investigating","version":4}}"#,
    );
    let port = http(rec.clone());
    let link = IncidentChangeInput::Link {
        expected_version: 3,
        reason: "Same branch outage".to_owned(),
        ticket_id: "t2".to_owned(),
        ticket_version: 1,
    };
    run(port.change_incident("i1", &link)).expect("link result");
    let body = &rec.calls()[0].0;
    assert!(body.contains(r#""action":"link""#), "{body}");
    assert!(body.contains(r#""ticketId":"t2""#), "{body}");
    assert!(body.contains(r#""ticketVersion":1"#), "{body}");
}

#[test]
fn http_change_incident_write_validation_stays_local() {
    let rec = Rec::new(200, incident_receipt());
    let port = http(rec.clone());
    let change = IncidentChangeInput::Start {
        expected_version: 3,
        reason: "Investigation started".to_owned(),
    };
    let err = run(port.change_incident("", &change)).expect_err("empty id must fail");
    assert_eq!(
        err,
        SupportError::Invalid("incident id is required".to_owned())
    );
    let stale = IncidentChangeInput::Start {
        expected_version: 0,
        reason: "Investigation started".to_owned(),
    };
    let err = run(port.change_incident("i1", &stale)).expect_err("stale version must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let short_reason = IncidentChangeInput::Start {
        expected_version: 3,
        reason: "no".to_owned(),
    };
    let err = run(port.change_incident("i1", &short_reason)).expect_err("short reason");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let short_root = IncidentChangeInput::Mitigate {
        expected_version: 3,
        reason: "Workaround published".to_owned(),
        root_cause: "x".to_owned(),
        mitigation: "Failover link enabled".to_owned(),
    };
    let err = run(port.change_incident("i1", &short_root)).expect_err("short root cause");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let no_owner = IncidentChangeInput::Reassign {
        expected_version: 3,
        reason: "Owner on leave".to_owned(),
        owner_id: String::new(),
        due_date: "2026-12-22".to_owned(),
    };
    let err = run(port.change_incident("i1", &no_owner)).expect_err("missing owner");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let stale_link = IncidentChangeInput::Link {
        expected_version: 3,
        reason: "Same branch outage".to_owned(),
        ticket_id: "t2".to_owned(),
        ticket_version: 0,
    };
    let err = run(port.change_incident("i1", &stale_link)).expect_err("stale link target");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid changes must not be sent");
}

#[test]
fn http_change_incident_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let change = IncidentChangeInput::Close {
        expected_version: 3,
        reason: "Service restored and verified".to_owned(),
    };
    let port = http(Rec::new(403, &denied));
    let err = run(port.change_incident("i1", &change)).expect_err("forbidden change");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_incident("i1", &change)).expect_err("transport change");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
}

fn session_create_input() -> CreateSession {
    CreateSession {
        ticket_id: "t1".to_owned(),
        ticket_version: 2,
        requested_for: "u9".to_owned(),
        expires_at: 1_800_000_000_000,
        reason: "Guide the customer by phone".to_owned(),
    }
}

#[test]
fn http_create_session_request_and_result() {
    let want_id = format!("support-session-{SESSION_CREATE_KEY}");
    let rec = Rec::new(
        201,
        &format!(r#"{{"data":{{"id":{want_id:?},"status":"pending","version":1}}}}"#),
    );
    let port = http(rec.clone());
    let done = run(port.create_session_with_key(&session_create_input(), SESSION_CREATE_KEY))
        .expect("session result");
    assert_eq!(done.id, want_id);
    assert_eq!(done.status, "pending");
    assert_eq!(done.version, 1);
    let err = run(
        http(Rec::new(
            201,
            r#"{"data":{"id":"s1","status":"pending","version":1}}"#,
        ))
        .create_session_with_key(&session_create_input(), SESSION_CREATE_KEY),
    )
    .expect_err("foreign session ack must fail");
    assert!(
        matches!(err, SupportError::Unavailable(_)),
        "foreign session ack: {err:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""ticketId":"t1""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""ticketVersion":2"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""requestedFor":"u9""#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""expiresAt":1800000000000"#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/sessions"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(SESSION_CREATE_KEY)
    );
}

#[test]
fn http_create_session_write_validation_stays_local() {
    let rec = Rec::new(201, r#"{"data":{"id":"s1","status":"pending","version":1}}"#);
    let port = http(rec.clone());
    let mut no_ticket = session_create_input();
    no_ticket.ticket_id = String::new();
    let err = run(port.create_session_with_key(&no_ticket, SESSION_CREATE_KEY))
        .expect_err("missing ticket must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut stale = session_create_input();
    stale.ticket_version = 0;
    let err = run(port.create_session_with_key(&stale, SESSION_CREATE_KEY))
        .expect_err("stale ticket must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut no_requester = session_create_input();
    no_requester.requested_for = String::new();
    let err = run(port.create_session_with_key(&no_requester, SESSION_CREATE_KEY))
        .expect_err("missing requester must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut no_expiry = session_create_input();
    no_expiry.expires_at = 0;
    let err = run(port.create_session_with_key(&no_expiry, SESSION_CREATE_KEY))
        .expect_err("missing expiry must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut short_reason = session_create_input();
    short_reason.reason = "no".to_owned();
    let err = run(port.create_session_with_key(&short_reason, SESSION_CREATE_KEY))
        .expect_err("short reason must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.create_session_with_key(&session_create_input(), "short"))
        .expect_err("bad key must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid sessions must not be sent");
}

#[test]
fn http_create_session_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let port = http(Rec::new(403, &denied));
    let err = run(port.create_session_with_key(&session_create_input(), SESSION_CREATE_KEY))
        .expect_err("forbidden session");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_session_with_key(&session_create_input(), SESSION_CREATE_KEY))
        .expect_err("transport session");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
}

#[test]
fn http_change_session_request_and_result() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"s1","status":"approved","version":2}}"#,
    );
    let port = http(rec.clone());
    let change = SessionChangeInput::Approve {
        expected_version: 1,
        reason: "Business need confirmed".to_owned(),
    };
    let done = run(port.change_session_with_key("s1", &change, SESSION_CHANGE_KEY))
        .expect("session change result");
    assert_eq!(done.id, "s1");
    assert_eq!(done.status, "approved");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""id":"s1""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""action":"approve""#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/sessions"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(SESSION_CHANGE_KEY)
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"s1","status":"approved","version":3}}"#,
    );
    let port = http(rec.clone());
    let issue = SessionChangeInput::IssueCapability {
        expected_version: 2,
        reason: "Order context needed".to_owned(),
        code: "customer_order_context".to_owned(),
    };
    run(port.change_session_with_key("s1", &issue, SESSION_CHANGE_KEY))
        .expect("issue capability result");
    let body = &rec.calls()[0].0;
    assert!(body.contains(r#""action":"issue-capability""#), "{body}");
    assert!(body.contains(r#""code":"customer_order_context""#), "{body}");
}

#[test]
fn http_change_session_write_validation_stays_local() {
    let rec = Rec::new(200, r#"{"data":{"id":"s1","status":"approved","version":2}}"#);
    let port = http(rec.clone());
    let change = SessionChangeInput::Approve {
        expected_version: 1,
        reason: "Business need confirmed".to_owned(),
    };
    let err = run(port.change_session_with_key("", &change, SESSION_CHANGE_KEY))
        .expect_err("empty id must fail");
    assert_eq!(
        err,
        SupportError::Invalid("session id is required".to_owned())
    );
    let stale = SessionChangeInput::Approve {
        expected_version: 0,
        reason: "Business need confirmed".to_owned(),
    };
    let err = run(port.change_session_with_key("s1", &stale, SESSION_CHANGE_KEY))
        .expect_err("stale version must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let short_reason = SessionChangeInput::Approve {
        expected_version: 1,
        reason: "no".to_owned(),
    };
    let err = run(port.change_session_with_key("s1", &short_reason, SESSION_CHANGE_KEY))
        .expect_err("short reason must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let bad_code = SessionChangeInput::IssueCapability {
        expected_version: 1,
        reason: "Order context needed".to_owned(),
        code: "everything".to_owned(),
    };
    let err = run(port.change_session_with_key("s1", &bad_code, SESSION_CHANGE_KEY))
        .expect_err("unknown capability must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let no_capability = SessionChangeInput::RevokeCapability {
        expected_version: 1,
        reason: "No longer needed".to_owned(),
        capability_id: String::new(),
        expected_capability_version: 1,
    };
    let err = run(port.change_session_with_key("s1", &no_capability, SESSION_CHANGE_KEY))
        .expect_err("missing capability must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.change_session_with_key("s1", &change, "short"))
        .expect_err("bad key must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid changes must not be sent");
}

#[test]
fn http_change_session_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let change = SessionChangeInput::Revoke {
        expected_version: 1,
        reason: "No longer needed".to_owned(),
    };
    let port = http(Rec::new(403, &denied));
    let err = run(port.change_session_with_key("s1", &change, SESSION_CHANGE_KEY))
        .expect_err("forbidden change");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_session_with_key("s1", &change, SESSION_CHANGE_KEY))
        .expect_err("transport change");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
}

fn sla_attach_input() -> SlaAttach {
    SlaAttach {
        expected_version: 2,
        policy_id: "p1".to_owned(),
        policy_version: 3,
        reason: "Standard target applies".to_owned(),
    }
}

#[test]
fn http_attach_sla_request_and_result() {
    let rec = Rec::new(200, r#"{"data":{"id":"t1","version":3}}"#);
    let port = http(rec.clone());
    let done = run(port.attach_sla_with_key("t1", &sla_attach_input(), SLA_ATTACH_KEY))
        .expect("attach result");
    assert_eq!(done.id, "t1");
    assert_eq!(done.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"attach""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""id":"t1""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""expectedVersion":2"#),
        "{}",
        calls[0].0
    );
    assert!(calls[0].0.contains(r#""policyId":"p1""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""policyVersion":3"#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/sla"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(SLA_ATTACH_KEY));
}

#[test]
fn http_attach_sla_write_validation_stays_local() {
    let rec = Rec::new(200, r#"{"data":{"id":"t1","version":3}}"#);
    let port = http(rec.clone());
    let err = run(port.attach_sla_with_key("", &sla_attach_input(), SLA_ATTACH_KEY))
        .expect_err("empty ticket id must fail");
    assert_eq!(
        err,
        SupportError::Invalid("ticket id is required".to_owned())
    );
    let mut stale = sla_attach_input();
    stale.expected_version = 0;
    let err = run(port.attach_sla_with_key("t1", &stale, SLA_ATTACH_KEY))
        .expect_err("stale version must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut no_policy = sla_attach_input();
    no_policy.policy_id = String::new();
    let err = run(port.attach_sla_with_key("t1", &no_policy, SLA_ATTACH_KEY))
        .expect_err("missing policy must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut stale_policy = sla_attach_input();
    stale_policy.policy_version = 0;
    let err = run(port.attach_sla_with_key("t1", &stale_policy, SLA_ATTACH_KEY))
        .expect_err("stale policy must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut short_reason = sla_attach_input();
    short_reason.reason = "no".to_owned();
    let err = run(port.attach_sla_with_key("t1", &short_reason, SLA_ATTACH_KEY))
        .expect_err("short reason must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.attach_sla_with_key("t1", &sla_attach_input(), "short"))
        .expect_err("bad key must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid attaches must not be sent");
}

#[test]
fn http_attach_sla_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let port = http(Rec::new(403, &denied));
    let err = run(port.attach_sla_with_key("t1", &sla_attach_input(), SLA_ATTACH_KEY))
        .expect_err("forbidden attach");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.attach_sla_with_key("t1", &sla_attach_input(), SLA_ATTACH_KEY))
        .expect_err("transport attach");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let port = http(Rec::new(200, r#"{"data":{"id":"t1","version":9}}"#));
    let err = run(port.attach_sla_with_key("t1", &sla_attach_input(), SLA_ATTACH_KEY))
        .expect_err("unbound receipt must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    let port = http(Rec::new(200, r#"{"data":{"id":"t2","version":3}}"#));
    let err = run(port.attach_sla_with_key("t1", &sla_attach_input(), SLA_ATTACH_KEY))
        .expect_err("foreign receipt must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
}

fn sla_policy_create_input() -> CreateSlaPolicy {
    CreateSlaPolicy {
        name: "Standard support".to_owned(),
        reason: "Approved operating target".to_owned(),
        spec: SlaPolicySpec {
            target_minutes: 480,
            pause_while_waiting: true,
            calendar: SlaCalendar {
                timezone: "Asia/Bangkok".to_owned(),
                weekdays: vec![1, 2, 3, 4, 5],
                opens_at_minute: 540,
                closes_at_minute: 1020,
                holidays: vec!["2026-12-25".to_owned()],
            },
        },
    }
}

#[test]
fn http_create_sla_policy_request_and_result() {
    let want_id = format!("support-policy-{SLA_POLICY_CREATE_KEY}");
    let rec = Rec::new(201, &format!(r#"{{"data":{{"id":{want_id:?},"version":1}}}}"#));
    let port = http(rec.clone());
    let done = run(port.create_sla_policy_with_key(&sla_policy_create_input(), SLA_POLICY_CREATE_KEY))
        .expect("policy create result");
    assert_eq!(done.id, want_id);
    assert_eq!(done.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].0.contains(r#""action":"create-policy""#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""name":"Standard support""#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""targetMinutes":480"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""pauseWhileWaiting":true"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""timezone":"Asia/Bangkok""#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""weekdays":[1,2,3,4,5]"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""opensAtMinute":540"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""closesAtMinute":1020"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""holidays":["2026-12-25"]"#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/sla"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(SLA_POLICY_CREATE_KEY)
    );
}

#[test]
fn http_create_sla_policy_write_validation_stays_local() {
    let rec = Rec::new(201, "{}");
    let port = http(rec.clone());
    let mut short_name = sla_policy_create_input();
    short_name.name = "x".to_owned();
    let err = run(port.create_sla_policy_with_key(&short_name, SLA_POLICY_CREATE_KEY))
        .expect_err("short name must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut short_reason = sla_policy_create_input();
    short_reason.reason = "no".to_owned();
    let err = run(port.create_sla_policy_with_key(&short_reason, SLA_POLICY_CREATE_KEY))
        .expect_err("short reason must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut no_target = sla_policy_create_input();
    no_target.spec.target_minutes = 0;
    let err = run(port.create_sla_policy_with_key(&no_target, SLA_POLICY_CREATE_KEY))
        .expect_err("zero target must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut spaced_zone = sla_policy_create_input();
    spaced_zone.spec.calendar.timezone = "Asia Bangkok".to_owned();
    let err = run(port.create_sla_policy_with_key(&spaced_zone, SLA_POLICY_CREATE_KEY))
        .expect_err("spaced timezone must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut no_days = sla_policy_create_input();
    no_days.spec.calendar.weekdays = Vec::new();
    let err = run(port.create_sla_policy_with_key(&no_days, SLA_POLICY_CREATE_KEY))
        .expect_err("missing weekdays must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut dup_days = sla_policy_create_input();
    dup_days.spec.calendar.weekdays = vec![1, 1];
    let err = run(port.create_sla_policy_with_key(&dup_days, SLA_POLICY_CREATE_KEY))
        .expect_err("repeated weekday must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut reversed = sla_policy_create_input();
    reversed.spec.calendar.closes_at_minute = reversed.spec.calendar.opens_at_minute;
    let err = run(port.create_sla_policy_with_key(&reversed, SLA_POLICY_CREATE_KEY))
        .expect_err("closing not after opening must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let mut bad_holiday = sla_policy_create_input();
    bad_holiday.spec.calendar.holidays = vec!["2026-02-30".to_owned()];
    let err = run(port.create_sla_policy_with_key(&bad_holiday, SLA_POLICY_CREATE_KEY))
        .expect_err("impossible holiday must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.create_sla_policy_with_key(&sla_policy_create_input(), "short"))
        .expect_err("bad key must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid policies must not be sent");
}

#[test]
fn http_create_sla_policy_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let port = http(Rec::new(403, &denied));
    let err = run(port.create_sla_policy_with_key(&sla_policy_create_input(), SLA_POLICY_CREATE_KEY))
        .expect_err("forbidden policy create");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_sla_policy_with_key(&sla_policy_create_input(), SLA_POLICY_CREATE_KEY))
        .expect_err("transport policy create");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let port = http(Rec::new(201, r#"{"data":{"id":"other-policy","version":1}}"#));
    let err = run(port.create_sla_policy_with_key(&sla_policy_create_input(), SLA_POLICY_CREATE_KEY))
        .expect_err("unbound receipt must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_change_sla_policy_request_and_result() {
    let rec = Rec::new(200, r#"{"data":{"id":"p1","version":2}}"#);
    let port = http(rec.clone());
    let change = SlaPolicyChangeInput::Approve {
        expected_version: 1,
        reason: "Reviewed and approved".to_owned(),
    };
    let done = run(port.change_sla_policy_with_key("p1", &change, SLA_POLICY_CHANGE_KEY))
        .expect("policy change result");
    assert_eq!(done.id, "p1");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].0.contains(r#""action":"approve""#),
        "{}",
        calls[0].0
    );
    assert!(calls[0].0.contains(r#""id":"p1""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""expectedVersion":1"#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/sla"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(SLA_POLICY_CHANGE_KEY)
    );
    let rec = Rec::new(200, r#"{"data":{"id":"p1","version":2}}"#);
    let port = http(rec.clone());
    let retire = SlaPolicyChangeInput::Retire {
        expected_version: 1,
        reason: "Superseded by new target".to_owned(),
    };
    let done = run(port.change_sla_policy_with_key("p1", &retire, SLA_POLICY_CHANGE_KEY))
        .expect("policy retire result");
    assert_eq!(done.version, 2);
    assert!(
        rec.calls()[0].0.contains(r#""action":"retire""#),
        "{}",
        rec.calls()[0].0
    );
}

#[test]
fn http_change_sla_policy_write_validation_stays_local() {
    let rec = Rec::new(200, r#"{"data":{"id":"p1","version":2}}"#);
    let port = http(rec.clone());
    let change = SlaPolicyChangeInput::Approve {
        expected_version: 1,
        reason: "Reviewed and approved".to_owned(),
    };
    let err = run(port.change_sla_policy_with_key("", &change, SLA_POLICY_CHANGE_KEY))
        .expect_err("empty id must fail");
    assert_eq!(
        err,
        SupportError::Invalid("policy id is required".to_owned())
    );
    let stale = SlaPolicyChangeInput::Approve {
        expected_version: 0,
        reason: "Reviewed and approved".to_owned(),
    };
    let err = run(port.change_sla_policy_with_key("p1", &stale, SLA_POLICY_CHANGE_KEY))
        .expect_err("stale version must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let short_reason = SlaPolicyChangeInput::Retire {
        expected_version: 1,
        reason: "no".to_owned(),
    };
    let err = run(port.change_sla_policy_with_key("p1", &short_reason, SLA_POLICY_CHANGE_KEY))
        .expect_err("short reason must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.change_sla_policy_with_key("p1", &change, "short"))
        .expect_err("bad key must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid changes must not be sent");
}

#[test]
fn http_change_sla_policy_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let change = SlaPolicyChangeInput::Approve {
        expected_version: 1,
        reason: "Reviewed and approved".to_owned(),
    };
    let port = http(Rec::new(403, &denied));
    let err = run(port.change_sla_policy_with_key("p1", &change, SLA_POLICY_CHANGE_KEY))
        .expect_err("forbidden change");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_sla_policy_with_key("p1", &change, SLA_POLICY_CHANGE_KEY))
        .expect_err("transport change");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let port = http(Rec::new(200, r#"{"data":{"id":"p1","version":7}}"#));
    let err = run(port.change_sla_policy_with_key("p1", &change, SLA_POLICY_CHANGE_KEY))
        .expect_err("unbound receipt must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_acknowledge_sla_request_and_result() {
    let rec = Rec::new(200, r#"{"data":{"id":"a1","version":5}}"#);
    let port = http(rec.clone());
    let input = SlaAcknowledge {
        expected_version: 4,
        reason: "Escalation accepted by on-call".to_owned(),
    };
    let done = run(port.acknowledge_sla_with_key("a1", &input, SLA_ACK_KEY))
        .expect("acknowledge result");
    assert_eq!(done.id, "a1");
    assert_eq!(done.version, 5);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].0.contains(r#""action":"acknowledge""#),
        "{}",
        calls[0].0
    );
    assert!(calls[0].0.contains(r#""id":"a1""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""expectedVersion":4"#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/support/sla"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(SLA_ACK_KEY));
}

#[test]
fn http_acknowledge_sla_write_validation_stays_local() {
    let rec = Rec::new(200, r#"{"data":{"id":"a1","version":5}}"#);
    let port = http(rec.clone());
    let input = SlaAcknowledge {
        expected_version: 4,
        reason: "Escalation accepted by on-call".to_owned(),
    };
    let err = run(port.acknowledge_sla_with_key("", &input, SLA_ACK_KEY))
        .expect_err("empty id must fail");
    assert_eq!(
        err,
        SupportError::Invalid("alert id is required".to_owned())
    );
    let stale = SlaAcknowledge {
        expected_version: 0,
        reason: "Escalation accepted by on-call".to_owned(),
    };
    let err = run(port.acknowledge_sla_with_key("a1", &stale, SLA_ACK_KEY))
        .expect_err("stale version must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let short_reason = SlaAcknowledge {
        expected_version: 4,
        reason: "no".to_owned(),
    };
    let err = run(port.acknowledge_sla_with_key("a1", &short_reason, SLA_ACK_KEY))
        .expect_err("short reason must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    let err = run(port.acknowledge_sla_with_key("a1", &input, "short"))
        .expect_err("bad key must fail");
    assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    assert!(rec.calls().is_empty(), "invalid acknowledgements must not be sent");
}

#[test]
fn http_acknowledge_sla_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let input = SlaAcknowledge {
        expected_version: 4,
        reason: "Escalation accepted by on-call".to_owned(),
    };
    let port = http(Rec::new(403, &denied));
    let err = run(port.acknowledge_sla_with_key("a1", &input, SLA_ACK_KEY))
        .expect_err("forbidden acknowledge");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.acknowledge_sla_with_key("a1", &input, SLA_ACK_KEY))
        .expect_err("transport acknowledge");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let port = http(Rec::new(200, r#"{"data":{"id":"a1","version":9}}"#));
    let err = run(port.acknowledge_sla_with_key("a1", &input, SLA_ACK_KEY))
        .expect_err("unbound receipt must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
}

fn bind_input() -> BindEvidence {
    BindEvidence {
        expected_version: 4,
        attachment_set_ids: vec!["set1".to_owned()],
        reason: "Printer photo evidence".to_owned(),
    }
}

fn revoke_input() -> RevokeEvidence {
    RevokeEvidence {
        expected_version: 4,
        attachment_id: "a1".to_owned(),
        reason: "Wrong file attached".to_owned(),
    }
}

#[test]
fn http_evidence_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let port = http(Rec::new(403, &denied));
    let err = run(port.bind_evidence_with_key("t1", &bind_input(), "support-evidence-bind-001"))
        .expect_err("forbidden bind");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.bind_evidence_with_key("t1", &bind_input(), "support-evidence-bind-001"))
        .expect_err("transport bind");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let port = http(Rec::new(403, &denied));
    let err = run(port.revoke_evidence_with_key("t1", &revoke_input(), "support-evidence-revoke-001"))
        .expect_err("forbidden revoke");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.revoke_evidence_with_key("t1", &revoke_input(), "support-evidence-revoke-001"))
        .expect_err("transport revoke");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let port = http(Rec::new(200, r#"{"data":{"id":"t1","version":9}}"#));
    let err = run(port.revoke_evidence_with_key("t1", &revoke_input(), "support-evidence-revoke-001"))
        .expect_err("unbound receipt must fail");
    assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_portal_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"FORBIDDEN","message":"{DENIED_MESSAGE}"}}}}"#);
    let port = http(Rec::new(403, &denied));
    let err = run(port.prepare_portal_with_key(&prepare_input(), "support-portal-prepare-001"))
        .expect_err("forbidden prepare");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.prepare_portal_with_key(&prepare_input(), "support-portal-prepare-001"))
        .expect_err("transport prepare");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let decision = PortalDecisionInput::Approve {
        expected_version: 1,
        reason: "Reviewed the summary".to_owned(),
    };
    let port = http(Rec::new(403, &denied));
    let err = run(port.decide_portal_with_key("b1", &decision, "support-portal-decision-001"))
        .expect_err("forbidden decision");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.decide_portal_with_key("b1", &decision, "support-portal-decision-001"))
        .expect_err("transport decision");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let respond = PortalRespond {
        expected_binding_version: 2,
        expected_response_version: 1,
        message: "The printer is repaired.".to_owned(),
        reason: "Engineer confirmed repair".to_owned(),
    };
    let port = http(Rec::new(403, &denied));
    let err = run(port.respond_portal_with_key("b1", &respond, "support-portal-respond-01"))
        .expect_err("forbidden respond");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.respond_portal_with_key("b1", &respond, "support-portal-respond-01"))
        .expect_err("transport respond");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
}

#[test]
fn http_service_team_write_forbidden_and_unknown() {
    let denied = format!(r#"{{"error":{{"code":"OWNER_REQUIRED","message":"{DENIED_MESSAGE}"}}}}"#);
    let port = http(Rec::new(403, &denied));
    let err = run(port.save_service_team_with_key(Some("team1"), &team_input(), TEAM_KEY))
        .expect_err("forbidden save");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.save_service_team_with_key(Some("team1"), &team_input(), TEAM_KEY))
        .expect_err("transport save");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err), "unknown result must stay retryable: {err:?}");
    assert_eq!(rec.calls().len(), 1, "one attempt may have reached the server");
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let mut create = team_input();
    create.expected_version = 1;
    let err = run(port.save_service_team_with_key(None, &create, TEAM_KEY))
        .expect_err("transport create save");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(403, &denied));
    let err = run(port.preview_service_team(None, &team_input())).expect_err("forbidden preview");
    assert_eq!(err, SupportError::Denied(DENIED_MESSAGE.to_owned()));
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.preview_service_team(None, &team_input())).expect_err("transport preview");
    assert_eq!(
        err,
        SupportError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn ticket_resubmit_after_reload_reuses_kept_key_for_identical_intent() {
    let kept =
        build_create_general("Printer down", "Branch printer is down").expect("kept intent builds");
    let identical = build_create_general("  Printer down ", " Branch printer is down")
        .expect("identical intent builds");
    let plan = ticket_key_plan(
        false,
        "",
        None,
        "support-ticket-kept-1",
        Some(&kept),
        &identical,
    );
    assert_eq!(plan, TicketKeyPlan::ReuseKept);
    let changed =
        build_create_general("Printer down again", "Branch printer is down").expect("changed intent builds");
    let plan = ticket_key_plan(
        false,
        "",
        None,
        "support-ticket-kept-1",
        Some(&kept),
        &changed,
    );
    assert_eq!(plan, TicketKeyPlan::Mint);
    let plan = ticket_key_plan(
        true,
        "support-ticket-live-1",
        Some(&kept),
        "support-ticket-live-1",
        Some(&kept),
        &changed,
    );
    assert_eq!(plan, TicketKeyPlan::BlockEdit);
}

#[test]
fn sibling_resubmit_after_reload_reuses_kept_key_for_identical_intent() {
    let incident = CreateIncident {
        ticket_id: "ticket-1".to_owned(),
        ticket_version: 3,
        title: "Bridge down".to_owned(),
        impact: "Branch offline".to_owned(),
        severity: "high".to_owned(),
        owner_id: "user-1".to_owned(),
        due_date: "2026-12-21".to_owned(),
    };
    let plan = key_plan(
        false,
        "",
        None,
        "support-incident-kept-1",
        Some(&incident),
        &incident,
        same_incident_create,
        true,
    );
    assert_eq!(plan, KeyPlan::ReuseKept);
    let mut changed_incident = incident.clone();
    changed_incident.title = "Bridge down again".to_owned();
    let plan = key_plan(
        false,
        "",
        None,
        "support-incident-kept-1",
        Some(&incident),
        &changed_incident,
        same_incident_create,
        true,
    );
    assert_eq!(plan, KeyPlan::Mint);

    let session = CreateSession {
        ticket_id: "ticket-1".to_owned(),
        ticket_version: 3,
        requested_for: "user-1".to_owned(),
        expires_at: 1766304000000,
        reason: "Needs remote help".to_owned(),
    };
    let plan = key_plan(
        false,
        "",
        None,
        "support-session-kept-1",
        Some(&session),
        &session,
        same_session_create,
        false,
    );
    assert_eq!(plan, KeyPlan::ReuseKept);
    let mut changed_session = session.clone();
    changed_session.reason = "Needs onsite help".to_owned();
    let plan = key_plan(
        true,
        "support-session-live-1",
        Some(&session),
        "support-session-live-1",
        Some(&session),
        &changed_session,
        same_session_create,
        false,
    );
    assert_eq!(plan, KeyPlan::BlockEdit);

    let policy = CreateSlaPolicy {
        name: "Support hours".to_owned(),
        reason: "Contract terms".to_owned(),
        spec: SlaPolicySpec {
            target_minutes: 480,
            pause_while_waiting: true,
            calendar: SlaCalendar {
                timezone: "Asia/Bangkok".to_owned(),
                weekdays: vec![1, 2, 3, 4, 5],
                opens_at_minute: 540,
                closes_at_minute: 1020,
                holidays: Vec::new(),
            },
        },
    };
    let plan = key_plan(
        false,
        "",
        None,
        "support-sla-policy-kept-1",
        Some(&policy),
        &policy,
        same_create_sla_policy,
        false,
    );
    assert_eq!(plan, KeyPlan::ReuseKept);

    let desk = CreateDeskRequest {
        kind: "it".to_owned(),
        category: "it".to_owned(),
        title: "Laptop".to_owned(),
        description: "Need laptop".to_owned(),
        location: "Bangkok".to_owned(),
        impact: "normal".to_owned(),
        branch_id: None,
        department_id: None,
        needed_date: "2026-12-24".to_owned(),
        currency: "THB".to_owned(),
        items: vec![DeskRequestItem {
            description: "Laptop".to_owned(),
            quantity: "1".to_owned(),
            unit: "piece".to_owned(),
            estimated_cost: "1000".to_owned(),
        }],
        parent_request_id: None,
    };
    let plan = key_plan(
        false,
        "",
        None,
        "support-desk-kept-1",
        Some(&desk),
        &desk,
        same_create_desk_request,
        true,
    );
    assert_eq!(plan, KeyPlan::ReuseKept);

    let team = ServiceTeamInput {
        name: "Field team".to_owned(),
        active: true,
        expected_version: 1,
        members: Vec::new(),
        coverage: Vec::new(),
    };
    let plan = key_plan(
        false,
        "",
        None,
        "support-team-kept-1",
        Some(&team),
        &team,
        same_service_team_input,
        false,
    );
    assert_eq!(plan, KeyPlan::ReuseKept);

    let portal = CreatePortalBinding {
        ticket_id: "ticket-1".to_owned(),
        ticket_version: 2,
        customer_name: "Ada".to_owned(),
        email: "ada@example.com".to_owned(),
        subject: "Case update".to_owned(),
        summary: "Summary".to_owned(),
        expires_at: 1893456000000,
        reason: "Customer request".to_owned(),
    };
    let plan = key_plan(
        false,
        "",
        None,
        "support-portal-kept-1",
        Some(&portal),
        &portal,
        same_portal_prepare,
        false,
    );
    assert_eq!(plan, KeyPlan::ReuseKept);
}

#[test]
fn http_window_switch_replaces_scoped_context_and_invalid_window_sends_nothing() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"sources":[],"canCreate":false,"canCreateOrder":false,"ownReportsOnly":false}}"#,
    );
    let poison: Vec<(String, String)> = [
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
    ]
    .iter()
    .map(|name| (name.to_string(), "stale".to_string()))
    .collect();
    let first = HttpSupportPort::new(
        "http://127.0.0.1:4100",
        "acme",
        poison.clone(),
        rec.clone(),
    )
    .with_context(ctx());
    run(first.list_tickets()).expect("first window page");
    let second_ctx =
        Context::new("co2", "asg2", 9, 5, None, Some("ops".to_owned())).expect("second window");
    let second = HttpSupportPort::new(
        "http://127.0.0.1:4100",
        "acme",
        poison,
        rec.clone(),
    )
    .with_context(second_ctx);
    run(second.list_tickets()).expect("second window page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert_eq!(
            call.1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support"
        );
        assert_eq!(header(&call.2, "host"), None);
        for (_, value) in &call.2 {
            assert_ne!(value, "stale");
        }
    }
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
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-revision"), Some("9"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment-version"),
        Some("5")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-workspace-branch"), None);
    assert_eq!(
        header(&calls[1].2, "x-erpx-workspace-department"),
        Some("ops")
    );
    for name in [
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
    ] {
        assert_eq!(
            calls[1]
                .2
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .count(),
            if name == "x-erpx-workspace-branch" {
                0
            } else {
                1
            },
            "{name}"
        );
    }
    assert!(Context::new("co2", "asg2", 9, 0, None, None).is_none());
    assert!(Context::new("co2", "asg2", 9, 5, Some("Bad Branch".to_owned()), None).is_none());
    assert!(Context::new("", "asg2", 9, 5, None, None).is_none());
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn stale_context_user_dropped_without_valid_replacement() {
    let body = r#"{"data":{"items":[],"sources":[],"canCreate":false,"canCreateOrder":false,"ownReportsOnly":false}}"#;
    let stale: Vec<(String, String)> = vec![
        ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
        ("X-ErPx-CoNtExT-UsEr".to_owned(), "stale-user".to_owned()),
    ];
    let replacements: Vec<Option<String>> = vec![
        None,
        Some(String::new()),
        Some("bad\nuser".to_owned()),
        Some("x".repeat(257)),
    ];
    for replacement in replacements {
        let rec = Rec::new(200, body);
        let mut port = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale.clone(),
            rec.clone(),
        )
        .with_context(ctx());
        if let Some(user) = &replacement {
            port = port.with_context_user(user.clone());
        }
        let page = run(port.list_tickets()).expect("ticket list");
        assert!(page.items.is_empty());
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            0,
            "{replacement:?} must transmit no context user"
        );
        assert!(
            calls[0].2.iter().all(|(_, value)| value != "stale-user"),
            "{replacement:?} must not transmit stale-user"
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    }
    let rec = Rec::new(200, body);
    let port = HttpSupportPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale,
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    let page = run(port.list_tickets()).expect("ticket list");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        1
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
    assert!(calls[0].2.iter().all(|(_, value)| value != "stale-user"));
}

#[test]
fn sequential_user_switch_clears_prior_actor_then_valid_stamps_once() {
    let body = r#"{"data":{"items":[],"sources":[],"canCreate":false,"canCreateOrder":false,"ownReportsOnly":false}}"#;
    let rec = Rec::new(200, body);
    let port = http(rec.clone())
        .with_context_user("actor-a")
        .with_context_user("bad\nactor-b");
    let page = run(port.list_tickets()).expect("ticket list after invalid switch");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        0,
        "invalid second stamp must transmit no context user"
    );
    assert!(
        calls[0].2.iter().all(|(_, value)| value != "actor-a"),
        "outgoing request must not retain actor-a"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let port = port.with_context_user("actor-c");
    let page = run(port.list_tickets()).expect("ticket list after valid switch");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[1]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        1
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("actor-c"));
    assert!(calls[1].2.iter().all(|(_, value)| value != "actor-a"));
}

#[test]
fn customer_portal_href_escapes_slug_and_binding_id() {
    let binding = portal_binding("p 2#x?y", "approved");
    assert_eq!(
        customer_portal_href("acme", &binding).as_deref(),
        Some("/customer-portal/acme/tickets#support-ticket-p%202%23x%3Fy")
    );
    let unicode = portal_binding("p-é", "approved");
    assert_eq!(
        customer_portal_href("acme", &unicode).as_deref(),
        Some("/customer-portal/acme/tickets#support-ticket-p-%C3%A9")
    );
    let plain = portal_binding("p.2-3_4~5", "approved");
    assert_eq!(
        customer_portal_href("north-star_1", &plain).as_deref(),
        Some("/customer-portal/north-star_1/tickets#support-ticket-p.2-3_4~5")
    );
    for bad in ["acme/hq west", "café", "north-star_1.~x", "Acme", "a/b", "a b", "..", ".", ""] {
        assert_eq!(customer_portal_href(bad, &binding), None, "{bad}");
    }
    assert_eq!(customer_portal_href(&"a".repeat(129), &binding), None);
    assert!(customer_portal_href(&"a".repeat(128), &binding).is_some());
    for status in ["Approved", "APPROVED", " approved", "approved "] {
        let candidate = portal_binding("p9", status);
        assert_eq!(customer_portal_href("acme", &candidate), None, "{status}");
    }
}

#[test]
fn http_customer_portal_never_sends_scoped_or_stale_authority() {
    let body = r#"{"data":{"schemaAvailable":true,"contextKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","items":[{"id":"pb1","ticketId":"t1","subject":"Printer updates","summary":"Printer is down on floor 3","customerName":"Acme Co","version":2,"expiresAt":1767225600000,"response":{"id":"resp1","version":1,"message":"We replaced the fuser.","publishedAt":1767225600000},"acknowledgedAt":null,"sharedFiles":[{"linkId":"link1","label":"Printer photo","previewAvailable":true}]}]}}"#;
    let poison: Vec<(String, String)> = [
        ("x-erpx-context-company", "stale-co"),
        ("x-erpx-context-assignment", "stale-asg"),
        ("x-erpx-context-revision", "99"),
        ("x-erpx-context-assignment-version", "99"),
        ("x-erpx-workspace-branch", "stale-branch"),
        ("x-erpx-workspace-department", "stale-dept"),
        ("x-erpx-context-module", "stale-module"),
        ("x-erpx-context-destination", "stale-dest"),
        ("x-erpx-context-proof", "stale-proof"),
        ("x-erpx-context-role", "stale-role"),
        ("x-erpx-context-roles", "stale-roles"),
        ("x-erpx-requested-company", "stale-req"),
        ("x-erpx-context-user", "stale-user"),
        ("X-ERPX-CONTEXT-COMPANY", "stale-co-2"),
        ("host", "acme.jesadakorn.com"),
        ("authorization", "Bearer current"),
        ("x-custom", "kept"),
    ]
    .iter()
    .map(|(name, value)| (name.to_string(), value.to_string()))
    .collect();
    let rec = Rec::new(200, body);
    let port = HttpSupportPort::new("http://127.0.0.1:4100", "acme", poison, rec.clone())
        .with_context(ctx())
        .with_context_user("u-1");
    let workspace = run(port.customer_portal_workspace()).expect("customer portal");
    assert!(workspace.schema_available);
    assert_eq!(workspace.items.len(), 1);
    assert_eq!(workspace.items[0].id, "pb1");
    assert_eq!(workspace.items[0].ticket_id, "t1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/customer-portal/acme/tickets"
    );
    for name in [
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
        "x-erpx-context-module",
        "x-erpx-context-destination",
        "x-erpx-context-proof",
        "x-erpx-context-role",
        "x-erpx-context-roles",
        "x-erpx-requested-company",
        "x-erpx-context-user",
    ] {
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .count(),
            0,
            "{name}"
        );
    }
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer current"));
    assert_eq!(header(&calls[0].2, "x-custom"), Some("kept"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
}

use dioxus::prelude::*;

fn record_text(mutations: &dioxus::dioxus_vdom::Mutations) -> String {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation};
    let mut text = String::new();
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value }
                if value.len() <= 512 =>
            {
                text.push_str(value);
                text.push('\n');
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } if value.len() <= 512 => {
                text.push_str(value);
                text.push('\n');
            }
            _ => {}
        }
    }
    text
}

fn settle(dom: &mut VirtualDom) -> String {
    dom.rebuild_in_place();
    let mut text = String::new();
    for _ in 0..16 {
        text.push_str(&record_text(&dom.render_immediate_to_vec()));
    }
    text
}

fn settle_full(dom: &mut VirtualDom) -> String {
    let mut text = record_text(&dom.rebuild_to_vec());
    for _ in 0..16 {
        dom.process_events();
        text.push_str(&record_text(&dom.render_immediate_to_vec()));
    }
    text
}

#[derive(Default)]
struct RecordStub {
    tickets: Vec<TicketDetail>,
    incidents: Vec<IncidentDetail>,
    sessions: Vec<SessionDetail>,
    desk_request: Option<DeskRequestDetail>,
    desk_error: Option<SupportError>,
    portal: Option<PortalWorkspace>,
    portal_list: Option<Result<PortalWorkspace, SupportError>>,
    ticket_error: Option<SupportError>,
    incident_error: Option<SupportError>,
    session_error: Option<SupportError>,
    portal_error: Option<SupportError>,
}

impl SupportPort for RecordStub {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
    }

    fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
        Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
    }

    fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
        Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
    }

    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        let found = self.tickets.iter().find(|item| item.ticket.id == id).cloned();
        match &self.ticket_error {
            Some(error) => {
                let error = error.clone();
                Box::pin(async move { Err(error) })
            }
            None => Box::pin(async move { Ok(found) }),
        }
    }

    fn get_desk_request_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<DeskRequestDetail>> {
        let found = self
            .desk_request
            .as_ref()
            .filter(|item| item.id == id)
            .cloned();
        match &self.desk_error {
            Some(error) => {
                let error = error.clone();
                Box::pin(async move { Err(error) })
            }
            None => Box::pin(async move { Ok(found) }),
        }
    }

    fn get_incident_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
        let found = self
            .incidents
            .iter()
            .find(|item| item.incident.id == id)
            .cloned();
        match &self.incident_error {
            Some(error) => {
                let error = error.clone();
                Box::pin(async move { Err(error) })
            }
            None => Box::pin(async move { Ok(found) }),
        }
    }

    fn get_session_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SessionDetail>> {
        let found = self
            .sessions
            .iter()
            .find(|item| item.session.id == id)
            .cloned();
        match &self.session_error {
            Some(error) => {
                let error = error.clone();
                Box::pin(async move { Err(error) })
            }
            None => Box::pin(async move { Ok(found) }),
        }
    }

    fn portal_workspace<'a>(&'a self, _ticket_id: Option<&'a str>) -> Fut<'a, PortalWorkspace> {
        match &self.portal_list {
            Some(Ok(page)) => {
                let page = page.clone();
                Box::pin(async move { Ok(page) })
            }
            Some(Err(error)) => {
                let error = error.clone();
                Box::pin(async move { Err(error) })
            }
            None => {
                let page = self.portal.clone();
                Box::pin(async move {
                    page.ok_or_else(|| SupportError::Unavailable("stub".into()))
                })
            }
        }
    }

    fn get_portal_binding<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
        let found = self.portal.clone();
        match &self.portal_error {
            Some(error) => {
                let error = error.clone();
                Box::pin(async move { Err(error) })
            }
            None => Box::pin(async move { Ok(found) }),
        }
    }
}

#[derive(Clone)]
struct RecordProps {
    port: Arc<dyn SupportPort>,
}

fn case_root(props: RecordProps) -> Element {
    CaseRecord(props.port, "acme".to_owned(), "t2".to_owned())
}

fn desk_root(props: RecordProps) -> Element {
    DeskRecord(props.port, "acme".to_owned(), "t1".to_owned())
}

fn incident_root(props: RecordProps) -> Element {
    IncidentRecord(props.port, "acme".to_owned(), "i1".to_owned())
}

fn session_root(props: RecordProps) -> Element {
    SessionRecord(props.port, "acme".to_owned(), "s1".to_owned())
}

fn portal_record_root(props: RecordProps) -> Element {
    PortalRecord(props.port, "acme".to_owned(), "b1".to_owned())
}

fn portal_b9_root(props: RecordProps) -> Element {
    PortalRecord(props.port, "acme".to_owned(), "b9".to_owned())
}

fn portal_list_root(props: RecordProps) -> Element {
    PortalList(props.port, "acme".to_owned())
}

#[derive(Clone)]
struct NavProps {
    port: Arc<dyn SupportPort>,
    start: String,
    slot: Arc<Mutex<Option<Signal<String>>>>,
}

#[component]
fn nav_case_root(props: NavProps) -> Element {
    let current = use_signal(|| props.start.clone());
    if let Ok(mut held) = props.slot.lock() {
        *held = Some(current);
    }
    let id = current.read().clone();
    CaseRecord(props.port.clone(), "acme".to_owned(), id)
}

#[component]
fn nav_incident_root(props: NavProps) -> Element {
    let current = use_signal(|| props.start.clone());
    if let Ok(mut held) = props.slot.lock() {
        *held = Some(current);
    }
    let id = current.read().clone();
    IncidentRecord(props.port.clone(), "acme".to_owned(), id)
}

#[component]
fn nav_desk_root(props: NavProps) -> Element {
    let current = use_signal(|| props.start.clone());
    if let Ok(mut held) = props.slot.lock() {
        *held = Some(current);
    }
    let id = current.read().clone();
    DeskRecord(props.port.clone(), "acme".to_owned(), id)
}

#[component]
fn nav_session_root(props: NavProps) -> Element {
    let current = use_signal(|| props.start.clone());
    if let Ok(mut held) = props.slot.lock() {
        *held = Some(current);
    }
    let id = current.read().clone();
    SessionRecord(props.port.clone(), "acme".to_owned(), id)
}

#[component]
fn nav_portal_root(props: NavProps) -> Element {
    let current = use_signal(|| props.start.clone());
    if let Ok(mut held) = props.slot.lock() {
        *held = Some(current);
    }
    let id = current.read().clone();
    PortalRecord(props.port.clone(), "acme".to_owned(), id)
}

fn nav_slot() -> Arc<Mutex<Option<Signal<String>>>> {
    Arc::new(Mutex::new(None))
}

fn nav_go(dom: &mut VirtualDom, slot: &Arc<Mutex<Option<Signal<String>>>>, id: &str) {
    let _guard = dioxus::dioxus_vdom::RuntimeGuard::new(dom.runtime());
    let mut signal = slot
        .lock()
        .expect("slot lock")
        .clone()
        .expect("nav signal held");
    signal.set(id.to_owned());
}

fn case_detail_fixture() -> TicketDetail {
    let mut detail = ticket_detail("open");
    detail.ticket = kind_ticket("t2", "Order broken", "sales_order");
    detail.ticket.issue = "Item damaged".to_owned();
    detail.ticket.customer_name = "Acme Co".to_owned();
    detail
}

fn session_detail_fixture(id: &str, customer: &str) -> SessionDetail {
    SessionDetail {
        session: SupportSession {
            id: id.to_owned(),
            ticket_id: "t1".to_owned(),
            ticket_version: 1,
            title: "Printer help".to_owned(),
            order_number: "SO-9".to_owned(),
            customer_name: customer.to_owned(),
            requested_for: "u9".to_owned(),
            requested_for_name: "Fern".to_owned(),
            reason: "Needs remote help".to_owned(),
            status: "pending".to_owned(),
            effective_status: "approved".to_owned(),
            created_by: "u1".to_owned(),
            reviewed_by: String::new(),
            expires_at: 1_767_229_200_000,
            version: 1,
            can_review: false,
            can_manage: false,
            can_approve: false,
            can_issue_capability: false,
        },
        capabilities: vec![SessionCapability {
            id: "c1".to_owned(),
            code: "customer_order_context".to_owned(),
            status: "active".to_owned(),
            reason: "View order".to_owned(),
            issued_by: "u2".to_owned(),
            version: 2,
        }],
        history: vec![SessionHistoryEvent {
            id: "h1".to_owned(),
            version: 1,
            action: "request".to_owned(),
            reason: "Needs remote help".to_owned(),
            status: "pending".to_owned(),
        }],
    }
}

fn portal_page_fixture() -> PortalWorkspace {
    let mut page = portal_workspace(true);
    page.bindings = vec![portal_binding("b1", "draft")];
    page
}

#[test]
fn case_record_renders_matching_customer_case_section() {
    let stub = RecordStub {
        tickets: vec![case_detail_fixture()],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(case_root, RecordProps { port });
    let text = settle_full(&mut dom);
    for needle in ["Service cases", "Order broken", "Item damaged", "sales_order"] {
        assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
    }
    assert!(!text.contains("Case not found"), "{text}");
}

#[test]
fn case_record_forbidden_falls_back_without_server_detail() {
    let stub = RecordStub {
        ticket_error: Some(SupportError::Denied("other-holding-secret-scope".into())),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(case_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "{text}"
    );
    assert!(!text.contains("other-holding-secret-scope"), "{text}");
    assert!(!text.contains("Case not found"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
}

#[test]
fn case_record_shows_no_stale_case_after_navigation() {
    let general = ticket_detail("open");
    let stub = RecordStub {
        tickets: vec![case_detail_fixture(), general],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let slot = nav_slot();
    let mut dom = VirtualDom::new_with_props(
        nav_case_root,
        NavProps {
            port,
            start: "t2".to_owned(),
            slot: slot.clone(),
        },
    );
    let first = settle(&mut dom);
    assert!(first.contains("Order broken"), "{first}");
    nav_go(&mut dom, &slot, "t1");
    let text = settle(&mut dom);
    assert!(text.contains("Case not found"), "{text}");
    assert!(!text.contains("Order broken"), "{text}");
    assert!(!text.contains("Item damaged"), "{text}");
}

#[test]
fn incident_record_renders_matching_incident_section() {
    let stub = RecordStub {
        incidents: vec![incident_detail("investigating")],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(incident_root, RecordProps { port });
    let text = settle(&mut dom);
    for needle in ["Incident", "Branch outage", "Branch offline", "investigating"] {
        assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
    }
    assert!(!text.contains("Incident not found"), "{text}");
}

#[test]
fn incident_record_forbidden_falls_back_without_server_detail() {
    let stub = RecordStub {
        incident_error: Some(SupportError::Denied("other-holding-secret-scope".into())),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(incident_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "{text}"
    );
    assert!(!text.contains("other-holding-secret-scope"), "{text}");
    assert!(!text.contains("Incident not found"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
}

#[test]
fn incident_record_shows_no_stale_incident_after_navigation() {
    let mut second = incident_detail("open");
    second.incident = incident("i2", "Card payments delayed");
    second.incident.impact = "Card payments delayed at tills".to_owned();
    let stub = RecordStub {
        incidents: vec![incident_detail("investigating"), second],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let slot = nav_slot();
    let mut dom = VirtualDom::new_with_props(
        nav_incident_root,
        NavProps {
            port,
            start: "i1".to_owned(),
            slot: slot.clone(),
        },
    );
    let first = settle(&mut dom);
    assert!(first.contains("Branch outage"), "{first}");
    nav_go(&mut dom, &slot, "i2");
    let text = settle(&mut dom);
    assert!(text.contains("Card payments delayed"), "{text}");
    assert!(!text.contains("Branch outage"), "{text}");
    assert!(!text.contains("Branch offline"), "{text}");
}

#[test]
fn desk_record_renders_matching_general_ticket_section() {
    let stub = RecordStub {
        tickets: vec![ticket_detail("open")],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let text = settle_full(&mut dom);
    for needle in ["Service desk", "Cannot print", "Printer down"] {
        assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
    }
    assert!(!text.contains("Desk ticket not found"), "{text}");
}

#[test]
fn desk_record_request_id_renders_server_submit_action() {
    let stub = RecordStub {
        desk_request: Some(DeskRequestDetail {
            id: "t1".to_owned(),
            kind: "service".to_owned(),
            state: "draft".to_owned(),
            version: 1,
            title: "Fix pump".to_owned(),
            actions: vec![
                "edit".to_owned(),
                "submit".to_owned(),
                "cancel".to_owned(),
            ],
            handlers: Vec::new(),
        }),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let text = settle_full(&mut dom);
    for needle in ["Fix pump", "draft", "Submit request", "Cancel request"] {
        assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
    }
    assert!(!text.contains("Edit request"), "{text}");
    assert!(!text.contains("Desk ticket not found"), "{text}");

    let stub = RecordStub {
        desk_error: Some(SupportError::Denied("other-holding-secret-scope".into())),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "{text}"
    );
    assert!(!text.contains("other-holding-secret-scope"), "{text}");
    assert!(!text.contains("Fix pump"), "{text}");
    assert!(!text.contains("Submit request"), "{text}");
}

fn desk_detail_fixture(actions: Vec<String>) -> DeskRequestDetail {
    DeskRequestDetail {
        id: "t1".to_owned(),
        kind: "service".to_owned(),
        state: "draft".to_owned(),
        version: 1,
        title: "Fix pump".to_owned(),
        actions,
        handlers: vec![DeskHandler {
            user_id: "user-1".to_owned(),
            name: "Ada".to_owned(),
        }],
    }
}

fn desk_progress_detail(kind: &str, id: &str) -> DeskRequestDetail {
    DeskRequestDetail {
        id: id.to_owned(),
        kind: kind.to_owned(),
        state: "in_progress".to_owned(),
        version: 2,
        title: "Buy pump seals".to_owned(),
        actions: Vec::new(),
        handlers: Vec::new(),
    }
}

#[test]
fn desk_purchase_progress_href_is_canonical_for_purchase_requests() {
    let request = desk_progress_detail("purchase", "req-1");
    assert_eq!(
        desk_purchase_progress_href("acme", &request).as_deref(),
        Some("/holdings/acme/purchasing/requisitions/req-1/progress")
    );
    let marked = desk_progress_detail("purchase", "req_1.2:3");
    assert_eq!(
        desk_purchase_progress_href("north-star_1", &marked).as_deref(),
        Some("/holdings/north-star_1/purchasing/requisitions/req_1.2:3/progress")
    );
    let boundary = desk_progress_detail("purchase", &"r".repeat(200));
    assert!(desk_purchase_progress_href("acme", &boundary).is_some());
}

#[test]
fn desk_purchase_progress_href_rejects_other_kinds() {
    for kind in ["service", "equipment", "", "Purchase", " purchase", "purchase "] {
        let request = desk_progress_detail(kind, "req-1");
        assert_eq!(
            desk_purchase_progress_href("acme", &request),
            None,
            "kind {kind:?}"
        );
    }
}

#[test]
fn desk_purchase_progress_href_rejects_unsafe_ids_and_slugs() {
    for id in [
        "",
        " ",
        " req-1",
        "req-1 ",
        "req/1",
        "req\\1",
        "req?next=evil",
        "req#frag",
        "req%2f1",
        "req 1",
        "req\t1",
        ".",
        "..",
        "req..1",
        "../evil",
    ] {
        let request = desk_progress_detail("purchase", id);
        assert_eq!(
            desk_purchase_progress_href("acme", &request),
            None,
            "id {id:?}"
        );
    }
    let overlong = desk_progress_detail("purchase", &"r".repeat(201));
    assert_eq!(desk_purchase_progress_href("acme", &overlong), None);
    let request = desk_progress_detail("purchase", "req-1");
    for slug in [
        "",
        "../evil",
        "acme/evil",
        "Acme",
        "acme.example.com",
        "acme?next=evil",
        "acme#evil",
    ] {
        assert_eq!(
            desk_purchase_progress_href(slug, &request),
            None,
            "slug {slug:?}"
        );
    }
    assert_eq!(
        desk_purchase_progress_href(&"a".repeat(129), &request),
        None
    );
    assert!(desk_purchase_progress_href(&"a".repeat(128), &request).is_some());
}

#[test]
fn desk_record_purchase_request_renders_progress_entry() {
    let stub = RecordStub {
        desk_request: Some(desk_progress_detail("purchase", "t1")),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let text = settle_full(&mut dom);
    assert!(
        text.contains("/holdings/acme/purchasing/requisitions/t1/progress"),
        "{text}"
    );
    assert!(text.contains("View purchase-to-payment progress"), "{text}");
}

#[test]
fn desk_record_service_request_hides_progress_entry() {
    let stub = RecordStub {
        desk_request: Some(desk_progress_detail("service", "t1")),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let text = settle_full(&mut dom);
    assert!(!text.contains("purchasing/requisitions"), "{text}");
    assert!(!text.contains("View purchase-to-payment progress"), "{text}");
}

#[test]
fn desk_actions_offer_only_mutating_server_actions() {
    let detail = desk_detail_fixture(vec![
        "edit".to_owned(),
        "submit".to_owned(),
        " submit ".to_owned(),
        "cancel".to_owned(),
        "resource-request".to_owned(),
        "assign".to_owned(),
        "link-order".to_owned(),
        "bogus".to_owned(),
    ]);
    assert_eq!(
        desk_request_actions(&detail),
        vec!["submit", "cancel", "assign", "link-order"]
    );
    assert!(desk_request_mutating("submit"));
    assert!(desk_request_mutating("assign"));
    assert!(!desk_request_mutating("edit"));
    assert!(!desk_request_mutating("resource-request"));
    assert!(desk_request_mutating("link-order"));
    assert_eq!(desk_request_action_label("assign"), "Assign handler");
    assert_eq!(desk_request_action_label("link-order"), "Link purchase order");
    assert!(build_desk_request_action(&detail, "edit", "", "", "").is_err());
    assert!(build_desk_request_action(&detail, "bogus", "", "", "").is_err());
    assert_eq!(
        build_desk_request_action(&detail, "submit", " go ", "user-1", "order-ignored")
            .expect("submit builds"),
        (
            "submit".to_owned(),
            1,
            "go".to_owned(),
            String::new(),
            String::new()
        )
    );
    assert!(build_desk_request_action(&detail, "link-order", "", "", " ").is_err());
    assert!(build_desk_request_action(&detail, "link-order", "", "", &"x".repeat(181)).is_err());
    assert_eq!(
        build_desk_request_action(&detail, "link-order", " ", "", " order-7 ").expect("link builds"),
        (
            "link-order".to_owned(),
            1,
            "".to_owned(),
            String::new(),
            "order-7".to_owned()
        )
    );
    assert!(desk_request_conflict(&SupportError::Conflict("stale".into())));
    assert!(!desk_request_conflict(&SupportError::Unavailable("down".into())));
    assert!(DESK_CONFLICT_TEXT.contains("Reload"));
}

#[test]
fn desk_assign_and_resolve_build_only_from_offered_actions() {
    let detail = desk_detail_fixture(vec!["assign".to_owned(), "resolve".to_owned()]);
    assert_eq!(
        build_desk_request_action(&detail, "assign", "", " user-1 ", "").expect("assign builds"),
        ("assign".to_owned(), 1, String::new(), "user-1".to_owned(), String::new())
    );
    assert!(build_desk_request_action(&detail, "assign", "", "", "").is_err());
    assert!(build_desk_request_action(&detail, "assign", "", "user-9", "").is_err());
    let submit_only = desk_detail_fixture(vec!["submit".to_owned()]);
    assert!(build_desk_request_action(&submit_only, "assign", "", "user-1", "").is_err());
    assert!(build_desk_request_action(&detail, "resolve", "", "", "").is_err());
    assert!(build_desk_request_action(&detail, "resolve", " x ", "", "").is_err());
    assert_eq!(
        build_desk_request_action(&detail, "resolve", " pump replaced ", "user-1", "")
            .expect("resolve builds"),
        (
            "resolve".to_owned(),
            1,
            "pump replaced".to_owned(),
            String::new(),
            String::new()
        )
    );
}

#[test]
fn desk_reject_requires_offered_action_and_rejection_note() {
    let detail = desk_detail_fixture(vec!["reject".to_owned()]);
    assert_eq!(desk_request_actions(&detail), vec!["reject"]);
    assert!(desk_request_mutating("reject"));
    assert_eq!(desk_request_action_label("reject"), "Reject request");
    assert!(build_desk_request_action(&detail, "reject", "", "", "").is_err());
    assert!(build_desk_request_action(&detail, "reject", " x ", "", "").is_err());
    assert_eq!(
        build_desk_request_action(&detail, "reject", " Not defensible ", "", "")
            .expect("reject builds"),
        (
            "reject".to_owned(),
            1,
            "Not defensible".to_owned(),
            String::new(),
            String::new()
        )
    );
    let unoffered = desk_detail_fixture(vec!["cancel".to_owned()]);
    assert!(build_desk_request_action(&unoffered, "reject", "Not defensible", "", "").is_err());
}

#[test]
fn desk_fallback_request_covers_ticket_probe_outcomes() {
    let general = ticket_detail("open");
    assert!(desk_fallback_request("t1", &Ok(None)));
    assert!(desk_fallback_request(
        "t1",
        &Err(SupportError::NotFound)
    ));
    assert!(desk_fallback_request(
        "t1",
        &Err(SupportError::Denied("scope".into()))
    ));
    assert!(desk_fallback_request(
        "t1",
        &Err(SupportError::Unavailable(
            "malformed ticket row in Support response".into()
        ))
    ));
    assert!(!desk_fallback_request("t1", &Err(SupportError::Unauthorized)));
    assert!(!desk_fallback_request(
        "t1",
        &Err(SupportError::Invalid("bad".into()))
    ));
    assert!(!desk_fallback_request("t1", &Ok(Some(general))));
    let mut case = ticket_detail("open");
    case.ticket = kind_ticket("t1", "Order broken", "sales_order");
    assert!(desk_fallback_request("t1", &Ok(Some(case.clone()))));
    case.ticket.managed = true;
    assert!(!desk_fallback_request("t1", &Ok(Some(case))));
    let mut wrong_id = ticket_detail("open");
    wrong_id.ticket = kind_ticket("t9", "Order broken", "sales_order");
    assert!(!desk_fallback_request("t1", &Ok(Some(wrong_id))));
}

#[test]
fn desk_record_falls_back_to_request_when_ticket_probe_fails() {
    for ticket_error in [
        SupportError::NotFound,
        SupportError::Denied("other-holding-secret-scope".into()),
        SupportError::Unavailable("malformed ticket row in Support response".into()),
    ] {
        let stub = RecordStub {
            ticket_error: Some(ticket_error),
            desk_request: Some(desk_detail_fixture(vec![
                "edit".to_owned(),
                "submit".to_owned(),
            ])),
            ..Default::default()
        };
        let port: Arc<dyn SupportPort> = Arc::new(stub);
        let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
        let text = settle_full(&mut dom);
        assert!(text.contains("Fix pump"), "{text}");
        assert!(text.contains("Submit request"), "{text}");
        assert!(!text.contains("Edit request"), "{text}");
        assert!(!text.contains("other-holding-secret-scope"), "{text}");
        assert!(!text.contains("Desk ticket not found"), "{text}");
    }
}

#[test]
fn desk_record_mismatched_ticket_falls_back_unless_managed() {
    let mut case = ticket_detail("open");
    case.ticket = kind_ticket("t1", "Order broken", "sales_order");
    let stub = RecordStub {
        tickets: vec![case],
        desk_request: Some(desk_detail_fixture(vec!["submit".to_owned()])),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let text = settle_full(&mut dom);
    assert!(text.contains("Fix pump"), "{text}");
    assert!(!text.contains("Order broken"), "{text}");

    let mut managed = ticket_detail("open");
    managed.ticket = kind_ticket("t1", "Order broken", "sales_order");
    managed.ticket.managed = true;
    let stub = RecordStub {
        tickets: vec![managed],
        desk_request: Some(desk_detail_fixture(vec!["submit".to_owned()])),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let text = settle_full(&mut dom);
    assert!(!text.contains("Fix pump"), "{text}");
    assert!(text.contains("Desk ticket not found"), "{text}");

    let mut case = ticket_detail("open");
    case.ticket = kind_ticket("t1", "Order broken", "sales_order");
    let stub = RecordStub {
        tickets: vec![case],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let text = settle_full(&mut dom);
    assert!(text.contains("Desk ticket not found"), "{text}");
    assert!(!text.contains("Order broken"), "{text}");
}

#[test]
fn session_record_rejects_prior_record_identity() {
    let prior = session_detail_fixture("s2", "Other Co");
    let stub = RecordStub {
        sessions: vec![prior],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(session_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(text.contains(CASE_DENIED_TEXT), "{text}");
    assert!(!text.contains("Support session not found"), "{text}");
    assert!(!text.contains("Other Co"), "{text}");
    assert!(!text.contains("Needs remote help"), "{text}");
}

#[test]
fn portal_record_renders_matching_binding_and_case_handoff() {
    let stub = RecordStub {
        portal: Some(portal_page_fixture()),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(portal_record_root, RecordProps { port });
    let text = settle_full(&mut dom);
    for needle in [
        "Customer ticket access",
        "Selected Helpdesk case",
        "Cannot print",
        "Return to the original case",
    ] {
        assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
    }
    assert!(!text.contains("Customer access not found"), "{text}");
}

#[test]
fn portal_record_rejects_prior_binding_and_shows_sign_in_fallback() {
    let stub = RecordStub {
        portal: Some(portal_page_fixture()),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(portal_b9_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(text.contains("Customer access not found"), "{text}");
    assert!(!text.contains("Selected Helpdesk case"), "{text}");

    let stub = RecordStub {
        portal_error: Some(SupportError::Unauthorized),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(portal_record_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(text.contains("Sign-in required"), "{text}");
    assert!(!text.contains("Selected Helpdesk case"), "{text}");
}

#[test]
fn portal_record_rejects_empty_bindings_without_case_handoff() {
    let stub = RecordStub {
        portal: Some(portal_workspace(true)),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(portal_b9_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(text.contains("Customer access not found"), "{text}");
    assert!(!text.contains("Selected Helpdesk case"), "{text}");
    assert!(!text.contains("Cannot print"), "{text}");
    assert!(!text.contains("Return to the original case"), "{text}");
}

#[test]
fn portal_list_renders_bindings_and_shows_sign_in_fallback() {
    let stub = RecordStub {
        portal_list: Some(Ok(portal_page_fixture())),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(portal_list_root, RecordProps { port });
    let text = settle_full(&mut dom);
    assert!(text.contains("Customer ticket access"), "{text}");
    assert!(
        text.contains("Customer access bindings returned: 1"),
        "{text}"
    );
    assert!(text.contains("Printer update"), "{text}");

    let stub = RecordStub {
        portal_list: Some(Err(SupportError::Unauthorized)),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(portal_list_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(text.contains("Sign-in required"), "{text}");
    assert!(!text.contains("No customer access yet"), "{text}");
    assert!(!text.contains("Customer access bindings returned: 1"), "{text}");
}

fn desk_second_fixture() -> TicketDetail {
    let mut detail = ticket_detail("open");
    detail.ticket = kind_ticket("t9", "VPN slow", "general");
    detail.ticket.issue = "Tunnel down".to_owned();
    detail
}

#[test]
fn desk_record_forbidden_falls_back_without_server_detail() {
    let stub = RecordStub {
        ticket_error: Some(SupportError::Denied("other-holding-secret-scope".into())),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "{text}"
    );
    assert!(!text.contains("other-holding-secret-scope"), "{text}");
    assert!(!text.contains("Desk ticket not found"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
}

#[test]
fn desk_record_rejects_prior_ticket_identity() {
    let stub = RecordStub {
        tickets: vec![desk_second_fixture()],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(text.contains(CASE_DENIED_TEXT), "{text}");
    assert!(!text.contains("Desk ticket not found"), "{text}");
    assert!(!text.contains("VPN slow"), "{text}");
    assert!(!text.contains("Cannot print"), "{text}");
}

#[test]
fn desk_record_shows_no_stale_ticket_after_navigation() {
    let stub = RecordStub {
        tickets: vec![ticket_detail("open"), desk_second_fixture()],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let slot = nav_slot();
    let mut dom = VirtualDom::new_with_props(
        nav_desk_root,
        NavProps {
            port,
            start: "t1".to_owned(),
            slot: slot.clone(),
        },
    );
    let first = settle(&mut dom);
    assert!(first.contains("Cannot print"), "{first}");
    nav_go(&mut dom, &slot, "t9");
    let text = settle(&mut dom);
    assert!(text.contains("VPN slow"), "{text}");
    assert!(!text.contains("Cannot print"), "{text}");
    assert!(!text.contains("Printer down"), "{text}");
}

#[test]
fn incident_record_rejects_prior_incident_identity() {
    let mut other = incident_detail("open");
    other.incident = incident("i2", "Card payments delayed");
    let stub = RecordStub {
        incidents: vec![other],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(incident_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(text.contains(CASE_DENIED_TEXT), "{text}");
    assert!(!text.contains("Incident not found"), "{text}");
    assert!(!text.contains("Card payments delayed"), "{text}");
    assert!(!text.contains("Branch outage"), "{text}");
}

#[test]
fn session_record_renders_matching_session_section() {
    let stub = RecordStub {
        sessions: vec![session_detail_fixture("s1", "Acme Co")],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(session_root, RecordProps { port });
    let text = settle(&mut dom);
    for needle in ["Support session", "Printer help", "Acme Co", "Needs remote help", "Fern", "SO-9"] {
        assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
    }
    assert!(!text.contains("Support session not found"), "{text}");
}

#[test]
fn session_record_forbidden_falls_back_without_server_detail() {
    let stub = RecordStub {
        session_error: Some(SupportError::Denied("other-holding-secret-scope".into())),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(session_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "{text}"
    );
    assert!(!text.contains("other-holding-secret-scope"), "{text}");
    assert!(!text.contains("Support session not found"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
}

#[test]
fn session_record_shows_no_stale_session_after_navigation() {
    let stub = RecordStub {
        sessions: vec![
            session_detail_fixture("s1", "Acme Co"),
            session_detail_fixture("s2", "Other Co"),
        ],
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let slot = nav_slot();
    let mut dom = VirtualDom::new_with_props(
        nav_session_root,
        NavProps {
            port,
            start: "s1".to_owned(),
            slot: slot.clone(),
        },
    );
    let first = settle(&mut dom);
    assert!(first.contains("Acme Co"), "{first}");
    nav_go(&mut dom, &slot, "s2");
    let text = settle(&mut dom);
    assert!(text.contains("Other Co"), "{text}");
    assert!(!text.contains("Acme Co"), "{text}");
}

#[test]
fn portal_record_forbidden_falls_back_without_binding_detail() {
    let stub = RecordStub {
        portal_error: Some(SupportError::Denied(
            "other-holding-secret-scope".into(),
        )),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(portal_record_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "{text}"
    );
    assert!(!text.contains("other-holding-secret-scope"), "{text}");
    assert!(!text.contains("Selected Helpdesk case"), "{text}");
    assert!(!text.contains("Cannot print"), "{text}");
    assert!(!text.contains("Customer access not found"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
}

#[test]
fn portal_record_shows_no_stale_binding_after_navigation() {
    let stub = RecordStub {
        portal: Some(portal_page_fixture()),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let slot = nav_slot();
    let mut dom = VirtualDom::new_with_props(
        nav_portal_root,
        NavProps {
            port,
            start: "b1".to_owned(),
            slot: slot.clone(),
        },
    );
    let first = settle(&mut dom);
    assert!(first.contains("Selected Helpdesk case"), "{first}");
    nav_go(&mut dom, &slot, "b9");
    let text = settle(&mut dom);
    assert!(text.contains("Customer access not found"), "{text}");
    assert!(!text.contains("Selected Helpdesk case"), "{text}");
    assert!(!text.contains("Cannot print"), "{text}");
}

#[test]
fn portal_list_forbidden_falls_back_without_bindings() {
    let stub = RecordStub {
        portal_list: Some(Err(SupportError::Denied("No access".into()))),
        ..Default::default()
    };
    let port: Arc<dyn SupportPort> = Arc::new(stub);
    let mut dom = VirtualDom::new_with_props(portal_list_root, RecordProps { port });
    let text = settle(&mut dom);
    assert!(text.contains("No access"), "{text}");
    assert!(!text.contains("No customer access yet"), "{text}");
    assert!(!text.contains("Customer access bindings returned: 1"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
}

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use erpx_support_product_ui::port::TicketResult;
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct RtEl {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct RtTree {
    els: Vec<RtEl>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl RtTree {
    fn new() -> Self {
        Self {
            els: vec![RtEl {
                tag: String::new(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }],
            by_id: HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
        }
    }

    fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
        for (offset, item) in items.iter().enumerate() {
            self.detach(*item);
            self.els[*item].parent = Some(parent);
            self.els[parent].kids.insert(at + offset, *item);
        }
    }

    fn clone_sub(&mut self, idx: usize) -> usize {
        let src = &self.els[idx];
        let copy = RtEl {
            tag: src.tag.clone(),
            text: src.text.clone(),
            attrs: src.attrs.clone(),
            kids: Vec::new(),
            parent: None,
        };
        let at = self.els.len();
        self.els.push(copy);
        let kids = self.els[idx].kids.clone();
        for kid in kids {
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
        for edit in mutations.edits {
            match edit {
                Mutation::PushId { id } => {
                    let node = self.by_id[&id.raw()];
                    self.stack.push(node);
                }
                Mutation::SetId { id } => {
                    let node = self.top();
                    self.by_id.insert(id.raw(), node);
                }
                Mutation::Child { index } => {
                    let parent = self.top();
                    let kid = self.els[parent].kids[index];
                    *self.stack.last_mut().expect("mutation stack") = kid;
                }
                Mutation::Pop => {
                    self.stack.pop();
                }
                Mutation::CreateElement { tag, .. } => {
                    let at = self.els.len();
                    self.els.push(RtEl {
                        tag,
                        text: String::new(),
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    self.els.push(RtEl {
                        tag: String::new(),
                        text: value,
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::Clone => {
                    let node = self.top();
                    let copy = self.clone_sub(node);
                    *self.stack.last_mut().expect("mutation stack") = copy;
                }
                Mutation::AppendChildren { m } => {
                    let parent_at = self.stack.len() - m - 1;
                    let parent = self.stack[parent_at];
                    let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                    let at = self.els[parent].kids.len();
                    self.insert(parent, at, &items);
                }
                Mutation::ReplaceWith { m } => {
                    let target_at = self.stack.len() - m - 1;
                    let target = self.stack[target_at];
                    let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                    self.stack.pop();
                    if let Some(parent) = self.els[target].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == target)
                            .expect("replace target");
                        self.detach(target);
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertAfter { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor")
                            + 1;
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertBefore { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { name, value, .. } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                    };
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                }
                Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut s = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            s.push_str(&self.text_of(kid));
        }
        s
    }

    fn button_id(&self, needle: &str) -> ElementId {
        fn walk(tree: &RtTree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        let node = live
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle))
            .expect("button");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("button id")
    }

    fn button_id_after(&self, anchor: &str, needle: &str) -> ElementId {
        fn walk(tree: &RtTree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        let anchor_at = live
            .iter()
            .position(|idx| {
                self.els[*idx].tag == "p" && self.text_of(*idx).contains(anchor)
            })
            .expect("anchor");
        let node = live[anchor_at + 1..]
            .iter()
            .find(|idx| self.els[**idx].tag == "button" && self.text_of(**idx).contains(needle))
            .expect("button after anchor");
        self.by_id
            .iter()
            .find(|(_, found)| **found == *node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("button id")
    }

    fn field_id(&self, needle: &str) -> ElementId {
        fn walk(tree: &RtTree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        let node = live
            .into_iter()
            .find(|idx| {
                self.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == needle)
            })
            .expect("field");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("field id")
    }

    fn button_attrs(&self, needle: &str) -> Vec<(String, String)> {
        fn walk(tree: &RtTree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        let node = live
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle))
            .expect("button");
        self.els[node].attrs.clone()
    }

    fn field_value(&self, needle: &str) -> String {
        fn walk(tree: &RtTree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        let node = live
            .into_iter()
            .find(|idx| {
                self.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == needle)
            })
            .expect("field");
        self.els[node]
            .attrs
            .iter()
            .find(|(key, _)| key == "value")
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    }
}

struct RtForm {
    value: String,
}

impl dioxus::html::HasFileData for RtForm {
    fn files(&self) -> Vec<dioxus::html::FileData> {
        Vec::new()
    }
}

impl dioxus::html::HasFormData for RtForm {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, dioxus::html::FormValue)> {
        vec![(
            "value".to_owned(),
            dioxus::html::FormValue::Text(self.value.clone()),
        )]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct RtKey {
    key: dioxus::html::Key,
    code: dioxus::html::Code,
}

impl dioxus::html::ModifiersInteraction for RtKey {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::HasKeyboardData for RtKey {
    fn key(&self) -> dioxus::html::Key {
        self.key.clone()
    }

    fn code(&self) -> dioxus::html::Code {
        self.code
    }

    fn location(&self) -> dioxus::html::Location {
        dioxus::html::Location::Standard
    }

    fn is_auto_repeating(&self) -> bool {
        false
    }

    fn is_composing(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct RtClick;

impl dioxus::html::InteractionLocation for RtClick {
    fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
        dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
        dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
        dioxus::html::geometry::PagePoint::new(0.0, 0.0)
    }
}

impl dioxus::html::InteractionElementOffset for RtClick {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for RtClick {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for RtClick {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }

    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for RtClick {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct RtConv;

impl dioxus::html::HtmlEventConverter for RtConv {
    fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
    fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
    fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
    fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
    fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
    fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
    fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
    fn convert_form_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
        let data = e.downcast::<RtForm>().expect("form text events carry text");
        dioxus::html::FormData::new(RtForm {
            value: data.value.clone(),
        })
    }
    fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
    fn convert_keyboard_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData {
        let data = e.downcast::<RtKey>().expect("key events carry key data");
        dioxus::html::KeyboardData::new(RtKey {
            key: data.key.clone(),
            code: data.code,
        })
    }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<RtClick>().expect("click events carry click data");
        dioxus::html::MouseData::new(RtClick)
    }
    fn convert_pointer_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData { panic!("unsupported") }
    fn convert_resize_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData { panic!("unsupported") }
    fn convert_scroll_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData { panic!("unsupported") }
    fn convert_selection_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData { panic!("unsupported") }
    fn convert_toggle_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData { panic!("unsupported") }
    fn convert_touch_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData { panic!("unsupported") }
    fn convert_transition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData { panic!("unsupported") }
    fn convert_visible_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData { panic!("unsupported") }
    fn convert_wheel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData { panic!("unsupported") }
}

fn rt_install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(RtConv)));
}

fn rt_pump(dom: &mut VirtualDom, tree: &mut RtTree) {
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        tree.apply(mutations);
        if done {
            break;
        }
    }
}

fn rt_shown(tree: &RtTree) -> String {
    tree.text_of(0)
}

fn rt_click(dom: &mut VirtualDom, tree: &RtTree, needle: &str) {
    rt_install();
    let id = tree.button_id(needle);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(RtClick))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
}

fn rt_click_after(dom: &mut VirtualDom, tree: &RtTree, anchor: &str, needle: &str) {
    rt_install();
    let id = tree.button_id_after(anchor, needle);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(RtClick))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
}

fn rt_fill(dom: &mut VirtualDom, tree: &RtTree, html_id: &str, value: &str) {
    rt_install();
    let id = tree.field_id(html_id);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(RtForm {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
}

struct RtStub {
    detail: TicketDetail,
    calls: Arc<AtomicUsize>,
    inputs: Arc<Mutex<Vec<TicketChangeInput>>>,
    fails: usize,
}

impl SupportPort for RtStub {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        let found = (self.detail.ticket.id == id).then(|| self.detail.clone());
        Box::pin(async move { Ok(found) })
    }

    fn change_ticket<'a>(
        &'a self,
        _id: &'a str,
        change: &'a TicketChangeInput,
    ) -> Fut<'a, TicketResult> {
        self.inputs
            .lock()
            .expect("inputs lock")
            .push(change.clone());
        let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if call <= self.fails {
            Box::pin(async move {
                Err(SupportError::Unavailable(
                    "support store unreachable".into(),
                ))
            })
        } else {
            Box::pin(std::future::pending::<Result<TicketResult, SupportError>>())
        }
    }
}

#[derive(Clone)]
struct RtSwitchP {
    ports: Vec<Arc<dyn SupportPort>>,
    gate: Arc<Mutex<Option<Signal<usize>>>>,
}

fn rt_switch_root(p: RtSwitchP) -> Element {
    let at = use_signal(|| 0usize);
    {
        let mut gate = p.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(at);
        }
    }
    let current = *at.read();
    DeskRecord(p.ports[current].clone(), "acme".to_owned(), "t1".to_owned())
}

fn rt_go(dom: &mut VirtualDom, slot: &Arc<Mutex<Option<Signal<usize>>>>, at: usize) {
    let _guard = dioxus::dioxus_vdom::RuntimeGuard::new(dom.runtime());
    let mut signal = slot
        .lock()
        .expect("slot lock")
        .clone()
        .expect("switch signal held");
    signal.set(at);
}

fn rt_picked(tree: &RtTree) -> bool {
    let attrs = tree.button_attrs("Record proposed resolution");
    attrs
        .iter()
        .any(|(key, value)| key == "aria-pressed" && value == "true")
        && attrs
            .iter()
            .any(|(key, value)| key == "class" && value.contains("sup-action-active"))
}

#[test]
fn ticket_record_failed_resolve_retry_keeps_selection_across_permissions() {
    let allowed = ticket_detail("in_progress");
    let mut revoked = allowed.clone();
    revoked.can_work = false;
    let mk = |detail: TicketDetail, fails: usize| {
        let calls = Arc::new(AtomicUsize::new(0));
        let inputs = Arc::new(Mutex::new(Vec::new()));
        let port: Arc<dyn SupportPort> = Arc::new(RtStub {
            detail,
            calls: Arc::clone(&calls),
            inputs: Arc::clone(&inputs),
            fails,
        });
        (port, calls, inputs)
    };
    let (first, first_calls, first_inputs) = mk(allowed.clone(), 1);
    let (second, second_calls, second_inputs) = mk(revoked, usize::MAX);
    let (third, third_calls, third_inputs) = mk(allowed, 0);
    let gate = Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        rt_switch_root,
        RtSwitchP {
            ports: vec![first, second, third],
            gate: Arc::clone(&gate),
        },
    );
    let mut tree = RtTree::new();
    tree.apply(dom.rebuild_to_vec());
    rt_pump(&mut dom, &mut tree);
    let shown = rt_shown(&tree);
    assert!(shown.contains("Record proposed resolution"), "{shown}");
    rt_click(&mut dom, &tree, "Record proposed resolution");
    rt_pump(&mut dom, &mut tree);
    rt_fill(
        &mut dom,
        &tree,
        "sup-act-reason",
        "Printer replaced and verified",
    );
    rt_pump(&mut dom, &mut tree);
    rt_click(&mut dom, &tree, "Record change");
    rt_pump(&mut dom, &mut tree);
    assert_eq!(first_calls.load(Ordering::SeqCst), 1);
    let sent = first_inputs.lock().expect("inputs lock").clone();
    assert_eq!(sent.len(), 1);
    let shown = rt_shown(&tree);
    assert!(shown.contains("Outcome unknown"), "{shown}");
    assert!(rt_picked(&tree), "selection lost after failed submit");
    assert_eq!(
        tree.field_value("sup-act-reason"),
        "Printer replaced and verified"
    );
    rt_fill(
        &mut dom,
        &tree,
        "sup-act-reason",
        "Changed after the failed attempt",
    );
    rt_pump(&mut dom, &mut tree);
    rt_click(&mut dom, &tree, "Record change");
    rt_pump(&mut dom, &mut tree);
    assert_eq!(first_calls.load(Ordering::SeqCst), 1);
    let shown = rt_shown(&tree);
    assert!(
        shown.contains("The previous attempt may have reached the server."),
        "{shown}"
    );
    rt_fill(
        &mut dom,
        &tree,
        "sup-act-reason",
        "Printer replaced and verified",
    );
    rt_pump(&mut dom, &mut tree);
    assert_eq!(second_calls.load(Ordering::SeqCst), 0);
    assert!(second_inputs.lock().expect("inputs lock").is_empty());
    rt_go(&mut dom, &gate, 1);
    rt_pump(&mut dom, &mut tree);
    let shown = rt_shown(&tree);
    assert!(
        shown.contains("This action belongs to the assigned support colleague."),
        "{shown}"
    );
    assert!(rt_picked(&tree), "selection lost across permission change");
    assert_eq!(
        tree.field_value("sup-act-reason"),
        "Printer replaced and verified"
    );
    assert_eq!(
        second_calls.load(Ordering::SeqCst),
        0,
        "held intent auto-resubmitted on port switch"
    );
    assert!(
        second_inputs.lock().expect("inputs lock").is_empty(),
        "revoked port received held intent on switch"
    );
    rt_click(&mut dom, &tree, "Record change");
    rt_pump(&mut dom, &mut tree);
    assert_eq!(second_calls.load(Ordering::SeqCst), 0);
    assert!(second_inputs.lock().expect("inputs lock").is_empty());
    assert_eq!(third_calls.load(Ordering::SeqCst), 0);
    rt_go(&mut dom, &gate, 2);
    rt_pump(&mut dom, &mut tree);
    assert_eq!(
        third_calls.load(Ordering::SeqCst),
        0,
        "held intent auto-resubmitted on port switch"
    );
    assert!(
        third_inputs.lock().expect("inputs lock").is_empty(),
        "held intent auto-resubmitted on port switch"
    );
    rt_click_after(&mut dom, &tree, "Outcome unknown", "Try again");
    rt_pump(&mut dom, &mut tree);
    rt_click(&mut dom, &tree, "Record change");
    rt_pump(&mut dom, &mut tree);
    assert_eq!(third_calls.load(Ordering::SeqCst), 1);
    {
        let resent = third_inputs.lock().expect("inputs lock").clone();
        assert_eq!(resent, sent);
    }
    assert!(rt_picked(&tree), "selection lost after retry");
    assert!(!rt_shown(&tree).contains("Change recorded"));
}

type RtDeskActs = Vec<(String, String, i64, String, String, String, String)>;

struct RtDeskStub {
    detail: Arc<Mutex<DeskRequestDetail>>,
    acts: Arc<Mutex<RtDeskActs>>,
    fails: Arc<Mutex<Vec<SupportError>>>,
}

impl SupportPort for RtDeskStub {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
        Box::pin(async move {
            Err(SupportError::Unavailable("bare port".to_owned()))
        })
    }

    fn get_ticket_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_desk_request_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<DeskRequestDetail>> {
        let found = self.detail.lock().expect("detail lock").clone();
        Box::pin(async move { Ok((found.id == id).then_some(found)) })
    }

    fn act_desk_request_with_key<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        note: &'a str,
        assignee_user_id: &'a str,
        purchase_order_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, DeskRequestResult> {
        self.acts.lock().expect("acts lock").push((
            id.to_owned(),
            action.to_owned(),
            expected_version,
            note.to_owned(),
            assignee_user_id.to_owned(),
            purchase_order_id.to_owned(),
            key.to_owned(),
        ));
        let fail = {
            let mut queue = self.fails.lock().expect("fails lock");
            if queue.is_empty() {
                None
            } else {
                Some(queue.remove(0))
            }
        };
        let done_id = id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(DeskRequestResult {
                    id: done_id,
                    state: "submitted".to_owned(),
                    version: expected_version + 1,
                }),
            }
        })
    }
}

fn rt_desk(
    detail: DeskRequestDetail,
    fails: Vec<SupportError>,
) -> (
    Arc<dyn SupportPort>,
    Arc<Mutex<DeskRequestDetail>>,
    Arc<Mutex<RtDeskActs>>,
) {
    let detail = Arc::new(Mutex::new(detail));
    let acts = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn SupportPort> = Arc::new(RtDeskStub {
        detail: Arc::clone(&detail),
        acts: Arc::clone(&acts),
        fails: Arc::new(Mutex::new(fails)),
    });
    (port, detail, acts)
}

fn rt_desk_dom(port: Arc<dyn SupportPort>) -> (VirtualDom, RtTree) {
    let mut dom = VirtualDom::new_with_props(desk_root, RecordProps { port });
    let mut tree = RtTree::new();
    tree.apply(dom.rebuild_to_vec());
    rt_pump(&mut dom, &mut tree);
    (dom, tree)
}

#[test]
fn desk_request_submit_resends_exactly_after_unavailable() {
    let (port, _detail, acts) = rt_desk(
        desk_detail_fixture(vec![
            "edit".to_owned(),
            "submit".to_owned(),
            "cancel".to_owned(),
        ]),
        vec![SupportError::Unavailable("support store unreachable".into())],
    );
    let (mut dom, mut tree) = rt_desk_dom(port);
    let shown = rt_shown(&tree);
    assert!(shown.contains("Submit request"), "{shown}");
    assert!(!shown.contains("Edit request"), "{shown}");
    rt_click(&mut dom, &tree, "Submit request");
    rt_pump(&mut dom, &mut tree);
    {
        let sent = acts.lock().expect("acts lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "t1");
        assert_eq!(sent[0].1, "submit");
        assert_eq!(sent[0].2, 1);
        assert_eq!(sent[0].3, "");
        assert_eq!(sent[0].4, "");
        assert_eq!(sent[0].5, "");
        assert!(!sent[0].6.is_empty());
    }
    assert!(rt_shown(&tree).contains("Outcome unknown"), "{}", rt_shown(&tree));
    rt_fill(&mut dom, &tree, "sup-desk-request-note", "Changed note");
    rt_pump(&mut dom, &mut tree);
    rt_click(&mut dom, &tree, "Submit request");
    rt_pump(&mut dom, &mut tree);
    assert_eq!(acts.lock().expect("acts lock").len(), 1);
    assert!(
        rt_shown(&tree).contains("The previous attempt may have reached the server."),
        "{}",
        rt_shown(&tree)
    );
    rt_fill(&mut dom, &tree, "sup-desk-request-note", "");
    rt_pump(&mut dom, &mut tree);
    rt_click(&mut dom, &tree, "Submit request");
    rt_pump(&mut dom, &mut tree);
    {
        let sent = acts.lock().expect("acts lock");
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0], sent[1]);
    }
    let shown = rt_shown(&tree);
    assert!(shown.contains("Request action recorded"), "{shown}");
    assert!(shown.contains("t1 is submitted (version 2)"), "{shown}");
}

#[test]
fn desk_assign_and_resolve_require_handler_and_resolution_note() {
    let (port, _detail, acts) = rt_desk(
        desk_detail_fixture(vec!["assign".to_owned(), "resolve".to_owned()]),
        Vec::new(),
    );
    let (mut dom, mut tree) = rt_desk_dom(port);
    let shown = rt_shown(&tree);
    assert!(shown.contains("Assign handler"), "{shown}");
    assert!(shown.contains("Resolve request"), "{shown}");
    assert!(shown.contains("Ada"), "{shown}");
    rt_click(&mut dom, &tree, "Assign handler");
    rt_pump(&mut dom, &mut tree);
    assert!(
        rt_shown(&tree).contains("Choose a handler for this request."),
        "{}",
        rt_shown(&tree)
    );
    assert!(acts.lock().expect("acts lock").is_empty());
    rt_click(&mut dom, &tree, "Resolve request");
    rt_pump(&mut dom, &mut tree);
    assert!(
        rt_shown(&tree).contains("Add a resolution note of at least 2 characters."),
        "{}",
        rt_shown(&tree)
    );
    assert!(acts.lock().expect("acts lock").is_empty());
}

#[test]
fn desk_request_link_order_requires_purchase_order_id() {
    let mut detail = desk_detail_fixture(vec!["resolve".to_owned(), "link-order".to_owned()]);
    detail.kind = "purchase".to_owned();
    detail.state = "in_progress".to_owned();
    detail.version = 3;
    let (port, _detail, acts) = rt_desk(detail, Vec::new());
    let (mut dom, mut tree) = rt_desk_dom(port);
    let shown = rt_shown(&tree);
    assert!(shown.contains("Link purchase order"), "{shown}");
    assert!(shown.contains("Purchase order ID"), "{shown}");
    rt_click(&mut dom, &tree, "Link purchase order");
    rt_pump(&mut dom, &mut tree);
    assert!(acts.lock().expect("acts lock").is_empty());
    assert!(
        rt_shown(&tree).contains("Choose a purchase order."),
        "{}",
        rt_shown(&tree)
    );
    rt_fill(&mut dom, &tree, "sup-desk-request-order", " order-7 ");
    rt_pump(&mut dom, &mut tree);
    rt_click(&mut dom, &tree, "Link purchase order");
    rt_pump(&mut dom, &mut tree);
    {
        let sent = acts.lock().expect("acts lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1, "link-order");
        assert_eq!(sent[0].2, 3);
        assert_eq!(sent[0].5, "order-7");
        assert!(!sent[0].6.is_empty());
    }
    assert!(rt_shown(&tree).contains("Request action recorded"), "{}", rt_shown(&tree));
}

#[test]
fn desk_request_conflict_offers_reload_and_blocks_stale_resubmit() {
    let (port, detail, acts) = rt_desk(
        desk_detail_fixture(vec!["submit".to_owned(), "cancel".to_owned()]),
        vec![SupportError::Conflict("stale-version-secret".into())],
    );
    let (mut dom, mut tree) = rt_desk_dom(port);
    rt_click(&mut dom, &tree, "Submit request");
    rt_pump(&mut dom, &mut tree);
    assert_eq!(acts.lock().expect("acts lock").len(), 1);
    let shown = rt_shown(&tree);
    assert!(shown.contains(DESK_CONFLICT_TEXT), "{shown}");
    assert!(shown.contains("Reload request"), "{shown}");
    assert!(!shown.contains("stale-version-secret"), "{shown}");
    assert!(!shown.contains("Try again"), "{shown}");
    rt_click(&mut dom, &tree, "Submit request");
    rt_pump(&mut dom, &mut tree);
    assert_eq!(acts.lock().expect("acts lock").len(), 1);
    {
        let mut held = detail.lock().expect("detail lock");
        held.state = "submitted".to_owned();
        held.version = 2;
        held.actions = Vec::new();
    }
    rt_click(&mut dom, &tree, "Reload request");
    rt_pump(&mut dom, &mut tree);
    let shown = rt_shown(&tree);
    assert!(
        shown.contains("No further actions are available for this request."),
        "{shown}"
    );
    assert!(!shown.contains(DESK_CONFLICT_TEXT), "{shown}");
    assert_eq!(acts.lock().expect("acts lock").len(), 1);
}

#[test]
fn desk_request_held_intent_stays_with_originating_port() {
    let down = || SupportError::Unavailable("support store unreachable".to_owned());
    let (first, _first_detail, first_acts) = rt_desk(
        desk_detail_fixture(vec!["submit".to_owned()]),
        vec![down(), down(), down()],
    );
    let (second, _second_detail, second_acts) =
        rt_desk(desk_detail_fixture(vec!["submit".to_owned()]), Vec::new());
    let gate = Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        rt_switch_root,
        RtSwitchP {
            ports: vec![first, second],
            gate: Arc::clone(&gate),
        },
    );
    let mut tree = RtTree::new();
    tree.apply(dom.rebuild_to_vec());
    rt_pump(&mut dom, &mut tree);
    rt_click(&mut dom, &tree, "Submit request");
    rt_pump(&mut dom, &mut tree);
    assert_eq!(first_acts.lock().expect("acts lock").len(), 1);
    rt_go(&mut dom, &gate, 1);
    rt_pump(&mut dom, &mut tree);
    assert!(
        second_acts.lock().expect("acts lock").is_empty(),
        "held intent auto-resubmitted on port switch"
    );
    let shown = rt_shown(&tree);
    assert!(shown.contains("Outcome unknown"), "{shown}");
    assert!(shown.contains("Submit request"), "{shown}");
    rt_click(&mut dom, &tree, "Submit request");
    rt_pump(&mut dom, &mut tree);
    assert!(
        second_acts.lock().expect("acts lock").is_empty(),
        "held key sent to the new port"
    );
    assert!(
        rt_shown(&tree).contains("The previous attempt may have reached the server."),
        "{}",
        rt_shown(&tree)
    );
    rt_click_after(&mut dom, &tree, "Outcome unknown", "Try again");
    rt_pump(&mut dom, &mut tree);
    rt_click(&mut dom, &tree, "Submit request");
    rt_pump(&mut dom, &mut tree);
    let first_key = first_acts.lock().expect("acts lock")[0].6.clone();
    let resent = second_acts.lock().expect("acts lock");
    assert_eq!(resent.len(), 1);
    assert_eq!(resent[0].0, "t1");
    assert_eq!(resent[0].1, "submit");
    assert_eq!(resent[0].2, 1);
    assert_ne!(resent[0].6, first_key);
    assert!(rt_shown(&tree).contains("Request action recorded"), "{}", rt_shown(&tree));
}

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_crm_product_ui::port::{
    Activity, ActivityChange, ActivityCreate, ActivityPage, CaptureBranch, CaptureCampaign,
    CaptureContext, CrmError, CrmPort, Fut, HttpCrmPort, Lead, LeadCreate, LeadPage, LeadQualify,
    LeadReassign, OpportunityChange, activity_change_key, activity_key, command_key,
    lead_create_key, qualify_key, reassign_key,
};
use erpx_crm_product_ui::screens::{
    activities_lead, activity_rows, build_lead_create, campaign_label, capture_block, error_line,
    lead_rows, money, qualified_count, retryable, valid_close_reference,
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

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    collab: Arc<Result<(u16, String), String>>,
    activities: Arc<Result<(u16, String), String>>,
}

impl RouteRec {
    fn new(collab: (u16, &str), activities: (u16, &str)) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            collab: Arc::new(Ok((collab.0, collab.1.to_owned()))),
            activities: Arc::new(Ok((activities.0, activities.1.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            collab: Arc::new(Err(message.to_owned())),
            activities: Arc::new(Err(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for RouteRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        let reply = if url.contains("collaboration-lead") {
            &self.collab
        } else {
            &self.activities
        };
        match reply.as_ref() {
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

struct Mock {
    leads: Vec<Lead>,
    activities: Vec<Activity>,
    fail: Option<CrmError>,
    act_leads: Arc<Mutex<Vec<String>>>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            leads: vec![
                Lead {
                    id: "lead1".to_owned(),
                    title: "Acme expansion".to_owned(),
                    contact_name: "Niran".to_owned(),
                    state: "discovery".to_owned(),
                    owner_name: "Somsri".to_owned(),
                    customer_name: "Acme Co".to_owned(),
                    expected_minor: Some(250_000),
                    currency: "THB".to_owned(),
                    due_date: "2026-12-18".to_owned(),
                    close_date: "2027-01-15".to_owned(),
                },
                Lead {
                    id: "lead2".to_owned(),
                    title: "Northstar booth".to_owned(),
                    contact_name: "Mali".to_owned(),
                    state: "open".to_owned(),
                    owner_name: "Somsri".to_owned(),
                    customer_name: String::new(),
                    expected_minor: None,
                    currency: String::new(),
                    due_date: "2026-12-22".to_owned(),
                    close_date: String::new(),
                },
            ],
            activities: vec![Activity {
                id: "act1".to_owned(),
                lead_title: "Acme expansion".to_owned(),
                subject: "Call Niran".to_owned(),
                kind: "call".to_owned(),
                owner_name: "Somsri".to_owned(),
                due_date: "2026-12-20".to_owned(),
                state: "open".to_owned(),
                outcome: String::new(),
            }],
            fail: None,
            act_leads: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl CrmPort for Mock {
    fn list_leads<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, LeadPage> {
        let page = LeadPage {
            items: self.leads.clone(),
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

    fn get_lead<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Lead>> {
        let found = self.leads.iter().find(|lead| lead.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_activities<'a>(&'a self, lead_id: &'a str) -> Fut<'a, ActivityPage> {
        self.act_leads
            .lock()
            .expect("act leads lock")
            .push(lead_id.to_owned());
        let page = ActivityPage {
            items: self.activities.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_activity<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Activity>> {
        let found = self
            .activities
            .iter()
            .find(|activity| activity.id == id)
            .cloned();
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
fn mock_lead_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_leads(None)).expect("lead page");
    let rows = lead_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Acme expansion");
    assert_eq!(rows[0].sub, "Niran · discovery");
    assert_eq!(rows[0].amount, "2,500.00 THB");
    assert_eq!(rows[1].amount, "");
    let second = run(mock.get_lead("lead2")).expect("lead read");
    assert_eq!(
        second.map(|lead| lead.title),
        Some("Northstar booth".to_owned())
    );
    let found = run(mock.get_lead("lead1")).expect("lead read");
    assert_eq!(
        found.map(|lead| lead.customer_name),
        Some("Acme Co".to_owned())
    );
    let absent = run(mock.get_lead("gone")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn mock_activity_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_activities("lead1")).expect("activity page");
    let rows = activity_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Call Niran");
    assert_eq!(rows[0].sub, "call · open");
    assert_eq!(rows[0].amount, "2026-12-20");
    let found = run(mock.get_activity("act1")).expect("activity read");
    assert_eq!(
        found.map(|activity| activity.lead_title),
        Some("Acme expansion".to_owned())
    );
    let absent = run(mock.get_activity("nope")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn picked_lead_mounts_activities_for_picked_id() {
    assert_eq!(activities_lead(&None), None);
    let mock = Mock::sample();
    let picked = Some("lead1".to_owned());
    let lead_id = activities_lead(&picked).expect("picked lead id");
    assert_eq!(lead_id, "lead1");
    let page = run(mock.list_activities(&lead_id)).expect("activity page");
    let rows = activity_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Call Niran");
    assert_eq!(
        mock.act_leads.lock().expect("act leads lock").clone(),
        vec!["lead1".to_owned()]
    );
    let picked = Some("lead2".to_owned());
    let lead_id = activities_lead(&picked).expect("picked lead id");
    let _page = run(mock.list_activities(&lead_id)).expect("activity page");
    assert_eq!(
        mock.act_leads.lock().expect("act leads lock").clone(),
        vec!["lead1".to_owned(), "lead2".to_owned()]
    );
}

#[test]
fn picked_empty_lead_id_is_port_error_not_empty_page() {
    let picked = Some(String::new());
    assert_eq!(activities_lead(&picked), Some(String::new()));
    let port = http(Rec::new(200, "{}"));
    let err = run(port.list_activities("")).expect_err("empty lead id must fail");
    assert_eq!(err, CrmError::Invalid("lead id is required".to_owned()));
}

#[test]
fn empty_pages_have_no_rows() {
    let leads = LeadPage {
        items: Vec::new(),
        next_cursor: None,
    };
    let activities = ActivityPage { items: Vec::new() };
    assert!(lead_rows(&leads).is_empty());
    assert!(activity_rows(&activities).is_empty());
    assert_eq!(qualified_count(&leads), 0);
}

#[test]
fn qualified_counts_only_opportunities() {
    let mock = Mock::sample();
    let page = run(mock.list_leads(None)).expect("lead page");
    assert_eq!(qualified_count(&page), 1);
}

#[test]
fn money_formats_minor_units() {
    assert_eq!(money(250_000, "THB"), "2,500.00 THB");
    assert_eq!(money(0, "THB"), "0.00 THB");
    assert_eq!(money(5, ""), "0.05");
    assert_eq!(money(-500, "USD"), "-5.00 USD");
    assert_eq!(money(1_234_567_890, "THB"), "12,345,678.90 THB");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&CrmError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&CrmError::Unauthorized));
    assert_eq!(
        error_line(&CrmError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&CrmError::NotFound));
    assert_eq!(
        error_line(&CrmError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&CrmError::Unavailable("down".to_owned())));
    assert!(!retryable(&CrmError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(CrmError::Unavailable("down".to_owned()));
    let err = run(mock.list_leads(None)).expect_err("page must fail");
    assert_eq!(err, CrmError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpCrmPort<Rec> {
    HttpCrmPort::new(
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
fn http_list_leads_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_leads(Some("cur/1"))).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads?cursor=cur%2F1"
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
fn http_list_leads_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"lead1","title":"Acme expansion","contact_name":"Niran","status":"qualified","stage":"discovery","opportunity_id":"opp1","expected_minor":250000,"currency":"THB","close_date":"2027-01-15","due_date":"2026-12-18","owner_id":"u1","owner_name":"Somsri","customer_id":"c1","customer_name":"Acme Co","version":3,"updated_at":100}],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":"cur2","hasMore":true},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_leads(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.items.len(), 1);
    let lead = &page.items[0];
    assert_eq!(lead.id, "lead1");
    assert_eq!(lead.title, "Acme expansion");
    assert_eq!(lead.contact_name, "Niran");
    assert_eq!(lead.state, "discovery");
    assert_eq!(lead.owner_name, "Somsri");
    assert_eq!(lead.customer_name, "Acme Co");
    assert_eq!(lead.expected_minor, Some(250_000));
    assert_eq!(lead.currency, "THB");
    assert_eq!(lead.due_date, "2026-12-18");
    assert_eq!(lead.close_date, "2027-01-15");
}

#[test]
fn http_get_lead_parse_workspace_row() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"lead2","title":"Northstar booth","contact_name":"Mali","status":"open","stage":null,"opportunity_id":null,"expected_minor":null,"currency":null,"due_date":"2026-12-22","owner_id":"u1","owner_name":"Somsri"},"companyCurrency":"THB","canAct":true,"canManage":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_lead("lead2")).expect("lead");
    let lead = got.expect("some lead");
    assert_eq!(lead.state, "open");
    assert_eq!(lead.expected_minor, None);
    assert_eq!(lead.owner_name, "Somsri");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/workspace/lead2"
    );
}

#[test]
fn http_list_activities_request_shape_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Niran","details":"Intro","owner_id":"u1","due_date":"2026-12-20","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true}],"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_activities("lead/1")).expect("page");
    assert_eq!(page.items.len(), 1);
    let activity = &page.items[0];
    assert_eq!(activity.id, "act1");
    assert_eq!(activity.subject, "Call Niran");
    assert_eq!(activity.kind, "call");
    assert_eq!(activity.lead_title, "Acme expansion");
    assert_eq!(activity.owner_name, "Somsri");
    assert_eq!(activity.due_date, "2026-12-20");
    assert_eq!(activity.state, "open");
    assert_eq!(activity.outcome, "");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/activities?leadId=lead%2F1"
    );
}

fn http_route(transport: RouteRec) -> HttpCrmPort<RouteRec> {
    HttpCrmPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

#[test]
fn http_get_activity_derives_lead_then_record() {
    let rec = RouteRec::new(
        (200, r#"{"data":{"lead_id":"lead1"},"context":{}}"#),
        (
            200,
            r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act0","lead_id":"lead1","activity_type":"email","subject":"Send quote","details":"Intro","owner_id":"u2","due_date":"2026-12-19","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Mali","owner_eligible":1,"canComplete":true},{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Niran","details":"Intro","owner_id":"u1","due_date":"2026-12-20","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true}],"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
        ),
    );
    let port = http_route(rec.clone());
    let got = run(port.get_activity("act1")).expect("activity");
    let activity = got.expect("some activity");
    assert_eq!(activity.id, "act1");
    assert_eq!(activity.subject, "Call Niran");
    assert_eq!(activity.kind, "call");
    assert_eq!(activity.lead_title, "Acme expansion");
    assert_eq!(activity.owner_name, "Somsri");
    assert_eq!(activity.due_date, "2026-12-20");
    assert_eq!(activity.state, "open");
    assert_eq!(activity.outcome, "");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/collaboration-lead?id=act1"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/activities?leadId=lead1"
    );
}

#[test]
fn http_get_activity_missing_lead_is_none() {
    let rec = RouteRec::new((200, r#"{"data":null,"context":{}}"#), (200, "{}"));
    let port = http_route(rec.clone());
    assert_eq!(run(port.get_activity("gone")).expect("read"), None);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_activity_absent_from_lead_list_is_none() {
    let rec = RouteRec::new(
        (200, r#"{"data":{"lead_id":"lead1"},"context":{}}"#),
        (
            200,
            r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act0","lead_id":"lead1","activity_type":"email","subject":"Send quote","details":"Intro","owner_id":"u2","due_date":"2026-12-19","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Mali","owner_eligible":1,"canComplete":true}],"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
        ),
    );
    let port = http_route(rec.clone());
    assert_eq!(run(port.get_activity("act1")).expect("read"), None);
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_get_activity_transport_error_propagates() {
    let rec = RouteRec::down("connection refused");
    let port = http_route(rec.clone());
    let err = run(port.get_activity("act1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        CrmError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_leads(None)).expect_err("must be unauthorized");
    assert_eq!(err, CrmError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"CRM_MODULE_FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.list_activities("lead1")).expect_err("must be unauthorized");
    assert_eq!(err, CrmError::Unauthorized);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"CRM_LEAD_NOT_FOUND","message":"Lead not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_lead("lead9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_leads(None)).expect_err("list 404 must fail");
    assert_eq!(err, CrmError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_leads(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        CrmError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"CRM_PIPELINE_ENTITLEMENT_UNPROVEN","message":"The CRM pipeline entitlement is unavailable."}}"#,
    ));
    let err = run(port.list_leads(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        CrmError::Unavailable("The CRM pipeline entitlement is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpCrmPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_leads(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        CrmError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_lead("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        CrmError::Invalid("lead id is required".to_owned())
    );
    let err = run(port.list_activities("")).expect_err("empty lead id must fail");
    assert_eq!(
        err,
        CrmError::Invalid("lead id is required".to_owned())
    );
    let err = run(port.get_activity("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        CrmError::Invalid("activity id is required".to_owned())
    );
    let err = run(port.get_opportunity("")).expect_err("empty id must fail");
    assert_eq!(err, CrmError::Invalid("lead id is required".to_owned()));
    let err = run(port.get_activity_context("")).expect_err("empty lead id must fail");
    assert_eq!(err, CrmError::Invalid("lead id is required".to_owned()));
    let err = run(port.get_activity_change_context("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        CrmError::Invalid("activity id is required".to_owned())
    );
}

#[test]
fn http_list_leads_missing_items_is_unavailable_not_empty() {
    let rec = Rec::new(
        200,
        r#"{"data":{"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_leads(None)).expect_err("missing items must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("missing items in CRM response".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_activities_missing_items_is_unavailable_not_empty() {
    let rec = Rec::new(
        200,
        r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_activities("lead1")).expect_err("missing items must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("missing items in CRM response".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_activities_absent_lead_is_not_found_error() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"CRM_LEAD_NOT_FOUND","message":"Lead not found in this scope."}}"#,
    );
    let port = http(rec);
    let err = run(port.list_activities("lead9")).expect_err("absent lead must fail");
    assert_eq!(err, CrmError::NotFound);
}

#[test]
fn http_get_lead_missing_row_is_unavailable_not_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"companyCurrency":"THB","canAct":true,"canManage":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_lead("lead1")).expect_err("missing row must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("missing lead row in CRM response".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_lead_malformed_row_is_unavailable_not_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"title":"No id here"},"companyCurrency":"THB","canAct":true,"canManage":false},"context":{}}"#,
    );
    let port = http(rec);
    let err = run(port.get_lead("lead1")).expect_err("malformed row must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("malformed lead row in CRM response".to_owned())
    );
}

#[test]
fn http_get_lead_unregistered_target_404_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_lead("lead1")).expect_err("generic 404 must fail");
    assert_eq!(err, CrmError::NotFound);
}

#[test]
fn http_get_lead_source_not_found_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"CRM_SOURCE_NOT_FOUND","message":"The original CRM source is unavailable in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_lead("lead9")).expect("read"), None);
}

#[test]
fn http_get_lead_denied_is_unauthorized_not_none() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"CRM_MODULE_FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_lead("lead1")).expect_err("denied must fail");
    assert_eq!(err, CrmError::Unauthorized);
}

#[test]
fn http_get_activity_collaboration_404_propagates() {
    let rec = RouteRec::new(
        (404, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#),
        (200, "{}"),
    );
    let port = http_route(rec.clone());
    let err = run(port.get_activity("act1")).expect_err("collaboration 404 must fail");
    assert_eq!(err, CrmError::NotFound);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_activity_collaboration_denied_propagates() {
    let rec = RouteRec::new(
        (
            403,
            r#"{"error":{"code":"CRM_PERMISSION_REQUIRED","message":"Denied"}}"#,
        ),
        (200, "{}"),
    );
    let port = http_route(rec.clone());
    let err = run(port.get_activity("act1")).expect_err("denied must fail");
    assert_eq!(err, CrmError::Unauthorized);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_activity_collaboration_missing_lead_id_is_unavailable() {
    let rec = RouteRec::new((200, r#"{"data":{},"context":{}}"#), (200, "{}"));
    let port = http_route(rec.clone());
    let err = run(port.get_activity("act1")).expect_err("missing lead_id must fail");
    assert_eq!(
        err,
        CrmError::Unavailable(
            "missing lead_id in CRM collaboration response".to_owned()
        )
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_activity_second_hop_missing_items_is_unavailable() {
    let rec = RouteRec::new(
        (200, r#"{"data":{"lead_id":"lead1"},"context":{}}"#),
        (
            200,
            r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
        ),
    );
    let port = http_route(rec.clone());
    let err = run(port.get_activity("act1")).expect_err("missing items must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("missing items in CRM response".to_owned())
    );
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_get_activity_second_hop_lead_gone_is_none() {
    let rec = RouteRec::new(
        (200, r#"{"data":{"lead_id":"lead1"},"context":{}}"#),
        (
            404,
            r#"{"error":{"code":"CRM_LEAD_NOT_FOUND","message":"Lead not found in this scope."}}"#,
        ),
    );
    let port = http_route(rec.clone());
    assert_eq!(run(port.get_activity("act1")).expect("read"), None);
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_get_opportunity_parse_workspace_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"lead/1","status":"qualified","stage":"discovery","opportunity_id":"opp1","version":3,"opportunity_version":2,"quote_id":"q1","quote_version":4,"sales_id":"s1","sales_version":5,"reservation_id":"r1","property_id":"p1","expected_minor":250000,"currency":"THB","close_date":"2027-01-15"},"companyCurrency":"THB","canAct":true,"canManage":false,"sales":[{"id":"s1","number":"SO-9","version":5,"state":"open"},{"id":"s2","number":"SO-10","version":0,"state":"open"}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_opportunity("lead/1")).expect("opportunity");
    let opp = got.expect("some opportunity");
    assert_eq!(opp.lead_id, "lead/1");
    assert_eq!(opp.opportunity_id.as_deref(), Some("opp1"));
    assert_eq!(opp.status, "qualified");
    assert_eq!(opp.stage, "discovery");
    assert_eq!(opp.lead_version, Some(3));
    assert_eq!(opp.opportunity_version, Some(2));
    assert_eq!(opp.quote_id.as_deref(), Some("q1"));
    assert_eq!(opp.quote_version, Some(4));
    assert_eq!(opp.sales_id.as_deref(), Some("s1"));
    assert_eq!(opp.sales_version, Some(5));
    assert_eq!(opp.reservation_id.as_deref(), Some("r1"));
    assert_eq!(opp.property_id.as_deref(), Some("p1"));
    assert_eq!(opp.expected_minor, Some(250_000));
    assert_eq!(opp.currency, "THB");
    assert_eq!(opp.close_date, "2027-01-15");
    assert_eq!(opp.linked_sales.len(), 1);
    assert_eq!(opp.linked_sales[0].id, "s1");
    assert_eq!(opp.linked_sales[0].number, "SO-9");
    assert_eq!(opp.linked_sales[0].version, 5);
    assert_eq!(opp.linked_sales[0].state, "open");
    assert_eq!(opp.can_act, Some(true));
    assert_eq!(opp.can_manage, Some(false));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/workspace/lead%2F1"
    );
}

#[test]
fn http_get_opportunity_not_found_codes_are_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"CRM_LEAD_NOT_FOUND","message":"Lead not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_opportunity("lead9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"CRM_SOURCE_NOT_FOUND","message":"The original CRM source is unavailable in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_opportunity("lead9")).expect("read"), None);
}

#[test]
fn http_get_opportunity_generic_404_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_opportunity("lead1")).expect_err("generic 404 must fail");
    assert_eq!(err, CrmError::NotFound);
}

#[test]
fn http_get_opportunity_denied_is_unauthorized_not_none() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"CRM_MODULE_FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_opportunity("lead1")).expect_err("denied must fail");
    assert_eq!(err, CrmError::Unauthorized);
}

#[test]
fn http_get_opportunity_transport_error_is_unavailable() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_opportunity("lead1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        CrmError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_get_opportunity_missing_row_is_unavailable_not_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"companyCurrency":"THB","canAct":true,"canManage":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_opportunity("lead1")).expect_err("missing row must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("missing lead row in CRM response".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        200,
        r#"{"data":{"row":{"id":"other","status":"qualified"},"companyCurrency":"THB","canAct":true,"canManage":false},"context":{}}"#,
    ));
    let err = run(port.get_opportunity("lead1")).expect_err("wrong row id must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("malformed lead row in CRM response".to_owned())
    );
}

#[test]
fn http_get_activity_context_parse_and_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[],"canCreate":true,"canManage":false,"history":[],"recipients":[{"id":"u1","name":"Somsri"},{"id":"u2","name":"Mali"}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_activity_context("lead1")).expect("context");
    let found = got.expect("some context");
    assert_eq!(found.lead_id, "lead1");
    assert_eq!(found.lead_version, Some(3));
    assert_eq!(found.status, "qualified");
    assert_eq!(found.stage, "discovery");
    assert!(found.can_create);
    assert_eq!(found.recipients.len(), 2);
    assert_eq!(found.recipients[0].id, "u1");
    assert_eq!(found.recipients[0].name, "Somsri");
    assert_eq!(found.recipients[1].id, "u2");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/activities?leadId=lead1"
    );
}

#[test]
fn http_get_activity_context_not_found_is_none() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"CRM_LEAD_NOT_FOUND","message":"Lead not found in this scope."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(run(port.get_activity_context("lead9")).expect("read"), None);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_activity_context_generic_404_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_activity_context("lead1")).expect_err("generic 404 must fail");
    assert_eq!(err, CrmError::NotFound);
}

#[test]
fn http_get_activity_context_denied_is_unauthorized_not_none() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"CRM_PERMISSION_REQUIRED","message":"Denied"}}"#,
    ));
    let err = run(port.get_activity_context("lead1")).expect_err("denied must fail");
    assert_eq!(err, CrmError::Unauthorized);
}

#[test]
fn http_get_activity_context_transport_error_is_unavailable() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_activity_context("lead1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        CrmError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_get_activity_context_malformed_is_unavailable_not_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"canCreate":true,"recipients":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_activity_context("lead1")).expect_err("malformed must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("malformed activity workspace in CRM response".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        200,
        r#"{"data":{"lead":{"id":"other","status":"qualified","stage":"discovery","version":3},"canCreate":true,"recipients":[]},"context":{}}"#,
    ));
    let err = run(port.get_activity_context("lead1")).expect_err("wrong lead must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("malformed activity workspace in CRM response".to_owned())
    );
}

#[test]
fn http_get_activity_duplicate_rows_is_unavailable() {
    let rec = RouteRec::new(
        (200, r#"{"data":{"lead_id":"lead1"},"context":{}}"#),
        (
            200,
            r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Niran","details":"Intro","owner_id":"u1","due_date":"2026-12-20","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true},{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Niran again","details":"Intro","owner_id":"u1","due_date":"2026-12-21","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true}],"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
        ),
    );
    let port = http_route(rec.clone());
    let err = run(port.get_activity("act1")).expect_err("duplicate must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("duplicate activity in CRM response".to_owned())
    );
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_get_activity_change_context_parse_flags() {
    let rec = RouteRec::new(
        (200, r#"{"data":{"lead_id":"lead1"},"context":{}}"#),
        (
            200,
            r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Niran","details":"Intro","owner_id":"u1","due_date":"2026-12-20","status":"open","outcome":null,"version":2,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true,"canChange":false,"canManage":true}],"canCreate":true,"canManage":true,"history":[],"recipients":[]},"context":{}}"#,
        ),
    );
    let port = http_route(rec.clone());
    let got = run(port.get_activity_change_context("act1")).expect("context");
    let found = got.expect("some context");
    assert_eq!(found.activity_id, "act1");
    assert_eq!(found.version, Some(2));
    assert_eq!(found.status, "open");
    assert_eq!(found.can_complete, Some(true));
    assert_eq!(found.can_change, Some(false));
    assert_eq!(found.can_manage, Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/collaboration-lead?id=act1"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/activities?leadId=lead1"
    );
}

#[test]
fn http_get_activity_change_context_missing_lead_is_none() {
    let rec = RouteRec::new((200, r#"{"data":null,"context":{}}"#), (200, "{}"));
    let port = http_route(rec.clone());
    assert_eq!(
        run(port.get_activity_change_context("gone")).expect("read"),
        None
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_activity_change_context_absent_from_lead_list_is_unavailable() {
    let rec = RouteRec::new(
        (200, r#"{"data":{"lead_id":"lead1"},"context":{}}"#),
        (
            200,
            r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act0","lead_id":"lead1","activity_type":"email","subject":"Send quote","details":"Intro","owner_id":"u2","due_date":"2026-12-19","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Mali","owner_eligible":1,"canComplete":true}],"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
        ),
    );
    let port = http_route(rec.clone());
    let err = run(port.get_activity_change_context("act1")).expect_err("absent must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("missing activity in CRM activity response".to_owned())
    );
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_get_activity_change_context_duplicate_is_unavailable() {
    let rec = RouteRec::new(
        (200, r#"{"data":{"lead_id":"lead1"},"context":{}}"#),
        (
            200,
            r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Niran","details":"Intro","owner_id":"u1","due_date":"2026-12-20","status":"open","outcome":null,"version":2,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true,"canChange":true,"canManage":true},{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Niran again","details":"Intro","owner_id":"u1","due_date":"2026-12-21","status":"open","outcome":null,"version":2,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true,"canChange":true,"canManage":true}],"canCreate":true,"canManage":true,"history":[],"recipients":[]},"context":{}}"#,
        ),
    );
    let port = http_route(rec.clone());
    let err = run(port.get_activity_change_context("act1")).expect_err("duplicate must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("duplicate activity in CRM activity response".to_owned())
    );
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_get_activity_change_context_second_hop_lead_gone_is_none() {
    let rec = RouteRec::new(
        (200, r#"{"data":{"lead_id":"lead1"},"context":{}}"#),
        (
            404,
            r#"{"error":{"code":"CRM_LEAD_NOT_FOUND","message":"Lead not found in this scope."}}"#,
        ),
    );
    let port = http_route(rec.clone());
    assert_eq!(
        run(port.get_activity_change_context("act1")).expect("read"),
        None
    );
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_get_activity_change_context_denied_and_transport_propagate() {
    let rec = RouteRec::new(
        (
            403,
            r#"{"error":{"code":"CRM_PERMISSION_REQUIRED","message":"Denied"}}"#,
        ),
        (200, "{}"),
    );
    let port = http_route(rec.clone());
    let err = run(port.get_activity_change_context("act1")).expect_err("denied must fail");
    assert_eq!(err, CrmError::Unauthorized);
    assert_eq!(rec.calls().len(), 1);
    let rec = RouteRec::down("connection refused");
    let port = http_route(rec.clone());
    let err = run(port.get_activity_change_context("act1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        CrmError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_activity_change_context_collaboration_missing_lead_id_is_unavailable() {
    let rec = RouteRec::new((200, r#"{"data":{},"context":{}}"#), (200, "{}"));
    let port = http_route(rec.clone());
    let err = run(port.get_activity_change_context("act1")).expect_err("missing lead_id");
    assert_eq!(
        err,
        CrmError::Unavailable(
            "missing lead_id in CRM collaboration response".to_owned()
        )
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_rows_never_show_ids_as_names() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"lead1","title":"Acme expansion","contact_name":"Niran","status":"qualified","stage":"discovery","opportunity_id":null,"expected_minor":null,"currency":null,"close_date":null,"due_date":"2026-12-18","owner_id":"u1","owner_name":null,"customer_id":"c1","customer_name":null,"version":3,"updated_at":100}],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_leads(None)).expect("page");
    assert_eq!(page.items[0].owner_name, "");
    assert_eq!(page.items[0].customer_name, "");
    let rec = Rec::new(
        200,
        r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Niran","details":"Intro","owner_id":"u1","due_date":"2026-12-20","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":null,"owner_eligible":1,"canComplete":true}],"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_activities("lead1")).expect("page");
    assert_eq!(page.items[0].owner_name, "");
}

#[test]
fn css_fallbacks_are_canonical_horizon_pulse_values() {
    let css = include_str!("../src/crm.css");
    for want in [
        "var(--ui-ink-strong,#182534)",
        "var(--ui-muted,#586577)",
        "var(--ui-card,#fff)",
        "var(--ui-card-2,#e9eef4)",
        "var(--ui-line,#dce2e9)",
        "var(--ui-line-strong,#b9c4d1)",
        "var(--ui-brand,#2f69f5)",
        "var(--ui-blue-soft,#edf2fb)",
        "var(--ui-on-brand,#fff)",
        "var(--ui-red,#a43f39)",
        "var(--ui-green,#306746)",
        "var(--ui-control-height,44px)",
        "var(--ui-motion-fast,140ms)",
        "var(--ui-ease-standard,cubic-bezier(0.2,0,0,1))",
    ] {
        assert!(css.contains(want), "{want}");
    }
    for legacy in [
        "#1d5fb8", "#17202b", "#62748a", "#d8e0ea", "#e6ecf2", "#b9cbdf", "#eef4fc", "#b3261e",
        "#137333", "#f7f9fc", "var(--ui-ease-standard,ease)",
    ] {
        assert!(!css.contains(legacy), "{legacy}");
    }
    assert!(css.contains("@media (prefers-reduced-motion: reduce)"));
    assert!(css.contains(":focus-visible"));
}

#[derive(Clone)]
struct PostRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl PostRec {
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

impl Transport for PostRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("get is not used by qualify".to_owned())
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
            Ok((status, reply)) => Ok(TransportResponse {
                status: *status,
                body: reply.clone(),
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
        Err("patch is not used by qualify".to_owned())
    }
}

fn http_post(transport: PostRec) -> HttpCrmPort<PostRec> {
    HttpCrmPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

fn qual(intent: &str) -> LeadQualify {
    LeadQualify {
        customer_id: "customer-1".to_owned(),
        expected_value: "12500.00".to_owned(),
        close_date: "2026-12-31".to_owned(),
        expected_version: 2,
        reason: "Reviewed customer".to_owned(),
        intent: intent.to_owned(),
    }
}

#[test]
fn http_qualify_lead_request_shape_and_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":"opportunity-1"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.qualify_lead("lead1", &qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect("qualify receipt");
    assert_eq!(receipt.id, "lead1");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.opportunity_id, "opportunity-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads/lead1/changes"
    );
    for want in [
        "\"action\":\"qualify\"",
        "\"expectedVersion\":2",
        "\"customerId\":\"customer-1\"",
        "\"expectedValue\":\"12500.00\"",
        "\"closeDate\":\"2026-12-31\"",
        "\"reason\":\"Reviewed customer\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let key = header(&calls[0].2, "idempotency-key").expect("idempotency key");
    assert!((8..=180).contains(&key.len()));
}

#[test]
fn http_qualify_lead_receipt_mismatch_is_unavailable() {
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":9,"opportunityId":"opportunity-1"},"context":{}}"#,
    ));
    let err = run(port.qualify_lead("lead1", &qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("mismatched version must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched lead qualify receipt in CRM response".to_owned())
    );
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"other","version":3,"opportunityId":"opportunity-1"},"context":{}}"#,
    ));
    let err = run(port.qualify_lead("lead1", &qual("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")))
        .expect_err("mismatched lead must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched lead qualify receipt in CRM response".to_owned())
    );
}

#[test]
fn http_qualify_lead_denied_and_conflict_map() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_OWNER_REQUIRED","message":"The assigned salesperson must qualify this lead."}}"#,
    ));
    let err = run(port.qualify_lead("lead1", &qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("denied must fail");
    assert_eq!(
        err,
        CrmError::Denied("The assigned salesperson must qualify this lead.".to_owned())
    );
    let port = http_post(PostRec::new(
        409,
        r#"{"error":{"code":"CRM_LEAD_VERSION_CHANGED","message":"The lead changed. Reload and retry."}}"#,
    ));
    let err = run(port.qualify_lead("lead1", &qual("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")))
        .expect_err("conflict must fail");
    assert_eq!(
        err,
        CrmError::Conflict("The lead changed. Reload and retry.".to_owned())
    );
}

#[test]
fn http_qualify_lead_validation_never_calls_transport() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":"opportunity-1"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let mut bad_value = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    bad_value.expected_value = "1.234".to_owned();
    let err = run(port.qualify_lead("lead1", &bad_value)).expect_err("bad value must fail");
    assert_eq!(err, CrmError::Invalid("Use a valid expected value.".to_owned()));
    let err = run(port.qualify_lead("lead1", &qual(""))).expect_err("bad intent must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid qualification intent.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_opportunity_parse_qualify_context() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"lead1","status":"open","stage":null,"opportunity_id":null,"version":2,"account_customer_id":"customer-1"},"companyCurrency":"THB","canAct":true,"canManage":false,"customers":[{"id":"customer-1","name":"Acme Co"},{"id":"customer-2","name":"Other Co"}]},"context":{}}"#,
    );
    let port = http(rec);
    let got = run(port.get_opportunity("lead1")).expect("opportunity");
    let opp = got.expect("some opportunity");
    assert_eq!(opp.opportunity_id, None);
    assert_eq!(opp.lead_version, Some(2));
    assert_eq!(opp.account_customer_id.as_deref(), Some("customer-1"));
    assert_eq!(opp.customers.len(), 2);
    assert_eq!(opp.customers[0].id, "customer-1");
    assert_eq!(opp.customers[0].name, "Acme Co");
    assert_eq!(opp.customers[1].id, "customer-2");
    assert_eq!(opp.company_currency, "THB");
    assert_eq!(opp.can_act, Some(true));
}

#[test]
fn valid_close_reference_counts_unicode_scalars_not_bytes() {
    assert!(valid_close_reference(&"a".repeat(200)));
    assert!(!valid_close_reference(&"a".repeat(201)));
    assert!(valid_close_reference(&"é".repeat(150)));
    assert!(valid_close_reference(&"é".repeat(200)));
    assert!(!valid_close_reference(&"é".repeat(201)));
    assert!(valid_close_reference(&"😀".repeat(150)));
    assert!(!valid_close_reference(&"😀".repeat(201)));
    assert!(valid_close_reference(&format!("  {}  ", "é".repeat(150))));
    assert!(!valid_close_reference(""));
    assert!(!valid_close_reference("   "));
    assert!(!valid_close_reference("bad\u{0007}id"));
}

fn lead_create(intent: &str) -> LeadCreate {
    LeadCreate {
        branch_id: "branch-1".to_owned(),
        title: "Acme expansion".to_owned(),
        contact_name: "Niran".to_owned(),
        contact_detail: "Call Niran about expansion".to_owned(),
        source: "Referral from partner".to_owned(),
        source_evidence: Some("Partner email reference".to_owned()),
        campaign_id: Some("camp-1".to_owned()),
        account_id: None,
        contact_id: None,
        brief: "Needs Ramadan stock".to_owned(),
        due_date: "2026-12-20".to_owned(),
        intent: intent.to_owned(),
    }
}

fn capture_ctx(can_create: Option<bool>) -> CaptureContext {
    CaptureContext {
        can_create,
        branches: vec![CaptureBranch {
            id: "branch-1".to_owned(),
            name: "Head Office".to_owned(),
        }],
        campaigns: vec![CaptureCampaign {
            id: "camp-1".to_owned(),
            code: "SPR26".to_owned(),
            name: "Spring".to_owned(),
        }],
    }
}

#[test]
fn http_get_capture_context_parse_and_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"branches":[{"id":"branch-1","display_name":"Head Office"},{"id":"branch-2","display_name":"Chiang Mai"}],"campaigns":[{"id":"camp-1","code":"SPR26","name":"Spring"}],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_capture_context()).expect("capture context");
    assert_eq!(found.can_create, Some(true));
    assert_eq!(found.branches.len(), 2);
    assert_eq!(found.branches[0].id, "branch-1");
    assert_eq!(found.branches[0].name, "Head Office");
    assert_eq!(found.branches[1].name, "Chiang Mai");
    assert_eq!(found.campaigns.len(), 1);
    assert_eq!(found.campaigns[0].code, "SPR26");
    assert_eq!(campaign_label(&found.campaigns[0]), "SPR26 · Spring");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/workspace"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_capture_context_fail_closed_shapes() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[],"campaigns":[],"canCreate":false},"context":{}}"#,
    ));
    let err = run(port.get_capture_context()).expect_err("missing branches must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("missing branches in CRM response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[],"branches":[],"campaigns":[]},"context":{}}"#,
    ));
    let found = run(port.get_capture_context()).expect("context without canCreate");
    assert_eq!(found.can_create, None);
    assert!(capture_block(&found).is_some());
    let denied = run(http(Rec::new(403, r#"{"error":{"code":"X","message":"no"}}"#)).get_capture_context())
        .expect_err("denied must fail");
    assert_eq!(denied, CrmError::Unauthorized);
}

#[test]
fn http_create_lead_request_shape_and_receipt() {
    let create = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let body = format!(
        r#"{{"data":{{"id":"lead-{}","version":1}},"context":{{}}}}"#,
        lead_create_key(&create)
    );
    let rec = PostRec::new(200, &body);
    let port = http_post(rec.clone());
    let receipt = run(port.create_lead(&create)).expect("create receipt");
    assert_eq!(receipt.id, format!("lead-{}", lead_create_key(&create)));
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads"
    );
    for want in [
        "\"branchId\":\"branch-1\"",
        "\"title\":\"Acme expansion\"",
        "\"contactName\":\"Niran\"",
        "\"contactDetail\":\"Call Niran about expansion\"",
        "\"source\":\"Referral from partner\"",
        "\"sourceEvidence\":\"Partner email reference\"",
        "\"campaignId\":\"camp-1\"",
        "\"brief\":\"Needs Ramadan stock\"",
        "\"dueDate\":\"2026-12-20\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert!(!calls[0].0.contains("accountId"));
    assert!(!calls[0].0.contains("contactId"));
    assert!(!calls[0].0.contains("sourceKind"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(lead_create_key(&create).as_str())
    );
}

#[test]
fn http_create_lead_receipt_mismatch_is_unavailable() {
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"lead-other","version":1},"context":{}}"#,
    ));
    let err = run(port.create_lead(&lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("mismatched id must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched lead receipt in CRM response".to_owned())
    );
    let create = lead_create("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    let body = format!(
        r#"{{"data":{{"id":"lead-{}","version":2}},"context":{{}}}}"#,
        lead_create_key(&create)
    );
    let port = http_post(PostRec::new(200, &body));
    let err = run(port.create_lead(&create)).expect_err("mismatched version must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched lead receipt in CRM response".to_owned())
    );
}

#[test]
fn http_create_lead_denied_maps() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_LEAD_SALES_REQUIRED","message":"Your role does not grant lead create access."}}"#,
    ));
    let err = run(port.create_lead(&lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("denied must fail");
    assert_eq!(
        err,
        CrmError::Denied("Your role does not grant lead create access.".to_owned())
    );
}

#[test]
fn http_create_lead_validation_never_calls_transport() {
    let rec = PostRec::new(200, r#"{"data":{"id":"lead-x","version":1},"context":{}}"#);
    let port = http_post(rec.clone());
    let mut short_title = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    short_title.title = "ab".to_owned();
    let err = run(port.create_lead(&short_title)).expect_err("short title must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a bounded lead title.".to_owned())
    );
    let mut orphan = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    orphan.contact_id = Some("contact-1".to_owned());
    let err = run(port.create_lead(&orphan)).expect_err("orphan contact must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Select the account for this contact.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn capture_builder_gates_role_branch_campaign_and_fields() {
    let denied = capture_ctx(Some(false));
    assert!(capture_block(&denied).is_some());
    assert!(build_lead_create(
        &denied,
        "branch-1",
        "Acme expansion",
        "Niran",
        "Call Niran about expansion",
        "Referral from partner",
        "",
        "",
        "Needs Ramadan stock",
        "2026-12-20",
    )
    .is_err());
    let unknown = capture_ctx(None);
    assert!(capture_block(&unknown).is_some());
    let found = capture_ctx(Some(true));
    assert!(capture_block(&found).is_none());
    let built = build_lead_create(
        &found,
        " branch-1 ",
        " Acme expansion ",
        "Niran",
        "Call Niran about expansion",
        "Referral from partner",
        "  ",
        " camp-1 ",
        "Needs Ramadan stock",
        "2026-12-20",
    )
    .expect("capture build");
    assert_eq!(built.branch_id, "branch-1");
    assert_eq!(built.title, "Acme expansion");
    assert_eq!(built.source_evidence, None);
    assert_eq!(built.campaign_id.as_deref(), Some("camp-1"));
    assert_eq!(built.account_id, None);
    assert_eq!(built.contact_id, None);
    assert!(build_lead_create(
        &found,
        "branch-9",
        "Acme expansion",
        "Niran",
        "Call Niran about expansion",
        "Referral from partner",
        "",
        "",
        "Needs Ramadan stock",
        "2026-12-20",
    )
    .is_err());
    assert!(build_lead_create(
        &found,
        "branch-1",
        "Acme expansion",
        "Niran",
        "Call Niran about expansion",
        "Referral from partner",
        "",
        "camp-9",
        "Needs Ramadan stock",
        "2026-12-20",
    )
    .is_err());
    assert!(build_lead_create(
        &found,
        "branch-1",
        "ab",
        "Niran",
        "Call Niran about expansion",
        "Referral from partner",
        "",
        "",
        "Needs Ramadan stock",
        "2026-12-20",
    )
    .is_err());
    assert!(build_lead_create(
        &found,
        "branch-1",
        "Acme expansion",
        "Niran",
        "Call Niran about expansion",
        "Referral from partner",
        "",
        "",
        "Needs Ramadan stock",
        "2026-02-30",
    )
    .is_err());
}

#[test]
fn default_port_capture_paths_are_unavailable() {
    let mock = Mock::sample();
    let err = run(mock.get_capture_context()).expect_err("capture context must fail closed");
    assert_eq!(
        err,
        CrmError::Unavailable("Lead capture is unavailable in this port".to_owned())
    );
    let err = run(mock.create_lead(&lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("create must fail closed");
    assert_eq!(
        err,
        CrmError::Unavailable("Lead capture is unavailable in this port".to_owned())
    );
}

fn opp_change(intent: &str) -> OpportunityChange {
    OpportunityChange {
        action: "negotiate".to_owned(),
        expected_version: 1,
        lead_version: 2,
        quote_id: None,
        quote_version: None,
        loss_reason: None,
        sales_id: None,
        sales_version: None,
        reservation_id: None,
        property_id: None,
        reason: "Customer requested negotiation".to_owned(),
        intent: intent.to_owned(),
    }
}

#[test]
fn http_change_opportunity_request_shape_and_receipt() {
    let change = opp_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"opp1","version":2,"leadVersion":3,"stage":"negotiation"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_opportunity("lead1", &change)).expect("opportunity receipt");
    assert_eq!(receipt.id, "opp1");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.lead_version, 3);
    assert_eq!(receipt.stage, "negotiation");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads/lead1/opportunity/changes"
    );
    for want in [
        "\"action\":\"negotiate\"",
        "\"expectedVersion\":1",
        "\"leadVersion\":2",
        "\"reason\":\"Customer requested negotiation\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let key = header(&calls[0].2, "idempotency-key").expect("idempotency key");
    assert_eq!(key, command_key("lead1", &change));
    assert!((8..=180).contains(&key.len()));
}

#[test]
fn http_change_opportunity_validation_never_calls_transport() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"opp1","version":2,"leadVersion":3,"stage":"negotiation"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let change = opp_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let err = run(port.change_opportunity("", &change)).expect_err("empty lead id must fail");
    assert_eq!(err, CrmError::Invalid("lead id is required".to_owned()));
    let err = run(port.change_opportunity("lead1", &opp_change("")))
        .expect_err("bad intent must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid opportunity intent.".to_owned())
    );
    let mut unlinked = opp_change("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    unlinked.action = "link-quote".to_owned();
    let err = run(port.change_opportunity("lead1", &unlinked))
        .expect_err("missing quote link must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid linked quote.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_change_opportunity_forbidden_maps_to_denied() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_PERMISSION_REQUIRED","message":"Only the assigned salesperson can change this stage."}}"#,
    ));
    let err = run(
        port.change_opportunity("lead1", &opp_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
    )
    .expect_err("forbidden must fail");
    assert_eq!(
        err,
        CrmError::Denied("Only the assigned salesperson can change this stage.".to_owned())
    );
    assert!(!retryable(&err));
}

#[test]
fn http_change_opportunity_result_unknown_is_unavailable_and_retryable() {
    let rec = PostRec::down("connection refused");
    let port = http_post(rec.clone());
    let err = run(
        port.change_opportunity("lead1", &opp_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
    )
    .expect_err("transport failure must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"opp1","version":2,"leadVersion":3,"stage":"won"},"context":{}}"#,
    ));
    let err = run(
        port.change_opportunity("lead1", &opp_change("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")),
    )
    .expect_err("mismatched stage must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched opportunity receipt in CRM response".to_owned())
    );
    assert!(retryable(&err));
}

fn act_create(intent: &str) -> ActivityCreate {
    ActivityCreate {
        lead_id: "lead1".to_owned(),
        expected_version: 2,
        activity_type: "call".to_owned(),
        subject: "Call Niran".to_owned(),
        details: "Intro call details".to_owned(),
        owner_id: "u1".to_owned(),
        due_date: "2026-12-20".to_owned(),
        intent: intent.to_owned(),
    }
}

#[test]
fn http_create_activity_request_shape_and_receipt() {
    let create = act_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let body = format!(
        r#"{{"data":{{"id":"crm-activity-{}","version":1,"status":"open"}},"context":{{}}}}"#,
        activity_key(&create)
    );
    let rec = PostRec::new(200, &body);
    let port = http_post(rec.clone());
    let receipt = run(port.create_activity(&create)).expect("activity receipt");
    assert_eq!(receipt.id, format!("crm-activity-{}", activity_key(&create)));
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.status, "open");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/activities"
    );
    for want in [
        "\"leadId\":\"lead1\"",
        "\"expectedVersion\":2",
        "\"activityType\":\"call\"",
        "\"subject\":\"Call Niran\"",
        "\"details\":\"Intro call details\"",
        "\"ownerId\":\"u1\"",
        "\"dueDate\":\"2026-12-20\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(activity_key(&create).as_str())
    );
}

#[test]
fn http_create_activity_validation_never_calls_transport() {
    let rec = PostRec::new(200, r#"{"data":{"id":"crm-activity-x","version":1,"status":"open"}}"#);
    let port = http_post(rec.clone());
    let mut bad_type = act_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    bad_type.activity_type = "letter".to_owned();
    let err = run(port.create_activity(&bad_type)).expect_err("bad type must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Choose a call, email, meeting or task activity.".to_owned())
    );
    let mut short_subject = act_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    short_subject.subject = "ab".to_owned();
    let err = run(port.create_activity(&short_subject)).expect_err("short subject must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a subject of 3 to 200 characters.".to_owned())
    );
    let err = run(port.create_activity(&act_create(""))).expect_err("bad intent must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid activity intent.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_activity_forbidden_maps_to_denied() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_PERMISSION_REQUIRED","message":"Creating activities is not available for your role."}}"#,
    ));
    let err = run(port.create_activity(&act_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        CrmError::Denied("Creating activities is not available for your role.".to_owned())
    );
    assert!(!retryable(&err));
}

#[test]
fn http_create_activity_result_unknown_is_unavailable_and_retryable() {
    let rec = PostRec::down("connection refused");
    let port = http_post(rec.clone());
    let err = run(port.create_activity(&act_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("transport failure must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"crm-activity-other","version":1,"status":"open"},"context":{}}"#,
    ));
    let err = run(port.create_activity(&act_create("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")))
        .expect_err("mismatched id must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched activity receipt in CRM response".to_owned())
    );
    assert!(retryable(&err));
}

fn act_change(intent: &str) -> ActivityChange {
    ActivityChange {
        action: "complete".to_owned(),
        expected_version: 1,
        reason: "Call completed with customer".to_owned(),
        intent: intent.to_owned(),
    }
}

#[test]
fn http_change_activity_request_shape_and_receipt() {
    let change = act_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"act1","version":2,"status":"completed"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_activity("act1", &change)).expect("activity change receipt");
    assert_eq!(receipt.id, "act1");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.status, "completed");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/activities/act1/changes"
    );
    for want in [
        "\"action\":\"complete\"",
        "\"expectedVersion\":1",
        "\"reason\":\"Call completed with customer\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(activity_change_key("act1", &change).as_str())
    );
}

#[test]
fn http_change_activity_validation_never_calls_transport() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"act1","version":2,"status":"completed"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let change = act_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let err = run(port.change_activity("", &change)).expect_err("empty activity id must fail");
    assert_eq!(
        err,
        CrmError::Invalid("activity id is required".to_owned())
    );
    let mut bad_action = act_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    bad_action.action = "reassign".to_owned();
    let err = run(port.change_activity("act1", &bad_action)).expect_err("bad action must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Choose a complete or cancel activity action.".to_owned())
    );
    let err = run(port.change_activity("act1", &act_change("")))
        .expect_err("bad intent must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid activity change intent.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_change_activity_forbidden_maps_to_denied() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_PERMISSION_REQUIRED","message":"Only the assigned salesperson can complete this activity."}}"#,
    ));
    let err = run(port.change_activity("act1", &act_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        CrmError::Denied("Only the assigned salesperson can complete this activity.".to_owned())
    );
    assert!(!retryable(&err));
}

#[test]
fn http_change_activity_result_unknown_is_unavailable_and_retryable() {
    let rec = PostRec::down("connection refused");
    let port = http_post(rec.clone());
    let err = run(port.change_activity("act1", &act_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("transport failure must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"act1","version":2,"status":"cancelled"},"context":{}}"#,
    ));
    let err = run(port.change_activity("act1", &act_change("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")))
        .expect_err("mismatched status must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched activity change receipt in CRM response".to_owned())
    );
    assert!(retryable(&err));
}

#[test]
fn http_qualify_lead_transport_error_is_unavailable_and_retryable() {
    let rec = PostRec::down("connection refused");
    let port = http_post(rec.clone());
    let err = run(port.qualify_lead("lead1", &qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("transport failure must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_create_lead_transport_error_is_unavailable_and_retryable() {
    let rec = PostRec::down("connection refused");
    let port = http_post(rec.clone());
    let err = run(port.create_lead(&lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("transport failure must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
}

fn opp_win(intent: &str) -> OpportunityChange {
    OpportunityChange {
        action: "win".to_owned(),
        expected_version: 1,
        lead_version: 2,
        quote_id: None,
        quote_version: None,
        loss_reason: None,
        sales_id: Some("sales-1".to_owned()),
        sales_version: Some(3),
        reservation_id: None,
        property_id: None,
        reason: "Customer confirmed order".to_owned(),
        intent: intent.to_owned(),
    }
}

#[test]
fn http_win_opportunity_request_shape_and_receipt() {
    let change = opp_win("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"opp1","version":2,"leadVersion":3,"stage":"won"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_opportunity("lead1", &change)).expect("win receipt");
    assert_eq!(receipt.id, "opp1");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.lead_version, 3);
    assert_eq!(receipt.stage, "won");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads/lead1/opportunity/changes"
    );
    for want in [
        "\"action\":\"win\"",
        "\"expectedVersion\":1",
        "\"leadVersion\":2",
        "\"salesId\":\"sales-1\"",
        "\"salesVersion\":3",
        "\"reason\":\"Customer confirmed order\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(command_key("lead1", &change).as_str())
    );
}

#[test]
fn http_win_opportunity_validation_never_calls_transport() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"opp1","version":2,"leadVersion":3,"stage":"won"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let mut unlinked = opp_win("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    unlinked.sales_id = None;
    let err = run(port.change_opportunity("lead1", &unlinked))
        .expect_err("win without sales order must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid linked sales order.".to_owned())
    );
    let mut unversioned = opp_win("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    unversioned.sales_version = None;
    let err = run(port.change_opportunity("lead1", &unversioned))
        .expect_err("win without sales version must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid linked sales order.".to_owned())
    );
    let err = run(port.change_opportunity("lead1", &opp_win("")))
        .expect_err("bad intent must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid opportunity intent.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_win_opportunity_forbidden_maps_to_denied() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_PERMISSION_REQUIRED","message":"Only the assigned salesperson can close this opportunity."}}"#,
    ));
    let err = run(port.change_opportunity("lead1", &opp_win("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        CrmError::Denied(
            "Only the assigned salesperson can close this opportunity.".to_owned()
        )
    );
    assert!(!retryable(&err));
}

#[test]
fn http_command_sends_derived_idempotency_key_once_despite_stale_header() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":"opportunity-1"},"context":{}}"#,
    );
    let port = HttpCrmPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("idempotency-key".to_owned(), "stale-key".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    run(port.qualify_lead("lead1", &qualify)).expect("qualify receipt");
    let calls = rec.calls();
    let keys: Vec<&str> = calls[0]
        .2
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
        .map(|(_, value)| value.as_str())
        .collect();
    assert_eq!(keys, vec![qualify_key("lead1", &qualify).as_str()]);
}

#[test]
fn http_create_lead_replay_reuses_key_body_and_receipt() {
    let create = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let body = format!(
        r#"{{"data":{{"id":"lead-{}","version":1}},"context":{{}}}}"#,
        lead_create_key(&create)
    );
    let rec = PostRec::new(200, &body);
    let port = http_post(rec.clone());
    let first = run(port.create_lead(&create)).expect("first receipt");
    let replay = run(port.create_lead(&create)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(lead_create_key(&create).as_str())
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), header(&calls[1].2, "idempotency-key"));
}

#[test]
fn http_qualify_lead_replay_reuses_key_body_and_receipt() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":"opportunity-1"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let first = run(port.qualify_lead("lead1", &qualify)).expect("first receipt");
    let replay = run(port.qualify_lead("lead1", &qualify)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(qualify_key("lead1", &qualify).as_str())
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), header(&calls[1].2, "idempotency-key"));
}

#[test]
fn http_create_activity_replay_reuses_key_body_and_receipt() {
    let create = act_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let body = format!(
        r#"{{"data":{{"id":"crm-activity-{}","version":1,"status":"open"}},"context":{{}}}}"#,
        activity_key(&create)
    );
    let rec = PostRec::new(200, &body);
    let port = http_post(rec.clone());
    let first = run(port.create_activity(&create)).expect("first receipt");
    let replay = run(port.create_activity(&create)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(activity_key(&create).as_str())
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), header(&calls[1].2, "idempotency-key"));
}

#[test]
fn http_change_activity_replay_reuses_key_body_and_receipt() {
    let change = act_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"act1","version":2,"status":"completed"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let first = run(port.change_activity("act1", &change)).expect("first receipt");
    let replay = run(port.change_activity("act1", &change)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(activity_change_key("act1", &change).as_str())
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), header(&calls[1].2, "idempotency-key"));
}

#[test]
fn http_win_opportunity_replay_reuses_key_body_and_receipt() {
    let change = opp_win("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"opp1","version":2,"leadVersion":3,"stage":"won"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let first = run(port.change_opportunity("lead1", &change)).expect("first receipt");
    let replay = run(port.change_opportunity("lead1", &change)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(command_key("lead1", &change).as_str())
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), header(&calls[1].2, "idempotency-key"));
}

fn reassign(intent: &str) -> LeadReassign {
    LeadReassign {
        owner_id: "user-2".to_owned(),
        due_date: "2026-03-01".to_owned(),
        expected_version: 2,
        reason: "Owner left the region".to_owned(),
        intent: intent.to_owned(),
    }
}

#[test]
fn http_get_opportunity_parses_recipients_and_owner() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"lead1","status":"open","stage":null,"opportunity_id":null,"version":2,"owner_id":"user-1","account_customer_id":"customer-1"},"companyCurrency":"THB","canAct":false,"canManage":true,"customers":[],"recipients":[{"id":"user-1","name":"Somsri"},{"id":"user-2","name":"Niran"}]},"context":{}}"#,
    );
    let port = http(rec);
    let got = run(port.get_opportunity("lead1")).expect("opportunity");
    let opp = got.expect("some opportunity");
    assert_eq!(opp.owner_id.as_deref(), Some("user-1"));
    assert_eq!(opp.recipients.len(), 2);
    assert_eq!(opp.recipients[1].id, "user-2");
    assert_eq!(opp.recipients[1].name, "Niran");
    assert_eq!(opp.can_manage, Some(true));
}

#[test]
fn http_reassign_lead_request_shape_and_receipt() {
    let change = reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":null},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.reassign_lead("lead1", &change)).expect("reassign receipt");
    assert_eq!(receipt.id, "lead1");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads/lead1/changes"
    );
    for want in [
        "\"action\":\"reassign\"",
        "\"expectedVersion\":2",
        "\"ownerId\":\"user-2\"",
        "\"dueDate\":\"2026-03-01\"",
        "\"reason\":\"Owner left the region\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(reassign_key("lead1", &change).as_str())
    );
}

#[test]
fn http_reassign_lead_validation_never_calls_transport() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":null},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let mut blank_owner = reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    blank_owner.owner_id = "  ".to_owned();
    let err = run(port.reassign_lead("lead1", &blank_owner)).expect_err("blank owner must fail");
    assert_eq!(err, CrmError::Invalid("Use a valid owner.".to_owned()));
    let mut bad_date = reassign("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    bad_date.due_date = "2026-02-30".to_owned();
    let err = run(port.reassign_lead("lead1", &bad_date)).expect_err("bad date must fail");
    assert_eq!(err, CrmError::Invalid("Use a valid due date.".to_owned()));
    let mut short_reason = reassign("cccccccccccccccccccccccccccccccc");
    short_reason.reason = "no".to_owned();
    let err = run(port.reassign_lead("lead1", &short_reason)).expect_err("short reason must fail");
    assert_eq!(err, CrmError::Invalid("Use a bounded reason.".to_owned()));
    let mut unversioned = reassign("dddddddddddddddddddddddddddddddd");
    unversioned.expected_version = 0;
    let err = run(port.reassign_lead("lead1", &unversioned)).expect_err("bad version must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a positive expected version.".to_owned())
    );
    let err = run(port.reassign_lead("lead1", &reassign(""))).expect_err("bad intent must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid reassignment intent.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_reassign_lead_forbidden_maps_to_denied() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_MANAGER_REQUIRED","message":"A sales manager must change ownership or reopen a closed lead."}}"#,
    ));
    let err = run(port.reassign_lead("lead1", &reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        CrmError::Denied(
            "A sales manager must change ownership or reopen a closed lead.".to_owned()
        )
    );
    assert!(!retryable(&err));
}

#[test]
fn http_reassign_lead_stale_version_conflict_maps() {
    let port = http_post(PostRec::new(
        409,
        r#"{"error":{"code":"CRM_STATE_CHANGED","message":"Review the current lead or opportunity state."}}"#,
    ));
    let err = run(port.reassign_lead("lead1", &reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("stale version must fail");
    assert_eq!(
        err,
        CrmError::Conflict("Review the current lead or opportunity state.".to_owned())
    );
    assert!(retryable(&err));
}

#[test]
fn http_reassign_lead_receipt_mismatch_is_unavailable() {
    let with_opportunity = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":"opportunity-9"},"context":{}}"#,
    ));
    let err = run(
        with_opportunity.reassign_lead("lead1", &reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
    )
    .expect_err("reassign receipt with opportunity must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
    let wrong_version = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":2,"opportunityId":null},"context":{}}"#,
    ));
    let err = run(
        wrong_version.reassign_lead("lead1", &reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
    )
    .expect_err("stale receipt version must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
    let wrong_lead = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"lead9","version":3,"opportunityId":null},"context":{}}"#,
    ));
    let err = run(
        wrong_lead.reassign_lead("lead1", &reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
    )
    .expect_err("receipt for another lead must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
}

#[test]
fn http_reassign_lead_replay_reuses_key_body_and_receipt() {
    let change = reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":null},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let first = run(port.reassign_lead("lead1", &change)).expect("first receipt");
    let replay = run(port.reassign_lead("lead1", &change)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(reassign_key("lead1", &change).as_str())
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), header(&calls[1].2, "idempotency-key"));
}

#[test]
fn http_reassign_lead_transport_error_is_unavailable_and_retryable() {
    let rec = PostRec::down("connection refused");
    let port = http_post(rec.clone());
    let err = run(port.reassign_lead("lead1", &reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("transport failure must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
}

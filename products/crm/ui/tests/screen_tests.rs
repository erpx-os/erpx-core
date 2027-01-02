use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_crm_product_ui::port::{
    Activity, ActivityChange, ActivityCreate, ActivityPage, CaptureBranch, CaptureCampaign,
    CaptureContext, CrmError, CrmPort, Fut, HttpCrmPort, Identities, IdentityAccount,
    IdentityAccountCreate, IdentityContact, IdentityContactCreate, IdentityGuestLink,
    IdentityGuestSharing, IdentityLinkFinance, IdentityLinkGuest, Lead, LeadCreate, LeadPage,
    LeadQualify, LeadReassign, LeadStateChange, OpportunityChange, OpportunityReceipt,
    QualifyCustomer, ReportFilters,
    ReportValue, activity_change_key, activity_key, command_key, guest_sharing_key,
    identity_account_key, identity_contact_key, identity_link_finance_key, identity_link_guest_key,
    lead_create_key, lead_state_key, qualify_key, reassign_key,
};
use erpx_crm_product_ui::screens::{
    account_row, activities_lead, activity_rows, build_identity_account, build_identity_contact,
    build_identity_guest_link, build_identity_guest_sharing, build_identity_link_finance,
    build_lead_create, build_report_filters, campaign_label, capture_block, contact_row,
    error_line, guest_link_label, home_overview_error, lead_record_ready, lead_rows, money,
    opp_receipt_matches_held, pick_for_stamp, qualified_count, report_access_text,
    report_block, report_rows, report_value_text, retryable, source_fingerprint, tenant_key,
    tenant_record_current, unlinked_accounts, valid_close_reference,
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
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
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
fn http_filtered_leads_request_shape_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"lead1","title":"Acme expansion","contact_name":"Niran","status":"qualified","stage":"discovery","opportunity_id":"opp1","expected_minor":250000,"currency":"THB","close_date":"2027-01-15","due_date":"2026-12-18","owner_id":"u1","owner_name":"Somsri","customer_id":"c1","customer_name":"Acme Co","version":3,"updated_at":100}],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":"cur2","hasMore":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_leads_filtered(Some("cur/1"), "Acme expansion", Some("discovery")))
        .expect("filtered page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "lead1");
    assert_eq!(page.items[0].state, "discovery");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads?q=Acme%20expansion&stage=discovery&cursor=cur%2F1"
    );
}

#[test]
fn http_filtered_leads_unfiltered_omits_query() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_leads_filtered(None, "  ", Some(""))).expect("unfiltered page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads"
    );
}

#[test]
fn http_filtered_leads_validation_never_calls_transport() {
    let cases: Vec<(Option<String>, String, Option<String>)> = vec![
        (None, "acme".to_owned(), Some("bogus".to_owned())),
        (None, "x".repeat(201), None),
        (None, "a\u{1}b".to_owned(), None),
        (Some(String::new()), "acme".to_owned(), None),
        (Some("x".repeat(4_097)), String::new(), None),
    ];
    for (cursor, search, stage) in cases {
        let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
        let port = http(rec.clone());
        let err = run(port.list_leads_filtered(cursor.as_deref(), &search, stage.as_deref()))
            .expect_err("invalid filter must fail locally");
        assert!(matches!(err, CrmError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty(), "validation must not call transport");
    }
}

#[test]
fn http_filtered_leads_forbidden_maps_to_unauthorized() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"CRM_MODULE_FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.list_leads_filtered(None, "acme", Some("discovery")))
        .expect_err("denied must fail");
    assert_eq!(err, CrmError::Denied("No access".to_owned()));
}

#[test]
fn http_filtered_leads_transport_error_is_unavailable() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_leads_filtered(None, "acme", None)).expect_err("must be unavailable");
    assert!(matches!(err, CrmError::Unavailable(_)), "{err:?}");
    assert!(retryable(&err));
}

#[test]
fn mock_filtered_leads_delegates_unfiltered_and_fails_closed() {
    let mock = Mock::sample();
    let page = run(mock.list_leads_filtered(None, "", None)).expect("delegated page");
    assert_eq!(page.items.len(), 2);
    let searched = run(mock.list_leads_filtered(None, "acme", None))
        .expect_err("search must fail closed in the mock port");
    assert!(matches!(searched, CrmError::Unavailable(_)), "{searched:?}");
    let staged = run(mock.list_leads_filtered(None, "", Some("won")))
        .expect_err("stage filter must fail closed in the mock port");
    assert!(matches!(staged, CrmError::Unavailable(_)), "{staged:?}");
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
}

#[test]
fn http_list_activities_request_shape_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"lead":{"id":"lead/1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act1","lead_id":"lead/1","activity_type":"call","subject":"Call Niran","details":"Intro","owner_id":"u1","due_date":"2026-12-20","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true}],"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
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
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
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
    assert_eq!(err, CrmError::Denied("No access".to_owned()));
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
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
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
    assert_eq!(err, CrmError::Invalid("lead id is required".to_owned()));
    let err = run(port.list_activities("")).expect_err("empty lead id must fail");
    assert_eq!(err, CrmError::Invalid("lead id is required".to_owned()));
    let err = run(port.get_activity("")).expect_err("empty id must fail");
    assert_eq!(err, CrmError::Invalid("activity id is required".to_owned()));
    let err = run(port.get_opportunity("")).expect_err("empty id must fail");
    assert_eq!(err, CrmError::Invalid("lead id is required".to_owned()));
    let err = run(port.get_activity_context("")).expect_err("empty lead id must fail");
    assert_eq!(err, CrmError::Invalid("lead id is required".to_owned()));
    let err = run(port.get_activity_change_context("")).expect_err("empty id must fail");
    assert_eq!(err, CrmError::Invalid("activity id is required".to_owned()));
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
fn http_list_leads_malformed_row_is_unavailable_not_partial() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"lead1","title":"Acme expansion","status":"open"},{"title":"No id","status":"open"}],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_leads(None)).expect_err("malformed row must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("malformed lead row in CRM response".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_leads_duplicate_row_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"lead1","title":"Acme expansion","status":"open"},{"id":"lead1","title":"Other lead","status":"open"}],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_leads(None)).expect_err("duplicate row must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("duplicate lead in CRM response".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_leads_malformed_cursor_is_unavailable_not_end() {
    let bodies = [
        r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":7,"hasMore":true},"context":{}}"#,
        r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":"","hasMore":true},"context":{}}"#,
        r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":true},"context":{}}"#,
        r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":"cur2","hasMore":false},"context":{}}"#,
    ];
    for body in bodies {
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let err = run(port.list_leads(None)).expect_err("malformed cursor must fail");
        assert_eq!(
            err,
            CrmError::Unavailable("malformed lead page in CRM response".to_owned())
        );
        assert_eq!(rec.calls().len(), 1);
    }
}

#[test]
fn http_list_leads_missing_cursor_keys_is_unavailable_not_end() {
    let bodies = [
        r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null},"context":{}}"#,
        r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null},"context":{}}"#,
        r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"hasMore":false},"context":{}}"#,
    ];
    for body in bodies {
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let err = run(port.list_leads(None)).expect_err("missing cursor keys must fail");
        assert_eq!(
            err,
            CrmError::Unavailable("malformed lead page in CRM response".to_owned())
        );
        assert_eq!(rec.calls().len(), 1);
    }
}

#[test]
fn http_list_leads_oversize_cursor_is_unavailable() {
    let body = format!(
        r#"{{"data":{{"items":[],"forecast":{{}},"canCreate":true,"purchase":null,"nextCursor":"{}","hasMore":true}},"context":{{}}}}"#,
        "x".repeat(4_097)
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let err = run(port.list_leads(None)).expect_err("oversize cursor must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("malformed lead page in CRM response".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_leads_overfull_page_is_unavailable() {
    let rows: Vec<String> = (0..31)
        .map(|index| format!(r#"{{"id":"lead{index}","title":"T{index}","status":"open"}}"#))
        .collect();
    let body = format!(
        r#"{{"data":{{"items":[{}],"forecast":{{}},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false}},"context":{{}}}}"#,
        rows.join(",")
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let err = run(port.list_leads(None)).expect_err("overfull page must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("malformed lead page in CRM response".to_owned())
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
fn http_list_activities_duplicate_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Niran","details":"Intro","owner_id":"u1","due_date":"2026-12-20","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true},{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Secret Duplicate Contact","details":"Intro","owner_id":"u1","due_date":"2026-12-21","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true}],"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_activities("lead1")).expect_err("duplicate must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("duplicate activity in CRM response".to_owned())
    );
    let shown = format!("{err:?}");
    assert!(!shown.contains("Secret Duplicate"), "{shown}");
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_list_activities_cross_lead_after_lead_change_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"lead":{"id":"lead1","title":"Acme expansion","status":"qualified","stage":"discovery","version":3},"items":[{"id":"act1","lead_id":"lead1","activity_type":"call","subject":"Call Niran","details":"Intro","owner_id":"u1","due_date":"2026-12-20","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true},{"id":"act9","lead_id":"lead2","activity_type":"call","subject":"Call Secret Contact","details":"Intro","owner_id":"u9","due_date":"2026-12-20","status":"open","outcome":null,"version":1,"lead_title":"Secret other lead title","lead_status":"qualified","lead_stage":"discovery","owner_name":"Secret Owner","owner_eligible":1,"canComplete":true}],"canCreate":true,"canManage":false,"history":[],"recipients":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let before = activities_lead(&Some("lead1".to_owned())).expect("previous lead id");
    let after = activities_lead(&Some("lead2".to_owned())).expect("current lead id");
    let stamp = |lead_id: &str| {
        source_fingerprint(&[
            tenant_key("acme", Some("co1"), None, None, None),
            String::new(),
            String::new(),
            lead_id.to_owned(),
        ])
    };
    let late = (stamp(&before), run(port.list_activities(&before)));
    assert!(tenant_record_current(Some(&late), &stamp(&after)).is_none());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/activities?leadId=lead1"
    );
    let err = late.1.expect_err("cross-lead activity must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("malformed activity workspace in CRM response".to_owned())
    );
    let shown = format!("{err:?}");
    for secret in [
        "Secret other lead title",
        "Call Secret Contact",
        "Secret Owner",
        "lead2",
    ] {
        assert!(!shown.contains(secret), "{shown}");
    }
}

#[test]
fn http_list_activities_stale_workspace_lead_is_unavailable() {
    let body = |lead: &str| {
        format!(
            r#"{{"data":{{"lead":{{"id":"{lead}","title":"Acme expansion","status":"qualified","stage":"discovery","version":3}},"items":[{{"id":"act1","lead_id":"{lead}","activity_type":"call","subject":"Call Secret Contact","details":"Intro","owner_id":"u1","due_date":"2026-12-20","status":"open","outcome":null,"version":1,"lead_title":"Acme expansion","lead_status":"qualified","lead_stage":"discovery","owner_name":"Somsri","owner_eligible":1,"canComplete":true}}],"canCreate":true,"canManage":false,"history":[],"recipients":[]}},"context":{{}}}}"#
        )
    };
    let rec = Rec::new(200, &body("lead1"));
    let port = http(rec.clone());
    let page = run(port.list_activities("lead1")).expect("matching workspace");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "act1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/activities?leadId=lead1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    let rec = Rec::new(200, &body("lead9"));
    let port = http(rec.clone());
    let err = run(port.list_activities("lead1")).expect_err("stale workspace must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("malformed activity workspace in CRM response".to_owned())
    );
    let shown = format!("{err:?}");
    for secret in ["lead9", "Call Secret Contact"] {
        assert!(!shown.contains(secret), "{shown}");
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/activities?leadId=lead1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn stale_workspace_and_failed_reload_record_cannot_remain_actionable() {
    let stamp = |company: &str| {
        source_fingerprint(&[
            tenant_key("acme", Some(company), None, None, None),
            "user-1".to_owned(),
            "scope-1".to_owned(),
            "lead1".to_owned(),
        ])
    };
    let lead = Mock::sample().leads[0].clone();
    assert_eq!(lead.id, "lead1");
    let stale: (String, Result<Option<Lead>, CrmError>) = (stamp("co1"), Ok(Some(lead.clone())));
    let current = stamp("co2");
    let stale_shown = tenant_record_current(Some(&stale), &current);
    assert!(stale_shown.is_none());
    assert!(!lead_record_ready(stale_shown));
    let refreshed: (String, Result<Option<Lead>, CrmError>) =
        (current.clone(), Ok(Some(lead)));
    assert!(lead_record_ready(tenant_record_current(
        Some(&refreshed),
        &current
    )));
    let denied_reload: (String, Result<Option<Lead>, CrmError>) =
        (current.clone(), Err(CrmError::Unauthorized));
    let denied_shown = tenant_record_current(Some(&denied_reload), &current);
    assert!(matches!(denied_shown, Some(Err(CrmError::Unauthorized))));
    assert!(!lead_record_ready(denied_shown));
    let home_stamp = |company: &str| {
        source_fingerprint(&[
            tenant_key("acme", Some(company), None, None, None),
            "user-1".to_owned(),
            "scope-1".to_owned(),
        ])
    };
    let prior_page: (String, Result<LeadPage, CrmError>) = (
        home_stamp("co1"),
        Ok(run(Mock::sample().list_leads(None)).expect("prior page")),
    );
    let stale_page = tenant_record_current(Some(&prior_page), &home_stamp("co2"));
    assert!(stale_page.is_none());
    assert_eq!(home_overview_error(stale_page), None);
    let failed_page: (String, Result<LeadPage, CrmError>) = (
        home_stamp("co2"),
        Err(CrmError::Denied(
            "CRM access is denied for your role".to_owned(),
        )),
    );
    let failed_shown = tenant_record_current(Some(&failed_page), &home_stamp("co2"));
    assert_eq!(
        home_overview_error(failed_shown),
        Some(CrmError::Denied(
            "CRM access is denied for your role".to_owned()
        ))
    );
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
    assert_eq!(err, CrmError::Denied("No access".to_owned()));
}

#[test]
fn http_get_activity_collaboration_404_propagates() {
    let rec = RouteRec::new(
        (
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ),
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
    assert_eq!(err, CrmError::Denied("Denied".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_activity_collaboration_missing_lead_id_is_unavailable() {
    let rec = RouteRec::new((200, r#"{"data":{},"context":{}}"#), (200, "{}"));
    let port = http_route(rec.clone());
    let err = run(port.get_activity("act1")).expect_err("missing lead_id must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("missing lead_id in CRM collaboration response".to_owned())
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
fn http_opportunity_workspace_binds_role_and_purchase_in_one_read() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"lead1","owner_id":"user-1","status":"qualified","stage":"discovery","opportunity_id":"opp1","version":3,"opportunity_version":1},"canAct":false,"canManage":true,"purchase":{"newWork":false,"settleExisting":false,"history":true,"revision":"rev-3"}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let (record, controls) = run(port.opportunity_workspace("lead1")).unwrap().unwrap();
    assert_eq!(record.opportunity_id.as_deref(), Some("opp1"));
    assert_eq!(record.can_act, Some(false));
    assert_eq!(record.can_manage, Some(true));
    assert!(!controls.unwrap().settle_allowed());
    assert_eq!(rec.calls().len(), 1);
    let malformed = Rec::new(
        200,
        r#"{"data":{"row":{"id":"lead1"},"canAct":true,"purchase":{}},"context":{}}"#,
    );
    assert!(matches!(
        run(http(malformed).opportunity_workspace("lead1")),
        Err(CrmError::Unavailable(_))
    ));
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
    assert_eq!(err, CrmError::Denied("No access".to_owned()));
}

#[test]
fn http_get_opportunity_transport_error_is_unavailable() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_opportunity("lead1")).expect_err("must be unavailable");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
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
    assert_eq!(err, CrmError::Denied("Denied".to_owned()));
}

#[test]
fn http_get_activity_context_transport_error_is_unavailable() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_activity_context("lead1")).expect_err("must be unavailable");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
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
    assert_eq!(err, CrmError::Denied("Denied".to_owned()));
    assert_eq!(rec.calls().len(), 1);
    let rec = RouteRec::down("connection refused");
    let port = http_route(rec.clone());
    let err = run(port.get_activity_change_context("act1")).expect_err("must be unavailable");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_activity_change_context_collaboration_missing_lead_id_is_unavailable() {
    let rec = RouteRec::new((200, r#"{"data":{},"context":{}}"#), (200, "{}"));
    let port = http_route(rec.clone());
    let err = run(port.get_activity_change_context("act1")).expect_err("missing lead_id");
    assert_eq!(
        err,
        CrmError::Unavailable("missing lead_id in CRM collaboration response".to_owned())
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
        "#1d5fb8",
        "#17202b",
        "#62748a",
        "#d8e0ea",
        "#e6ecf2",
        "#b9cbdf",
        "#eef4fc",
        "#b3261e",
        "#137333",
        "#f7f9fc",
        "var(--ui-ease-standard,ease)",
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
    get_reply: Arc<Result<(u16, String), String>>,
}

impl PostRec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            get_reply: Arc::new(Err("get is not used by qualify".to_owned())),
        }
    }

    fn new_with_get(post_status: u16, post_body: &str, get_status: u16, get_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((post_status, post_body.to_owned()))),
            get_reply: Arc::new(Ok((get_status, get_body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
            get_reply: Arc::new(Err("get is not used by qualify".to_owned())),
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
        match self.get_reply.as_ref() {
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

#[derive(Clone)]
struct SeqPostRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    replies: Arc<Mutex<VecDeque<Result<(u16, String), String>>>>,
    get_reply: Arc<Result<(u16, String), String>>,
}

impl SeqPostRec {
    fn new(replies: Vec<Result<(u16, String), String>>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            get_reply: Arc::new(Err("get is not used by writes".to_owned())),
        }
    }

    fn new_with_get(
        replies: Vec<Result<(u16, String), String>>,
        get_status: u16,
        get_body: &str,
    ) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            get_reply: Arc::new(Ok((get_status, get_body.to_owned()))),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for SeqPostRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.get_reply.as_ref() {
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
        match self
            .replies
            .lock()
            .expect("replies lock")
            .pop_front()
        {
            Some(Ok((status, reply))) => Ok(TransportResponse {
                status,
                body: reply,
            }),
            Some(Err(message)) => Err(message),
            None => Err("no reply queued".to_owned()),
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
        Err("patch is not used by writes".to_owned())
    }
}

fn http_seq(transport: SeqPostRec) -> HttpCrmPort<SeqPostRec> {
    HttpCrmPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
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
    let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let body = format!(
        r#"{{"data":{{"id":"lead1","version":3,"opportunityId":"opportunity-{}"}},"context":{{}}}}"#,
        qualify_key("lead1", &qualify)
    );
    let rec = PostRec::new_with_get(
        200,
        &body,
        200,
        &qualify_readback(
            "lead1",
            3,
            &format!("opportunity-{}", qualify_key("lead1", &qualify)),
        ),
    );
    let port = http_post(rec.clone());
    let receipt = run(port.qualify_lead("lead1", &qualify)).expect("qualify receipt");
    assert_eq!(receipt.id, "lead1");
    assert_eq!(receipt.version, 3);
    assert_eq!(
        receipt.opportunity_id,
        format!("opportunity-{}", qualify_key("lead1", &qualify))
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/workspace/lead1"
    );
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
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let key = header(&calls[0].2, "idempotency-key").expect("idempotency key");
    assert!((8..=180).contains(&key.len()));
}

#[test]
fn http_qualify_lead_unconfirmed_readback_is_unavailable_and_retryable() {
    let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let opportunity_id = format!("opportunity-{}", qualify_key("lead1", &qualify));
    let body = format!(
        r#"{{"data":{{"id":"lead1","version":3,"opportunityId":"{opportunity_id}"}},"context":{{}}}}"#
    );
    let stale = r#"{"data":{"row":{"id":"lead1","status":"open","stage":null,"opportunity_id":null,"version":2},"companyCurrency":"THB","canAct":true,"canManage":false},"context":{}}"#;
    let rec = PostRec::new_with_get(200, &body, 200, stale);
    let port = http_post(rec.clone());
    let err = run(port.qualify_lead("lead1", &qualify))
        .expect_err("stale readback must not report success");
    assert_eq!(
        err,
        CrmError::Unavailable(
            "lead qualification outcome is unknown; reload the record before retrying"
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 2);
    let foreign = qualify_readback("lead1", 3, "opportunity-other");
    let rec = PostRec::new_with_get(200, &body, 200, &foreign);
    let port = http_post(rec.clone());
    let err = run(port.qualify_lead("lead1", &qualify))
        .expect_err("foreign readback must not report success");
    assert_eq!(
        err,
        CrmError::Unavailable(
            "lead qualification outcome is unknown; reload the record before retrying"
                .to_owned()
        )
    );
    assert!(retryable(&err));
    let rec = PostRec::new(200, &body);
    let port = http_post(rec.clone());
    let err = run(port.qualify_lead("lead1", &qualify))
        .expect_err("failed readback must not report success");
    assert_eq!(
        err,
        CrmError::Unavailable(
            "lead qualification outcome is unknown; reload the record before retrying"
                .to_owned()
        )
    );
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_qualify_lead_mismatched_creation_readback_is_unavailable_and_retryable() {
    let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let opportunity_id = format!("opportunity-{}", qualify_key("lead1", &qualify));
    let body = format!(
        r#"{{"data":{{"id":"lead1","version":3,"opportunityId":"{opportunity_id}"}},"context":{{}}}}"#
    );
    let created = qualify_readback("lead1", 3, &opportunity_id);
    for readback in [
        created.replace("\"status\":\"qualified\"", "\"status\":\"open\""),
        created.replace("\"stage\":\"discovery\"", "\"stage\":\"proposal\""),
        created.replace("\"opportunity_version\":1", "\"opportunity_version\":2"),
        created.replace(
            "\"account_customer_id\":\"customer-1\"",
            "\"account_customer_id\":\"customer-2\"",
        ),
        created.replace("\"expected_minor\":1250000", "\"expected_minor\":1250001"),
        created.replace("\"close_date\":\"2026-12-31\"", "\"close_date\":\"2027-01-31\""),
        created.replace(
            "\"close_date\":\"2026-12-31\"",
            "\"close_date\":\"2026-12-31\",\"quote_id\":\"quote-1\",\"quote_version\":1",
        ),
        created.replace(
            "\"close_date\":\"2026-12-31\"",
            "\"close_date\":\"2026-12-31\",\"sales_id\":\"sales-1\",\"sales_version\":1",
        ),
        created.replace(
            "\"close_date\":\"2026-12-31\"",
            "\"close_date\":\"2026-12-31\",\"reservation_id\":\"reservation-1\",\"property_id\":\"property-1\"",
        ),
    ] {
        let rec = PostRec::new_with_get(200, &body, 200, &readback);
        let port = http_post(rec.clone());
        let err = run(port.qualify_lead("lead1", &qualify))
            .expect_err("mismatched creation readback must not report success");
        assert_eq!(
            err,
            CrmError::Unavailable(
                "lead qualification outcome is unknown; reload the record before retrying"
                    .to_owned()
            )
        );
        assert!(retryable(&err));
        assert_eq!(rec.calls().len(), 2);
    }
}

#[test]
fn http_qualify_lead_receipt_mismatch_is_unavailable() {
    let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let body = format!(
        r#"{{"data":{{"id":"lead1","version":9,"opportunityId":"opportunity-{}"}},"context":{{}}}}"#,
        qualify_key("lead1", &qualify)
    );
    let port = http_post(PostRec::new(200, &body));
    let err = run(port.qualify_lead("lead1", &qualify)).expect_err("mismatched version must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched lead qualify receipt in CRM response".to_owned())
    );
    let qualify = qual("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    let body = format!(
        r#"{{"data":{{"id":"other","version":3,"opportunityId":"opportunity-{}"}},"context":{{}}}}"#,
        qualify_key("lead1", &qualify)
    );
    let port = http_post(PostRec::new(200, &body));
    let err = run(port.qualify_lead("lead1", &qualify)).expect_err("mismatched lead must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched lead qualify receipt in CRM response".to_owned())
    );
    let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let foreign = format!("opportunity-{}", qualify_key("lead2", &qualify));
    let body = format!(
        r#"{{"data":{{"id":"lead1","version":3,"opportunityId":"{foreign}"}},"context":{{}}}}"#
    );
    let port = http_post(PostRec::new(200, &body));
    let err = run(port.qualify_lead("lead1", &qualify))
        .expect_err("foreign opportunity must fail");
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
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid expected value.".to_owned())
    );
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
    let denied =
        run(http(Rec::new(403, r#"{"error":{"code":"X","message":"no"}}"#)).get_capture_context())
            .expect_err("denied must fail");
    assert_eq!(denied, CrmError::Denied("no".to_owned()));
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
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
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
    assert!(
        build_lead_create(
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
        .is_err()
    );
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
    assert!(
        build_lead_create(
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
        .is_err()
    );
    assert!(
        build_lead_create(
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
        .is_err()
    );
    assert!(
        build_lead_create(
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
        .is_err()
    );
    assert!(
        build_lead_create(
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
        .is_err()
    );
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

fn qualify_readback(lead_id: &str, version: i64, opportunity_id: &str) -> String {
    format!(
        r#"{{"data":{{"row":{{"id":"{lead_id}","status":"qualified","stage":"discovery","opportunity_id":"{opportunity_id}","version":{version},"opportunity_version":1,"account_customer_id":"customer-1","expected_minor":1250000,"close_date":"2026-12-31"}},"companyCurrency":"THB","canAct":true,"canManage":false}},"context":{{}}}}"#
    )
}

fn opp_readback(stage: &str, opportunity_version: i64) -> String {
    format!(
        r#"{{"data":{{"row":{{"id":"lead1","status":"qualified","stage":"{stage}","opportunity_id":"opp1","version":3,"opportunity_version":{opportunity_version},"sales_id":"sales-1","sales_version":3,"reservation_id":"r1","property_id":"p1"}},"companyCurrency":"THB","canAct":true,"canManage":false}},"context":{{}}}}"#
    )
}

#[test]
fn http_change_opportunity_request_shape_and_receipt() {
    let change = opp_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new_with_get(
        200,
        r#"{"data":{"id":"lead1","version":2,"leadVersion":3,"stage":"negotiation"},"context":{}}"#,
        200,
        &opp_readback("negotiation", 2),
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_opportunity("lead1", &change)).expect("opportunity receipt");
    assert_eq!(receipt.id, "lead1");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.lead_version, 3);
    assert_eq!(receipt.stage, "negotiation");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/workspace/lead1"
    );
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
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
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
    let err =
        run(port.change_opportunity("lead1", &opp_change(""))).expect_err("bad intent must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid opportunity intent.".to_owned())
    );
    let mut unlinked = opp_change("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    unlinked.action = "link-quote".to_owned();
    let err =
        run(port.change_opportunity("lead1", &unlinked)).expect_err("missing quote link must fail");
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
    let err =
        run(port.change_opportunity("lead1", &opp_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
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
    let err =
        run(port.change_opportunity("lead1", &opp_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
            .expect_err("transport failure must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"opp1","version":2,"leadVersion":3,"stage":"won"},"context":{}}"#,
    ));
    let err =
        run(port.change_opportunity("lead1", &opp_change("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")))
            .expect_err("mismatched stage must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched opportunity receipt in CRM response".to_owned())
    );
    assert!(retryable(&err));
}

#[test]
fn http_change_opportunity_stale_readback_after_ack_is_unknown_without_resubmission() {
    let rec = PostRec::new_with_get(
        200,
        r#"{"data":{"id":"lead1","version":2,"leadVersion":3,"stage":"negotiation"},"context":{}}"#,
        200,
        &opp_readback("negotiation", 1),
    );
    let port = http_post(rec.clone());
    let err = run(port.change_opportunity(
        "lead1",
        &opp_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ))
    .expect_err("stale readback after ack must not report success");
    assert_eq!(
        err,
        CrmError::Unavailable(
            "opportunity change outcome is unknown; reload the record before retrying".to_owned()
        )
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.starts_with("POST "), "{}", calls[0].0);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/workspace/lead1"
    );
}

#[test]
fn http_list_leads_stale_envelope_context_is_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false},"context":{"companyId":"co2"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_leads(None)).expect_err("stale envelope must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("stale work context in CRM response".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn held_opportunity_receipt_and_pick_require_current_scope() {
    let change = opp_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let done = OpportunityReceipt {
        id: "lead1".to_owned(),
        version: 2,
        lead_version: 3,
        stage: "negotiation".to_owned(),
    };
    assert!(opp_receipt_matches_held(&done, "lead1", &change));
    let opportunity_id_receipt = OpportunityReceipt {
        id: "opp1".to_owned(),
        ..done.clone()
    };
    assert!(!opp_receipt_matches_held(
        &opportunity_id_receipt,
        "lead1",
        &change
    ));
    let wrong_stage = OpportunityReceipt {
        stage: "won".to_owned(),
        ..done.clone()
    };
    assert!(!opp_receipt_matches_held(&wrong_stage, "lead1", &change));
    let wrong_version = OpportunityReceipt {
        version: 1,
        ..done
    };
    assert!(!opp_receipt_matches_held(&wrong_version, "lead1", &change));
    let picked = Some("lead1".to_owned());
    assert_eq!(pick_for_stamp(&picked, "stamp-a", "stamp-a"), picked);
    assert_eq!(pick_for_stamp(&picked, "stamp-a", "stamp-b"), None);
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
    assert_eq!(
        receipt.id,
        format!("crm-activity-{}", activity_key(&create))
    );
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
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(activity_key(&create).as_str())
    );
}

#[test]
fn http_create_activity_validation_never_calls_transport() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"crm-activity-x","version":1,"status":"open"}}"#,
    );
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
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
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
    assert_eq!(err, CrmError::Invalid("activity id is required".to_owned()));
    let mut bad_action = act_change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    bad_action.action = "reassign".to_owned();
    let err = run(port.change_activity("act1", &bad_action)).expect_err("bad action must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Choose a complete or cancel activity action.".to_owned())
    );
    let err = run(port.change_activity("act1", &act_change(""))).expect_err("bad intent must fail");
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
    let rec = PostRec::new_with_get(
        200,
        r#"{"data":{"id":"lead1","version":2,"leadVersion":3,"stage":"won"},"context":{}}"#,
        200,
        &opp_readback("won", 2),
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_opportunity("lead1", &change)).expect("win receipt");
    assert_eq!(receipt.id, "lead1");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.lead_version, 3);
    assert_eq!(receipt.stage, "won");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/workspace/lead1"
    );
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
    let err =
        run(port.change_opportunity("lead1", &opp_win(""))).expect_err("bad intent must fail");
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
        CrmError::Denied("Only the assigned salesperson can close this opportunity.".to_owned())
    );
    assert!(!retryable(&err));
}

#[test]
fn http_command_sends_derived_idempotency_key_once_despite_stale_header() {
    let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let body = format!(
        r#"{{"data":{{"id":"lead1","version":3,"opportunityId":"opportunity-{}"}},"context":{{}}}}"#,
        qualify_key("lead1", &qualify)
    );
    let rec = PostRec::new_with_get(
        200,
        &body,
        200,
        &qualify_readback(
            "lead1",
            3,
            &format!("opportunity-{}", qualify_key("lead1", &qualify)),
        ),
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
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_qualify_lead_replay_reuses_key_body_and_receipt() {
    let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let body = format!(
        r#"{{"data":{{"id":"lead1","version":3,"opportunityId":"opportunity-{}"}},"context":{{}}}}"#,
        qualify_key("lead1", &qualify)
    );
    let rec = PostRec::new_with_get(
        200,
        &body,
        200,
        &qualify_readback(
            "lead1",
            3,
            &format!("opportunity-{}", qualify_key("lead1", &qualify)),
        ),
    );
    let port = http_post(rec.clone());
    let first = run(port.qualify_lead("lead1", &qualify)).expect("first receipt");
    let replay = run(port.qualify_lead("lead1", &qualify)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0].0, calls[2].0);
    assert_eq!(calls[0].1, calls[2].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(qualify_key("lead1", &qualify).as_str())
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[2].2, "idempotency-key")
    );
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
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_create_activity_retry_after_ambiguous_failure_reuses_key_body_and_receipt() {
    let create = act_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let key = activity_key(&create);
    assert_ne!(key, activity_key(&act_create("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")));
    let body = format!(
        r#"{{"data":{{"id":"crm-activity-{key}","version":1,"status":"open"}},"context":{{}}}}"#
    );
    let rec = SeqPostRec::new(vec![
        Err("connection refused".to_owned()),
        Ok((200, body.clone())),
    ]);
    let port = http_seq(rec.clone());
    let err = run(port.create_activity(&create)).expect_err("lost reply must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    let receipt = run(port.create_activity(&create)).expect("retry receipt");
    assert_eq!(receipt.id, format!("crm-activity-{key}"));
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.status, "open");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
    let rec = SeqPostRec::new(vec![
        Ok((
            200,
            r#"{"data":{"id":"crm-activity-other","version":1,"status":"open"},"context":{}}"#
                .to_owned(),
        )),
        Ok((200, body)),
    ]);
    let port = http_seq(rec.clone());
    let err = run(port.create_activity(&create)).expect_err("mismatched reply must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched activity receipt in CRM response".to_owned())
    );
    assert!(retryable(&err));
    let receipt = run(port.create_activity(&create)).expect("retry receipt");
    assert_eq!(receipt.id, format!("crm-activity-{key}"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_qualify_lead_retry_after_ambiguous_failure_reuses_key_body_and_receipt() {
    let picked = Some("lead1".to_owned());
    let lead_id = activities_lead(&picked).expect("picked lead id");
    let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let key = qualify_key(&lead_id, &qualify);
    assert_ne!(
        key,
        qualify_key(&lead_id, &qual("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"))
    );
    let body = format!(
        r#"{{"data":{{"id":"{lead_id}","version":3,"opportunityId":"opportunity-{key}"}},"context":{{}}}}"#
    );
    let readback = qualify_readback(
        &lead_id,
        3,
        &format!("opportunity-{key}"),
    );
    let rec = SeqPostRec::new_with_get(
        vec![
            Err("connection refused".to_owned()),
            Ok((200, body.clone())),
        ],
        200,
        &readback,
    );
    let port = http_seq(rec.clone());
    let err = run(port.qualify_lead(&lead_id, &qualify)).expect_err("lost reply must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(activities_lead(&picked).as_deref(), Some(lead_id.as_str()));
    let receipt = run(port.qualify_lead(&lead_id, &qualify)).expect("retry receipt");
    assert_eq!(receipt.id.as_str(), lead_id.as_str());
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.opportunity_id, format!("opportunity-{key}"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(calls[2].0, "GET");
    assert_eq!(
        calls[2].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/workspace/lead1"
    );
    assert_eq!(header(&calls[2].2, "idempotency-key"), None);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
    let foreign = format!("opportunity-{}", qualify_key("lead2", &qualify));
    let mismatched = format!(
        r#"{{"data":{{"id":"{lead_id}","version":3,"opportunityId":"{foreign}"}},"context":{{}}}}"#
    );
    let rec = SeqPostRec::new_with_get(
        vec![Ok((200, mismatched)), Ok((200, body))],
        200,
        &readback,
    );
    let port = http_seq(rec.clone());
    let err = run(port.qualify_lead(&lead_id, &qualify))
        .expect_err("foreign opportunity must fail");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched lead qualify receipt in CRM response".to_owned())
    );
    assert!(retryable(&err));
    let receipt = run(port.qualify_lead(&lead_id, &qualify)).expect("retry receipt");
    assert_eq!(receipt.opportunity_id, format!("opportunity-{key}"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(calls[2].0, "GET");
    assert_eq!(
        calls[2].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/workspace/lead1"
    );
    assert_eq!(header(&calls[2].2, "idempotency-key"), None);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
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
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_win_opportunity_replay_reuses_key_body_and_receipt() {
    let change = opp_win("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new_with_get(
        200,
        r#"{"data":{"id":"lead1","version":2,"leadVersion":3,"stage":"won"},"context":{}}"#,
        200,
        &opp_readback("won", 2),
    );
    let port = http_post(rec.clone());
    let first = run(port.change_opportunity("lead1", &change)).expect("first receipt");
    let replay = run(port.change_opportunity("lead1", &change)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0].0, calls[2].0);
    assert_eq!(calls[0].1, calls[2].1);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(calls[3].0, "GET");
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(command_key("lead1", &change).as_str())
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[2].2, "idempotency-key")
    );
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
    let err =
        run(with_opportunity.reassign_lead("lead1", &reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
            .expect_err("reassign receipt with opportunity must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
    let wrong_version = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":2,"opportunityId":null},"context":{}}"#,
    ));
    let err =
        run(wrong_version.reassign_lead("lead1", &reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
            .expect_err("stale receipt version must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
    let wrong_lead = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"lead9","version":3,"opportunityId":null},"context":{}}"#,
    ));
    let err = run(wrong_lead.reassign_lead("lead1", &reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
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
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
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

fn lead_state(action: &str, intent: &str) -> LeadStateChange {
    LeadStateChange {
        action: action.to_owned(),
        expected_version: 2,
        reason: "Customer confirmed no need".to_owned(),
        intent: intent.to_owned(),
    }
}

#[test]
fn http_disqualify_lead_request_shape_and_receipt() {
    let change = lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":null},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_lead_state("lead1", &change)).expect("disqualify receipt");
    assert_eq!(receipt.id, "lead1");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads/lead1/changes"
    );
    for want in [
        "\"action\":\"disqualify\"",
        "\"expectedVersion\":2",
        "\"reason\":\"Customer confirmed no need\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(lead_state_key("lead1", &change).as_str())
    );
}

#[test]
fn http_reopen_lead_request_shape_and_receipt() {
    let mut change = lead_state("reopen", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    change.reason = "Customer asked to resume".to_owned();
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":null},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_lead_state("lead1", &change)).expect("reopen receipt");
    assert_eq!(receipt.id, "lead1");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads/lead1/changes"
    );
    for want in [
        "\"action\":\"reopen\"",
        "\"expectedVersion\":2",
        "\"reason\":\"Customer asked to resume\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(lead_state_key("lead1", &change).as_str())
    );
    assert_ne!(
        lead_state_key("lead1", &change),
        lead_state_key(
            "lead1",
            &lead_state("disqualify", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        )
    );
}

#[test]
fn http_lead_state_validation_never_calls_transport() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":null},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let err = run(port.change_lead_state(
        "lead1",
        &lead_state("qualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ))
    .expect_err("unsupported action must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Choose a supported lead action.".to_owned())
    );
    let mut short_reason = lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    short_reason.reason = "no".to_owned();
    let err =
        run(port.change_lead_state("lead1", &short_reason)).expect_err("short reason must fail");
    assert_eq!(err, CrmError::Invalid("Use a bounded reason.".to_owned()));
    let mut unversioned = lead_state("reopen", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    unversioned.expected_version = 0;
    let err =
        run(port.change_lead_state("lead1", &unversioned)).expect_err("bad version must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a positive expected version.".to_owned())
    );
    let err = run(port.change_lead_state("lead1", &lead_state("disqualify", "")))
        .expect_err("bad intent must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid lead state intent.".to_owned())
    );
    let err = run(port.change_lead_state(
        "",
        &lead_state("disqualify", "cccccccccccccccccccccccccccccccc"),
    ))
    .expect_err("blank lead must fail");
    assert_eq!(err, CrmError::Invalid("lead id is required".to_owned()));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_disqualify_lead_forbidden_maps_to_denied() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_OWNER_REQUIRED","message":"The assigned salesperson must qualify this lead."}}"#,
    ));
    let err = run(port.change_lead_state(
        "lead1",
        &lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ))
    .expect_err("forbidden must fail");
    assert_eq!(
        err,
        CrmError::Denied("The assigned salesperson must qualify this lead.".to_owned())
    );
    assert!(!retryable(&err));
}

#[test]
fn http_reopen_lead_forbidden_and_stale_version_map() {
    let forbidden = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_MANAGER_REQUIRED","message":"A sales manager must change ownership or reopen a closed lead."}}"#,
    ));
    let err = run(forbidden.change_lead_state(
        "lead1",
        &lead_state("reopen", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ))
    .expect_err("forbidden must fail");
    assert_eq!(
        err,
        CrmError::Denied(
            "A sales manager must change ownership or reopen a closed lead.".to_owned()
        )
    );
    assert!(!retryable(&err));
    let stale = http_post(PostRec::new(
        409,
        r#"{"error":{"code":"CRM_STATE_CHANGED","message":"Review the current lead or opportunity state."}}"#,
    ));
    let err = run(stale.change_lead_state(
        "lead1",
        &lead_state("reopen", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
    ))
    .expect_err("stale version must fail");
    assert_eq!(
        err,
        CrmError::Conflict("Review the current lead or opportunity state.".to_owned())
    );
    assert!(retryable(&err));
}

#[test]
fn http_lead_state_receipt_mismatch_is_unavailable() {
    let change = lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let with_opportunity = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":"opportunity-9"},"context":{}}"#,
    ));
    let err = run(with_opportunity.change_lead_state("lead1", &change))
        .expect_err("state receipt with opportunity must fail closed");
    assert_eq!(
        err,
        CrmError::Unavailable("mismatched lead state receipt in CRM response".to_owned())
    );
    let wrong_version = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":2,"opportunityId":null},"context":{}}"#,
    ));
    let err = run(wrong_version.change_lead_state("lead1", &change))
        .expect_err("stale receipt version must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
    let wrong_lead = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"lead9","version":3,"opportunityId":null},"context":{}}"#,
    ));
    let err = run(wrong_lead.change_lead_state("lead1", &change))
        .expect_err("receipt for another lead must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
}

#[test]
fn http_lead_state_replay_reuses_key_body_and_receipt() {
    let change = lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"lead1","version":3,"opportunityId":null},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let first = run(port.change_lead_state("lead1", &change)).expect("first receipt");
    let replay = run(port.change_lead_state("lead1", &change)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(lead_state_key("lead1", &change).as_str())
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_lead_state_transport_error_is_unavailable_and_retryable() {
    let rec = PostRec::down("connection refused");
    let port = http_post(rec.clone());
    let err = run(port.change_lead_state(
        "lead1",
        &lead_state("reopen", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ))
    .expect_err("transport failure must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn default_port_lead_state_path_is_unavailable() {
    let mock = Mock::sample();
    let err = run(mock.change_lead_state(
        "lead1",
        &lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ))
    .expect_err("lead state must fail closed");
    assert_eq!(
        err,
        CrmError::Unavailable("Lead state changes are unavailable in this port".to_owned())
    );
}

const IDENTITIES_BODY: &str = r#"{"data":{"accounts":[{"id":"account-1","kind":"business","name":"Acme Pty Ltd","finance_party_id":null,"review_evidence":null,"version":2,"finance_customer_name":null},{"id":"account-2","kind":"individual","name":"Linked Person","finance_party_id":"customer-1","review_evidence":"Reviewed customer","version":3,"finance_customer_name":"Acme Customer"}],"contacts":[{"id":"contact-1","account_id":"account-1","name":"Ada Lovelace","detail":"ada@example.com","version":1}],"customers":[{"id":"customer-1","name":"Acme Customer"}],"guestLinks":[{"id":"guest-link-1","contact_id":"contact-1","guest_id":"guest-1","property_id":"property-1","sharing_state":"granted","sharing_evidence":"Guest consented","version":3,"property_name":"Hotel One"}],"canReview":true,"canCreate":true,"canGuestReview":false},"context":{}}"#;

#[test]
fn http_get_identities_parse_and_request_shape() {
    let rec = Rec::new(200, IDENTITIES_BODY);
    let port = http(rec.clone());
    let found = run(port.get_identities()).expect("identities");
    assert_eq!(found.accounts.len(), 2);
    assert_eq!(found.accounts[0].name, "Acme Pty Ltd");
    assert_eq!(found.accounts[0].finance_party_id, None);
    assert_eq!(found.accounts[0].version, Some(2));
    assert_eq!(
        found.accounts[1].finance_customer_name.as_deref(),
        Some("Acme Customer")
    );
    assert_eq!(found.contacts[0].name, "Ada Lovelace");
    assert_eq!(found.contacts[0].account_id, "account-1");
    assert_eq!(found.customers.len(), 1);
    assert_eq!(found.customers[0].id, "customer-1");
    assert_eq!(found.guest_links.len(), 1);
    assert_eq!(found.guest_links[0].sharing_state, "granted");
    assert_eq!(
        found.guest_links[0].property_name.as_deref(),
        Some("Hotel One")
    );
    assert_eq!(found.can_review, Some(true));
    assert_eq!(found.can_create, Some(true));
    assert_eq!(found.can_guest_review, Some(false));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/identities"
    );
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
}

#[test]
fn http_get_identities_fail_closed_shapes() {
    let missing_accounts = http(Rec::new(
        200,
        r#"{"data":{"contacts":[],"customers":[],"guestLinks":[]},"context":{}}"#,
    ));
    let err = run(missing_accounts.get_identities()).expect_err("missing accounts must fail");
    assert!(matches!(err, CrmError::Unavailable(_)));
    let missing_links = http(Rec::new(
        200,
        r#"{"data":{"accounts":[],"contacts":[],"customers":[]},"context":{}}"#,
    ));
    let err = run(missing_links.get_identities()).expect_err("missing guest links must fail");
    assert!(matches!(err, CrmError::Unavailable(_)));
    let denied = http(Rec::new(
        403,
        r#"{"error":{"code":"CRM_MODULE_FORBIDDEN","message":"Your current role cannot access the CRM pipeline."}}"#,
    ));
    let err = run(denied.get_identities()).expect_err("denied read must fail");
    assert_eq!(
        err,
        CrmError::Denied("Your current role cannot access the CRM pipeline.".to_owned())
    );
    let down = http(Rec::down("connection refused"));
    let err = run(down.get_identities()).expect_err("transport failure must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
}

fn id_account(intent: &str) -> IdentityAccountCreate {
    IdentityAccountCreate {
        kind: "business".to_owned(),
        name: "Acme Pty Ltd".to_owned(),
        intent: intent.to_owned(),
    }
}

fn id_contact(intent: &str) -> IdentityContactCreate {
    IdentityContactCreate {
        account_id: "account-1".to_owned(),
        name: "Ada Lovelace".to_owned(),
        detail: "ada@example.com".to_owned(),
        intent: intent.to_owned(),
    }
}

fn id_link(intent: &str) -> IdentityLinkFinance {
    IdentityLinkFinance {
        account_id: "account-1".to_owned(),
        customer_id: "customer-1".to_owned(),
        expected_version: 2,
        evidence: "Reviewed customer".to_owned(),
        intent: intent.to_owned(),
    }
}

fn id_guest(intent: &str) -> IdentityLinkGuest {
    IdentityLinkGuest {
        contact_id: "contact-1".to_owned(),
        guest_id: "guest-1".to_owned(),
        property_id: "property-1".to_owned(),
        evidence: "Confirmed stay".to_owned(),
        sharing_evidence: None,
        intent: intent.to_owned(),
    }
}

fn id_sharing(intent: &str) -> IdentityGuestSharing {
    IdentityGuestSharing {
        link_id: "guest-link-1".to_owned(),
        expected_version: 3,
        state: "revoked".to_owned(),
        evidence: "Review completed".to_owned(),
        intent: intent.to_owned(),
    }
}

#[test]
fn http_create_identity_account_request_shape_and_receipt() {
    let create = id_account("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let key = identity_account_key(&create);
    let rec = PostRec::new(
        200,
        &format!(r#"{{"data":{{"id":"account-{key}","version":1}},"context":{{}}}}"#),
    );
    let port = http_post(rec.clone());
    let receipt = run(port.create_identity_account(&create)).expect("account receipt");
    assert_eq!(receipt.id, format!("account-{key}"));
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/identity/changes"
    );
    for want in [
        "\"action\":\"create-account\"",
        "\"kind\":\"business\"",
        "\"name\":\"Acme Pty Ltd\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

#[test]
fn http_create_identity_contact_request_shape_and_receipt() {
    let create = id_contact("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let key = identity_contact_key(&create);
    let rec = PostRec::new(
        200,
        &format!(r#"{{"data":{{"id":"contact-{key}","version":1}},"context":{{}}}}"#),
    );
    let port = http_post(rec.clone());
    let receipt = run(port.create_identity_contact(&create)).expect("contact receipt");
    assert_eq!(receipt.id, format!("contact-{key}"));
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/identity/changes"
    );
    for want in [
        "\"action\":\"create-contact\"",
        "\"accountId\":\"account-1\"",
        "\"name\":\"Ada Lovelace\"",
        "\"detail\":\"ada@example.com\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

#[test]
fn http_link_identity_finance_request_shape_and_receipt() {
    let link = id_link("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"account-1","version":3},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.link_identity_finance(&link)).expect("link receipt");
    assert_eq!(receipt.id, "account-1");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/crm/identity/changes"
    );
    for want in [
        "\"action\":\"link-finance\"",
        "\"accountId\":\"account-1\"",
        "\"customerId\":\"customer-1\"",
        "\"expectedVersion\":2",
        "\"evidence\":\"Reviewed customer\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(identity_link_finance_key(&link).as_str())
    );
}

#[test]
fn http_link_identity_guest_request_shape_and_receipt() {
    let link = id_guest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"contact-1","version":1},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.link_identity_guest(&link)).expect("guest receipt");
    assert_eq!(receipt.id, "contact-1");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    for want in [
        "\"action\":\"link-guest\"",
        "\"contactId\":\"contact-1\"",
        "\"guestId\":\"guest-1\"",
        "\"propertyId\":\"property-1\"",
        "\"evidence\":\"Confirmed stay\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert!(!calls[0].0.contains("sharingEvidence"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(identity_link_guest_key(&link).as_str())
    );
    let mut granted = id_guest("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    granted.sharing_evidence = Some("Guest consented".to_owned());
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"contact-1","version":1},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    run(port.link_identity_guest(&granted)).expect("granted guest receipt");
    let calls = rec.calls();
    assert!(
        calls[0]
            .0
            .contains("\"sharingEvidence\":\"Guest consented\"")
    );
}

#[test]
fn http_guest_sharing_request_shape_and_receipt() {
    let change = id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"guest-link-1","version":4},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_guest_sharing(&change)).expect("sharing receipt");
    assert_eq!(receipt.id, "guest-link-1");
    assert_eq!(receipt.version, 4);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    for want in [
        "\"action\":\"guest-sharing\"",
        "\"linkId\":\"guest-link-1\"",
        "\"expectedVersion\":3",
        "\"state\":\"revoked\"",
        "\"evidence\":\"Review completed\"",
    ] {
        assert!(calls[0].0.contains(want), "{want}");
    }
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(guest_sharing_key(&change).as_str())
    );
}

#[test]
fn http_identity_receipt_mismatch_is_unavailable() {
    let wrong_account = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"account-other","version":1},"context":{}}"#,
    ));
    let err =
        run(wrong_account.create_identity_account(&id_account("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
            .expect_err("wrong account receipt must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
    let stale_link = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"account-1","version":2},"context":{}}"#,
    ));
    let err = run(stale_link.link_identity_finance(&id_link("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("stale link receipt must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
    let wrong_guest = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"guest-link-1","version":1},"context":{}}"#,
    ));
    let err = run(wrong_guest.link_identity_guest(&id_guest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("guest-link id receipt must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
    let wrong_sharing = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"guest-link-1","version":3},"context":{}}"#,
    ));
    let err =
        run(wrong_sharing.change_guest_sharing(&id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
            .expect_err("stale sharing receipt must fail closed");
    assert!(matches!(err, CrmError::Unavailable(_)));
}

#[test]
fn http_link_identity_finance_forbidden_maps_to_denied() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_ACCOUNT_REVIEW_REQUIRED","message":"An independent reviewer must link the Finance customer."}}"#,
    ));
    let err = run(port.link_identity_finance(&id_link("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        CrmError::Denied("An independent reviewer must link the Finance customer.".to_owned())
    );
    assert!(!retryable(&err));
}

#[test]
fn http_guest_sharing_forbidden_and_stale_version_map() {
    let denied = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CRM_PERMISSION_REQUIRED","message":"Your selected role does not grant guest review."}}"#,
    ));
    let err = run(denied.change_guest_sharing(&id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("forbidden sharing must fail");
    assert_eq!(
        err,
        CrmError::Denied("Your selected role does not grant guest review.".to_owned())
    );
    assert!(!retryable(&err));
    let stale = http_post(PostRec::new(
        409,
        r#"{"error":{"code":"CRM_IDENTITY_VERSION_CONFLICT","message":"The identity record changed."}}"#,
    ));
    let err = run(stale.change_guest_sharing(&id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("stale sharing must fail");
    assert_eq!(
        err,
        CrmError::Conflict("The identity record changed.".to_owned())
    );
    assert!(retryable(&err));
}

#[test]
fn http_identity_validation_never_calls_transport() {
    let rec = PostRec::new(200, r#"{"data":{"id":"x","version":1},"context":{}}"#);
    let port = http_post(rec.clone());
    let mut bad_kind = id_account("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    bad_kind.kind = "organization".to_owned();
    let err = run(port.create_identity_account(&bad_kind)).expect_err("bad kind must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Choose a business or individual account kind.".to_owned())
    );
    let mut short_name = id_account("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    short_name.name = "A".to_owned();
    let err = run(port.create_identity_account(&short_name)).expect_err("short name must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a bounded account name.".to_owned())
    );
    let mut blank_account = id_contact("cccccccccccccccccccccccccccccccc");
    blank_account.account_id = "  ".to_owned();
    let err =
        run(port.create_identity_contact(&blank_account)).expect_err("blank account must fail");
    assert_eq!(err, CrmError::Invalid("Use a valid account.".to_owned()));
    let mut unversioned = id_link("dddddddddddddddddddddddddddddddd");
    unversioned.expected_version = 0;
    let err = run(port.link_identity_finance(&unversioned)).expect_err("bad version must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a positive expected version.".to_owned())
    );
    let mut blank_guest = id_guest("eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee");
    blank_guest.guest_id = String::new();
    let err = run(port.link_identity_guest(&blank_guest)).expect_err("blank guest must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use valid guest link references.".to_owned())
    );
    let mut bad_state = id_sharing("ffffffffffffffffffffffffffffffff");
    bad_state.state = "pending".to_owned();
    let err = run(port.change_guest_sharing(&bad_state)).expect_err("bad state must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Choose granted or revoked sharing.".to_owned())
    );
    let err = run(port.create_identity_account(&id_account(""))).expect_err("bad intent must fail");
    assert_eq!(
        err,
        CrmError::Invalid("Use a valid identity intent.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_identity_account_replay_reuses_key_body_and_receipt() {
    let create = id_account("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let key = identity_account_key(&create);
    let rec = PostRec::new(
        200,
        &format!(r#"{{"data":{{"id":"account-{key}","version":1}},"context":{{}}}}"#),
    );
    let port = http_post(rec.clone());
    let first = run(port.create_identity_account(&create)).expect("first receipt");
    let replay = run(port.create_identity_account(&create)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_link_identity_finance_replay_reuses_key_body_and_receipt() {
    let link = id_link("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"account-1","version":3},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let first = run(port.link_identity_finance(&link)).expect("first receipt");
    let replay = run(port.link_identity_finance(&link)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(identity_link_finance_key(&link).as_str())
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_guest_sharing_replay_reuses_key_body_and_receipt() {
    let change = id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"guest-link-1","version":4},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let first = run(port.change_guest_sharing(&change)).expect("first receipt");
    let replay = run(port.change_guest_sharing(&change)).expect("replay receipt");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(guest_sharing_key(&change).as_str())
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_identity_transport_error_is_unavailable_and_retryable() {
    let rec = PostRec::down("connection refused");
    let port = http_post(rec.clone());
    let err = run(port.link_identity_guest(&id_guest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("transport failure must fail");
    assert_eq!(err, CrmError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn default_port_identity_paths_are_unavailable() {
    let mock = Mock::sample();
    let err = run(mock.get_identities()).expect_err("identities must fail closed");
    assert_eq!(
        err,
        CrmError::Unavailable("CRM identities are unavailable in this port".to_owned())
    );
    let err = run(mock.create_identity_account(&id_account("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("identity create must fail closed");
    assert_eq!(
        err,
        CrmError::Unavailable("Identity changes are unavailable in this port".to_owned())
    );
    let err = run(mock.change_guest_sharing(&id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")))
        .expect_err("guest sharing must fail closed");
    assert_eq!(
        err,
        CrmError::Unavailable("Identity changes are unavailable in this port".to_owned())
    );
}

fn identities_fixture() -> Identities {
    Identities {
        accounts: vec![
            IdentityAccount {
                id: "account-1".to_owned(),
                kind: "business".to_owned(),
                name: "Acme Pty Ltd".to_owned(),
                finance_party_id: None,
                review_evidence: None,
                version: Some(2),
                finance_customer_name: None,
            },
            IdentityAccount {
                id: "account-2".to_owned(),
                kind: "individual".to_owned(),
                name: "Linked Person".to_owned(),
                finance_party_id: Some("customer-1".to_owned()),
                review_evidence: Some("Reviewed customer".to_owned()),
                version: Some(3),
                finance_customer_name: Some("Acme Customer".to_owned()),
            },
        ],
        contacts: vec![IdentityContact {
            id: "contact-1".to_owned(),
            account_id: "account-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            detail: Some("ada@example.com".to_owned()),
            version: Some(1),
        }],
        customers: vec![QualifyCustomer {
            id: "customer-1".to_owned(),
            name: "Acme Customer".to_owned(),
        }],
        guest_links: vec![IdentityGuestLink {
            id: "guest-link-1".to_owned(),
            contact_id: "contact-1".to_owned(),
            guest_id: "guest-1".to_owned(),
            property_id: "property-1".to_owned(),
            sharing_state: "granted".to_owned(),
            sharing_evidence: Some("Guest consented".to_owned()),
            version: Some(3),
            property_name: Some("Hotel One".to_owned()),
        }],
        can_review: Some(true),
        can_create: Some(true),
        can_guest_review: Some(true),
    }
}

#[test]
fn identity_builders_gate_roles_versions_and_fields() {
    let found = identities_fixture();
    let denied = Identities {
        can_create: Some(false),
        ..found.clone()
    };
    assert!(build_identity_account(&denied, "business", "Acme Pty Ltd").is_err());
    assert!(
        build_identity_contact(&denied, "account-1", "Ada Lovelace", "ada@example.com").is_err()
    );
    let unknown = Identities {
        can_review: None,
        can_guest_review: None,
        ..found.clone()
    };
    assert!(
        build_identity_link_finance(&unknown, "account-1", "customer-1", "Reviewed customer")
            .is_err()
    );
    assert!(
        build_identity_guest_sharing(&unknown, "guest-link-1", "revoked", "Review completed")
            .is_err()
    );
    let link = build_identity_link_finance(&found, "account-1", "customer-1", "Reviewed customer")
        .expect("link");
    assert_eq!(link.expected_version, 2);
    assert!(
        build_identity_link_finance(&found, "account-2", "customer-1", "Reviewed customer")
            .is_err()
    );
    let mut versionless = found.clone();
    versionless.accounts[0].version = None;
    assert!(
        build_identity_link_finance(&versionless, "account-1", "customer-1", "Reviewed customer")
            .is_err()
    );
    let guest = build_identity_guest_link(
        &found,
        "contact-1",
        "guest-1",
        "property-1",
        "Confirmed stay",
        "",
    )
    .expect("guest link");
    assert_eq!(guest.sharing_evidence, None);
    assert!(
        build_identity_guest_link(
            &found,
            "contact-9",
            "guest-1",
            "property-1",
            "Confirmed stay",
            ""
        )
        .is_err()
    );
    let sharing =
        build_identity_guest_sharing(&found, "guest-link-1", "revoked", "Review completed")
            .expect("sharing");
    assert_eq!(sharing.expected_version, 3);
    assert!(
        build_identity_guest_sharing(&found, "guest-link-1", "pending", "Review completed")
            .is_err()
    );
    assert_eq!(unlinked_accounts(&found).len(), 1);
}

#[test]
fn identity_rows_show_names_not_ids() {
    let found = identities_fixture();
    let account = account_row(&found.accounts[1]);
    assert_eq!(account.title, "Linked Person");
    assert_eq!(account.sub, "Individual · Acme Customer");
    let prospect = account_row(&found.accounts[0]);
    assert_eq!(prospect.sub, "Business · Prospect");
    let contact = contact_row(&found, &found.contacts[0]);
    assert_eq!(contact.title, "Ada Lovelace");
    assert_eq!(contact.sub, "Acme Pty Ltd · ada@example.com");
    assert_eq!(
        guest_link_label(&found, &found.guest_links[0]),
        "Ada Lovelace · Hotel One · granted"
    );
}

const REPORT_BODY: &str = r##"{"data":{"filters":{"from":"2026-01-01","to":"2026-01-31","branchId":"br1","ownerId":"u1"},"access":{"crm":true,"marketing":false,"hotel":false,"salesRevenue":true,"hotelRevenue":false,"costs":false,"revision":"rev-1"},"metrics":[{"id":"received","unit":"count","formula":"Distinct leads created in the selected dates","source":"crm_leads","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok","label":"Leads received","value":3,"drilldown":["l1","l2","l3"]},{"id":"conversion","unit":"ratio","formula":"Won cohort leads / received cohort leads","source":"crm_leads","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok","label":"Lead to won conversion","value":0.5,"drilldown":[]},{"id":"booked","unit":"minor THB","formula":"Sum confirmed THB values","source":"commerce_orders","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok","label":"Confirmed booked value","value":125000,"drilldown":["l1"]},{"id":"repeat","unit":"count","formula":"Restricted","source":"crm_accounts","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok","label":"Repeat customers","value":null,"drilldown":[]}],"definitions":[{"id":"transitions","unit":"count","formula":"One opportunity event per stage change","source":"crm_case_events","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok"}],"transitions":[{"action":"qualify","count":2,"leadIds":["l1","l2"]}],"lossReasons":[{"reason":"price","count":1,"leadIds":["l3"]}],"outcomes":[{"leadId":"l1","source":"sales","sourceId":"o1","currentSourceState":"confirmed","sourceAvailable":true}]},"options":{"branches":[{"id":"br1","name":"Bangkok"}],"properties":[],"campaigns":[],"owners":[{"id":"u1","name":"Ada"}],"access":{"crm":true,"marketing":false,"hotel":false,"salesRevenue":true,"hotelRevenue":false,"costs":false,"revision":"rev-1"}},"context":{}}"##;

fn report_filters() -> ReportFilters {
    ReportFilters {
        from: Some("2026-01-01".to_owned()),
        to: Some("2026-01-31".to_owned()),
        branch_id: Some("br1".to_owned()),
        property_id: None,
        campaign_id: None,
        owner_id: Some("u1".to_owned()),
    }
}

#[test]
fn http_get_report_parse_and_populated_rows() {
    let rec = Rec::new(200, REPORT_BODY);
    let port = http(rec.clone());
    let view = run(port.get_report(&report_filters())).expect("crm report");
    assert_eq!(view.from, "2026-01-01");
    assert_eq!(view.to, "2026-01-31");
    assert_eq!(view.branch_id.as_deref(), Some("br1"));
    assert_eq!(view.property_id, None);
    assert_eq!(view.owner_id.as_deref(), Some("u1"));
    assert!(view.access.crm);
    assert!(!view.access.marketing);
    assert_eq!(view.access.revision, "rev-1");
    assert_eq!(view.metrics.len(), 4);
    assert_eq!(view.metrics[0].value, ReportValue::Int(3));
    assert_eq!(view.metrics[0].drilldown.len(), 3);
    assert_eq!(view.metrics[1].value, ReportValue::Float(0.5));
    assert_eq!(view.metrics[2].value, ReportValue::Int(125000));
    assert_eq!(view.metrics[3].value, ReportValue::None);
    assert_eq!(view.definitions.len(), 1);
    assert_eq!(view.transitions[0].name, "qualify");
    assert_eq!(view.transitions[0].count, 2);
    assert_eq!(view.loss_reasons[0].name, "price");
    assert_eq!(view.loss_reasons[0].count, 1);
    assert_eq!(view.outcomes[0].lead_id, "l1");
    assert_eq!(view.outcomes[0].source_id, "o1");
    assert!(view.outcomes[0].available);
    assert_eq!(view.branches[0].name, "Bangkok");
    assert_eq!(view.owners[0].id, "u1");
    assert!(view.properties.is_empty());
    assert_eq!(report_block(&view), None);
    let rows = report_rows(&view);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].title, "Leads received");
    assert_eq!(rows[0].amount, "3");
    assert_eq!(report_value_text(&view.metrics[1]), "50.0%");
    assert_eq!(report_value_text(&view.metrics[2]), "1,250.00 THB");
    assert_eq!(report_value_text(&view.metrics[3]), "—");
    assert_eq!(
        report_access_text(&view.access),
        "Available sources: CRM · Sales revenue"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/reports/sales-crm?from=2026-01-01&to=2026-01-31&branchId=br1&ownerId=u1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
}

#[test]
fn http_get_report_malformed_is_unavailable() {
    let cases = [
        REPORT_BODY.replace("\"timezone\":\"Asia/Bangkok\"", "\"timezone\":\"UTC\""),
        REPORT_BODY.replace(
            "\"from\":\"2026-01-01\",\"to\":\"2026-01-31\",\"timezone\":\"Asia/Bangkok\",\"label\":\"Leads received\"",
            "\"from\":\"2026-01-02\",\"to\":\"2026-01-31\",\"timezone\":\"Asia/Bangkok\",\"label\":\"Leads received\"",
        ),
        REPORT_BODY.replace("\"value\":3", "\"value\":\"3\""),
        REPORT_BODY.replace("\"leadId\":\"l1\"", "\"leadId\":\"\""),
        REPORT_BODY.replace("\"branchId\":\"br1\"", "\"branchId\":\"br9\""),
        REPORT_BODY.replace("\"id\":\"conversion\"", "\"id\":\"received\""),
    ];
    for body in cases.iter() {
        let port = http(Rec::new(200, body));
        assert!(matches!(
            run(port.get_report(&report_filters())).expect_err("malformed report"),
            CrmError::Unavailable(_)
        ));
    }
    let mismatched_access = REPORT_BODY.replace(
        "\"options\":{\"branches\":[{\"id\":\"br1\",\"name\":\"Bangkok\"}],\"properties\":[],\"campaigns\":[],\"owners\":[{\"id\":\"u1\",\"name\":\"Ada\"}],\"access\":{\"crm\":true",
        "\"options\":{\"branches\":[{\"id\":\"br1\",\"name\":\"Bangkok\"}],\"properties\":[],\"campaigns\":[],\"owners\":[{\"id\":\"u1\",\"name\":\"Ada\"}],\"access\":{\"crm\":false",
    );
    let port = http(Rec::new(200, &mismatched_access));
    assert!(matches!(
        run(port.get_report(&report_filters())).expect_err("options access mismatch"),
        CrmError::Unavailable(_)
    ));
}

#[test]
fn http_get_report_forbidden_and_unauthorized_map() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"REPORT_ACCESS_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_report(&report_filters())).expect_err("denied report"),
        CrmError::Denied("No access".to_owned())
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.get_report(&report_filters())).expect_err("signed out report"),
        CrmError::Unauthorized
    );
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"CRM_SALES_REPORT_REQUEST_INVALID","message":"Review the report filters and use valid ISO dates."}}"#,
    ));
    assert!(matches!(
        run(port.get_report(&report_filters())).expect_err("invalid report filters"),
        CrmError::Invalid(_)
    ));
}

#[test]
fn http_get_report_validation_never_calls_transport() {
    let rec = Rec::new(200, REPORT_BODY);
    let port = http(rec.clone());
    let mut bad_date = report_filters();
    bad_date.from = Some("2026-13-01".to_owned());
    assert!(matches!(
        run(port.get_report(&bad_date)).expect_err("bad month"),
        CrmError::Invalid(_)
    ));
    let mut reversed = report_filters();
    reversed.from = Some("2026-02-01".to_owned());
    assert!(matches!(
        run(port.get_report(&reversed)).expect_err("reversed range"),
        CrmError::Invalid(_)
    ));
    let mut long_id = report_filters();
    long_id.branch_id = Some("x".repeat(201));
    assert!(matches!(
        run(port.get_report(&long_id)).expect_err("long branch id"),
        CrmError::Invalid(_)
    ));
    let mut control_id = report_filters();
    control_id.owner_id = Some("u\u{0001}".to_owned());
    assert!(matches!(
        run(port.get_report(&control_id)).expect_err("control owner id"),
        CrmError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
    assert!(build_report_filters("2026-02-30", "", "", "", "", "").is_err());
    assert!(build_report_filters("2026-02-01", "2026-01-01", "", "", "", "").is_err());
}

#[test]
fn http_get_report_blank_filters_omit_query_and_transport_error_is_unavailable() {
    let blank = ReportFilters {
        from: Some("  ".to_owned()),
        to: None,
        branch_id: Some(String::new()),
        property_id: None,
        campaign_id: None,
        owner_id: None,
    };
    let blank_body = REPORT_BODY.replace(",\"branchId\":\"br1\",\"ownerId\":\"u1\"", "");
    let rec = Rec::new(200, &blank_body);
    let port = http(rec.clone());
    let view = run(port.get_report(&blank)).expect("blank report filters omitted");
    assert_eq!(view.from, "2026-01-01");
    assert_eq!(view.branch_id, None);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/reports/sales-crm"
    );
    let port = http(Rec::down("report transport down"));
    assert!(matches!(
        run(port.get_report(&report_filters())).expect_err("report transport"),
        CrmError::Unavailable(_)
    ));
}

#[test]
fn http_get_report_denied_access_view_is_blocked() {
    let denied_body = REPORT_BODY.replace("\"crm\":true", "\"crm\":false");
    let port = http(Rec::new(200, &denied_body));
    let view = run(port.get_report(&report_filters())).expect("report without crm access");
    assert!(!view.access.crm);
    assert_eq!(
        report_block(&view).as_deref(),
        Some("The original current report authority and purchased history are required.")
    );
    assert_eq!(
        report_access_text(&view.access),
        "Available sources: Sales revenue"
    );
}

#[test]
fn default_port_report_path_is_unavailable() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.get_report(&report_filters())).expect_err("mock has no report"),
        CrmError::Unavailable(_)
    ));
}

#[test]
fn http_window_switch_derives_headers_from_selected_company() {
    let body = r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"#;
    let rec = Rec::new(200, body);
    let stale = vec![
        ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
        ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
    ];
    let first = HttpCrmPort::new("http://127.0.0.1:4100", "acme", stale.clone(), rec.clone())
        .with_context(ctx())
        .with_context_user("u-1");
    run(first.list_leads(None)).expect("first window page");
    let second_ctx =
        Context::new("co2", "asg2", 8, 1, Some("hnl".to_owned()), Some("sales".to_owned()))
            .expect("second window");
    let second = HttpCrmPort::new("http://127.0.0.1:4100", "acme", stale, rec.clone())
        .with_context(second_ctx)
        .with_context_user("u-2");
    run(second.list_leads(None)).expect("second window page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].1, calls[0].1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-revision"), Some("8"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment-version"),
        Some("1")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-workspace-branch"), Some("hnl"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-workspace-department"),
        Some("sales")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("u-2"));
    for name in [
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-context-user",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
    ] {
        assert_eq!(
            calls[1]
                .2
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .count(),
            1,
            "{name}"
        );
    }
    for invalid in [
        Context::new("", "asg3", 1, 1, None, None),
        Context::new("co3", "", 1, 1, None, None),
        Context::new("co3", "asg3", 1, 0, None, None),
        Context::new(
            "co3",
            "asg3",
            1,
            1,
            Some("Bad Branch".to_owned()),
            None,
        ),
    ] {
        assert!(invalid.is_none());
        if let Some(window) = invalid {
            let port =
                HttpCrmPort::new("http://127.0.0.1:4100", "acme", vec![], rec.clone())
                    .with_context(window);
            let _ = run(port.list_leads(None));
        }
    }
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_mixed_case_stale_user_without_valid_replacement_is_not_transmitted() {
    let body = r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"#;
    let stale = vec![("X-ErPx-CoNtExT-UsEr".to_owned(), "stale-user".to_owned())];
    let count = |headers: &[(String, String)]| {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count()
    };
    for replacement in [None, Some(String::new()), Some("a".repeat(257))] {
        let rec = Rec::new(200, body);
        let port =
            HttpCrmPort::new("http://127.0.0.1:4100", "acme", stale.clone(), rec.clone())
                .with_context(ctx());
        let port = match replacement.as_deref() {
            Some(user) => port.with_context_user(user),
            None => port,
        };
        run(port.list_leads(None)).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(count(&calls[0].2), 0, "{replacement:?}");
        assert!(calls[0].2.iter().all(|(_, value)| value != "stale-user"));
    }
    let rec = Rec::new(200, body);
    let port = HttpCrmPort::new("http://127.0.0.1:4100", "acme", stale, rec.clone())
        .with_context(ctx())
        .with_context_user("u-1");
    run(port.list_leads(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(count(&calls[0].2), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
}

#[test]
fn http_sequential_user_switch_rejected_actor_clears_prior_then_valid_actor() {
    let body = r#"{"data":{"items":[],"forecast":{},"canCreate":true,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"#;
    let rec = Rec::new(200, body);
    let stale = vec![("X-ErPx-CoNtExT-UsEr".to_owned(), "stale-user".to_owned())];
    let port = HttpCrmPort::new("http://127.0.0.1:4100", "acme", stale, rec.clone())
        .with_context(ctx())
        .with_context_user("actor-a")
        .with_context_user("bad\u{1}actor-b");
    run(port.list_leads(None)).expect("page after invalid replacement");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    assert!(
        calls[0]
            .2
            .iter()
            .all(|(_, value)| value != "actor-a" && value != "stale-user")
    );
    let port = port.with_context_user("actor-c");
    run(port.list_leads(None)).expect("page after valid replacement");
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

use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};
use erpx_recruit_product_ui::port::{
    Application, ApplicationAction, ApplicationDetail, ApplicationPage, Candidate,
    CandidatePrivacy, Fut, HireConsume, HirePayGroupCreate, HireWorkspace, HttpRecruitPort,
    OfferAction, Owner,
    PrivacyAction, PrivacyReceipt,
    ProposalAction, Recommendation, RecruitError, RecruitPort, Requisition, RequisitionAction,
    RequisitionDetail, RequisitionEvent, RequisitionPage, RequisitionReceipt, Workspace,
};
use erpx_recruit_product_ui::screens::{
    ApplicationRecordPaneSection, CandidatePrivacyRecordSection, CandidateRecordPane,
    CandidateRecordPaneSection, HireHandoffRecordSection, RequisitionRecordPane,
    RequisitionRecordPaneSection, View, application_create_ok,
    application_record_section_ok, application_rows, can_create_application,
    can_create_candidate, candidate_draft_ok, candidate_privacy_record_section_ok,
    can_consume_hire_handoff, candidate_privacy_view, candidate_record_section_ok, error_line, hire_handoff_record_section_ok,
    hire_workspace_view, held_locked,
    held_uncertain, requisition_event_line,
    requisition_record_section_ok, requisition_rows, requisition_view, retryable, scope_key,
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
        Err("patch is not used by reads".to_owned())
    }
}

struct Mock {
    requisitions: Vec<Requisition>,
    applications: Vec<Application>,
    candidates: Vec<Candidate>,
    privacy: Option<CandidatePrivacy>,
    fail: Option<RecruitError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            requisitions: vec![
                Requisition {
                    id: "req1".to_owned(),
                    title: "Engineer".to_owned(),
                    openings: 3,
                    starts: "2027-01-15".to_owned(),
                    state: "open".to_owned(),
                    version: 2,
                    created_by: Some("user-1".to_owned()),
                    can_approve: Some(false),
                    can_reject: Some(false),
                    can_open: Some(false),
                    can_close: Some(true),
                    can_cancel: Some(false),
                },
                Requisition {
                    id: "req2".to_owned(),
                    title: "Designer".to_owned(),
                    openings: 1,
                    starts: "2027-02-01".to_owned(),
                    state: "draft".to_owned(),
                    version: 1,
                    created_by: Some("user-1".to_owned()),
                    can_approve: Some(true),
                    can_reject: Some(true),
                    can_open: Some(false),
                    can_close: Some(false),
                    can_cancel: Some(true),
                },
            ],
            applications: vec![
                Application {
                    id: "app1".to_owned(),
                    title: "Engineer".to_owned(),
                    candidate: "Jane Doe".to_owned(),
                    state: "interview".to_owned(),
                },
                Application {
                    id: "app2".to_owned(),
                    title: "Designer".to_owned(),
                    candidate: "John Smith".to_owned(),
                    state: "applied".to_owned(),
                },
            ],
            candidates: vec![Candidate {
                id: "cand1".to_owned(),
                name: "Jane Doe".to_owned(),
                email: "jane@example.test".to_owned(),
                phone: Some("081-555-0100".to_owned()),
                retention_until: "2028-01-01".to_owned(),
                status: "active".to_owned(),
                version: 3,
                updated_at: 5,
            }],
            privacy: Some(CandidatePrivacy {
                id: "cand1".to_owned(),
                status: "active".to_owned(),
                version: 3,
                retention_until: "2028-01-01".to_owned(),
                privacy_hold: false,
                can_hold: Some(true),
                can_release: Some(false),
                can_withdraw: Some(true),
                can_erase: Some(false),
                history: Vec::new(),
                purchase: None,
            }),
            fail: None,
        }
    }
}

impl RecruitPort for Mock {
    fn list_requisitions<'a>(&'a self) -> Fut<'a, RequisitionPage> {
        let page = RequisitionPage {
            items: self.requisitions.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_requisition<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Requisition>> {
        let found = self.requisitions.iter().find(|req| req.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_requisition_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RequisitionDetail>> {
        let found = self.requisitions.iter().find(|req| req.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found.map(|requisition| RequisitionDetail {
                    events: vec![RequisitionEvent {
                        version: 1,
                        action: "create".to_owned(),
                        actor_id: "user-1".to_owned(),
                        reason: "Headcount opened".to_owned(),
                        status: "draft".to_owned(),
                        created_at: 10,
                    }],
                    requisition,
                })),
            }
        })
    }

    fn change_requisition<'a>(
        &'a self,
        id: &'a str,
        action: RequisitionAction,
        expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, RequisitionReceipt> {
        let receipt = RequisitionReceipt {
            id: id.to_owned(),
            status: action.status().to_owned(),
            version: expected_version + 1,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn list_applications<'a>(&'a self) -> Fut<'a, ApplicationPage> {
        let page = ApplicationPage {
            items: self.applications.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_application<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Application>> {
        let found = self.applications.iter().find(|app| app.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_candidate_privacy<'a>(&'a self, id: &'a str) -> Fut<'a, Option<CandidatePrivacy>> {
        let found = self
            .privacy
            .as_ref()
            .filter(|view| view.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn change_candidate_privacy<'a>(
        &'a self,
        id: &'a str,
        action: PrivacyAction,
        expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PrivacyReceipt> {
        let status = match action {
            PrivacyAction::Withdraw => "withdrawn",
            PrivacyAction::Erase => "erased",
            PrivacyAction::Hold | PrivacyAction::Release => "active",
        };
        let hold = match action {
            PrivacyAction::Hold => Some(true),
            PrivacyAction::Release | PrivacyAction::Erase => Some(false),
            PrivacyAction::Withdraw => Some(false),
        };
        let receipt = PrivacyReceipt {
            id: id.to_owned(),
            status: status.to_owned(),
            version: expected_version + 1,
            privacy_hold: hold,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn get_workspace<'a>(&'a self) -> Fut<'a, Workspace> {
        let workspace = Workspace {
            requisitions: self.requisitions.clone(),
            candidates: self.candidates.clone(),
            people: Vec::new(),
            can_write: Some(true),
            purchases_present: false,
            candidate_new_work: true,
            application_new_work: true,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(workspace),
            }
        })
    }

    fn get_application_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ApplicationDetail>> {
        let found = self.applications.iter().find(|app| app.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found.map(|application| ApplicationDetail {
                    application,
                    requisition_id: None,
                    candidate_email: None,
                    retention_until: None,
                    candidate_status: None,
                    interview_starts_at: None,
                    interview_ends_at: None,
                    owner_eligible: None,
                    version: None,
                    can_write: None,
                    proposal_status: None,
                    owners: Vec::new(),
                    proposal: None,
                    offer: None,
                    can_review: None,
                    actor_id: None,
                    owner_id: None,
                    created_by: None,
                    history: Vec::new(),
                    handoff: None,
                    purchases: None,
                })),
            }
        })
    }
}

#[test]
fn mock_requisition_list_then_by_id_read() {
    let mock = Mock::sample();
    let page = run(mock.list_requisitions()).expect("requisition page");
    let rows = requisition_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Engineer");
    assert_eq!(rows[0].sub, "open · 3 openings");
    assert_eq!(rows[0].amount, "2027-01-15");
    let found = run(mock.get_requisition("req2")).expect("requisition read");
    assert_eq!(found.map(|req| req.title), Some("Designer".to_owned()));
    assert_eq!(
        run(mock.get_requisition("gone")).expect("missing read"),
        None
    );
}

#[test]
fn mock_application_list_then_by_id_read() {
    let mock = Mock::sample();
    let page = run(mock.list_applications()).expect("application page");
    let rows = application_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Engineer");
    assert_eq!(rows[0].sub, "Jane Doe");
    assert_eq!(rows[0].amount, "interview");
    let found = run(mock.get_application("app1")).expect("application read");
    assert_eq!(found.map(|app| app.candidate), Some("Jane Doe".to_owned()));
    assert_eq!(
        run(mock.get_application("nope")).expect("missing read"),
        None
    );
    let detail = run(mock.get_application_detail("app2"))
        .expect("application detail read")
        .expect("some detail");
    assert_eq!(detail.application.id, "app2");
    assert_eq!(
        run(mock.get_application_detail("nope")).expect("missing detail read"),
        None
    );
}

#[test]
fn empty_pages_have_no_rows() {
    let requisitions = RequisitionPage { items: Vec::new() };
    let applications = ApplicationPage { items: Vec::new() };
    assert!(requisition_rows(&requisitions).is_empty());
    assert!(application_rows(&applications).is_empty());
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&RecruitError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&RecruitError::Unauthorized));
    assert_eq!(
        error_line(&RecruitError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&RecruitError::NotFound));
    assert_eq!(
        error_line(&RecruitError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&RecruitError::Unavailable("down".to_owned())));
    assert!(!retryable(&RecruitError::Invalid("bad".to_owned())));
    assert!(error_line(&RecruitError::Forbidden).contains("Access denied"));
    assert!(!retryable(&RecruitError::Forbidden));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(RecruitError::Unavailable("down".to_owned()));
    let err = run(mock.list_requisitions()).expect_err("page must fail");
    assert_eq!(err, RecruitError::Unavailable("down".to_owned()));
    let err = run(mock.list_applications()).expect_err("page must fail");
    assert_eq!(err, RecruitError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpRecruitPort<Rec> {
    HttpRecruitPort::new(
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
fn http_list_requisitions_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"requisitions":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_requisitions()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/requisitions"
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
fn http_context_user_stamp_reaches_requisitions_get_and_create_post_once() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let rec = Rec::new(200, r#"{"data":{"requisitions":[]},"context":{}}"#);
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(port.list_requisitions()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"talent-req-rec-requisition-create-test1","status":"draft","version":1},"context":{}}"#,
    );
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(port.create_requisition(
        "Engineer",
        3,
        "2027-01-15",
        "Build the product team.",
        "rec-requisition-create-test1",
    ))
    .expect("receipt");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(200, r#"{"data":{"requisitions":[]},"context":{}}"#);
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("");
    run(port.list_requisitions()).expect("page");
    let calls = rec.calls();
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
}

#[test]
fn http_mixed_case_stale_context_user_dropped_without_valid_replacement() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    fn stale_headers() -> Vec<(String, String)> {
        vec![
            ("X-ErPx-CoNtExT-UsEr".to_owned(), "stale-actor".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ]
    }
    let rec = Rec::new(200, r#"{"data":{"requisitions":[]},"context":{}}"#);
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale_headers(),
        rec.clone(),
    )
    .with_context(ctx());
    run(port.list_requisitions()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    for replacement in ["", "bad\u{0001}actor", "bad\nactor", "us\u{00e9}r-actor"] {
        let rec = Rec::new(200, r#"{"data":{"requisitions":[]},"context":{}}"#);
        let port = HttpRecruitPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale_headers(),
            rec.clone(),
        )
        .with_context(ctx())
        .with_context_user(replacement);
        run(port.list_requisitions()).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            user_headers(&calls[0].2),
            Vec::<&str>::new(),
            "replacement: {replacement:?}"
        );
    }
    let rec = Rec::new(200, r#"{"data":{"requisitions":[]},"context":{}}"#);
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale_headers(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("a".repeat(257));
    run(port.list_requisitions()).expect("page");
    let calls = rec.calls();
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"talent-req-rec-requisition-create-test1","status":"draft","version":1},"context":{}}"#,
    );
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale_headers(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("");
    run(port.create_requisition(
        "Engineer",
        3,
        "2027-01-15",
        "Build the product team.",
        "rec-requisition-create-test1",
    ))
    .expect("receipt");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    let rec = Rec::new(200, r#"{"data":{"requisitions":[]},"context":{}}"#);
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale_headers(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("fresh-actor");
    run(port.list_requisitions()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), vec!["fresh-actor"]);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_selected_window_authority_replaces_forged_headers_and_invalid_window_sends_nothing() {
    fn stamped<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let selected = Context::new(
        "co-selected",
        "asg-selected",
        11,
        4,
        Some("hn-branch".to_owned()),
        Some("talent-dept".to_owned()),
    )
    .expect("selected context");
    let forged = vec![
        ("x-erpx-context-company".to_owned(), "co-forged".to_owned()),
        ("x-erpx-context-assignment".to_owned(), "asg-forged".to_owned()),
        ("x-erpx-context-revision".to_owned(), "999".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "999".to_owned(),
        ),
        ("x-erpx-workspace-branch".to_owned(), "forged-branch".to_owned()),
        (
            "x-erpx-workspace-department".to_owned(),
            "forged-dept".to_owned(),
        ),
        ("x-erpx-context-user".to_owned(), "user-forged".to_owned()),
    ];
    let rec = Rec::new(200, r#"{"data":{"requisitions":[]},"context":{}}"#);
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        forged.clone(),
        rec.clone(),
    )
    .with_context(selected.clone())
    .with_context_user("user-selected");
    run(port.list_requisitions()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/requisitions"
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-company"),
        vec!["co-selected"]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-assignment"),
        vec!["asg-selected"]
    );
    assert_eq!(stamped(&calls[0].2, "x-erpx-context-revision"), vec!["11"]);
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-assignment-version"),
        vec!["4"]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-workspace-branch"),
        vec!["hn-branch"]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-workspace-department"),
        vec!["talent-dept"]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-user"),
        vec!["user-selected"]
    );
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        forged.clone(),
        rec.clone(),
    )
    .with_context(selected)
    .with_context_user("user-selected");
    let err = run(port.list_requisitions()).expect_err("denied list must fail");
    assert_eq!(err, RecruitError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-company"),
        vec!["co-selected"]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-workspace-branch"),
        vec!["hn-branch"]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-user"),
        vec!["user-selected"]
    );
    assert!(
        Context::new(
            "co-selected",
            "asg-selected",
            11,
            0,
            Some("Hanoi Branch".to_owned()),
            None,
        )
        .is_none()
    );
    let rec = Rec::new(200, r#"{"data":{},"context":{}}"#);
    let port = HttpRecruitPort::new("http://127.0.0.1:4100", "acme", forged, rec.clone());
    let err = run(port.get_hire_handoff("hire1")).expect_err("context-free hire read must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Company context is required for hire handoffs.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_list_requisitions_parse_array() {
    let rec = Rec::new(
        200,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open","version":2}]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_requisitions()).expect("page");
    assert_eq!(page.items.len(), 1);
    let req = &page.items[0];
    assert_eq!(req.id, "req1");
    assert_eq!(req.title, "Engineer");
    assert_eq!(req.openings, 3);
    assert_eq!(req.starts, "2027-01-15");
    assert_eq!(req.state, "open");
    assert_eq!(req.version, 2);
}

#[test]
fn http_list_applications_parse_workspace() {
    let rec = Rec::new(
        200,
        r#"{"data":{"applications":[{"id":"app1","job_title":"Engineer","candidate_name":"Jane Doe","status":"interview"}],"requisitions":[],"candidates":[],"people":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_applications()).expect("page");
    assert_eq!(page.items.len(), 1);
    let app = &page.items[0];
    assert_eq!(app.id, "app1");
    assert_eq!(app.title, "Engineer");
    assert_eq!(app.candidate, "Jane Doe");
    assert_eq!(app.state, "interview");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/workspace"
    );
}

#[test]
fn http_get_requisition_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"requisition":{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open","version":2},"events":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_requisition("req1")).expect("requisition");
    let req = got.expect("some requisition");
    assert_eq!(req.title, "Engineer");
    assert_eq!(req.openings, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/requisitions/req1"
    );
}

#[test]
fn http_get_application_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"interview","candidate_name":"Jane Doe"},"actorId":"user-1","canReview":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_application("app1")).expect("application");
    let app = got.expect("some application");
    assert_eq!(app.title, "Engineer");
    assert_eq!(app.candidate, "Jane Doe");
    assert_eq!(app.state, "interview");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/applications/app1/detail"
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_requisitions()).expect_err("must be unauthorized");
    assert_eq!(err, RecruitError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_application("app1")).expect_err("must be unauthorized");
    assert_eq!(err, RecruitError::Forbidden);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"TALENT_REQUISITION_NOT_FOUND","message":"Requisition not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_requisition("req9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"TALENT_APPLICATION_NOT_FOUND","message":"Application not found."}}"#,
    ));
    assert_eq!(run(port.get_application("app9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_applications()).expect_err("list 404 must fail");
    assert_eq!(err, RecruitError::NotFound);
}

#[test]
fn http_generic_not_found_detail_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_requisition("req9")).expect_err("generic 404 must fail");
    assert_eq!(err, RecruitError::NotFound);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_application("app9")).expect_err("generic 404 must fail");
    assert_eq!(err, RecruitError::NotFound);
    let port = http(Rec::new(404, r#"{"error":{"message":"Not found."}}"#));
    let err = run(port.get_requisition("req9")).expect_err("codeless 404 must fail");
    assert_eq!(err, RecruitError::NotFound);
    let port = http(Rec::new(404, "not json"));
    let err = run(port.get_application("app9")).expect_err("codeless 404 must fail");
    assert_eq!(err, RecruitError::NotFound);
}

#[test]
fn http_malformed_lists_are_unavailable() {
    let port = http(Rec::new(200, r#"{"data":{},"context":{}}"#));
    let err = run(port.list_requisitions()).expect_err("missing list must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("missing requisition list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"requisitions":{}},"context":{}}"#,
    ));
    let err = run(port.list_requisitions()).expect_err("non-array list must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("missing requisition list".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{},"context":{}}"#));
    let err = run(port.list_applications()).expect_err("missing list must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("missing application list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"applications":null},"context":{}}"#,
    ));
    let err = run(port.list_applications()).expect_err("null list must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("missing application list".to_owned())
    );
}

#[test]
fn http_malformed_requisition_rows_are_unavailable() {
    let bodies = [
        r#"{"data":{"requisitions":[{"job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open","version":2}]},"context":{}}"#,
        r#"{"data":{"requisitions":[{"id":"req1","openings":3,"target_start_date":"2027-01-15","status":"open","version":2}]},"context":{}}"#,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"","openings":3,"target_start_date":"2027-01-15","status":"open","version":2}]},"context":{}}"#,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","target_start_date":"2027-01-15","status":"open","version":2}]},"context":{}}"#,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","openings":"3","target_start_date":"2027-01-15","status":"open","version":2}]},"context":{}}"#,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","openings":0,"target_start_date":"2027-01-15","status":"open","version":2}]},"context":{}}"#,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open"}]},"context":{}}"#,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open","version":0}]},"context":{}}"#,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","openings":3,"status":"open","version":2}]},"context":{}}"#,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","version":2}]},"context":{}}"#,
        r#"{"data":{"requisitions":[null]},"context":{}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.list_requisitions()).expect_err("malformed row must fail");
        assert_eq!(
            err,
            RecruitError::Unavailable("malformed requisition row".to_owned()),
            "body: {body}"
        );
    }
}

#[test]
fn http_malformed_application_rows_are_unavailable() {
    let bodies = [
        r#"{"data":{"applications":[{"job_title":"Engineer","candidate_name":"Jane Doe","status":"interview"}]},"context":{}}"#,
        r#"{"data":{"applications":[{"id":"app1","candidate_name":"Jane Doe","status":"interview"}]},"context":{}}"#,
        r#"{"data":{"applications":[{"id":"app1","job_title":"Engineer","status":"interview"}]},"context":{}}"#,
        r#"{"data":{"applications":[{"id":"app1","job_title":"Engineer","candidate_name":"","status":"interview"}]},"context":{}}"#,
        r#"{"data":{"applications":[{"id":"app1","job_title":"Engineer","candidate_name":"Jane Doe"}]},"context":{}}"#,
        r#"{"data":{"applications":[{"id":7,"job_title":"Engineer","candidate_name":"Jane Doe","status":"interview"}]},"context":{}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.list_applications()).expect_err("malformed row must fail");
        assert_eq!(
            err,
            RecruitError::Unavailable("malformed application row".to_owned()),
            "body: {body}"
        );
    }
}

#[test]
fn http_malformed_detail_payloads_are_unavailable() {
    let port = http(Rec::new(200, r#"{"data":{"events":[]},"context":{}}"#));
    let err = run(port.get_requisition("req1")).expect_err("missing detail must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("missing requisition".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"requisition":null,"events":[]},"context":{}}"#,
    ));
    let err = run(port.get_requisition("req1")).expect_err("null detail must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed requisition".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"requisition":{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","version":2},"events":[]},"context":{}}"#,
    ));
    let err = run(port.get_requisition("req1")).expect_err("malformed detail must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed requisition".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"requisition":{"id":"req2","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open","version":2},"events":[]},"context":{}}"#,
    ));
    let err = run(port.get_requisition("req1")).expect_err("id mismatch must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("requisition id mismatch".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"actorId":"u1"},"context":{}}"#));
    let err = run(port.get_application("app1")).expect_err("missing detail must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("missing application".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"interview"},"actorId":"u1"},"context":{}}"#,
    ));
    let err = run(port.get_application("app1")).expect_err("malformed detail must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed application".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"application":{"id":"app2","job_title":"Engineer","status":"interview","candidate_name":"Jane Doe"},"actorId":"u1"},"context":{}}"#,
    ));
    let err = run(port.get_application("app1")).expect_err("id mismatch must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("application id mismatch".to_owned())
    );
}

#[test]
fn http_denied_lists_are_unauthorized_not_empty() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.list_applications()).expect_err("denied list must fail");
    assert_eq!(err, RecruitError::Forbidden);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"TALENT_PRIVACY_FORBIDDEN","message":"Candidate data requires Talent reviewer access."}}"#,
    ));
    let err = run(port.list_requisitions()).expect_err("denied list must fail");
    assert_eq!(err, RecruitError::Forbidden);
}

#[test]
fn http_denied_by_id_detail_reads_are_unauthorized() {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"TALENT_PRIVACY_FORBIDDEN","message":"Candidate data requires Talent reviewer access."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_requisition("req1")).expect_err("denied detail must fail");
    assert_eq!(err, RecruitError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/requisitions/req1"
    );
    let rec = Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_requisition("req1")).expect_err("signed-out detail must fail");
    assert_eq!(err, RecruitError::Unauthorized);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_application_detail("app1")).expect_err("denied detail must fail");
    assert_eq!(err, RecruitError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/applications/app1/detail"
    );
    let rec = Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_application_detail("app1")).expect_err("signed-out detail must fail");
    assert_eq!(err, RecruitError::Unauthorized);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_transport_detail_reads_are_unavailable() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_requisition("req1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_application("app1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_applications()).expect_err("must be unavailable");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"TALENT_READ_UNAVAILABLE","message":"The talent workspace is unavailable."}}"#,
    ));
    let err = run(port.list_applications()).expect_err("must be unavailable");
    assert_eq!(
        err,
        RecruitError::Unavailable("The talent workspace is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpRecruitPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_requisitions()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_requisition("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("requisition id is required".to_owned())
    );
    let err = run(port.get_application("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("application id is required".to_owned())
    );
    let err = run(port.get_application_detail("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("application id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_application_detail_request_and_full_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"application":{"id":"app1","company_id":"co1","requisition_id":"req1","candidate_id":"cand1","status":"selected","owner_id":"user-2","version":4,"job_title":"Engineer","candidate_name":"Jane Doe","candidate_email":"jane@example.test","retention_until":"2028-01-01","owner_eligible":1},"history":[],"proposal":{"id":"talent-proposal-1","application_id":"app1","application_version":4,"recommendation":"hire","score_bps":8750,"evidence":"Strong interview evidence","status":"accepted","submitted_by":"user-1","version":2},"offer":{"id":"talent-offer-1","company_id":"co1","application_id":"app1","application_version":4,"currency":"THB","base_amount_minor":4500050,"start_date":"2026-11-25","expires_on":"2026-12-01","terms":"Twelve-month contract","status":"draft","created_by":"user-1","approved_by":null,"accepted_evidence":null,"version":1},"handoff":null,"owners":[{"id":"user-2","name":"Recruiter"}],"actorId":"user-2","canReview":true,"canWrite":true,"purchases":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_application_detail("app1")).expect("application detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.application.id, "app1");
    assert_eq!(detail.application.candidate, "Jane Doe");
    assert_eq!(detail.requisition_id.as_deref(), Some("req1"));
    assert_eq!(detail.candidate_email.as_deref(), Some("jane@example.test"));
    assert_eq!(detail.retention_until.as_deref(), Some("2028-01-01"));
    assert_eq!(detail.owner_eligible, Some(true));
    assert_eq!(detail.version, Some(4));
    assert_eq!(detail.owner_id.as_deref(), Some("user-2"));
    assert_eq!(detail.can_write, Some(true));
    assert_eq!(detail.can_review, Some(true));
    assert_eq!(detail.actor_id.as_deref(), Some("user-2"));
    assert_eq!(detail.proposal_status.as_deref(), Some("accepted"));
    assert_eq!(detail.owners.len(), 1);
    assert_eq!(detail.owners[0].id, "user-2");
    let proposal = detail.proposal.expect("proposal");
    assert_eq!(proposal.id, "talent-proposal-1");
    assert_eq!(proposal.recommendation, "hire");
    assert_eq!(proposal.score_bps, 8750);
    assert_eq!(proposal.version, 2);
    let offer = detail.offer.expect("offer");
    assert_eq!(offer.id, "talent-offer-1");
    assert_eq!(offer.application_version, 4);
    assert_eq!(offer.currency, "THB");
    assert_eq!(offer.base_amount_minor, 4500050);
    assert_eq!(offer.status, "draft");
    assert_eq!(offer.version, 1);
    assert!(detail.history.is_empty());
    assert_eq!(detail.handoff, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/applications/app1/detail"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_application_detail_parses_purchases_and_rejects_malformed() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"interview","candidate_name":"Jane Doe"},"canWrite":true,"canReview":true,"actorId":"user-1","owners":[],"history":[],"purchases":{"recruit.applications":{"newWork":false,"settleExisting":true,"history":true,"revision":"r2"},"recruit.offers":{"newWork":true,"settleExisting":false,"history":false,"revision":"r3"}}},"context":{}}"#,
    ));
    let detail = run(port.get_application_detail("app1"))
        .expect("detail")
        .expect("some detail");
    let buys = detail.purchases.expect("purchases");
    assert_eq!(buys.len(), 2);
    let apps = buys.get("recruit.applications").expect("applications");
    assert!(!apps.new_work && apps.settle_existing && apps.history);
    assert_eq!(apps.revision, "r2");
    let offers = buys.get("recruit.offers").expect("offers");
    assert!(offers.new_work && !offers.settle_existing && !offers.history);
    let port = http(Rec::new(
        200,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"interview","candidate_name":"Jane Doe"},"canWrite":true,"purchases":{"recruit.unknown":{"newWork":true,"settleExisting":true,"history":true,"revision":"r"}}},"context":{}}"#,
    ));
    let err = run(port.get_application_detail("app1")).expect_err("malformed purchases must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed application detail".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"interview","candidate_name":"Jane Doe"},"canWrite":true,"purchases":null},"context":{}}"#,
    ));
    let bare = run(port.get_application_detail("app1"))
        .expect("bare detail")
        .expect("some detail");
    assert_eq!(bare.purchases, None);
}

#[test]
fn http_get_application_detail_not_found_and_transport_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"TALENT_APPLICATION_NOT_FOUND","message":"Application not found."}}"#,
    ));
    assert_eq!(
        run(port.get_application_detail("app9")).expect("missing detail"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_application_detail("app9")).expect_err("generic 404 must fail");
    assert_eq!(err, RecruitError::NotFound);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_application_detail("app1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_requisitions()).expect_err("must be unavailable");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_application_detail("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("application id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_application_detail_malformed_payloads_are_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"application":{"id":"app2","job_title":"Engineer","status":"interview","candidate_name":"Jane Doe"}},"context":{}}"#,
    ));
    let err = run(port.get_application_detail("app1")).expect_err("id mismatch must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("application id mismatch".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"interview","candidate_name":"Jane Doe"},"proposal":{"id":"p1","recommendation":"maybe","score_bps":1,"evidence":"Evidence","status":"submitted","version":1}},"context":{}}"#,
    ));
    let err = run(port.get_application_detail("app1")).expect_err("malformed proposal must fail");
    assert_eq!(err, RecruitError::Unavailable("malformed proposal".to_owned()));
    let port = http(Rec::new(
        200,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"selected","candidate_name":"Jane Doe"},"offer":{"id":"o1","application_id":"app1","application_version":1,"currency":"THB","base_amount_minor":100,"start_date":"2026-11-25","expires_on":"2026-12-01","terms":"Twelve-month contract","status":"pending","version":1}},"context":{}}"#,
    ));
    let err = run(port.get_application_detail("app1")).expect_err("malformed offer must fail");
    assert_eq!(err, RecruitError::Unavailable("malformed offer".to_owned()));
}

#[test]
fn http_get_application_detail_parses_history_and_handoff() {
    let rec = Rec::new(
        200,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"accepted","candidate_name":"Jane Doe"},"history":[{"id":"talent-app-event-k1","application_id":"app1","version":1,"action":"apply","actor_id":"user-2","reason":"Candidate applied to approved requisition","status":"applied","created_at":1764000000000},{"id":"talent-app-event-k2","application_id":"app1","version":2,"action":"interview","actor_id":"user-2","reason":"Panel scheduled for Tuesday","status":"interview","created_at":1764100000000}],"offer":{"id":"talent-offer-1","application_id":"app1","application_version":4,"currency":"THB","base_amount_minor":4500050,"start_date":"2026-11-25","expires_on":"2026-12-01","terms":"Twelve-month contract","status":"accepted","created_by":"user-1","approved_by":"user-2","accepted_evidence":"Signed offer returned","version":5},"handoff":{"id":"talent-hire-k3","offer_id":"talent-offer-1","company_id":"co1","branch_id":"bkk","department_id":null,"candidate_id":"cand1","source_offer_version":5,"status":"open","created_at":1764200000000},"actorId":"user-2","canReview":true,"canWrite":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_application_detail("app1")).expect("application detail");
    let detail = got.expect("some detail");
    assert_eq!(detail.history.len(), 2);
    let first = &detail.history[0];
    assert_eq!(first.id, "talent-app-event-k1");
    assert_eq!(first.application_id.as_deref(), Some("app1"));
    assert_eq!(first.version, 1);
    assert_eq!(first.action, "apply");
    assert_eq!(first.actor_id, "user-2");
    assert_eq!(first.reason, "Candidate applied to approved requisition");
    assert_eq!(first.status, "applied");
    assert_eq!(first.created_at, 1764000000000);
    let second = &detail.history[1];
    assert_eq!(second.version, 2);
    assert_eq!(second.action, "interview");
    assert_eq!(second.status, "interview");
    let handoff = detail.handoff.expect("handoff");
    assert_eq!(handoff.id, "talent-hire-k3");
    assert_eq!(handoff.offer_id, "talent-offer-1");
    assert_eq!(handoff.candidate_id, "cand1");
    assert_eq!(handoff.source_offer_version, 5);
    assert_eq!(handoff.status, "open");
    assert_eq!(handoff.created_at, 1764200000000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/applications/app1/detail"
    );
}

#[test]
fn http_get_application_detail_malformed_history_and_handoff_are_unavailable() {
    let history_bodies = [
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"applied","candidate_name":"Jane Doe"},"history":{}},"context":{}}"#,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"applied","candidate_name":"Jane Doe"},"history":[{"id":"e1","application_id":"app1","version":1,"action":"promote","actor_id":"user-1","reason":"Valid reason here","status":"applied","created_at":1}]},"context":{}}"#,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"applied","candidate_name":"Jane Doe"},"history":[{"id":"e1","application_id":"app1","version":1,"action":"apply","actor_id":"user-1","reason":"Valid reason here","status":"applied","created_at":1},{"id":"e2","application_id":"app1","version":1,"action":"interview","actor_id":"user-1","reason":"Valid reason here","status":"interview","created_at":2}]},"context":{}}"#,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"applied","candidate_name":"Jane Doe"},"history":[{"id":"e1","application_id":"app2","version":1,"action":"apply","actor_id":"user-1","reason":"Valid reason here","status":"applied","created_at":1}]},"context":{}}"#,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"applied","candidate_name":"Jane Doe"},"history":[{"id":"e1","application_id":"app1","version":1,"action":"apply","actor_id":"user-1","reason":"no","status":"applied","created_at":1}]},"context":{}}"#,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"applied","candidate_name":"Jane Doe"},"history":[{"id":"e1","application_id":"app1","version":1,"action":"apply","actor_id":"user-1","reason":"Valid reason here","status":"pending","created_at":1}]},"context":{}}"#,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"applied","candidate_name":"Jane Doe"},"history":[{"id":"e1","application_id":"app1","version":1,"action":"apply","actor_id":"user-1","reason":"Valid reason here","status":"applied","created_at":-1}]},"context":{}}"#,
        r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"applied","candidate_name":"Jane Doe"},"history":[null]},"context":{}}"#,
    ];
    for body in history_bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.get_application_detail("app1")).expect_err("malformed history must fail");
        assert_eq!(
            err,
            RecruitError::Unavailable("malformed application history".to_owned()),
            "body: {body}"
        );
    }
    let offer = r#""offer":{"id":"talent-offer-1","application_id":"app1","application_version":4,"currency":"THB","base_amount_minor":4500050,"start_date":"2026-11-25","expires_on":"2026-12-01","terms":"Twelve-month contract","status":"accepted","version":5}"#;
    let handoff_bodies = [
        format!(r#"{{"data":{{"application":{{"id":"app1","job_title":"Engineer","status":"accepted","candidate_name":"Jane Doe"}},{offer},"handoff":{{"id":"talent-hire-k3","offer_id":"talent-offer-9","candidate_id":"cand1","source_offer_version":5,"status":"open","created_at":1}}}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"application":{{"id":"app1","job_title":"Engineer","status":"accepted","candidate_name":"Jane Doe"}},{offer},"handoff":{{"id":"talent-hire-k3","offer_id":"talent-offer-1","candidate_id":"cand1","source_offer_version":5,"status":"consumed","created_at":1}}}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"application":{{"id":"app1","job_title":"Engineer","status":"accepted","candidate_name":"Jane Doe"}},{offer},"handoff":{{"id":"talent-hire-k3","offer_id":"talent-offer-1","candidate_id":"cand1","source_offer_version":0,"status":"open","created_at":1}}}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"application":{{"id":"app1","job_title":"Engineer","status":"accepted","candidate_name":"Jane Doe"}},{offer},"handoff":"talent-hire-k3"}},"context":{{}}}}"#),
    ];
    for body in &handoff_bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.get_application_detail("app1")).expect_err("malformed handoff must fail");
        assert!(
            matches!(err, RecruitError::Unavailable(_)),
            "body: {body} err: {err:?}"
        );
    }
    let orphan = r#"{"data":{"application":{"id":"app1","job_title":"Engineer","status":"accepted","candidate_name":"Jane Doe"},"offer":null,"handoff":{"id":"talent-hire-k3","offer_id":"talent-offer-1","candidate_id":"cand1","source_offer_version":5,"status":"open","created_at":1}},"context":{}}"#;
    let port = http(Rec::new(200, orphan));
    let err = run(port.get_application_detail("app1")).expect_err("orphan handoff must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed hire handoff".to_owned())
    );
}

#[test]
fn mock_requisition_change_returns_bound_receipt() {
    let mock = Mock::sample();
    let receipt = run(mock.change_requisition(
        "req2",
        RequisitionAction::Approve,
        1,
        "Independent review complete",
        "rec-requisition-change-test1",
    ))
    .expect("change receipt");
    assert_eq!(receipt.id, "req2");
    assert_eq!(receipt.status, "approved");
    assert_eq!(receipt.version, 2);
    let mut failing = Mock::sample();
    failing.fail = Some(RecruitError::Conflict("Independent review is required.".to_owned()));
    let err = run(failing.change_requisition(
        "req2",
        RequisitionAction::Approve,
        1,
        "Independent review complete",
        "rec-requisition-change-test1",
    ))
    .expect_err("change must fail");
    assert_eq!(
        err,
        RecruitError::Conflict("Independent review is required.".to_owned())
    );
}

#[test]
fn http_list_and_get_requisition_parse_gate_facts() {
    let rec = Rec::new(
        200,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"draft","version":1,"created_by":"user-1","canApprove":true,"canReject":true,"canOpen":false,"canClose":false,"canCancel":true}]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_requisitions()).expect("page");
    let req = &page.items[0];
    assert_eq!(req.created_by.as_deref(), Some("user-1"));
    assert_eq!(req.can_approve, Some(true));
    assert_eq!(req.can_reject, Some(true));
    assert_eq!(req.can_open, Some(false));
    assert_eq!(req.can_close, Some(false));
    assert_eq!(req.can_cancel, Some(true));
    let rec = Rec::new(
        200,
        r#"{"data":{"requisition":{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"approved","version":2,"created_by":"user-1","canApprove":false,"canReject":false,"canOpen":true,"canClose":false,"canCancel":false},"events":[]},"context":{}}"#,
    );
    let port = http(rec);
    let got = run(port.get_requisition("req1")).expect("requisition");
    let req = got.expect("some requisition");
    assert_eq!(req.can_open, Some(true));
    assert_eq!(req.can_approve, Some(false));
    let port = http(Rec::new(
        200,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"draft","version":1,"canApprove":"yes"}]},"context":{}}"#,
    ));
    let err = run(port.list_requisitions()).expect_err("malformed flag must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed requisition row".to_owned())
    );
}

#[test]
fn http_change_requisition_request_shape_and_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"req1","status":"approved","version":3},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.change_requisition(
        "req1",
        RequisitionAction::Approve,
        2,
        "  Independent review complete  ",
        "rec-requisition-change-test1",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "req1");
    assert_eq!(receipt.status, "approved");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].0.starts_with("POST "),
        "method: {}",
        calls[0].0
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/requisitions/req1"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-requisition-change-test1")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let body: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("body json");
    assert_eq!(body["action"], "approve");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["reason"], "Independent review complete");
}

#[test]
fn http_change_requisition_errors_and_local_validation() {
    let port = http(Rec::new(
        409,
        r#"{"error":{"code":"CONFLICT","message":"Independent review is required."}}"#,
    ));
    let err = run(port.change_requisition(
        "req1",
        RequisitionAction::Approve,
        1,
        "Independent review complete",
        "rec-requisition-change-test1",
    ))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        RecruitError::Conflict("Independent review is required.".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"TALENT_PERMISSION_REQUIRED","message":"No write authority"}}"#,
    ));
    let err = run(port.change_requisition(
        "req1",
        RequisitionAction::Approve,
        1,
        "Independent review complete",
        "rec-requisition-change-test1",
    ))
    .expect_err("denied change must fail");
    assert_eq!(err, RecruitError::Forbidden);
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"req1","status":"open","version":3},"context":{}}"#,
    ));
    let err = run(port.change_requisition(
        "req1",
        RequisitionAction::Approve,
        2,
        "Independent review complete",
        "rec-requisition-change-test1",
    ))
    .expect_err("wrong status receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed requisition receipt".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.change_requisition(
        "req1",
        RequisitionAction::Approve,
        1,
        "Independent review complete",
        "short",
    ))
    .expect_err("short key must fail locally");
    assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
    let err = run(port.change_requisition(
        "req1",
        RequisitionAction::Approve,
        1,
        "no",
        "rec-requisition-change-test1",
    ))
    .expect_err("short reason must fail locally");
    assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
    let err = run(port.change_requisition(
        "",
        RequisitionAction::Approve,
        1,
        "Independent review complete",
        "rec-requisition-change-test1",
    ))
    .expect_err("empty id must fail locally");
    assert_eq!(
        err,
        RecruitError::Invalid("requisition id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_privacy_read_and_change() {
    let mock = Mock::sample();
    let view = run(mock.get_candidate_privacy("cand1"))
        .expect("privacy read")
        .expect("some privacy view");
    assert_eq!(view.status, "active");
    assert_eq!(view.version, 3);
    assert_eq!(view.can_hold, Some(true));
    assert_eq!(view.can_erase, Some(false));
    assert_eq!(
        run(mock.get_candidate_privacy("gone")).expect("missing read"),
        None
    );
    let receipt = run(mock.change_candidate_privacy(
        "cand1",
        PrivacyAction::Withdraw,
        3,
        "Candidate withdrew consent",
        "rec-privacy-change-test1",
    ))
    .expect("change receipt");
    assert_eq!(receipt.id, "cand1");
    assert_eq!(receipt.status, "withdrawn");
    assert_eq!(receipt.version, 4);
    assert_eq!(receipt.privacy_hold, Some(false));
}

#[test]
fn http_get_candidate_privacy_request_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"candidate":{"id":"cand1","status":"active","version":3,"retentionUntil":"2028-01-01","privacyHold":true},"actions":{"hold":false,"release":true,"withdraw":true,"erase":false},"history":[{"id":"ev1","action":"hold","candidateVersion":2,"createdAt":1760000000000}],"purchase":{"newWork":true,"settleExisting":true,"history":true,"revision":"r9"}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_candidate_privacy("cand1")).expect("privacy view");
    let view = got.expect("some privacy view");
    assert_eq!(view.id, "cand1");
    assert_eq!(view.status, "active");
    assert_eq!(view.version, 3);
    assert_eq!(view.retention_until, "2028-01-01");
    assert!(view.privacy_hold);
    assert_eq!(view.can_hold, Some(false));
    assert_eq!(view.can_release, Some(true));
    assert_eq!(view.can_withdraw, Some(true));
    assert_eq!(view.can_erase, Some(false));
    assert_eq!(view.history.len(), 1);
    assert_eq!(view.history[0].action, "hold");
    assert_eq!(view.history[0].candidate_version, 2);
    assert_eq!(view.history[0].created_at, 1760000000000);
    let purchase = view.purchase.expect("purchase");
    assert!(purchase.new_work && purchase.settle_existing && purchase.history);
    assert_eq!(purchase.revision, "r9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/candidates/cand1/privacy"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_candidate_privacy_not_found_and_denied() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"CANDIDATE_NOT_FOUND","message":"Candidate not found."}}"#,
    ));
    assert_eq!(
        run(port.get_candidate_privacy("cand9")).expect("missing privacy"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_candidate_privacy("cand9")).expect_err("generic 404 must fail");
    assert_eq!(err, RecruitError::NotFound);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"CANDIDATE_PRIVACY_FORBIDDEN","message":"Choose a current Company privacy work role."}}"#,
    ));
    let err = run(port.get_candidate_privacy("cand1")).expect_err("denied privacy must fail");
    assert_eq!(err, RecruitError::Forbidden);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_candidate_privacy("cand1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_candidate_privacy("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("candidate id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_candidate_privacy_malformed_payloads_are_unavailable() {
    let bodies = [
        r#"{"data":{"actions":{}},"context":{}}"#,
        r#"{"data":{"candidate":{"id":"cand2","status":"active","version":3,"retentionUntil":"2028-01-01","privacyHold":false}},"context":{}}"#,
        r#"{"data":{"candidate":{"id":"cand1","status":"pending","version":3,"retentionUntil":"2028-01-01","privacyHold":false}},"context":{}}"#,
        r#"{"data":{"candidate":{"id":"cand1","status":"active","version":3,"retentionUntil":"2028-01-01","privacyHold":"no"}},"context":{}}"#,
        r#"{"data":{"candidate":{"id":"cand1","status":"active","version":3,"retentionUntil":"2028-01-01","privacyHold":false},"actions":{"hold":"yes"}},"context":{}}"#,
        r#"{"data":{"candidate":{"id":"cand1","status":"active","version":3,"retentionUntil":"2028-01-01","privacyHold":false},"history":[{"id":"ev1","action":"freeze","candidateVersion":1,"createdAt":1}]},"context":{}}"#,
        r#"{"data":{"candidate":{"id":"cand1","status":"active","version":3,"retentionUntil":"2028-01-01","privacyHold":false},"purchase":{"newWork":true}},"context":{}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.get_candidate_privacy("cand1")).expect_err("malformed must fail");
        assert!(
            matches!(err, RecruitError::Unavailable(_)),
            "body: {body} err: {err}"
        );
    }
}

#[test]
fn http_change_candidate_privacy_request_shape_and_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"cand1","status":"withdrawn","version":4,"privacyHold":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.change_candidate_privacy(
        "cand1",
        PrivacyAction::Withdraw,
        3,
        "  Candidate withdrew consent  ",
        "rec-privacy-change-test1",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "cand1");
    assert_eq!(receipt.status, "withdrawn");
    assert_eq!(receipt.version, 4);
    assert_eq!(receipt.privacy_hold, Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/candidates/cand1/privacy"
    );
    assert!(
        calls[0].0.starts_with("POST "),
        "method: {}",
        calls[0].0
    );
    assert!(calls[0].0.contains(r#""action":"withdraw""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""expectedVersion":3"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""reason":"Candidate withdrew consent""#),
        "{}",
        calls[0].0
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-privacy-change-test1")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
}

#[test]
fn http_change_candidate_privacy_receipt_and_local_validation() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"cand1","status":"active","version":4,"privacyHold":true},"context":{}}"#,
    ));
    let err = run(port.change_candidate_privacy(
        "cand1",
        PrivacyAction::Withdraw,
        3,
        "Candidate withdrew consent",
        "rec-privacy-change-test1",
    ))
    .expect_err("wrong status receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed candidate privacy receipt".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    for (id, version, reason, key) in [
        ("cand1", 3, "short", "rec-privacy-change-test1"),
        ("cand1", 0, "Candidate withdrew consent", "rec-privacy-change-test1"),
        ("cand1", 3, "Candidate withdrew consent", "short"),
        ("", 3, "Candidate withdrew consent", "rec-privacy-change-test1"),
    ] {
        let err = run(port.change_candidate_privacy(
            id,
            PrivacyAction::Erase,
            version,
            reason,
            key,
        ))
        .expect_err("invalid input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
    }
    assert!(rec.calls().is_empty());
}

fn workspace_fixture() -> Workspace {
    Workspace {
        requisitions: vec![
            Requisition {
                id: "req1".to_owned(),
                title: "Engineer".to_owned(),
                openings: 1,
                starts: "2027-01-15".to_owned(),
                state: "open".to_owned(),
                version: 2,
                created_by: None,
                can_approve: None,
                can_reject: None,
                can_open: None,
                can_close: None,
                can_cancel: None,
            },
            Requisition {
                id: "req2".to_owned(),
                title: "Designer".to_owned(),
                openings: 1,
                starts: "2027-02-01".to_owned(),
                state: "draft".to_owned(),
                version: 1,
                created_by: None,
                can_approve: None,
                can_reject: None,
                can_open: None,
                can_close: None,
                can_cancel: None,
            },
        ],
        candidates: vec![
            Candidate {
                id: "cand1".to_owned(),
                name: "Jane Doe".to_owned(),
                email: "jane@example.test".to_owned(),
                phone: None,
                retention_until: "2028-01-01".to_owned(),
                status: "active".to_owned(),
                version: 1,
                updated_at: 5,
            },
            Candidate {
                id: "cand2".to_owned(),
                name: "John Smith".to_owned(),
                email: "john@example.test".to_owned(),
                phone: Some("081".to_owned()),
                retention_until: "2029-01-01".to_owned(),
                status: "withdrawn".to_owned(),
                version: 3,
                updated_at: 6,
            },
        ],
        people: vec![Owner {
            id: "user-1".to_owned(),
            name: "Recruiter One".to_owned(),
        }],
        can_write: Some(true),
        purchases_present: false,
        candidate_new_work: false,
        application_new_work: false,
    }
}

#[test]
fn create_gating_requires_write_and_new_work() {
    let mut workspace = workspace_fixture();
    assert!(can_create_candidate(&workspace));
    assert!(can_create_application(&workspace));
    workspace.purchases_present = true;
    assert!(!can_create_candidate(&workspace));
    assert!(!can_create_application(&workspace));
    workspace.candidate_new_work = true;
    assert!(can_create_candidate(&workspace));
    assert!(!can_create_application(&workspace));
    workspace.application_new_work = true;
    assert!(can_create_application(&workspace));
    workspace.can_write = Some(false);
    assert!(!can_create_candidate(&workspace));
    assert!(!can_create_application(&workspace));
    workspace.can_write = None;
    assert!(!can_create_candidate(&workspace));
    let workspace = workspace_fixture();
    assert!(application_create_ok(&workspace, "req1", "cand1", "user-1"));
    assert!(!application_create_ok(&workspace, "req2", "cand1", "user-1"));
    assert!(!application_create_ok(&workspace, "req1", "cand2", "user-1"));
    assert!(!application_create_ok(&workspace, "req1", "cand1", "gone"));
    let mut expired_workspace = workspace_fixture();
    expired_workspace.candidates[0].retention_until = "1970-01-01".to_owned();
    assert!(!application_create_ok(
        &expired_workspace,
        "req1",
        "cand1",
        "user-1"
    ));
    let mut unversioned_workspace = workspace_fixture();
    unversioned_workspace.candidates[0].version = 0;
    assert!(!application_create_ok(
        &unversioned_workspace,
        "req1",
        "cand1",
        "user-1"
    ));
    assert!(candidate_draft_ok(
        "Jane Doe",
        "jane@example.test",
        "",
        "Consented at the careers fair.",
        "2028-01-01"
    ));
    assert!(!candidate_draft_ok(
        "Jane Doe",
        "jane@example",
        "",
        "Consented at the careers fair.",
        "2028-01-01"
    ));
    assert!(!candidate_draft_ok(
        "Jane Doe",
        "jane@example.test",
        "",
        "ab",
        "2028-01-01"
    ));
    assert!(!candidate_draft_ok(
        "Jane Doe",
        "jane@example.test",
        "",
        "Consented at the careers fair.",
        "2028-02-30"
    ));
    assert!(!candidate_draft_ok(
        "Jane Doe",
        "jane@example.test",
        "",
        "Consented at the careers fair.",
        "1970-01-01"
    ));
}

#[test]
fn http_get_workspace_request_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"requisitions":[{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open","version":2}],"candidates":[{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":null,"retention_until":"2028-01-01","status":"active","version":1,"updated_at":5}],"applications":[],"people":[{"id":"user-1","name":"Recruiter One"}],"actorId":"user-1","canReview":true,"canWrite":true,"purchases":{"recruit.candidates":{"newWork":true,"settleExisting":false,"history":true,"revision":"r1"},"recruit.applications":{"newWork":false,"settleExisting":true,"history":true,"revision":"r2"}}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let workspace = run(port.get_workspace()).expect("workspace");
    assert_eq!(workspace.requisitions.len(), 1);
    assert_eq!(workspace.candidates.len(), 1);
    assert_eq!(workspace.candidates[0].name, "Jane Doe");
    assert_eq!(workspace.people.len(), 1);
    assert_eq!(workspace.can_write, Some(true));
    assert!(workspace.purchases_present);
    assert!(workspace.candidate_new_work);
    assert!(!workspace.application_new_work);
    assert!(can_create_candidate(&workspace));
    assert!(!can_create_application(&workspace));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/workspace"
    );
}

#[test]
fn http_create_candidate_request_shape_and_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"talent-candidate-rec-candidate-test1","status":"active","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.create_candidate(
        "Jane Doe",
        "jane@example.test",
        Some("081-234-5678"),
        "Consented at the careers fair.",
        "2028-01-01",
        "rec-candidate-test1",
    ))
    .expect("candidate receipt");
    assert_eq!(receipt.id, "talent-candidate-rec-candidate-test1");
    assert_eq!(receipt.status, "active");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "), "{}", calls[0].0);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/candidates"
    );
    assert!(calls[0].0.contains(r#""legalName":"Jane Doe""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""email":"jane@example.test""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""phone":"081-234-5678""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""consentEvidence":"Consented at the careers fair.""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""retentionUntil":"2028-01-01""#), "{}", calls[0].0);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-candidate-test1")
    );
}

#[test]
fn http_create_candidate_receipt_and_local_validation() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"talent-candidate-other","status":"active","version":1},"context":{}}"#,
    ));
    let err = run(port.create_candidate(
        "Jane Doe",
        "jane@example.test",
        None,
        "Consented at the careers fair.",
        "2028-01-01",
        "rec-candidate-test1",
    ))
    .expect_err("wrong id receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed candidate receipt".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    for (name, email, consent, retention, key) in [
        ("J", "jane@example.test", "Consented at the fair.", "2028-01-01", "rec-candidate-test1"),
        ("Jane Doe", "jane@example", "Consented at the fair.", "2028-01-01", "rec-candidate-test1"),
        ("Jane Doe", "jane@example.test", "ab", "2028-01-01", "rec-candidate-test1"),
        ("Jane Doe", "jane@example.test", "Consented at the fair.", "2028-02-30", "rec-candidate-test1"),
        ("Jane Doe", "jane@example.test", "Consented at the fair.", "2028-01-01", "short"),
    ] {
        let err = run(port.create_candidate(name, email, None, consent, retention, key))
            .expect_err("invalid input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_application_request_shape_and_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"talent-application-rec-application-create-test1","status":"applied","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.create_application(
        "req1",
        2,
        "cand1",
        "user-1",
        "rec-application-create-test1",
    ))
    .expect("application receipt");
    assert_eq!(receipt.status, "applied");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "), "{}", calls[0].0);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/applications"
    );
    assert!(calls[0].0.contains(r#""requisitionId":"req1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""requisitionVersion":2"#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""candidateId":"cand1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""ownerId":"user-1""#), "{}", calls[0].0);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-application-create-test1")
    );
}

#[test]
fn http_create_application_receipt_and_local_validation() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"talent-application-rec-application-create-test1","status":"interview","version":1},"context":{}}"#,
    ));
    let err = run(port.create_application(
        "req1",
        2,
        "cand1",
        "user-1",
        "rec-application-create-test1",
    ))
    .expect_err("wrong status receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed application receipt".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    for (req, version, cand, owner, key) in [
        ("", 1, "cand1", "user-1", "rec-application-create-test1"),
        ("req1", 0, "cand1", "user-1", "rec-application-create-test1"),
        ("req1", 1, "", "user-1", "rec-application-create-test1"),
        ("req1", 1, "cand1", "", "rec-application-create-test1"),
        ("req1", 1, "cand1", "user-1", "short"),
    ] {
        let err = run(port.create_application(req, version, cand, owner, key))
            .expect_err("invalid input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
    }
    assert!(rec.calls().is_empty());
    let mock = Mock::sample();
    let err = run(mock.create_candidate(
        "Jane Doe",
        "jane@example.test",
        None,
        "Consented at the careers fair.",
        "2028-01-01",
        "rec-candidate-test1",
    ))
    .expect_err("mock without create support must stay unavailable");
    assert!(matches!(err, RecruitError::Unavailable(_)), "{err}");
}

fn assert_locks(error: &RecruitError) {
    assert!(retryable(error), "{error}");
    assert!(held_uncertain(true, Some(error)), "{error}");
    assert!(held_locked(true, false, Some(error)), "{error}");
    assert!(!held_uncertain(false, Some(error)), "{error}");
    assert!(!held_locked(false, false, Some(error)), "{error}");
}

fn assert_not_locks(error: &RecruitError) {
    assert!(!held_uncertain(true, Some(error)), "{error}");
    assert!(!held_locked(true, false, Some(error)), "{error}");
}

#[test]
fn http_create_requisition_success_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"talent-req-rec-requisition-create-test1","status":"draft","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.create_requisition(
        "  Engineer  ",
        3,
        "2027-01-15",
        "  Build the product team.  ",
        "rec-requisition-create-test1",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "talent-req-rec-requisition-create-test1");
    assert_eq!(receipt.status, "draft");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "), "{}", calls[0].0);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/requisitions"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-requisition-create-test1")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let body: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("body json");
    assert_eq!(body["jobTitle"], "Engineer");
    assert_eq!(body["openings"], 3);
    assert_eq!(body["targetStartDate"], "2027-01-15");
    assert_eq!(body["description"], "Build the product team.");
}

#[test]
fn http_create_requisition_validation_and_forbidden() {
    let rec = Rec::new(
        422,
        r#"{"error":{"code":"TALENT_VALIDATION","message":"Openings are required in this workspace."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_requisition(
        "Engineer",
        3,
        "2027-01-15",
        "Build the product team.",
        "rec-requisition-create-test1",
    ))
    .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Openings are required in this workspace.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"TALENT_PERMISSION_REQUIRED","message":"No write authority"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_requisition(
        "Engineer",
        3,
        "2027-01-15",
        "Build the product team.",
        "rec-requisition-create-test1",
    ))
    .expect_err("forbidden create must fail");
    assert_eq!(err, RecruitError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    for (title, openings, starts, description, key) in [
        ("E", 3, "2027-01-15", "Build the product team.", "rec-requisition-create-test1"),
        ("Engineer", 0, "2027-01-15", "Build the product team.", "rec-requisition-create-test1"),
        ("Engineer", 3, "2027-02-30", "Build the product team.", "rec-requisition-create-test1"),
        ("Engineer", 3, "2027-01-15", "ab", "rec-requisition-create-test1"),
        ("Engineer", 3, "2027-01-15", "Build the product team.", "short"),
    ] {
        let err = run(port.create_requisition(title, openings, starts, description, key))
            .expect_err("invalid input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
        assert_not_locks(&err);
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_requisition_unknown_result_locks_held_draft() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_requisition(
        "Engineer",
        3,
        "2027-01-15",
        "Build the product team.",
        "rec-requisition-create-test1",
    ))
    .expect_err("transport failure must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "), "{}", calls[0].0);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-requisition-create-test1")
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"talent-req-rec-requisition-create-test1","status":"approved","version":1},"context":{}}"#,
    ));
    let err = run(port.create_requisition(
        "Engineer",
        3,
        "2027-01-15",
        "Build the product team.",
        "rec-requisition-create-test1",
    ))
    .expect_err("malformed receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed requisition receipt".to_owned())
    );
    assert_locks(&err);
}

#[test]
fn http_change_application_success_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"app1","status":"interview","version":3},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.change_application(
        "app1",
        ApplicationAction::Interview,
        2,
        "  Panel scheduled for Tuesday  ",
        None,
        Some((1_800_003_600_000, 1_800_007_200_000)),
        "applied",
        "rec-application-change-test1",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "app1");
    assert_eq!(receipt.status, "interview");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/applications/app1"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-application-change-test1")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let body: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("body json");
    assert_eq!(body["action"], "interview");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["reason"], "Panel scheduled for Tuesday");
    assert_eq!(body["interviewStartsAt"], 1_800_003_600_000_i64);
    assert_eq!(body["interviewEndsAt"], 1_800_007_200_000_i64);
    assert_eq!(body.get("ownerId"), None);
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"app1","status":"interview","version":3},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.change_application(
        "app1",
        ApplicationAction::Reassign,
        2,
        "Owner is unavailable this week",
        Some("user-2"),
        None,
        "interview",
        "rec-application-reassign-test1",
    ))
    .expect("reassign receipt");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"reassign""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""ownerId":"user-2""#), "{}", calls[0].0);
}

#[test]
fn http_reschedule_application_success_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"app1","status":"interview","version":4},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.change_application(
        "app1",
        ApplicationAction::Reschedule,
        3,
        "Panel moved to Thursday",
        None,
        Some((1_800_003_600_000, 1_800_007_200_000)),
        "interview",
        "rec-application-reschedule-t1",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "app1");
    assert_eq!(receipt.status, "interview");
    assert_eq!(receipt.version, 4);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""action":"reschedule""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""interviewStartsAt":1800003600000"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""interviewEndsAt":1800007200000"#),
        "{}",
        calls[0].0
    );
}

#[test]
fn http_change_application_validation_and_forbidden() {
    let rec = Rec::new(
        422,
        r#"{"error":{"code":"TALENT_VALIDATION","message":"Give a reason of at least 3 characters."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_application(
        "app1",
        ApplicationAction::Interview,
        2,
        "Panel scheduled for Tuesday",
        None,
        Some((1_800_003_600_000, 1_800_007_200_000)),
        "applied",
        "rec-application-change-test1",
    ))
    .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Give a reason of at least 3 characters.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No write authority"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_application(
        "app1",
        ApplicationAction::Interview,
        2,
        "Panel scheduled for Tuesday",
        None,
        Some((1_800_003_600_000, 1_800_007_200_000)),
        "applied",
        "rec-application-change-test1",
    ))
    .expect_err("forbidden change must fail");
    assert_eq!(err, RecruitError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    for (id, action, version, reason, owner, schedule, key) in [
        ("app1", ApplicationAction::Interview, 0, "Panel scheduled", None, Some((1_800_003_600_000, 1_800_007_200_000)), "rec-application-change-test1"),
        ("app1", ApplicationAction::Interview, 2, "no", None, Some((1_800_003_600_000, 1_800_007_200_000)), "rec-application-change-test1"),
        ("app1", ApplicationAction::Reassign, 2, "Owner is unavailable", None, None, "rec-application-change-test1"),
        ("app1", ApplicationAction::Interview, 2, "Panel scheduled", Some("user-2"), Some((1_800_003_600_000, 1_800_007_200_000)), "rec-application-change-test1"),
        ("", ApplicationAction::Interview, 2, "Panel scheduled", None, Some((1_800_003_600_000, 1_800_007_200_000)), "rec-application-change-test1"),
        ("app1", ApplicationAction::Interview, 2, "Panel scheduled", None, Some((1_800_003_600_000, 1_800_007_200_000)), "short"),
    ] {
        let err = run(port.change_application(id, action, version, reason, owner, schedule, "applied", key))
            .expect_err("invalid input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
        assert_not_locks(&err);
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_change_application_unknown_result_locks_held_draft() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_application(
        "app1",
        ApplicationAction::Interview,
        2,
        "Panel scheduled for Tuesday",
        None,
        Some((1_800_003_600_000, 1_800_007_200_000)),
        "applied",
        "rec-application-change-test1",
    ))
    .expect_err("transport failure must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-application-change-test1")
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"app1","status":"interview","version":9},"context":{}}"#,
    ));
    let err = run(port.change_application(
        "app1",
        ApplicationAction::Interview,
        2,
        "Panel scheduled for Tuesday",
        None,
        Some((1_800_003_600_000, 1_800_007_200_000)),
        "applied",
        "rec-application-change-test1",
    ))
    .expect_err("malformed receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed application receipt".to_owned())
    );
    assert_locks(&err);
}

#[test]
fn http_change_application_receipt_rejects_illegal_source_status() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"app1","status":"selected","version":3},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_application(
        "app1",
        ApplicationAction::Select,
        2,
        "Panel selected the candidate",
        None,
        None,
        "applied",
        "rec-application-change-test1",
    ))
    .expect_err("receipt from an illegal source status must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed application receipt".to_owned())
    );
    assert_locks(&err);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_create_proposal_success_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"talent-proposal-rec-proposal-create-test1","status":"submitted","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.create_proposal(
        "app1",
        4,
        Recommendation::Hire,
        8750,
        "  Strong interview evidence  ",
        "rec-proposal-create-test1",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "talent-proposal-rec-proposal-create-test1");
    assert_eq!(receipt.status, "submitted");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/proposals"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-proposal-create-test1")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let body: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("body json");
    assert_eq!(body["applicationId"], "app1");
    assert_eq!(body["applicationVersion"], 4);
    assert_eq!(body["recommendation"], "hire");
    assert_eq!(body["scoreBps"], 8750);
    assert_eq!(body["evidence"], "Strong interview evidence");
}

#[test]
fn http_create_proposal_validation_and_forbidden() {
    let rec = Rec::new(
        422,
        r#"{"error":{"code":"TALENT_VALIDATION","message":"Give a score between 0 and 10000."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_proposal(
        "app1",
        4,
        Recommendation::Hire,
        8750,
        "Strong interview evidence",
        "rec-proposal-create-test1",
    ))
    .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Give a score between 0 and 10000.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No write authority"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_proposal(
        "app1",
        4,
        Recommendation::Hire,
        8750,
        "Strong interview evidence",
        "rec-proposal-create-test1",
    ))
    .expect_err("forbidden create must fail");
    assert_eq!(err, RecruitError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    for (app, version, score, evidence, key) in [
        ("app1", 0, 8750, "Strong interview evidence", "rec-proposal-create-test1"),
        ("app1", 4, 10001, "Strong interview evidence", "rec-proposal-create-test1"),
        ("app1", 4, -1, "Strong interview evidence", "rec-proposal-create-test1"),
        ("app1", 4, 8750, "ab", "rec-proposal-create-test1"),
        ("", 4, 8750, "Strong interview evidence", "rec-proposal-create-test1"),
        ("app1", 4, 8750, "Strong interview evidence", "short"),
    ] {
        let err = run(port.create_proposal(app, version, Recommendation::Hire, score, evidence, key))
            .expect_err("invalid input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
        assert_not_locks(&err);
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_proposal_unknown_result_locks_held_draft() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_proposal(
        "app1",
        4,
        Recommendation::Hire,
        8750,
        "Strong interview evidence",
        "rec-proposal-create-test1",
    ))
    .expect_err("transport failure must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-proposal-create-test1")
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"talent-proposal-rec-proposal-create-test1","status":"accepted","version":1},"context":{}}"#,
    ));
    let err = run(port.create_proposal(
        "app1",
        4,
        Recommendation::Hire,
        8750,
        "Strong interview evidence",
        "rec-proposal-create-test1",
    ))
    .expect_err("malformed receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed proposal receipt".to_owned())
    );
    assert_locks(&err);
}

#[test]
fn http_change_proposal_success_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"talent-proposal-1","status":"accepted","version":3},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.change_proposal(
        "talent-proposal-1",
        ProposalAction::Accept,
        2,
        "  Evidence reviewed and accepted  ",
        "rec-proposal-change-test1",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "talent-proposal-1");
    assert_eq!(receipt.status, "accepted");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/proposals/talent-proposal-1"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-proposal-change-test1")
    );
    let body: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("body json");
    assert_eq!(body["action"], "accept-proposal");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["reason"], "Evidence reviewed and accepted");
}

#[test]
fn http_change_proposal_validation_and_forbidden() {
    let rec = Rec::new(
        400,
        r#"{"error":{"code":"TALENT_VALIDATION","message":"Give a reason of at least 3 characters."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_proposal(
        "talent-proposal-1",
        ProposalAction::Reject,
        2,
        "Evidence reviewed and accepted",
        "rec-proposal-change-test1",
    ))
    .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Give a reason of at least 3 characters.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No write authority"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_proposal(
        "talent-proposal-1",
        ProposalAction::Reject,
        2,
        "Evidence reviewed and accepted",
        "rec-proposal-change-test1",
    ))
    .expect_err("forbidden change must fail");
    assert_eq!(err, RecruitError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    for (id, version, reason, key) in [
        ("talent-proposal-1", 0, "Evidence reviewed", "rec-proposal-change-test1"),
        ("talent-proposal-1", 2, "no", "rec-proposal-change-test1"),
        ("", 2, "Evidence reviewed", "rec-proposal-change-test1"),
        ("talent-proposal-1", 2, "Evidence reviewed", "short"),
    ] {
        let err = run(port.change_proposal(id, ProposalAction::Accept, version, reason, key))
            .expect_err("invalid input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
        assert_not_locks(&err);
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_change_proposal_unknown_result_locks_held_draft() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_proposal(
        "talent-proposal-1",
        ProposalAction::Accept,
        2,
        "Evidence reviewed and accepted",
        "rec-proposal-change-test1",
    ))
    .expect_err("transport failure must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-proposal-change-test1")
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"talent-proposal-1","status":"accepted","version":9},"context":{}}"#,
    ));
    let err = run(port.change_proposal(
        "talent-proposal-1",
        ProposalAction::Accept,
        2,
        "Evidence reviewed and accepted",
        "rec-proposal-change-test1",
    ))
    .expect_err("malformed receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed proposal receipt".to_owned())
    );
    assert_locks(&err);
}

#[test]
fn http_create_offer_success_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"talent-offer-rec-offer-create-test1","status":"draft","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.create_offer(
        "app1",
        4,
        "thb",
        "45000.50",
        "2026-11-25",
        "2026-12-01",
        "  Twelve-month contract  ",
        "rec-offer-create-test1",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "talent-offer-rec-offer-create-test1");
    assert_eq!(receipt.status, "draft");
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.handoff_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/offers"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-offer-create-test1")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let body: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("body json");
    assert_eq!(body["applicationId"], "app1");
    assert_eq!(body["applicationVersion"], 4);
    assert_eq!(body["currency"], "THB");
    assert_eq!(body["baseAmount"], "45000.50");
    assert_eq!(body["startDate"], "2026-11-25");
    assert_eq!(body["expiresOn"], "2026-12-01");
    assert_eq!(body["terms"], "Twelve-month contract");
}

#[test]
fn http_create_offer_validation_and_forbidden() {
    let rec = Rec::new(
        422,
        r#"{"error":{"code":"TALENT_VALIDATION","message":"Offer expiry must not precede the start date."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_offer(
        "app1",
        4,
        "THB",
        "45000.50",
        "2026-11-25",
        "2026-12-01",
        "Twelve-month contract",
        "rec-offer-create-test1",
    ))
    .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Offer expiry must not precede the start date.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No write authority"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_offer(
        "app1",
        4,
        "THB",
        "45000.50",
        "2026-11-25",
        "2026-12-01",
        "Twelve-month contract",
        "rec-offer-create-test1",
    ))
    .expect_err("forbidden create must fail");
    assert_eq!(err, RecruitError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    for (app, version, currency, amount, start, expires, terms, key) in [
        ("app1", 0, "THB", "45000.50", "2026-11-25", "2026-12-01", "Twelve-month contract", "rec-offer-create-test1"),
        ("app1", 4, "TH", "45000.50", "2026-11-25", "2026-12-01", "Twelve-month contract", "rec-offer-create-test1"),
        ("app1", 4, "THB", "45,000", "2026-11-25", "2026-12-01", "Twelve-month contract", "rec-offer-create-test1"),
        ("app1", 4, "THB", "45000.505", "2026-11-25", "2026-12-01", "Twelve-month contract", "rec-offer-create-test1"),
        ("app1", 4, "THB", "45000.50", "2026-02-30", "2026-12-01", "Twelve-month contract", "rec-offer-create-test1"),
        ("app1", 4, "THB", "45000.50", "2026-12-01", "2026-11-25", "Twelve-month contract", "rec-offer-create-test1"),
        ("app1", 4, "THB", "45000.50", "2026-11-25", "2026-12-01", "ab", "rec-offer-create-test1"),
        ("", 4, "THB", "45000.50", "2026-11-25", "2026-12-01", "Twelve-month contract", "rec-offer-create-test1"),
        ("app1", 4, "THB", "45000.50", "2026-11-25", "2026-12-01", "Twelve-month contract", "short"),
    ] {
        let err = run(port.create_offer(app, version, currency, amount, start, expires, terms, key))
            .expect_err("invalid input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
        assert_not_locks(&err);
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_offer_unknown_result_locks_held_draft() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_offer(
        "app1",
        4,
        "THB",
        "45000.50",
        "2026-11-25",
        "2026-12-01",
        "Twelve-month contract",
        "rec-offer-create-test1",
    ))
    .expect_err("transport failure must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-offer-create-test1")
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"talent-offer-rec-offer-create-test1","status":"draft","version":1,"handoffId":"talent-hire-1"},"context":{}}"#,
    ));
    let err = run(port.create_offer(
        "app1",
        4,
        "THB",
        "45000.50",
        "2026-11-25",
        "2026-12-01",
        "Twelve-month contract",
        "rec-offer-create-test1",
    ))
    .expect_err("malformed receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed offer receipt".to_owned())
    );
    assert_locks(&err);
}

#[test]
fn http_change_offer_success_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"talent-offer-1","status":"approved","version":2},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.change_offer(
        "talent-offer-1",
        OfferAction::Approve,
        1,
        "  Terms reviewed and approved  ",
        None,
        "rec-offer-change-test1",
    ))
    .expect("receipt");
    assert_eq!(receipt.id, "talent-offer-1");
    assert_eq!(receipt.status, "approved");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.handoff_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/offers/talent-offer-1"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-offer-change-test1")
    );
    let body: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("body json");
    assert_eq!(body["action"], "approve-offer");
    assert_eq!(body["expectedVersion"], 1);
    assert_eq!(body["reason"], "Terms reviewed and approved");
    assert_eq!(body.get("acceptanceEvidence"), None);
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"talent-offer-1","status":"accepted","version":5,"handoffId":"talent-hire-1"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.change_offer(
        "talent-offer-1",
        OfferAction::Accept,
        4,
        "Candidate accepted the offer",
        Some("  Signed offer returned  "),
        "rec-offer-accept-test1",
    ))
    .expect("accept receipt");
    assert_eq!(receipt.status, "accepted");
    assert_eq!(receipt.version, 5);
    assert_eq!(receipt.handoff_id.as_deref(), Some("talent-hire-1"));
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""action":"accept-offer""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""acceptanceEvidence":"Signed offer returned""#),
        "{}",
        calls[0].0
    );
}

#[test]
fn http_change_offer_validation_and_forbidden() {
    let rec = Rec::new(
        422,
        r#"{"error":{"code":"TALENT_VALIDATION","message":"Record candidate acceptance evidence."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_offer(
        "talent-offer-1",
        OfferAction::Accept,
        4,
        "Candidate accepted the offer",
        Some("Signed offer returned"),
        "rec-offer-change-test1",
    ))
    .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Record candidate acceptance evidence.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No write authority"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_offer(
        "talent-offer-1",
        OfferAction::Approve,
        1,
        "Terms reviewed and approved",
        None,
        "rec-offer-change-test1",
    ))
    .expect_err("forbidden change must fail");
    assert_eq!(err, RecruitError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    for (id, action, version, reason, evidence, key) in [
        ("talent-offer-1", OfferAction::Approve, 0, "Terms reviewed", None, "rec-offer-change-test1"),
        ("talent-offer-1", OfferAction::Approve, 1, "no", None, "rec-offer-change-test1"),
        ("talent-offer-1", OfferAction::Accept, 4, "Candidate accepted", None, "rec-offer-change-test1"),
        ("talent-offer-1", OfferAction::Accept, 4, "Candidate accepted", Some("ab"), "rec-offer-change-test1"),
        ("talent-offer-1", OfferAction::Approve, 1, "Terms reviewed", Some("Signed offer returned"), "rec-offer-change-test1"),
        ("", OfferAction::Approve, 1, "Terms reviewed", None, "rec-offer-change-test1"),
        ("talent-offer-1", OfferAction::Approve, 1, "Terms reviewed", None, "short"),
    ] {
        let err = run(port.change_offer(id, action, version, reason, evidence, key))
            .expect_err("invalid input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
        assert_not_locks(&err);
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_change_offer_unknown_result_locks_held_draft() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_offer(
        "talent-offer-1",
        OfferAction::Approve,
        1,
        "Terms reviewed and approved",
        None,
        "rec-offer-change-test1",
    ))
    .expect_err("transport failure must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-offer-change-test1")
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"talent-offer-1","status":"accepted","version":5},"context":{}}"#,
    ));
    let err = run(port.change_offer(
        "talent-offer-1",
        OfferAction::Accept,
        4,
        "Candidate accepted the offer",
        Some("Signed offer returned"),
        "rec-offer-change-test1",
    ))
    .expect_err("malformed receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed offer receipt".to_owned())
    );
    assert_locks(&err);
}

#[test]
fn http_change_requisition_validation_and_forbidden() {
    let rec = Rec::new(
        422,
        r#"{"error":{"code":"TALENT_VALIDATION","message":"Give a reason of at least 3 characters."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_requisition(
        "req1",
        RequisitionAction::Approve,
        2,
        "Independent review complete",
        "rec-requisition-change-test1",
    ))
    .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Give a reason of at least 3 characters.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"TALENT_PERMISSION_REQUIRED","message":"No write authority"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_requisition(
        "req1",
        RequisitionAction::Approve,
        2,
        "Independent review complete",
        "rec-requisition-change-test1",
    ))
    .expect_err("forbidden change must fail");
    assert_eq!(err, RecruitError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some("rec-requisition-change-test1")
    );
}

#[test]
fn http_change_requisition_unknown_result_locks_held_draft() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_requisition(
        "req1",
        RequisitionAction::Approve,
        2,
        "Independent review complete",
        "rec-requisition-change-test1",
    ))
    .expect_err("transport failure must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"req1","status":"open","version":3},"context":{}}"#,
    ));
    let err = run(port.change_requisition(
        "req1",
        RequisitionAction::Approve,
        2,
        "Independent review complete",
        "rec-requisition-change-test1",
    ))
    .expect_err("malformed receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed requisition receipt".to_owned())
    );
    assert_locks(&err);
}

#[test]
fn http_change_candidate_privacy_validation_and_forbidden() {
    let rec = Rec::new(
        422,
        r#"{"error":{"code":"CANDIDATE_PRIVACY_VALIDATION","message":"Give a privacy decision reason of at least 8 characters."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_candidate_privacy(
        "cand1",
        PrivacyAction::Withdraw,
        3,
        "Candidate withdrew consent",
        "rec-privacy-change-test1",
    ))
    .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid(
            "Give a privacy decision reason of at least 8 characters.".to_owned()
        )
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"CANDIDATE_PRIVACY_FORBIDDEN","message":"Choose a current Company privacy work role."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_candidate_privacy(
        "cand1",
        PrivacyAction::Withdraw,
        3,
        "Candidate withdrew consent",
        "rec-privacy-change-test1",
    ))
    .expect_err("forbidden change must fail");
    assert_eq!(err, RecruitError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some("rec-privacy-change-test1")
    );
}

#[test]
fn http_change_candidate_privacy_unknown_result_locks_held_draft() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_candidate_privacy(
        "cand1",
        PrivacyAction::Withdraw,
        3,
        "Candidate withdrew consent",
        "rec-privacy-change-test1",
    ))
    .expect_err("transport failure must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"cand1","status":"active","version":4,"privacyHold":true},"context":{}}"#,
    ));
    let err = run(port.change_candidate_privacy(
        "cand1",
        PrivacyAction::Withdraw,
        3,
        "Candidate withdrew consent",
        "rec-privacy-change-test1",
    ))
    .expect_err("malformed receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed candidate privacy receipt".to_owned())
    );
    assert_locks(&err);
}

#[test]
fn http_create_candidate_validation_and_forbidden() {
    let rec = Rec::new(
        422,
        r#"{"error":{"code":"CANDIDATE_VALIDATION","message":"Give a valid candidate email address."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_candidate(
        "Jane Doe",
        "jane@example.test",
        None,
        "Consented at the careers fair.",
        "2028-01-01",
        "rec-candidate-test1",
    ))
    .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Give a valid candidate email address.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No write authority"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_candidate(
        "Jane Doe",
        "jane@example.test",
        None,
        "Consented at the careers fair.",
        "2028-01-01",
        "rec-candidate-test1",
    ))
    .expect_err("forbidden create must fail");
    assert_eq!(err, RecruitError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some("rec-candidate-test1")
    );
}

#[test]
fn http_create_candidate_unknown_result_locks_held_draft() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_candidate(
        "Jane Doe",
        "jane@example.test",
        None,
        "Consented at the careers fair.",
        "2028-01-01",
        "rec-candidate-test1",
    ))
    .expect_err("transport failure must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"talent-candidate-other","status":"active","version":1},"context":{}}"#,
    ));
    let err = run(port.create_candidate(
        "Jane Doe",
        "jane@example.test",
        None,
        "Consented at the careers fair.",
        "2028-01-01",
        "rec-candidate-test1",
    ))
    .expect_err("malformed receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed candidate receipt".to_owned())
    );
    assert_locks(&err);
}

#[test]
fn http_create_application_validation_and_forbidden() {
    let rec = Rec::new(
        422,
        r#"{"error":{"code":"TALENT_VALIDATION","message":"Refresh the requisition before continuing."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_application(
        "req1",
        2,
        "cand1",
        "user-1",
        "rec-application-create-test1",
    ))
    .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Refresh the requisition before continuing.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No write authority"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_application(
        "req1",
        2,
        "cand1",
        "user-1",
        "rec-application-create-test1",
    ))
    .expect_err("forbidden create must fail");
    assert_eq!(err, RecruitError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some("rec-application-create-test1")
    );
}

#[test]
fn http_create_application_unknown_result_locks_held_draft() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_application(
        "req1",
        2,
        "cand1",
        "user-1",
        "rec-application-create-test1",
    ))
    .expect_err("transport failure must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"talent-application-rec-application-create-test1","status":"interview","version":1},"context":{}}"#,
    ));
    let err = run(port.create_application(
        "req1",
        2,
        "cand1",
        "user-1",
        "rec-application-create-test1",
    ))
    .expect_err("malformed receipt must fail");
    assert_eq!(
        err,
        RecruitError::Unavailable("malformed application receipt".to_owned())
    );
    assert_locks(&err);
}

#[test]
fn mock_candidate_by_id_read() {
    let mock = Mock::sample();
    let got = run(mock.get_candidate("cand1")).expect("candidate read");
    let candidate = got.expect("candidate present");
    assert_eq!(candidate.name, "Jane Doe");
    assert_eq!(candidate.email, "jane@example.test");
    assert_eq!(candidate.phone.as_deref(), Some("081-555-0100"));
    assert_eq!(candidate.retention_until, "2028-01-01");
    assert_eq!(candidate.status, "active");
    assert_eq!(candidate.version, 3);
    assert_eq!(candidate.updated_at, 5);
    assert_eq!(run(mock.get_candidate("gone")).expect("missing read"), None);
    let denied = Mock {
        fail: Some(RecruitError::Unauthorized),
        ..Mock::sample()
    };
    assert_eq!(
        run(denied.get_candidate("cand1")).expect_err("denied candidate must fail"),
        RecruitError::Unauthorized
    );
}

#[test]
fn http_get_candidate_request_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"requisitions":[],"candidates":[{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":"081-555-0100","retention_until":"2028-01-01","status":"active","version":3,"updated_at":5},{"id":"cand2","legal_name":"John Smith","email":"john@example.test","phone":null,"retention_until":"2029-01-01","status":"withdrawn","version":1,"updated_at":6}],"applications":[],"people":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_candidate("cand1")).expect("candidate read");
    let candidate = got.expect("candidate present");
    assert_eq!(candidate.id, "cand1");
    assert_eq!(candidate.name, "Jane Doe");
    assert_eq!(candidate.email, "jane@example.test");
    assert_eq!(candidate.phone.as_deref(), Some("081-555-0100"));
    assert_eq!(candidate.retention_until, "2028-01-01");
    assert_eq!(candidate.status, "active");
    assert_eq!(candidate.version, 3);
    assert_eq!(candidate.updated_at, 5);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/workspace"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_candidate_absent_is_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"requisitions":[],"candidates":[{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":null,"retention_until":"2028-01-01","status":"active","version":3,"updated_at":5}],"applications":[],"people":[]},"context":{}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.get_candidate("other-holding-candidate")).expect("missing candidate"),
        None
    );
}

#[test]
fn http_get_candidate_denied_and_transport_are_errors() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
    ));
    assert_eq!(
        run(port.get_candidate("cand1")).expect_err("denied candidate must fail"),
        RecruitError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_candidate("cand1")).expect_err("transport candidate must fail"),
        RecruitError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_get_candidate_malformed_payloads_are_unavailable() {
    let rows = [
        r#"{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":null,"retention_until":"2028-01-01","status":"pending","version":3,"updated_at":5}"#,
        r#"{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":null,"retention_until":"2028-01-01","status":"active","version":0,"updated_at":5}"#,
        r#"{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":null,"retention_until":"2028-01-01","status":"active","version":3,"updated_at":-1}"#,
        r#"{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":null,"retention_until":"2028-02-30","status":"active","version":3,"updated_at":5}"#,
        r#"{"id":"cand1","legal_name":"Jane Doe","email":"","phone":null,"retention_until":"2028-01-01","status":"active","version":3,"updated_at":5}"#,
        r#"{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":"","retention_until":"2028-01-01","status":"active","version":3,"updated_at":5}"#,
        r#"{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":42,"retention_until":"2028-01-01","status":"active","version":3,"updated_at":5}"#,
        r#"{"id":"cand1","email":"jane@example.test","phone":null,"retention_until":"2028-01-01","status":"active","version":3,"updated_at":5}"#,
    ];
    for row in rows {
        let body = format!(
            r#"{{"data":{{"requisitions":[],"candidates":[{row}],"applications":[],"people":[]}},"context":{{}}}}"#
        );
        let port = http(Rec::new(200, &body));
        let err = run(port.get_candidate("cand1")).expect_err("malformed candidate must fail");
        assert!(
            matches!(err, RecruitError::Unavailable(_)),
            "malformed row {row} gave {err:?}"
        );
    }
}

#[test]
fn http_get_candidate_validation_stays_local() {
    let rec = Rec::new(200, r#"{"data":{},"context":{}}"#);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_candidate("")).expect_err("empty candidate id must fail"),
        RecruitError::Invalid("candidate id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn candidate_record_section_gates() {
    assert!(candidate_record_section_ok(""));
    assert!(candidate_record_section_ok("overview"));
    assert!(!candidate_record_section_ok("history"));
    assert!(!candidate_record_section_ok("documents"));
    assert!(!candidate_record_section_ok("Overview"));
    assert!(!candidate_record_section_ok(" overview"));
}

#[test]
fn mock_requisition_detail_read() {
    let mock = Mock::sample();
    let got = run(mock.get_requisition_detail("req2")).expect("detail read");
    let detail = got.expect("detail present");
    assert_eq!(detail.requisition.id, "req2");
    assert_eq!(detail.requisition.title, "Designer");
    assert_eq!(detail.requisition.state, "draft");
    assert_eq!(detail.requisition.version, 1);
    assert_eq!(detail.events.len(), 1);
    assert_eq!(detail.events[0].version, 1);
    assert_eq!(detail.events[0].action, "create");
    assert_eq!(detail.events[0].actor_id, "user-1");
    assert_eq!(detail.events[0].reason, "Headcount opened");
    assert_eq!(detail.events[0].status, "draft");
    assert_eq!(detail.events[0].created_at, 10);
    assert_eq!(
        run(mock.get_requisition_detail("gone")).expect("missing detail"),
        None
    );
    let denied = Mock {
        fail: Some(RecruitError::Unauthorized),
        ..Mock::sample()
    };
    assert_eq!(
        run(denied.get_requisition_detail("req2")).expect_err("denied detail must fail"),
        RecruitError::Unauthorized
    );
}

#[test]
fn http_get_requisition_detail_request_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"requisition":{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open","version":2,"created_by":"user-1","canClose":true},"events":[{"version":1,"action":"create","actor_id":"user-1","reason":"Headcount opened","status":"draft","created_at":10},{"version":2,"action":"approve","actor_id":"user-2","reason":"Independent review complete","status":"approved","created_at":20}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_requisition_detail("req1")).expect("detail read");
    let detail = got.expect("detail present");
    assert_eq!(detail.requisition.title, "Engineer");
    assert_eq!(detail.requisition.state, "open");
    assert_eq!(detail.requisition.can_close, Some(true));
    assert_eq!(detail.events.len(), 2);
    assert_eq!(detail.events[0].action, "create");
    assert_eq!(detail.events[1].action, "approve");
    assert_eq!(detail.events[1].actor_id, "user-2");
    assert_eq!(detail.events[1].status, "approved");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/requisitions/req1"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_requisition_detail_not_found_and_denied() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"TALENT_REQUISITION_NOT_FOUND","message":"Requisition not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.get_requisition_detail("req9")).expect("missing detail"),
        None
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
    ));
    assert_eq!(
        run(port.get_requisition_detail("req1")).expect_err("denied detail must fail"),
        RecruitError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_requisition_detail("req1")).expect_err("transport detail must fail"),
        RecruitError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_get_requisition_detail_malformed_payloads_are_unavailable() {
    let requisition = r#"{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open","version":2}"#;
    let bodies = [
        format!(r#"{{"data":{{"requisition":{requisition}}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"requisition":{requisition},"events":{{}}}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"requisition":{requisition},"events":[{{"version":0,"action":"create","actor_id":"user-1","reason":"Headcount opened","status":"draft","created_at":10}}]}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"requisition":{requisition},"events":[{{"version":1,"action":"create","actor_id":"user-1","reason":"Headcount opened","status":"draft","created_at":10}},{{"version":1,"action":"approve","actor_id":"user-2","reason":"Independent review complete","status":"approved","created_at":20}}]}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"requisition":{requisition},"events":[{{"version":1,"action":"  ","actor_id":"user-1","reason":"Headcount opened","status":"draft","created_at":10}}]}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"requisition":{requisition},"events":[{{"version":1,"action":"create","actor_id":"","reason":"Headcount opened","status":"draft","created_at":10}}]}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"requisition":{requisition},"events":[{{"version":1,"action":"create","actor_id":"user-1","reason":" ","status":"draft","created_at":10}}]}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"requisition":{requisition},"events":[{{"version":1,"action":"create","actor_id":"user-1","reason":"Headcount opened","status":"","created_at":10}}]}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"requisition":{requisition},"events":[{{"version":1,"action":"create","actor_id":"user-1","reason":"Headcount opened","status":"draft","created_at":-1}}]}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"requisition":{{"id":"other","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open","version":2}},"events":[]}},"context":{{}}}}"#),
    ];
    for body in bodies {
        let port = http(Rec::new(200, &body));
        let err = run(port.get_requisition_detail("req1"))
            .expect_err("malformed detail must fail");
        assert!(
            matches!(err, RecruitError::Unavailable(_)),
            "malformed body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_get_requisition_detail_validation_stays_local() {
    let rec = Rec::new(200, r#"{"data":{},"context":{}}"#);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_requisition_detail("")).expect_err("empty requisition id must fail"),
        RecruitError::Invalid("requisition id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_change_requisition_replay_same_key_same_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"req1","status":"approved","version":3},"context":{}}"#,
    );
    let port = http(rec.clone());
    for _ in 0..2 {
        let receipt = run(port.change_requisition(
            "req1",
            RequisitionAction::Approve,
            2,
            "Independent review complete",
            "rec-requisition-change-test1",
        ))
        .expect("receipt");
        assert_eq!(receipt.id, "req1");
        assert_eq!(receipt.status, "approved");
        assert_eq!(receipt.version, 3);
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some("rec-requisition-change-test1")
    );
}

#[test]
fn requisition_record_section_gates() {
    assert!(requisition_record_section_ok(""));
    assert!(requisition_record_section_ok("overview"));
    assert!(!requisition_record_section_ok("history"));
    assert!(!requisition_record_section_ok("documents"));
    assert!(!requisition_record_section_ok("Overview"));
    assert!(!requisition_record_section_ok(" overview"));
}

#[test]
fn requisition_event_line_follows_owner_facts() {
    let event = RequisitionEvent {
        version: 2,
        action: "approve".to_owned(),
        actor_id: "user-2".to_owned(),
        reason: "Independent review complete".to_owned(),
        status: "approved".to_owned(),
        created_at: 20,
    };
    assert_eq!(
        requisition_event_line(&event),
        "Version 2 · approve · Independent review complete"
    );
}

#[test]
fn application_record_section_gates() {
    assert!(application_record_section_ok(""));
    assert!(application_record_section_ok("overview"));
    assert!(!application_record_section_ok("history"));
    assert!(!application_record_section_ok("documents"));
    assert!(!application_record_section_ok("Overview"));
    assert!(!application_record_section_ok(" overview"));
}

#[test]
fn http_change_application_replay_same_key_same_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"app1","status":"interview","version":3},"context":{}}"#,
    );
    let port = http(rec.clone());
    for _ in 0..2 {
        let receipt = run(port.change_application(
            "app1",
            ApplicationAction::Interview,
            2,
            "Panel scheduled for Tuesday",
            None,
            Some((1_800_003_600_000, 1_800_007_200_000)),
            "applied",
            "rec-application-change-test1",
        ))
        .expect("receipt");
        assert_eq!(receipt.id, "app1");
        assert_eq!(receipt.status, "interview");
        assert_eq!(receipt.version, 3);
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some("rec-application-change-test1")
    );
}

#[test]
fn http_candidate_record_pane_populated_read_replays_without_writes() {
    let rec = Rec::new(
        200,
        r#"{"data":{"requisitions":[],"candidates":[{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":"081-555-0100","retention_until":"2028-01-01","status":"erased","version":4,"updated_at":9}],"applications":[],"people":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    for _ in 0..2 {
        let candidate = run(port.get_candidate("cand1"))
            .expect("pane candidate read")
            .expect("pane candidate present");
        assert_eq!(candidate.id, "cand1");
        assert_eq!(candidate.name, "Erased candidate");
        assert_eq!(candidate.email, "");
        assert_eq!(candidate.phone.as_deref(), None);
        assert_eq!(candidate.status, "erased");
        assert_eq!(candidate.version, 4);
        assert_eq!(candidate.updated_at, 9);
    }
    assert_eq!(run(port.get_candidate("gone")).expect("absent pane read"), None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls.iter().all(|call| call.0 == "GET"));
    assert!(calls
        .iter()
        .all(|call| call.1.ends_with("/talent/workspace")));
}

#[test]
fn http_candidate_record_pane_validation_and_forbidden_fail_closed() {
    let rec = Rec::new(200, r#"{"data":{},"context":{}}"#);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_candidate("")).expect_err("empty pane candidate id must fail"),
        RecruitError::Invalid("candidate id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    for (status, want) in [
        (401, RecruitError::Unauthorized),
        (403, RecruitError::Forbidden),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
        ));
        assert_eq!(
            run(port.get_candidate("cand1")).expect_err("denied pane candidate must fail"),
            want
        );
    }
    let port = http(Rec::new(
        200,
        r#"{"data":{"requisitions":[],"candidates":[{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":null,"retention_until":"2028-01-01","status":"active","version":3,"updated_at":5},{"id":"cand2","legal_name":"Bad Row","email":"bad@example.test","phone":null,"retention_until":"2028-02-30","status":"active","version":1,"updated_at":1}],"applications":[],"people":[]},"context":{}}"#,
    ));
    let err = run(port.get_candidate("cand1")).expect_err("malformed sibling row must fail closed");
    assert!(matches!(err, RecruitError::Unavailable(_)), "{err:?}");
}

#[test]
fn candidate_record_pane_section_gates() {
    assert!(candidate_record_section_ok(""));
    assert!(candidate_record_section_ok("overview"));
    assert!(!candidate_record_section_ok("privacy"));
    assert!(!candidate_record_section_ok("history"));
    assert!(!candidate_record_section_ok("documents"));
    assert!(!candidate_record_section_ok("Overview"));
    assert!(!candidate_record_section_ok(" overview"));
}

#[test]
fn http_requisition_record_pane_populated_read_replays_without_writes() {
    let rec = Rec::new(
        200,
        r#"{"data":{"requisition":{"id":"req2","job_title":"Designer","openings":1,"target_start_date":"2027-02-01","status":"draft","version":1,"created_by":"user-1","canApprove":true,"canReject":true,"canCancel":true},"events":[{"version":1,"action":"create","actor_id":"user-1","reason":"Headcount opened","status":"draft","created_at":10}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    for _ in 0..2 {
        let detail = run(port.get_requisition_detail("req2"))
            .expect("pane requisition read")
            .expect("pane requisition present");
        assert_eq!(detail.requisition.id, "req2");
        assert_eq!(detail.requisition.title, "Designer");
        assert_eq!(detail.requisition.state, "draft");
        assert_eq!(detail.requisition.version, 1);
        assert_eq!(detail.requisition.can_approve, Some(true));
        assert_eq!(detail.requisition.can_reject, Some(true));
        assert_eq!(detail.requisition.can_cancel, Some(true));
        assert_eq!(detail.events.len(), 1);
        assert_eq!(detail.events[0].reason, "Headcount opened");
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.0 == "GET"));
    assert!(calls
        .iter()
        .all(|call| call.1.ends_with("/talent/requisitions/req2")));
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"TALENT_REQUISITION_NOT_FOUND","message":"Requisition not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.get_requisition_detail("gone")).expect("absent pane read"),
        None
    );
}

#[test]
fn http_requisition_record_pane_validation_and_forbidden_fail_closed() {
    let rec = Rec::new(200, r#"{"data":{},"context":{}}"#);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_requisition_detail("")).expect_err("empty pane requisition id must fail"),
        RecruitError::Invalid("requisition id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    for (status, want) in [
        (401, RecruitError::Unauthorized),
        (403, RecruitError::Forbidden),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
        ));
        assert_eq!(
            run(port.get_requisition_detail("req2")).expect_err("denied pane requisition must fail"),
            want
        );
    }
    let port = http(Rec::new(
        200,
        r#"{"data":{"requisition":{"id":"req2","job_title":"Designer","openings":1,"target_start_date":"2027-02-01","status":"draft","version":1},"events":[{"version":0,"action":"create","actor_id":"user-1","reason":"Headcount opened","status":"draft","created_at":10}]},"context":{}}"#,
    ));
    let err = run(port.get_requisition_detail("req2")).expect_err("malformed pane detail must fail closed");
    assert!(matches!(err, RecruitError::Unavailable(_)), "{err:?}");
}

#[test]
fn requisition_record_pane_section_gates() {
    assert!(requisition_record_section_ok(""));
    assert!(requisition_record_section_ok("overview"));
    assert!(!requisition_record_section_ok("history"));
    assert!(!requisition_record_section_ok("documents"));
    assert!(!requisition_record_section_ok("Overview"));
    assert!(!requisition_record_section_ok(" overview"));
}

#[test]
fn http_hire_handoff_queue_populated_read_replays_without_writes() {
    let rec = Rec::new(
        200,
        r#"{"data":{"handoffs":[{"id":"hire1","offer_id":"offer1","application_id":"app1","candidate_id":"cand1","candidate_version":3,"offer_version":4,"currency":"THB","base_amount_minor":6500000,"start_date":"2027-03-01","job_title":"Engineer","legal_name":"Jane Doe","candidate_status":"accepted","consumed":false,"created_at":42}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    for _ in 0..2 {
        let rows = run(port.list_hire_handoffs()).expect("handoff queue read");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "hire1");
        assert_eq!(rows[0].legal_name, "Jane Doe");
        assert_eq!(rows[0].offer_version, 4);
        assert!(!rows[0].consumed);
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.0 == "GET"));
    assert!(calls
        .iter()
        .all(|call| call.1.ends_with("/talent/hire-handoffs")));
}

#[test]
fn http_hire_handoff_detail_reads_and_fails_closed() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"handoff":{"id":"hire1","company_id":"co1","branch_id":"br1","department_id":null,"offer_id":"offer1","offer_version":4,"offer_status":"accepted","source_offer_version":4,"application_id":"app1","candidate_id":"cand1","candidate_version":3,"candidate_status":"active","retention_until":"2028-03-01","legal_name":"Jane Doe","email":"jane.doe@example.com","phone":null,"consent_evidence":"consent-form-1","accepted_evidence":"signed-offer-1","currency":"THB","base_amount_minor":6500000,"start_date":"2027-03-01","job_title":"Engineer","status":"open","created_at":42}},"context":{}}"#,
    ));
    let detail = run(port.get_hire_handoff("hire1"))
        .expect("handoff detail read")
        .expect("handoff present");
    assert_eq!(detail.id, "hire1");
    assert_eq!(detail.email, "jane.doe@example.com");
    assert_eq!(detail.status, "open");
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"HIRE_HANDOFF_NOT_FOUND","message":"Hire handoff not found."}}"#,
    ));
    assert_eq!(
        run(port.get_hire_handoff("gone")).expect("absent handoff read"),
        None
    );
    let rec = Rec::new(200, r#"{"data":{},"context":{}}"#);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_hire_handoff("")).expect_err("empty handoff id must fail"),
        RecruitError::Invalid("hire handoff id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    for (status, want) in [
        (401, RecruitError::Unauthorized),
        (403, RecruitError::Forbidden),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
        ));
        assert_eq!(
            run(port.list_hire_handoffs()).expect_err("denied queue must fail"),
            want
        );
        assert_eq!(
            run(port.get_hire_handoff("hire1")).expect_err("denied detail must fail"),
            want
        );
    }
    let port = http(Rec::new(
        200,
        r#"{"data":{"handoffs":[{"id":"hire1","offer_id":"offer1","application_id":"app1","candidate_id":"cand1","candidate_version":3,"offer_version":4,"currency":"THB","base_amount_minor":6500000,"start_date":"2027-03-01","job_title":"Engineer","legal_name":"Jane Doe","candidate_status":"accepted","consumed":"no","created_at":42}]},"context":{}}"#,
    ));
    let err = run(port.list_hire_handoffs()).expect_err("malformed queue must fail closed");
    assert!(matches!(err, RecruitError::Unavailable(_)), "{err:?}");
}

#[test]
fn hire_handoff_and_privacy_pane_section_gates() {
    for gate in [
        hire_handoff_record_section_ok as fn(&str) -> bool,
        candidate_privacy_record_section_ok,
    ] {
        assert!(gate(""));
        assert!(gate("overview"));
        assert!(!gate("history"));
        assert!(!gate("Overview"));
        assert!(!gate(" overview"));
    }
}

#[derive(Clone)]
struct NavPort(Arc<dyn RecruitPort>);

impl PartialEq for NavPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct NavProps {
    port: NavPort,
    id: String,
    section: String,
}

fn hire_nav_root(props: NavProps) -> Element {
    HireHandoffRecordSection(
        props.port.0,
        "acme".to_owned(),
        props.id,
        props.section,
    )
}

fn privacy_nav_root(props: NavProps) -> Element {
    CandidatePrivacyRecordSection(
        props.port.0,
        "acme".to_owned(),
        props.id,
        props.section,
    )
}

fn nav_collect(texts: &mut Vec<String>, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                texts.push(value.clone());
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => texts.push(value.clone()),
            _ => {}
        }
    }
}

fn nav_render<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut texts = Vec::new();
    nav_collect(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        nav_collect(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

fn nav_has(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|text| text.contains(needle))
}

fn nav_port(rec: &Rec) -> NavPort {
    NavPort(Arc::new(http(rec.clone())))
}

#[test]
fn hire_handoff_record_section_denies_invalid_before_fetch_and_overview_fetches() {
    let body = r#"{"data":{"handoff":{"id":"hire1","company_id":"co1","branch_id":"br1","department_id":null,"offer_id":"offer1","offer_version":4,"offer_status":"accepted","source_offer_version":4,"application_id":"app1","candidate_id":"cand1","candidate_version":3,"candidate_status":"active","retention_until":"2028-03-01","legal_name":"Jane Doe","email":"jane.doe@example.com","phone":null,"consent_evidence":"consent-form-1","accepted_evidence":"signed-offer-1","currency":"THB","base_amount_minor":6500000,"start_date":"2027-03-01","job_title":"Engineer","status":"open","created_at":42}},"context":{}}"#;
    for section in ["history", "documents", "Overview", " overview"] {
        let rec = Rec::new(200, body);
        let texts = nav_render(
            hire_nav_root,
            NavProps {
                port: nav_port(&rec),
                id: "hire1".to_owned(),
                section: section.to_owned(),
            },
        );
        assert!(
            nav_has(&texts, "Hire handoff not found"),
            "section {section:?} texts {texts:?}"
        );
        assert!(!nav_has(&texts, "Jane Doe"), "section {section:?}");
        assert!(
            !nav_has(&texts, "jane.doe@example.com"),
            "section {section:?}"
        );
        assert!(rec.calls().is_empty(), "section {section:?} must not fetch");
    }
    for section in ["", "overview"] {
        let rec = Rec::new(200, body);
        let texts = nav_render(
            hire_nav_root,
            NavProps {
                port: nav_port(&rec),
                id: "hire1".to_owned(),
                section: section.to_owned(),
            },
        );
        assert!(nav_has(&texts, "Jane Doe"), "section {section:?}");
        assert!(nav_has(&texts, "jane.doe@example.com"), "section {section:?}");
        assert!(!nav_has(&texts, "Hire handoff not found"), "section {section:?}");
        let calls = rec.calls();
        assert!(!calls.is_empty(), "section {section:?} must fetch");
        assert!(calls.iter().all(|call| call.0 == "GET"), "section {section:?}");
        assert!(
            calls
                .iter()
                .any(|call| call.1.ends_with("/talent/hire-handoffs/hire1")),
            "section {section:?} calls {calls:?}"
        );
    }
}

#[test]
fn candidate_privacy_record_section_denies_invalid_before_fetch_and_overview_fetches() {
    let body = r#"{"data":{"candidate":{"id":"cand1","status":"active","version":3,"retentionUntil":"2028-01-01","privacyHold":true},"actions":{"hold":false,"release":true,"withdraw":true,"erase":false},"history":[{"id":"ev1","action":"hold","candidateVersion":2,"createdAt":1760000000000}],"purchase":{"newWork":true,"settleExisting":true,"history":true,"revision":"r9"}},"context":{}}"#;
    for section in ["history", "documents", "Overview", " overview"] {
        let rec = Rec::new(200, body);
        let texts = nav_render(
            privacy_nav_root,
            NavProps {
                port: nav_port(&rec),
                id: "cand1".to_owned(),
                section: section.to_owned(),
            },
        );
        assert!(
            nav_has(&texts, "Candidate not found"),
            "section {section:?} texts {texts:?}"
        );
        assert!(!nav_has(&texts, "cand1"), "section {section:?}");
        assert!(!nav_has(&texts, "2028-01-01"), "section {section:?}");
        assert!(rec.calls().is_empty(), "section {section:?} must not fetch");
    }
    for section in ["", "overview"] {
        let rec = Rec::new(200, body);
        let texts = nav_render(
            privacy_nav_root,
            NavProps {
                port: nav_port(&rec),
                id: "cand1".to_owned(),
                section: section.to_owned(),
            },
        );
        assert!(nav_has(&texts, "cand1"), "section {section:?}");
        assert!(nav_has(&texts, "2028-01-01"), "section {section:?}");
        assert!(!nav_has(&texts, "Candidate not found"), "section {section:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "section {section:?}");
        assert_eq!(calls[0].0, "GET", "section {section:?}");
        assert!(
            calls[0]
                .1
                .ends_with("/talent/candidates/cand1/privacy"),
            "section {section:?} calls {calls:?}"
        );
    }
}

fn application_pane_root(props: NavProps) -> Element {
    ApplicationRecordPaneSection(
        props.port.0,
        "acme".to_owned(),
        props.id,
        props.section,
    )
}

fn candidate_pane_root(props: NavProps) -> Element {
    CandidateRecordPaneSection(
        props.port.0,
        "acme".to_owned(),
        props.id,
        props.section,
    )
}

fn requisition_pane_root(props: NavProps) -> Element {
    RequisitionRecordPaneSection(
        props.port.0,
        "acme".to_owned(),
        props.id,
        props.section,
    )
}

#[derive(Clone, PartialEq, Props)]
struct SwitchNavProps {
    port: NavPort,
    id: String,
    section: String,
    next_id: String,
    next_section: String,
}

fn application_pane_switch_root(props: SwitchNavProps) -> Element {
    let mut id = use_signal(|| props.id.clone());
    let mut section = use_signal(|| props.section.clone());
    let next_id = props.next_id.clone();
    let next_section = props.next_section.clone();
    use_effect(move || {
        id.set(next_id.clone());
        section.set(next_section.clone());
    });
    ApplicationRecordPaneSection(
        props.port.0,
        "acme".to_owned(),
        id.read().clone(),
        section.read().clone(),
    )
}

fn candidate_pane_switch_root(props: SwitchNavProps) -> Element {
    let mut id = use_signal(|| props.id.clone());
    let mut section = use_signal(|| props.section.clone());
    let next_id = props.next_id.clone();
    let next_section = props.next_section.clone();
    use_effect(move || {
        id.set(next_id.clone());
        section.set(next_section.clone());
    });
    CandidateRecordPaneSection(
        props.port.0,
        "acme".to_owned(),
        id.read().clone(),
        section.read().clone(),
    )
}

fn requisition_pane_switch_root(props: SwitchNavProps) -> Element {
    let mut id = use_signal(|| props.id.clone());
    let mut section = use_signal(|| props.section.clone());
    let next_id = props.next_id.clone();
    let next_section = props.next_section.clone();
    use_effect(move || {
        id.set(next_id.clone());
        section.set(next_section.clone());
    });
    RequisitionRecordPaneSection(
        props.port.0,
        "acme".to_owned(),
        id.read().clone(),
        section.read().clone(),
    )
}

fn nav_batches<P: Clone + PartialEq + 'static>(
    root: fn(P) -> Element,
    props: P,
) -> Vec<Vec<String>> {
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut batches = Vec::new();
    let mut first = Vec::new();
    nav_collect(&mut first, &dom.rebuild_to_vec());
    batches.push(first);
    let mut empty = 0;
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        let mut batch = Vec::new();
        nav_collect(&mut batch, &mutations);
        if !batch.is_empty() {
            batches.push(batch);
            empty = 0;
        } else if done {
            empty += 1;
            if empty >= 3 {
                break;
            }
        }
    }
    batches
}

fn assert_switched_to(batches: &[Vec<String>], new_marker: &str, old_marker: &str) {
    let switch = batches
        .iter()
        .position(|batch| nav_has(batch, new_marker))
        .unwrap_or_else(|| panic!("navigation never showed {new_marker:?} in {batches:?}"));
    for batch in &batches[switch..] {
        assert!(
            !nav_has(batch, old_marker),
            "stale {old_marker:?} after switch in {batch:?}"
        );
    }
}

#[test]
fn application_record_pane_section_alias_identity_section_forbidden_navigation() {
    let body = r#"{"data":{"application":{"id":"app1","company_id":"co1","requisition_id":"req1","candidate_id":"cand1","status":"selected","owner_id":"user-2","version":4,"job_title":"Engineer","candidate_name":"Jane Doe","candidate_email":"jane@example.test","retention_until":"2028-01-01","owner_eligible":1},"history":[],"proposal":{"id":"talent-proposal-1","application_id":"app1","application_version":4,"recommendation":"hire","score_bps":8750,"evidence":"Strong interview evidence","status":"accepted","submitted_by":"user-1","version":2},"offer":{"id":"talent-offer-1","company_id":"co1","application_id":"app1","application_version":4,"currency":"THB","base_amount_minor":4500050,"start_date":"2026-11-25","expires_on":"2026-12-01","terms":"Twelve-month contract","status":"draft","created_by":"user-1","approved_by":null,"accepted_evidence":null,"version":1},"handoff":null,"owners":[{"id":"user-2","name":"Recruiter"}],"actorId":"user-2","canReview":true,"canWrite":true,"purchases":null},"context":{}}"#;
    for section in ["", "overview"] {
        let rec = Rec::new(200, body);
        let texts = nav_render(
            application_pane_root,
            NavProps {
                port: nav_port(&rec),
                id: "app1".to_owned(),
                section: section.to_owned(),
            },
        );
        assert!(nav_has(&texts, "Jane Doe"), "section {section:?}");
        assert!(nav_has(&texts, "Engineer"), "section {section:?}");
        assert!(!nav_has(&texts, "Application not found"), "section {section:?}");
        let calls = rec.calls();
        assert!(!calls.is_empty(), "section {section:?} must fetch");
        assert!(calls.iter().all(|call| call.0 == "GET"), "section {section:?}");
        assert!(
            calls
                .iter()
                .any(|call| call.1.ends_with("/talent/applications/app1/detail")),
            "section {section:?} calls {calls:?}"
        );
    }
    for section in ["history", "documents", "Overview", " overview"] {
        let rec = Rec::new(200, body);
        let texts = nav_render(
            application_pane_root,
            NavProps {
                port: nav_port(&rec),
                id: "app1".to_owned(),
                section: section.to_owned(),
            },
        );
        assert!(
            nav_has(&texts, "Application not found"),
            "section {section:?} texts {texts:?}"
        );
        assert!(!nav_has(&texts, "Jane Doe"), "section {section:?}");
        assert!(rec.calls().is_empty(), "section {section:?} must not fetch");
    }
    let mismatched = body
        .replace("\"id\":\"app1\",\"company_id\"", "\"id\":\"app2\",\"company_id\"")
        .replace("\"application_id\":\"app1\"", "\"application_id\":\"app2\"");
    let rec = Rec::new(200, &mismatched);
    let texts = nav_render(
        application_pane_root,
        NavProps {
            port: nav_port(&rec),
            id: "app1".to_owned(),
            section: "overview".to_owned(),
        },
    );
    assert!(nav_has(&texts, "application id mismatch"), "{texts:?}");
    assert!(!nav_has(&texts, "Jane Doe"), "{texts:?}");
    assert!(!nav_has(&texts, "Application not found"), "{texts:?}");
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
    );
    let texts = nav_render(
        application_pane_root,
        NavProps {
            port: nav_port(&rec),
            id: "app1".to_owned(),
            section: "overview".to_owned(),
        },
    );
    assert!(nav_has(&texts, "Access denied"), "{texts:?}");
    assert!(!nav_has(&texts, "Jane Doe"), "{texts:?}");
    assert!(!nav_has(&texts, "Application not found"), "{texts:?}");
    assert!(!nav_has(&texts, "Try again"), "{texts:?}");
    let batches = nav_batches(
        application_pane_switch_root,
        SwitchNavProps {
            port: NavPort(Arc::new(Mock::sample())),
            id: "app1".to_owned(),
            section: "overview".to_owned(),
            next_id: "app2".to_owned(),
            next_section: "overview".to_owned(),
        },
    );
    assert_switched_to(&batches, "John Smith", "Jane Doe");
}

#[test]
fn candidate_record_pane_section_alias_identity_section_forbidden_navigation() {
    let body = r#"{"data":{"requisitions":[],"candidates":[{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":"081-555-0100","retention_until":"2028-01-01","status":"active","version":3,"updated_at":5},{"id":"cand2","legal_name":"John Smith","email":"john@example.test","phone":"081-555-0200","retention_until":"2028-02-01","status":"active","version":1,"updated_at":6}],"applications":[],"people":[]},"context":{}}"#;
    for section in ["", "overview"] {
        let rec = Rec::new(200, body);
        let texts = nav_render(
            candidate_pane_root,
            NavProps {
                port: nav_port(&rec),
                id: "cand2".to_owned(),
                section: section.to_owned(),
            },
        );
        assert!(nav_has(&texts, "John Smith"), "section {section:?}");
        assert!(nav_has(&texts, "john@example.test"), "section {section:?}");
        assert!(!nav_has(&texts, "Jane Doe"), "section {section:?}");
        assert!(!nav_has(&texts, "jane@example.test"), "section {section:?}");
        assert!(!nav_has(&texts, "Candidate not found"), "section {section:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "section {section:?}");
        assert_eq!(calls[0].0, "GET", "section {section:?}");
        assert!(
            calls[0].1.ends_with("/talent/workspace"),
            "section {section:?} calls {calls:?}"
        );
    }
    for section in ["privacy", "history", "documents", "Overview", " overview"] {
        let rec = Rec::new(200, body);
        let texts = nav_render(
            candidate_pane_root,
            NavProps {
                port: nav_port(&rec),
                id: "cand2".to_owned(),
                section: section.to_owned(),
            },
        );
        assert!(
            nav_has(&texts, "Candidate not found"),
            "section {section:?} texts {texts:?}"
        );
        assert!(!nav_has(&texts, "John Smith"), "section {section:?}");
        assert!(rec.calls().is_empty(), "section {section:?} must not fetch");
    }
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
    );
    let texts = nav_render(
        candidate_pane_root,
        NavProps {
            port: nav_port(&rec),
            id: "cand2".to_owned(),
            section: "overview".to_owned(),
        },
    );
    assert!(nav_has(&texts, "Access denied"), "{texts:?}");
    assert!(!nav_has(&texts, "John Smith"), "{texts:?}");
    assert!(!nav_has(&texts, "Candidate not found"), "{texts:?}");
    assert!(!nav_has(&texts, "Try again"), "{texts:?}");
    let mut mock = Mock::sample();
    mock.candidates.push(Candidate {
        id: "cand2".to_owned(),
        name: "John Smith".to_owned(),
        email: "john@example.test".to_owned(),
        phone: Some("081-555-0200".to_owned()),
        retention_until: "2028-02-01".to_owned(),
        status: "active".to_owned(),
        version: 1,
        updated_at: 6,
    });
    let batches = nav_batches(
        candidate_pane_switch_root,
        SwitchNavProps {
            port: NavPort(Arc::new(mock)),
            id: "cand1".to_owned(),
            section: "overview".to_owned(),
            next_id: "cand2".to_owned(),
            next_section: "overview".to_owned(),
        },
    );
    assert_switched_to(&batches, "John Smith", "Jane Doe");
}

#[test]
fn requisition_record_pane_section_alias_identity_section_forbidden_navigation() {
    let body = r#"{"data":{"requisition":{"id":"req2","job_title":"Designer","openings":1,"target_start_date":"2027-02-01","status":"draft","version":1,"created_by":"user-1","canApprove":true,"canReject":true,"canCancel":true},"events":[{"version":1,"action":"create","actor_id":"user-1","reason":"Headcount opened","status":"draft","created_at":10}]},"context":{}}"#;
    for section in ["", "overview"] {
        let rec = Rec::new(200, body);
        let texts = nav_render(
            requisition_pane_root,
            NavProps {
                port: nav_port(&rec),
                id: "req2".to_owned(),
                section: section.to_owned(),
            },
        );
        assert!(nav_has(&texts, "Designer"), "section {section:?}");
        assert!(nav_has(&texts, "Headcount opened"), "section {section:?}");
        assert!(!nav_has(&texts, "Engineer"), "section {section:?}");
        assert!(!nav_has(&texts, "Requisition not found"), "section {section:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "section {section:?}");
        assert_eq!(calls[0].0, "GET", "section {section:?}");
        assert!(
            calls[0].1.ends_with("/talent/requisitions/req2"),
            "section {section:?} calls {calls:?}"
        );
    }
    for section in ["history", "documents", "Overview", " overview"] {
        let rec = Rec::new(200, body);
        let texts = nav_render(
            requisition_pane_root,
            NavProps {
                port: nav_port(&rec),
                id: "req2".to_owned(),
                section: section.to_owned(),
            },
        );
        assert!(
            nav_has(&texts, "Requisition not found"),
            "section {section:?} texts {texts:?}"
        );
        assert!(!nav_has(&texts, "Designer"), "section {section:?}");
        assert!(rec.calls().is_empty(), "section {section:?} must not fetch");
    }
    let mismatched = body.replace("\"id\":\"req2\"", "\"id\":\"req1\"");
    let rec = Rec::new(200, &mismatched);
    let texts = nav_render(
        requisition_pane_root,
        NavProps {
            port: nav_port(&rec),
            id: "req2".to_owned(),
            section: "overview".to_owned(),
        },
    );
    assert!(nav_has(&texts, "requisition id mismatch"), "{texts:?}");
    assert!(!nav_has(&texts, "Designer"), "{texts:?}");
    assert!(!nav_has(&texts, "Requisition not found"), "{texts:?}");
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
    );
    let texts = nav_render(
        requisition_pane_root,
        NavProps {
            port: nav_port(&rec),
            id: "req2".to_owned(),
            section: "overview".to_owned(),
        },
    );
    assert!(nav_has(&texts, "Access denied"), "{texts:?}");
    assert!(!nav_has(&texts, "Designer"), "{texts:?}");
    assert!(!nav_has(&texts, "Requisition not found"), "{texts:?}");
    assert!(!nav_has(&texts, "Try again"), "{texts:?}");
    let batches = nav_batches(
        requisition_pane_switch_root,
        SwitchNavProps {
            port: NavPort(Arc::new(Mock::sample())),
            id: "req2".to_owned(),
            section: "overview".to_owned(),
            next_id: "req1".to_owned(),
            next_section: "overview".to_owned(),
        },
    );
    assert_switched_to(&batches, "Engineer", "Designer");
}

fn candidate_pane_only_root(props: NavProps) -> Element {
    CandidateRecordPane(props.port.0, "acme".to_owned(), props.id)
}

fn requisition_pane_only_root(props: NavProps) -> Element {
    RequisitionRecordPane(props.port.0, "acme".to_owned(), props.id)
}

fn candidate_pane_only_switch_root(props: SwitchNavProps) -> Element {
    let mut id = use_signal(|| props.id.clone());
    let next_id = props.next_id.clone();
    use_effect(move || {
        id.set(next_id.clone());
    });
    CandidateRecordPane(props.port.0, "acme".to_owned(), id.read().clone())
}

fn requisition_pane_only_switch_root(props: SwitchNavProps) -> Element {
    let mut id = use_signal(|| props.id.clone());
    let next_id = props.next_id.clone();
    use_effect(move || {
        id.set(next_id.clone());
    });
    RequisitionRecordPane(props.port.0, "acme".to_owned(), id.read().clone())
}

#[test]
fn candidate_record_pane_alias_identity_forbidden_navigation() {
    let body = r#"{"data":{"requisitions":[],"candidates":[{"id":"cand1","legal_name":"Jane Doe","email":"jane@example.test","phone":"081-555-0100","retention_until":"2028-01-01","status":"active","version":3,"updated_at":5},{"id":"cand2","legal_name":"John Smith","email":"john@example.test","phone":"081-555-0200","retention_until":"2028-02-01","status":"active","version":1,"updated_at":6}],"applications":[],"people":[]},"context":{}}"#;
    let rec = Rec::new(200, body);
    let texts = nav_render(
        candidate_pane_only_root,
        NavProps {
            port: nav_port(&rec),
            id: "cand2".to_owned(),
            section: String::new(),
        },
    );
    assert!(nav_has(&texts, "John Smith"), "{texts:?}");
    assert!(nav_has(&texts, "john@example.test"), "{texts:?}");
    assert!(!nav_has(&texts, "Jane Doe"), "{texts:?}");
    assert!(!nav_has(&texts, "jane@example.test"), "{texts:?}");
    assert!(!nav_has(&texts, "Candidate not found"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert!(
        calls[0].1.ends_with("/talent/workspace"),
        "calls {calls:?}"
    );
    let rec = Rec::new(200, body);
    let texts = nav_render(
        candidate_pane_only_root,
        NavProps {
            port: nav_port(&rec),
            id: "cand9".to_owned(),
            section: String::new(),
        },
    );
    assert!(nav_has(&texts, "Candidate not found"), "{texts:?}");
    assert!(!nav_has(&texts, "John Smith"), "{texts:?}");
    assert!(!nav_has(&texts, "Jane Doe"), "{texts:?}");
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
    );
    let texts = nav_render(
        candidate_pane_only_root,
        NavProps {
            port: nav_port(&rec),
            id: "cand2".to_owned(),
            section: String::new(),
        },
    );
    assert!(nav_has(&texts, "Access denied"), "{texts:?}");
    assert!(!nav_has(&texts, "John Smith"), "{texts:?}");
    assert!(!nav_has(&texts, "Candidate not found"), "{texts:?}");
    assert!(!nav_has(&texts, "Try again"), "{texts:?}");
    let mut mock = Mock::sample();
    mock.candidates.push(Candidate {
        id: "cand2".to_owned(),
        name: "John Smith".to_owned(),
        email: "john@example.test".to_owned(),
        phone: Some("081-555-0200".to_owned()),
        retention_until: "2028-02-01".to_owned(),
        status: "active".to_owned(),
        version: 1,
        updated_at: 6,
    });
    let batches = nav_batches(
        candidate_pane_only_switch_root,
        SwitchNavProps {
            port: NavPort(Arc::new(mock)),
            id: "cand1".to_owned(),
            section: "overview".to_owned(),
            next_id: "cand2".to_owned(),
            next_section: "overview".to_owned(),
        },
    );
    assert_switched_to(&batches, "John Smith", "Jane Doe");
}

#[test]
fn requisition_record_pane_alias_identity_forbidden_navigation() {
    let body = r#"{"data":{"requisition":{"id":"req2","job_title":"Designer","openings":1,"target_start_date":"2027-02-01","status":"draft","version":1,"created_by":"user-1","canApprove":true,"canReject":true,"canCancel":true},"events":[{"version":1,"action":"create","actor_id":"user-1","reason":"Headcount opened","status":"draft","created_at":10}]},"context":{}}"#;
    let rec = Rec::new(200, body);
    let texts = nav_render(
        requisition_pane_only_root,
        NavProps {
            port: nav_port(&rec),
            id: "req2".to_owned(),
            section: String::new(),
        },
    );
    assert!(nav_has(&texts, "Designer"), "{texts:?}");
    assert!(nav_has(&texts, "Headcount opened"), "{texts:?}");
    assert!(!nav_has(&texts, "Engineer"), "{texts:?}");
    assert!(!nav_has(&texts, "Requisition not found"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert!(
        calls[0].1.ends_with("/talent/requisitions/req2"),
        "calls {calls:?}"
    );
    let mismatched = body.replace("\"id\":\"req2\"", "\"id\":\"req1\"");
    let rec = Rec::new(200, &mismatched);
    let texts = nav_render(
        requisition_pane_only_root,
        NavProps {
            port: nav_port(&rec),
            id: "req2".to_owned(),
            section: String::new(),
        },
    );
    assert!(nav_has(&texts, "requisition id mismatch"), "{texts:?}");
    assert!(!nav_has(&texts, "Designer"), "{texts:?}");
    assert!(!nav_has(&texts, "Requisition not found"), "{texts:?}");
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
    );
    let texts = nav_render(
        requisition_pane_only_root,
        NavProps {
            port: nav_port(&rec),
            id: "req2".to_owned(),
            section: String::new(),
        },
    );
    assert!(nav_has(&texts, "Access denied"), "{texts:?}");
    assert!(!nav_has(&texts, "Designer"), "{texts:?}");
    assert!(!nav_has(&texts, "Requisition not found"), "{texts:?}");
    assert!(!nav_has(&texts, "Try again"), "{texts:?}");
    let batches = nav_batches(
        requisition_pane_only_switch_root,
        SwitchNavProps {
            port: NavPort(Arc::new(Mock::sample())),
            id: "req2".to_owned(),
            section: "overview".to_owned(),
            next_id: "req1".to_owned(),
            next_section: "overview".to_owned(),
        },
    );
    assert_switched_to(&batches, "Engineer", "Designer");
}

#[test]
fn requisition_record_pane_section_navigation_clears_stale_context() {
    let batches = nav_batches(
        requisition_pane_switch_root,
        SwitchNavProps {
            port: NavPort(Arc::new(Mock::sample())),
            id: "req2".to_owned(),
            section: "overview".to_owned(),
            next_id: "req2".to_owned(),
            next_section: "history".to_owned(),
        },
    );
    assert!(
        batches.iter().any(|batch| nav_has(batch, "Designer")),
        "overview never showed Designer in {batches:?}"
    );
    assert_switched_to(&batches, "Requisition not found", "Designer");
    let batches = nav_batches(
        requisition_pane_switch_root,
        SwitchNavProps {
            port: NavPort(Arc::new(Mock::sample())),
            id: "req2".to_owned(),
            section: "history".to_owned(),
            next_id: "req2".to_owned(),
            next_section: "overview".to_owned(),
        },
    );
    assert_switched_to(&batches, "Designer", "Requisition not found");
}

fn hire_workspace_body() -> &'static str {
    r#"{"companyId":"co1","handoff":{"id":"hire1","applicationId":"app1","offerVersion":4,"candidateVersion":3,"legalName":"Jane Doe","email":"jane.doe@example.com","jobTitle":"Engineer","currency":"THB","baseAmountMinor":6500000,"startDate":"2027-03-01"},"receipt":null,"payGroups":[{"id":"pg-1","name":"Monthly","currency":"THB","frequency":"monthly"}],"people":[{"id":"person-1","legalName":"Jane Doe","version":2,"status":"active","mergedIntoId":null}],"canConsume":true,"canCreatePayGroup":false,"purchase":{"newWork":true,"settleExisting":true,"history":true,"revision":"r1"}}"#
}

fn hire_pay_group_req() -> HirePayGroupCreate {
    HirePayGroupCreate {
        handoff_id: "hire1".to_owned(),
        expected_offer_version: 4,
        expected_candidate_version: 3,
        name: "Monthly salaries".to_owned(),
        country_code: "th".to_owned(),
        currency: "thb".to_owned(),
        frequency: "monthly".to_owned(),
        timezone: Some("Asia/Bangkok".to_owned()),
        overtime_multiplier_bps: Some(15_000),
        proration_method: Some("calendar_days".to_owned()),
    }
}

fn hire_consume_req() -> HireConsume {
    HireConsume {
        handoff_id: "hire1".to_owned(),
        expected_offer_version: 4,
        expected_candidate_version: 3,
        country_code: "TH".to_owned(),
        pay_group_id: "pg-1".to_owned(),
        reconcile_person_id: Some("person-1".to_owned()),
        expected_person_version: Some(2),
        evidence_ref: "signed offer and HR review".to_owned(),
    }
}

#[test]
fn http_get_hire_workspace_request_and_parse() {
    let rec = Rec::new(
        200,
        &format!(r#"{{"data":{},"context":{{}}}}"#, hire_workspace_body()),
    );
    let port = http(rec.clone());
    let found = run(port.get_hire_workspace("hire1"))
        .expect("hire workspace read")
        .expect("workspace present");
    assert_eq!(found.company_id, "co1");
    assert_eq!(found.handoff.id, "hire1");
    assert_eq!(found.handoff.offer_version, 4);
    assert_eq!(found.handoff.candidate_version, 3);
    assert_eq!(found.handoff.currency, "THB");
    assert_eq!(found.handoff.base_amount_minor, 6_500_000);
    assert_eq!(found.handoff.start_date, "2027-03-01");
    assert!(found.receipt.is_none());
    assert_eq!(found.pay_groups.len(), 1);
    assert_eq!(found.pay_groups[0].id, "pg-1");
    assert_eq!(found.people.len(), 1);
    assert_eq!(found.people[0].id, "person-1");
    assert_eq!(found.people[0].version, 2);
    assert!(found.can_consume);
    assert_eq!(found.can_create_pay_group, Some(false));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/hire-handoffs/hire1/pay-groups"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_hire_workspace_hides_erased_placeholder_and_rejects_wrong_company() {
    let body = hire_workspace_body()
        .replace(
            r#""legalName":"Jane Doe","email""#,
            r#""legalName":"Erased recruitment contact","email""#,
        )
        .replace("jane.doe@example.com", "talent-candidate-1@erased.invalid");
    let rec = Rec::new(200, &format!(r#"{{"data":{},"context":{{}}}}"#, body));
    let port = http(rec.clone());
    let found = run(port.get_hire_workspace("hire1"))
        .expect("erased hire workspace read")
        .expect("workspace present");
    assert_eq!(found.handoff.legal_name, "Erased candidate");
    assert_eq!(found.handoff.email, "");
    assert_eq!(found.company_id, "co1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/hire-handoffs/hire1/pay-groups"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let wrong_company =
        hire_workspace_body().replace(r#""companyId":"co1""#, r#""companyId":"co2""#);
    let port = http(Rec::new(
        200,
        &format!(r#"{{"data":{},"context":{{}}}}"#, wrong_company),
    ));
    assert_eq!(
        run(port.get_hire_workspace("hire1")).expect_err("wrong-company workspace must fail"),
        RecruitError::Unavailable("hire handoff company mismatch".to_owned())
    );
}

#[test]
fn http_get_hire_workspace_denied_and_malformed_fail_closed() {
    for (status, want) in [
        (401, RecruitError::Unauthorized),
        (403, RecruitError::Forbidden),
        (404, RecruitError::NotFound),
    ] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"HR_SETTINGS_FORBIDDEN","message":"denied"}}"#,
        ));
        assert_eq!(
            run(port.get_hire_workspace("hire1")).expect_err("denied workspace must fail"),
            want
        );
    }
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"HIRE_HANDOFF_NOT_FOUND","message":"Accepted hire handoff not found."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_hire_workspace("hire1")).expect("stale workspace read hides"),
        None
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/hire-handoffs/hire1/pay-groups"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"HIRE_HANDOFF_NOT_FOUND","message":"Accepted hire handoff not found."}}"#,
    ));
    assert_eq!(
        run(port.get_hire_workspace("hire1")).expect_err("scoped code at 403 must fail"),
        RecruitError::Forbidden
    );
    let port = http(Rec::new(404, r#"{"error":{"message":"missing"}}"#));
    assert_eq!(
        run(port.get_hire_workspace("hire1")).expect_err("codeless 404 must fail"),
        RecruitError::NotFound
    );
    let rec = Rec::new(200, r#"{"data":{},"context":{}}"#);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_hire_workspace("")).expect_err("empty handoff id must fail"),
        RecruitError::Invalid("hire handoff id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    for body in [
        r#"{"data":{"companyId":"co1","handoff":{"id":"other","offerVersion":4,"candidateVersion":3,"legalName":"Jane Doe","email":"jane.doe@example.com","jobTitle":"Engineer","currency":"THB","baseAmountMinor":6500000,"startDate":"2027-03-01"},"receipt":null,"payGroups":[],"people":[],"canConsume":true},"context":{}}"#,
        r#"{"data":{"companyId":"co1","handoff":{"id":"hire1","offerVersion":4,"candidateVersion":3,"legalName":"Jane Doe","email":"jane.doe@example.com","jobTitle":"Engineer","currency":"THB","baseAmountMinor":6500000,"startDate":"2027-03-01"},"receipt":null,"payGroups":[{"id":"pg-1","name":"Monthly","currency":"USD","frequency":"monthly"}],"people":[],"canConsume":true},"context":{}}"#,
        r#"{"data":{"companyId":"co1","handoff":{"id":"hire1","offerVersion":4,"candidateVersion":3,"legalName":"Jane Doe","email":"not-an-email","jobTitle":"Engineer","currency":"THB","baseAmountMinor":6500000,"startDate":"2027-03-01"},"receipt":null,"payGroups":[],"people":[],"canConsume":true},"context":{}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_hire_workspace("hire1"))
            .expect_err("malformed workspace must fail closed");
        assert!(matches!(err, RecruitError::Unavailable(_)), "{err:?}");
    }
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_hire_workspace("hire1")).expect_err("transport failure must fail");
    assert!(matches!(err, RecruitError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_create_hire_pay_group_request_shape_receipt_and_replay() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"pg-1","handoffId":"hire1","status":"active","currency":"THB"},"context":{}}"#,
    );
    let port = http(rec.clone());
    for _ in 0..2 {
        let created = run(
            port.create_hire_pay_group(&hire_pay_group_req(), "rec-hire-pay-group-abc123"),
        )
        .expect("pay group create");
        assert_eq!(created.id, "pg-1");
        assert_eq!(created.handoff_id, "hire1");
        assert_eq!(created.status, "active");
        assert_eq!(created.currency, "THB");
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert!(calls[0].0.starts_with("POST "), "{}", calls[0].0);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/hire-handoffs/hire1/pay-groups"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-hire-pay-group-abc123")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("body json");
    assert_eq!(body["expectedOfferVersion"], 4);
    assert_eq!(body["expectedCandidateVersion"], 3);
    assert_eq!(body["input"]["name"], "Monthly salaries");
    assert_eq!(body["input"]["countryCode"], "TH");
    assert_eq!(body["input"]["currency"], "THB");
    assert_eq!(body["input"]["frequency"], "monthly");
    assert_eq!(body["input"]["timezone"], "Asia/Bangkok");
    assert_eq!(body["input"]["overtimeMultiplierBps"], 15_000);
    assert_eq!(body["input"]["prorationMethod"], "calendar_days");
}

#[test]
fn http_create_hire_pay_group_validation_forbidden_and_malformed() {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"HR_SETTINGS_FORBIDDEN","message":"Your role cannot access this HR setting."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.create_hire_pay_group(&hire_pay_group_req(), "rec-hire-pay-group-abc123"))
            .expect_err("forbidden pay group create must fail"),
        RecruitError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        422,
        r#"{"error":{"code":"VALIDATION","message":"Choose a valid pay frequency."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_hire_pay_group(&hire_pay_group_req(), "rec-hire-pay-group-abc123"))
        .expect_err("server validation must fail");
    assert_eq!(
        err,
        RecruitError::Invalid("Choose a valid pay frequency.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    for body in [
        r#"{"data":{"id":"pg-1","handoffId":"other","status":"active","currency":"THB"},"context":{}}"#,
        r#"{"data":{"id":"pg-1","handoffId":"hire1","status":"draft","currency":"THB"},"context":{}}"#,
        r#"{"data":{"id":"pg-1","handoffId":"hire1","status":"active","currency":"USD"},"context":{}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.create_hire_pay_group(&hire_pay_group_req(), "rec-hire-pay-group-abc123"))
            .expect_err("malformed pay group result must fail closed");
        assert!(matches!(err, RecruitError::Unavailable(_)), "{err:?}");
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let base = hire_pay_group_req();
    let variants = [
        HirePayGroupCreate {
            expected_offer_version: 0,
            ..base.clone()
        },
        HirePayGroupCreate {
            name: "   ".to_owned(),
            ..base.clone()
        },
        HirePayGroupCreate {
            country_code: "THA".to_owned(),
            ..base.clone()
        },
        HirePayGroupCreate {
            currency: "TH".to_owned(),
            ..base.clone()
        },
        HirePayGroupCreate {
            frequency: "daily".to_owned(),
            ..base.clone()
        },
        HirePayGroupCreate {
            overtime_multiplier_bps: Some(9_999),
            ..base.clone()
        },
        HirePayGroupCreate {
            proration_method: Some("weekly".to_owned()),
            ..base.clone()
        },
    ];
    for req in &variants {
        let err = run(port.create_hire_pay_group(req, "rec-hire-pay-group-abc123"))
            .expect_err("invalid pay group input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
        assert_not_locks(&err);
    }
    let err = run(port.create_hire_pay_group(&base, "short"))
        .expect_err("short idempotency key must fail locally");
    assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_consume_hire_handoff_request_shape_receipt_and_replay() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"hire-consumption-k1","handoffId":"hire1","personId":"person-1","engagementId":"eng-1","compensationId":"comp-1","status":"consumed","version":1,"reconciled":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    for _ in 0..2 {
        let consumed = run(port.consume_hire_handoff(&hire_consume_req(), "rec-hire-consume-abc123"))
            .expect("hire consume");
        assert_eq!(consumed.id, "hire-consumption-k1");
        assert_eq!(consumed.handoff_id, "hire1");
        assert_eq!(consumed.person_id, "person-1");
        assert_eq!(consumed.engagement_id, "eng-1");
        assert_eq!(consumed.compensation_id, "comp-1");
        assert_eq!(consumed.status, "consumed");
        assert_eq!(consumed.version, 1);
        assert!(consumed.reconciled);
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/hire-handoffs/consume"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("rec-hire-consume-abc123")
    );
    let body: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("body json");
    assert_eq!(body["handoffId"], "hire1");
    assert_eq!(body["expectedOfferVersion"], 4);
    assert_eq!(body["expectedCandidateVersion"], 3);
    assert_eq!(body["countryCode"], "TH");
    assert_eq!(body["payGroupId"], "pg-1");
    assert_eq!(body["reconcilePersonId"], "person-1");
    assert_eq!(body["expectedPersonVersion"], 2);
    assert_eq!(body["evidenceRef"], "signed offer and HR review");
}

#[test]
fn http_consume_hire_handoff_validation_forbidden_and_malformed() {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"HR_SETTINGS_FORBIDDEN","message":"Your role cannot access this HR setting."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.consume_hire_handoff(&hire_consume_req(), "rec-hire-consume-abc123"))
            .expect_err("forbidden consume must fail"),
        RecruitError::Forbidden
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(
        409,
        r#"{"error":{"code":"VERSION_CONFLICT","message":"Handoff changed; reload it."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.consume_hire_handoff(&hire_consume_req(), "rec-hire-consume-abc123"))
        .expect_err("conflicting consume must fail");
    assert_eq!(
        err,
        RecruitError::Conflict("Handoff changed; reload it.".to_owned())
    );
    assert_not_locks(&err);
    assert_eq!(rec.calls().len(), 1);
    for body in [
        r#"{"data":{"id":"x","handoffId":"other","personId":"person-1","engagementId":"eng-1","compensationId":"comp-1","status":"consumed","version":1,"reconciled":true},"context":{}}"#,
        r#"{"data":{"id":"x","handoffId":"hire1","personId":"person-1","engagementId":"eng-1","compensationId":"comp-1","status":"consumed","version":2,"reconciled":true},"context":{}}"#,
        r#"{"data":{"id":"x","handoffId":"hire1","personId":"person-1","engagementId":"eng-1","compensationId":"comp-1","status":"open","version":1,"reconciled":true},"context":{}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.consume_hire_handoff(&hire_consume_req(), "rec-hire-consume-abc123"))
            .expect_err("malformed consumption must fail closed");
        assert!(matches!(err, RecruitError::Unavailable(_)), "{err:?}");
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let base = hire_consume_req();
    let variants = [
        HireConsume {
            expected_candidate_version: 0,
            ..base.clone()
        },
        HireConsume {
            country_code: "THA".to_owned(),
            ..base.clone()
        },
        HireConsume {
            pay_group_id: "  ".to_owned(),
            ..base.clone()
        },
        HireConsume {
            expected_person_version: None,
            ..base.clone()
        },
        HireConsume {
            reconcile_person_id: None,
            ..base.clone()
        },
        HireConsume {
            evidence_ref: "short".to_owned(),
            ..base.clone()
        },
    ];
    for req in &variants {
        let err = run(port.consume_hire_handoff(req, "rec-hire-consume-abc123"))
            .expect_err("invalid consume input must fail locally");
        assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
        assert_not_locks(&err);
    }
    let err = run(port.consume_hire_handoff(&base, "short"))
        .expect_err("short idempotency key must fail locally");
    assert!(matches!(err, RecruitError::Invalid(_)), "{err}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_hire_commands_unknown_result_locks_held_draft() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.create_hire_pay_group(&hire_pay_group_req(), "rec-hire-pay-group-abc123"))
        .expect_err("unknown pay group result must fail");
    assert!(matches!(err, RecruitError::Unavailable(_)), "{err:?}");
    assert_locks(&err);
    let err = run(port.consume_hire_handoff(&hire_consume_req(), "rec-hire-consume-abc123"))
        .expect_err("unknown consumption result must fail");
    assert!(matches!(err, RecruitError::Unavailable(_)), "{err:?}");
    assert_locks(&err);
}

#[test]
fn http_sequential_context_user_switch_clears_prior_actor_then_valid_actor_sends_once() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let rec = Rec::new(200, r#"{"data":{"requisitions":[]},"context":{}}"#);
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("actor-a")
    .with_context_user("bad\nactor-b");
    run(port.list_requisitions()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let port = port.with_context_user("actor-c");
    run(port.list_requisitions()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    assert_eq!(user_headers(&calls[1].2), vec!["actor-c"]);
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn scope_key_keeps_same_holding_port_state_and_remounts_foreign_navigation() {
    let port: Arc<dyn RecruitPort> = Arc::new(Mock::sample());
    let same_port = port.clone();
    let other_port: Arc<dyn RecruitPort> = Arc::new(Mock::sample());
    let here = scope_key("acme", &port);
    assert_eq!(here, scope_key("acme", &same_port));
    assert_ne!(here, scope_key("other", &port));
    assert_ne!(here, scope_key("acme", &other_port));
    assert_ne!(here, scope_key("", &port));
}

#[derive(Clone)]
struct Seq {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    replies: Arc<Mutex<VecDeque<Result<(u16, String), String>>>>,
}

impl Seq {
    fn new(replies: Vec<Result<(u16, String), String>>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }

    fn next(&self) -> Result<TransportResponse, String> {
        let reply = self
            .replies
            .lock()
            .expect("reply lock")
            .pop_front()
            .expect("queued reply");
        match reply {
            Ok((status, body)) => Ok(TransportResponse { status, body }),
            Err(message) => Err(message),
        }
    }
}

impl Transport for Seq {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        self.next()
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
        self.next()
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by reads".to_owned())
    }
}

#[test]
fn http_application_retry_replay_then_stale_requisition_response_is_hidden() {
    let seq = Seq::new(vec![
        Err("connection refused".to_owned()),
        Ok((
            200,
            r#"{"data":{"id":"app1","status":"interview","version":3},"context":{}}"#.to_owned(),
        )),
        Ok((
            200,
            r#"{"data":{"requisition":{"id":"req1","job_title":"Engineer","openings":3,"target_start_date":"2027-01-15","status":"open","version":2},"events":[]},"context":{}}"#.to_owned(),
        )),
    ]);
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        seq.clone(),
    )
    .with_context(ctx());
    let err = run(port.change_application(
        "app1",
        ApplicationAction::Interview,
        2,
        "Panel scheduled for Tuesday",
        None,
        Some((1_800_003_600_000, 1_800_007_200_000)),
        "applied",
        "rec-application-change-test1",
    ))
    .expect_err("first attempt must be unknown");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    let receipt = run(port.change_application(
        "app1",
        ApplicationAction::Interview,
        2,
        "Panel scheduled for Tuesday",
        None,
        Some((1_800_003_600_000, 1_800_007_200_000)),
        "applied",
        "rec-application-change-test1",
    ))
    .expect("retry receipt");
    assert_eq!(receipt.id, "app1");
    assert_eq!(receipt.status, "interview");
    assert_eq!(receipt.version, 3);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some("rec-application-change-test1")
    );
    let got = run(port.get_requisition("req1")).expect("requisition read");
    let result: Result<Option<Requisition>, RecruitError> = Ok(got);
    assert!(matches!(
        requisition_view(false, Some(&result), Some("req2")),
        View::Wait
    ));
    assert!(matches!(
        requisition_view(true, Some(&result), Some("req1")),
        View::Wait
    ));
    match requisition_view(false, Some(&result), Some("req1")) {
        View::Ready(Some(req)) => assert_eq!(req.id, "req1"),
        View::Ready(None) => panic!("matching requisition must be ready"),
        View::Wait => panic!("matching requisition must not wait"),
        View::Fail(_) => panic!("matching requisition must not fail"),
    }
    let calls = seq.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].0, "GET");
    assert_eq!(
        calls[2].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/talent/requisitions/req1"
    );
}

#[test]
fn stale_hire_workspace_and_failed_reload_cannot_remain_actionable() {
    let rec = Rec::new(
        200,
        &format!(r#"{{"data":{},"context":{{}}}}"#, hire_workspace_body()),
    );
    let port = http(rec.clone());
    let prior = run(port.get_hire_workspace("hire1"))
        .expect("hire workspace read")
        .expect("workspace present");
    assert_eq!(prior.handoff.id, "hire1");
    assert!(can_consume_hire_handoff(&prior));
    let ready: Result<Option<HireWorkspace>, RecruitError> = Ok(Some(prior));
    assert!(matches!(
        hire_workspace_view(false, Some(&ready), Some("hire2")),
        View::Wait
    ));
    assert!(matches!(
        hire_workspace_view(false, Some(&ready), None),
        View::Wait
    ));
    assert!(matches!(
        hire_workspace_view(true, Some(&ready), Some("hire1")),
        View::Wait
    ));
    match hire_workspace_view(false, Some(&ready), Some("hire1")) {
        View::Ready(Some(found)) => {
            assert_eq!(found.handoff.id, "hire1");
            assert!(can_consume_hire_handoff(&found));
        }
        View::Ready(None) => panic!("matching hire workspace must be ready"),
        View::Wait => panic!("matching hire workspace must not wait"),
        View::Fail(_) => panic!("matching hire workspace must not fail"),
    }
    for error in [RecruitError::Forbidden, RecruitError::Unauthorized] {
        let failed: Result<Option<HireWorkspace>, RecruitError> = Err(error.clone());
        match hire_workspace_view(false, Some(&failed), Some("hire1")) {
            View::Fail(found) => assert_eq!(*found, error),
            View::Ready(_) => panic!("failed reload must not expose a workspace"),
            View::Wait => panic!("failed reload must surface its error"),
        }
        assert!(matches!(
            hire_workspace_view(true, Some(&failed), Some("hire1")),
            View::Wait
        ));
    }
    let absent: Result<Option<HireWorkspace>, RecruitError> = Ok(None);
    assert!(matches!(
        hire_workspace_view(false, Some(&absent), Some("hire1")),
        View::Ready(None)
    ));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_candidate_privacy_retry_replay_preserves_selection_across_permission_change() {
    let seq = Seq::new(vec![
        Err("connection refused".to_owned()),
        Ok((
            200,
            r#"{"data":{"id":"cand1","status":"withdrawn","version":4,"privacyHold":true},"context":{}}"#.to_owned(),
        )),
    ]);
    let port = HttpRecruitPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        seq.clone(),
    )
    .with_context(ctx());
    let err = run(port.change_candidate_privacy(
        "cand1",
        PrivacyAction::Withdraw,
        3,
        "Candidate withdrew consent",
        "rec-privacy-change-test1",
    ))
    .expect_err("first privacy attempt must be unknown");
    assert_eq!(
        err,
        RecruitError::Unavailable("connection refused".to_owned())
    );
    assert_locks(&err);
    let prior = Mock::sample().privacy.expect("privacy fixture");
    let denied: Result<Option<CandidatePrivacy>, RecruitError> = Err(RecruitError::Forbidden);
    match candidate_privacy_view(false, Some(&denied), Some("cand1")) {
        View::Fail(found) => {
            assert_eq!(*found, RecruitError::Forbidden);
            assert_not_locks(found);
            assert!(!held_uncertain(true, Some(found)));
        }
        _ => panic!("forbidden reload must fail closed for cand1"),
    }
    let expired: Result<Option<CandidatePrivacy>, RecruitError> =
        Err(RecruitError::Unauthorized);
    match candidate_privacy_view(false, Some(&expired), Some("cand1")) {
        View::Fail(found) => assert_locks(found),
        _ => panic!("unauthorized reload must stay retryable for cand1"),
    }
    let ready: Result<Option<CandidatePrivacy>, RecruitError> = Ok(Some(prior));
    assert!(matches!(
        candidate_privacy_view(false, Some(&ready), Some("cand9")),
        View::Wait
    ));
    match candidate_privacy_view(false, Some(&ready), Some("cand1")) {
        View::Ready(Some(found)) => assert_eq!(found.id, "cand1"),
        _ => panic!("cand1 selection must survive the permission change"),
    }
    let receipt = run(port.change_candidate_privacy(
        "cand1",
        PrivacyAction::Withdraw,
        3,
        "Candidate withdrew consent",
        "rec-privacy-change-test1",
    ))
    .expect("privacy retry receipt");
    assert_eq!(receipt.id, "cand1");
    assert_eq!(receipt.status, "withdrawn");
    assert_eq!(receipt.version, 4);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some("rec-privacy-change-test1")
    );
}

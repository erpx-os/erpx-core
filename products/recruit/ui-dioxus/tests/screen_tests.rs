use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_recruit_product_ui::port::{
    Application, ApplicationDetail, ApplicationPage, Candidate, CandidatePrivacy, Fut,
    HttpRecruitPort, Owner, PrivacyAction, PrivacyReceipt, RecruitError, RecruitPort, Requisition,
    RequisitionAction, RequisitionPage, RequisitionReceipt, Workspace,
};
use erpx_recruit_product_ui::screens::{
    application_create_ok, application_rows, can_create_application, can_create_candidate,
    candidate_draft_ok, error_line, requisition_rows, retryable,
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
    assert_eq!(err, RecruitError::Unauthorized);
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
    assert_eq!(err, RecruitError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"TALENT_PRIVACY_FORBIDDEN","message":"Candidate data requires Talent reviewer access."}}"#,
    ));
    let err = run(port.list_requisitions()).expect_err("denied list must fail");
    assert_eq!(err, RecruitError::Unauthorized);
}

#[test]
fn http_denied_by_id_detail_reads_are_unauthorized() {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"TALENT_PRIVACY_FORBIDDEN","message":"Candidate data requires Talent reviewer access."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_requisition("req1")).expect_err("denied detail must fail");
    assert_eq!(err, RecruitError::Unauthorized);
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
    assert_eq!(err, RecruitError::Unauthorized);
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
    assert_eq!(err, RecruitError::Unauthorized);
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
    assert_eq!(err, RecruitError::Unauthorized);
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
                status: "active".to_owned(),
                version: 1,
            },
            Candidate {
                id: "cand2".to_owned(),
                name: "John Smith".to_owned(),
                status: "withdrawn".to_owned(),
                version: 3,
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

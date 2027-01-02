use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};
use erpx_learn_product_ui::port::{
    Assignment, AssignmentAction, AssignmentChange, AssignmentDetail, AssignmentPage,
    AssignmentRequest, BenefitConsumption, CertificateRevocation, Course, CourseAction,
    CourseChange, CoursePage, CourseRequest, DocumentLink, DocumentPage, DocumentSet,
    EligibilityQuery, EvidenceCursor, EvidenceQuery, EvidenceSearchQuery, ExecutiveMetricKind,
    ExecutiveMetricQuery, Fut, HttpLearnPort, LearnError, LearnPort, MetricBreakdown, MetricPage,
    MetricRow, WorkerAccount, WorkerDepartment, WorkerEngagement, WorkerNamed,
    WorkerPersonOption, WorkerPlacementRequest, WorkerPosition, WorkerPrepare, WorkerPreview,
    WorkerProfile, WorkerSelection, WorkerView,
};
use erpx_learn_product_ui::screens::{
    can_read_certificate_documents, can_read_course_documents, document_lines, size_text,
};
use erpx_learn_product_ui::screens::{
    ChangeDraft, ConsumeDraft, CourseChangeDraft, CourseCreateDraft, EnrollDraft, LearnAssignmentDraft,
    LearnCourseDraft, RevokeDraft, WorkerCancelDraft, WorkerForm, WorkerMode, WorkerPrepareDraft,
    WorkerSubmitDraft, AssignmentRecordPaneSection, AssignmentRecordSection, CourseRecordPane,
    CourseRecordPaneSection, LearnerRecordPaneSection, LearnerSettings, actions_for, assignment_rows, attachment_ids_of, can_cancel_worker, can_link,
    can_prepare, can_preview_worker, can_submit_worker, course_rows, day_ms, dur_text, effective_at_ms,
    effective_pick, error_line, filter_courses, learn_assignment_dirty, learn_course_dirty, metric_lines,
    View, learn_scope, plan_cancel, plan_draft, plan_metric, plan_prepare, plan_submit,
    readiness_text, record_section, replay_held, retryable, review_selection, same_company,
    submit_busy,
    score_text, scoped_view, search_assignments, settle_scope,
    worker_create_ok, worker_modes_for, worker_placement_request as placement_request_of,
    worker_preview_state, worker_selection_changed, worker_source_of,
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
    writes: Arc<Option<Result<(u16, String), String>>>,
    gets: Arc<Mutex<std::collections::VecDeque<(u16, String)>>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            writes: Arc::new(None),
            gets: Arc::new(Mutex::new(std::collections::VecDeque::new())),
        }
    }

    fn posting(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            writes: Arc::new(Some(Ok((status, body.to_owned())))),
            gets: Arc::new(Mutex::new(std::collections::VecDeque::new())),
        }
    }

    fn split(get_status: u16, get_body: &str, post_status: u16, post_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((get_status, get_body.to_owned()))),
            writes: Arc::new(Some(Ok((post_status, post_body.to_owned())))),
            gets: Arc::new(Mutex::new(std::collections::VecDeque::new())),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
            writes: Arc::new(None),
            gets: Arc::new(Mutex::new(std::collections::VecDeque::new())),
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
        if let Some((status, body)) = self.gets.lock().expect("gets lock").pop_front() {
            return Ok(TransportResponse { status, body });
        }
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
        match self.writes.as_ref() {
            Some(Ok((status, reply))) => Ok(TransportResponse {
                status: *status,
                body: reply.clone(),
            }),
            Some(Err(message)) => Err(message.clone()),
            None => match self.reply.as_ref() {
                Err(message) => Err(message.clone()),
                Ok(_) => Err("post is not used by reads".to_owned()),
            },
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
    courses: Vec<Course>,
    assignments: Vec<Assignment>,
    fail: Option<LearnError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            courses: vec![
                Course {
                    id: "c1".to_owned(),
                    title: "Safety basics".to_owned(),
                    description: "Shop floor safety".to_owned(),
                    provider: "Acme Learn".to_owned(),
                    duration_min: 45,
                    required_for: "All staff".to_owned(),
                    state: "published".to_owned(),
                    version: 1,
                    created_by: "u1".to_owned(),
                    can_read_documents: true,
                    can_manage_documents: true,
                },
                Course {
                    id: "c2".to_owned(),
                    title: "Privacy".to_owned(),
                    description: "Data handling".to_owned(),
                    provider: "Northstar".to_owned(),
                    duration_min: 30,
                    required_for: String::new(),
                    state: "draft".to_owned(),
                    version: 1,
                    created_by: "u1".to_owned(),
                    can_read_documents: true,
                    can_manage_documents: true,
                },
            ],
            assignments: vec![
                Assignment {
                    id: "a1".to_owned(),
                    course_id: "c1".to_owned(),
                    course_title: "Safety basics".to_owned(),
                    learner_name: "Niran".to_owned(),
                    due_date: "2026-01-15".to_owned(),
                    state: "in_progress".to_owned(),
                    score_bps: Some(9000),
                },
                Assignment {
                    id: "a2".to_owned(),
                    course_id: "c2".to_owned(),
                    course_title: "Privacy".to_owned(),
                    learner_name: "Mali".to_owned(),
                    due_date: "2026-02-01".to_owned(),
                    state: "assigned".to_owned(),
                    score_bps: None,
                },
            ],
            fail: None,
        }
    }
}

impl LearnPort for Mock {
    fn list_courses<'a>(&'a self) -> Fut<'a, CoursePage> {
        let page = CoursePage {
            items: self.courses.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_course<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Course>> {
        let found = self.courses.iter().find(|course| course.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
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
        let found = self
            .assignments
            .iter()
            .find(|item| item.id == id)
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
fn mock_course_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_courses()).expect("course page");
    let rows = course_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Safety basics");
    assert_eq!(rows[0].sub, "Acme Learn · published");
    assert_eq!(rows[0].amount, "45 min");
    let found = run(mock.get_course("c2")).expect("course read");
    assert_eq!(found.map(|course| course.title), Some("Privacy".to_owned()));
    let absent = run(mock.get_course("gone")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn mock_assignment_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_assignments()).expect("assignment page");
    let rows = assignment_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Safety basics");
    assert_eq!(rows[0].sub, "Niran · in_progress");
    assert_eq!(rows[0].amount, "90%");
    assert_eq!(rows[1].amount, "");
    let found = run(mock.get_assignment("a1")).expect("assignment read");
    assert_eq!(
        found.map(|item| item.learner_name),
        Some("Niran".to_owned())
    );
}

#[test]
fn empty_pages_have_no_rows() {
    let courses = CoursePage { items: Vec::new() };
    let assignments = AssignmentPage { items: Vec::new() };
    assert!(course_rows(&courses).is_empty());
    assert!(assignment_rows(&assignments).is_empty());
}

#[test]
fn dur_and_score_text() {
    assert_eq!(dur_text(45), "45 min");
    assert_eq!(dur_text(0), "0 min");
    assert_eq!(score_text(Some(9000)), "90%");
    assert_eq!(score_text(Some(9050)), "90.5%");
    assert_eq!(score_text(Some(9055)), "90.55%");
    assert_eq!(score_text(Some(0)), "0%");
    assert_eq!(score_text(Some(-500)), "-5%");
    assert_eq!(score_text(None), "");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&LearnError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&LearnError::Unauthorized));
    assert_eq!(
        error_line(&LearnError::Forbidden),
        "You do not have permission to do that. Ask your administrator for access to Learning."
    );
    assert!(!retryable(&LearnError::Forbidden));
    assert!(!replay_held(
        &Some("held".to_owned()),
        Some(&LearnError::Forbidden)
    ));
    assert_eq!(
        error_line(&LearnError::PackageRequired),
        "Your current Company package does not include this Learning command."
    );
    assert!(!retryable(&LearnError::PackageRequired));
    assert!(!replay_held(
        &Some("held".to_owned()),
        Some(&LearnError::PackageRequired)
    ));
    assert_eq!(
        error_line(&LearnError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&LearnError::NotFound));
    assert_eq!(
        error_line(&LearnError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&LearnError::Unavailable("down".to_owned())));
    assert!(!retryable(&LearnError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(LearnError::Unavailable("down".to_owned()));
    let err = run(mock.list_courses()).expect_err("page must fail");
    assert_eq!(err, LearnError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpLearnPort<Rec> {
    HttpLearnPort::new(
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

fn stamp_values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
    headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
        .collect()
}

const STAMP_NAMES: [&str; 11] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
];

fn forged_headers() -> Vec<(String, String)> {
    vec![
        ("x-erpx-context-company".to_owned(), "null".to_owned()),
        ("x-erpx-context-assignment".to_owned(), "null".to_owned()),
        ("x-erpx-context-revision".to_owned(), "null".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "null".to_owned(),
        ),
        ("x-erpx-workspace-branch".to_owned(), "branch-evil".to_owned()),
        (
            "x-erpx-workspace-department".to_owned(),
            "department-evil".to_owned(),
        ),
        ("x-erpx-context-branch".to_owned(), "branch-evil".to_owned()),
        (
            "x-erpx-context-department".to_owned(),
            "department-evil".to_owned(),
        ),
        ("x-erpx-context-module".to_owned(), "crm".to_owned()),
        ("x-erpx-context-destination".to_owned(), "evil".to_owned()),
        ("x-erpx-context-proof".to_owned(), "forged".to_owned()),
    ]
}

fn assert_no_stamps(headers: &[(String, String)]) {
    for name in STAMP_NAMES {
        assert!(stamp_values(headers, name).is_empty(), "{name}");
    }
}

fn assert_signed_in_stamps(headers: &[(String, String)]) {
    for (name, want) in [
        ("x-erpx-context-company", "co1"),
        ("x-erpx-context-assignment", "asg1"),
        ("x-erpx-context-revision", "7"),
        ("x-erpx-context-assignment-version", "3"),
        ("x-erpx-workspace-branch", "bkk"),
    ] {
        assert_eq!(stamp_values(headers, name), vec![want], "{name}");
    }
    for name in [
        "x-erpx-workspace-department",
        "x-erpx-context-branch",
        "x-erpx-context-department",
        "x-erpx-context-module",
        "x-erpx-context-destination",
        "x-erpx-context-proof",
    ] {
        assert!(stamp_values(headers, name).is_empty(), "{name}");
    }
    for (name, value) in headers {
        if STAMP_NAMES
            .iter()
            .any(|seen| seen.eq_ignore_ascii_case(name))
        {
            assert!(!value.is_empty() && value != "null", "{name}");
        }
    }
}

const WS_BODY: &str = r#"{"data":{"courses":[{"id":"c1","company_id":"co1","title":"Safety basics","description":"Shop floor safety","provider":"Acme Learn","duration_minutes":45,"required_for":"All staff","status":"published","created_by":"u1","reviewed_by":"u2","reviewed_at":1,"version":1,"created_at":1,"updated_at":1,"can_read_documents":true,"can_manage_documents":true},{"id":"c2","company_id":"co1","title":"Privacy","description":"Data handling","provider":"Northstar","duration_minutes":30,"required_for":null,"status":"draft","created_by":"u1","reviewed_by":null,"reviewed_at":null,"version":1,"created_at":1,"updated_at":1,"can_read_documents":true,"can_manage_documents":true}],"assignments":[{"id":"a1","company_id":"co1","branch_id":"b1","department_id":null,"course_id":"c1","course_version":1,"learner_id":"p1","due_date":"2026-01-15","status":"in_progress","attendance":null,"score_bps":9000,"result_evidence":null,"completion_reason":null,"created_by":"u2","version":2,"created_at":1,"updated_at":2,"course_title":"Safety basics","required_for":"All staff","learner_name":"Niran","learner_eligible":1}],"people":[],"canWrite":true,"canReview":false,"actorId":"u1"},"context":{}}"#;

const COURSE_BODY: &str = r#"{"data":{"id":"c2","company_id":"co1","title":"Privacy","description":"Data handling","provider":"Northstar","duration_minutes":30,"required_for":null,"status":"draft","created_by":"u1","reviewed_by":null,"reviewed_at":null,"version":1,"created_at":1,"updated_at":1,"can_read_documents":true,"can_manage_documents":true},"context":{}}"#;

const DETAIL_BODY: &str = r#"{"data":{"courses":[],"assignments":[],"people":[],"canWrite":true,"canReview":false,"actorId":"u1","assignment":{"id":"a1","company_id":"co1","branch_id":"b1","department_id":null,"course_id":"c1","course_version":2,"learner_id":"p1","due_date":"2026-01-15","status":"completed","attendance":"attended","score_bps":9050,"result_evidence":"sheet","completion_reason":"done","created_by":"u2","version":3,"created_at":1,"updated_at":3,"course_title":"Safety basics","required_for":"All staff","learner_name":"Niran","learner_eligible":1},"history":[],"handoff":null,"certificate":null,"canReadDocuments":true,"canManageDocuments":true,"benefitContinuation":null},"context":{}}"#;

#[test]
fn http_list_courses_request_shape() {
    let rec = Rec::new(200, WS_BODY);
    let port = http(rec.clone());
    let page = run(port.list_courses()).expect("page");
    assert_eq!(page.items.len(), 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/workspace"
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
fn http_list_courses_parse_page() {
    let port = http(Rec::new(200, WS_BODY));
    let page = run(port.list_courses()).expect("page");
    assert_eq!(page.items.len(), 2);
    let first = &page.items[0];
    assert_eq!(first.id, "c1");
    assert_eq!(first.title, "Safety basics");
    assert_eq!(first.provider, "Acme Learn");
    assert_eq!(first.duration_min, 45);
    assert_eq!(first.required_for, "All staff");
    assert_eq!(first.state, "published");
    assert_eq!(page.items[1].required_for, "");
    assert_eq!(page.items[1].state, "draft");
}

#[test]
fn signed_in_stamps_present_once_on_read_and_write() {
    let read_rec = Rec::new(200, WS_BODY);
    let read_port = http(read_rec.clone());
    run(read_port.list_courses()).expect("page");
    let read_calls = read_rec.calls();
    assert_eq!(read_calls.len(), 1);
    for (_, _, headers) in &read_calls {
        assert_signed_in_stamps(headers);
    }
    let body = created_course_body();
    let write_rec = Rec::split(200, &body, 201, COURSE_RECEIPT);
    let write_port = http(write_rec.clone());
    run(write_port.create_course(&new_course_request(), "learn-course-key-1"))
        .expect("created course");
    let write_calls = write_rec.calls();
    assert_eq!(write_calls.len(), 2);
    for (_, _, headers) in &write_calls {
        assert_signed_in_stamps(headers);
    }
}

#[test]
fn forged_and_null_stamps_never_reach_transport_without_context() {
    let rec = Rec::new(200, WS_BODY);
    let port = HttpLearnPort::new(
        "http://127.0.0.1:4100",
        "acme",
        forged_headers(),
        rec.clone(),
    );
    let page = run(port.list_courses()).expect("page");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "c1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_no_stamps(&calls[0].2);
}

#[test]
fn forged_company_stamp_is_replaced_by_signed_in_context() {
    let rec = Rec::new(200, WS_BODY);
    let mut headers = forged_headers();
    headers.push(("x-erpx-context-company".to_owned(), "co-evil".to_owned()));
    let port = HttpLearnPort::new("http://127.0.0.1:4100", "acme", headers, rec.clone())
        .with_context(ctx());
    let page = run(port.list_courses()).expect("page");
    assert_eq!(page.items[0].id, "c1");
    assert_eq!(page.items[0].title, "Safety basics");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_signed_in_stamps(&calls[0].2);
}

#[test]
fn http_window_switch_sends_only_selected_company_branch_and_role() {
    let rec = Rec::new(200, WS_BODY);
    let win_a = HttpLearnPort::new(
        "http://127.0.0.1:4100",
        "acme",
        forged_headers(),
        rec.clone(),
    )
    .with_context(ctx());
    let win_b = HttpLearnPort::new(
        "http://127.0.0.1:4100",
        "acme",
        forged_headers(),
        rec.clone(),
    )
    .with_context(
        Context::new(
            "co2",
            "asg2",
            9,
            5,
            Some("sin".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("window b context"),
    );
    assert_eq!(
        run(win_a.list_courses()).expect("window a page").items.len(),
        2
    );
    assert_eq!(
        run(win_b.list_courses()).expect("window b page").items.len(),
        2
    );
    let invalid = HttpLearnPort::new(
        "http://127.0.0.1:4100",
        "",
        forged_headers(),
        rec.clone(),
    )
    .with_context(
        Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("invalid window context"),
    );
    assert_eq!(
        run(invalid.list_courses()).expect_err("empty holding slug must fail"),
        LearnError::Invalid("holding slug is required".to_owned())
    );
    assert_eq!(rec.calls().len(), 2);
    assert!(Context::new("co2", "asg2", 9, 0, None, None).is_none());
    assert!(Context::new("co2", "asg2", 9, 5, Some("Bad Branch".to_owned()), None).is_none());
    assert!(Context::new("", "asg2", 9, 5, None, None).is_none());
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(
        run(win_a.list_courses()).expect("window a revisit").items.len(),
        2
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    for (call, company, assignment, revision, version, branch, department) in [
        (&calls[0], "co1", "asg1", "7", "3", Some("bkk"), None),
        (&calls[1], "co2", "asg2", "9", "5", Some("sin"), Some("ops")),
        (&calls[2], "co1", "asg1", "7", "3", Some("bkk"), None),
    ] {
        assert_eq!(call.0, "GET");
        assert_eq!(
            call.1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/learning/workspace"
        );
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some(company));
        assert_eq!(
            header(&call.2, "x-erpx-context-assignment"),
            Some(assignment)
        );
        assert_eq!(header(&call.2, "x-erpx-context-revision"), Some(revision));
        assert_eq!(
            header(&call.2, "x-erpx-context-assignment-version"),
            Some(version)
        );
        assert_eq!(header(&call.2, "x-erpx-workspace-branch"), branch);
        assert_eq!(header(&call.2, "x-erpx-workspace-department"), department);
        for (_, value) in &call.2 {
            assert!(!matches!(
                value.as_str(),
                "null" | "branch-evil" | "department-evil" | "crm" | "evil" | "forged"
            ));
        }
        for name in STAMP_NAMES {
            let want = match name {
                "x-erpx-context-company"
                | "x-erpx-context-assignment"
                | "x-erpx-context-revision"
                | "x-erpx-context-assignment-version" => 1,
                "x-erpx-workspace-branch" => usize::from(branch.is_some()),
                "x-erpx-workspace-department" => usize::from(department.is_some()),
                _ => 0,
            };
            assert_eq!(stamp_values(&call.2, name).len(), want, "{name}");
        }
    }
}

#[test]
fn unstamped_port_sends_no_stamps_and_401_maps_to_unauthorized() {
    let rec = Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    );
    let port = HttpLearnPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
    let err = run(port.list_courses()).expect_err("signed out read must fail");
    assert_eq!(err, LearnError::Unauthorized);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_no_stamps(&calls[0].2);
}

#[test]
fn http_work_context_changed_read_is_conflict_not_retryable() {
    let rec = Rec::new(
        409,
        r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your work role changed. Reload and review before submitting."}}"#,
    );
    let port = http(rec);
    let err = run(port.list_courses()).expect_err("stale context read must fail");
    assert_eq!(
        err,
        LearnError::Conflict(
            "Your work role changed. Reload and review before submitting.".to_owned()
        )
    );
    assert_eq!(
        error_line(&err),
        "Your work role changed. Reload and review before submitting."
    );
    assert!(!retryable(&err));
    assert!(!replay_held(&Some("draft"), Some(&err)));
}

#[test]
fn http_conflict_on_write_is_conflict_not_unavailable() {
    let rec = Rec::posting(
        409,
        r#"{"error":{"code":"LEARNING_STATE_CHANGED","message":"The course changed. Reload and review before submitting."}}"#,
    );
    let port = http(rec);
    let err = run(port.create_course(&new_course_request(), "learn-course-key-1"))
        .expect_err("conflicting write must fail");
    assert_eq!(
        err,
        LearnError::Conflict(
            "The course changed. Reload and review before submitting.".to_owned()
        )
    );
    assert!(!retryable(&err));
    assert!(!replay_held(&Some("draft"), Some(&err)));
}

#[test]
fn http_list_assignments_parse_page() {
    let rec = Rec::new(200, WS_BODY);
    let port = http(rec.clone());
    let page = run(port.list_assignments()).expect("page");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.id, "a1");
    assert_eq!(item.course_id, "c1");
    assert_eq!(item.course_title, "Safety basics");
    assert_eq!(item.learner_name, "Niran");
    assert_eq!(item.due_date, "2026-01-15");
    assert_eq!(item.state, "in_progress");
    assert_eq!(item.score_bps, Some(9000));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/workspace"
    );
}

#[test]
fn http_get_course_reads_by_id_not_workspace() {
    let rec = Rec::new(200, COURSE_BODY);
    let port = http(rec.clone());
    let got = run(port.get_course("c2")).expect("course");
    let course = got.expect("some course");
    assert_eq!(course.id, "c2");
    assert_eq!(course.title, "Privacy");
    assert_eq!(course.description, "Data handling");
    assert_eq!(course.provider, "Northstar");
    assert_eq!(course.duration_min, 30);
    assert_eq!(course.required_for, "");
    assert_eq!(course.state, "draft");
    assert_eq!(course.version, 1);
    assert_eq!(course.created_by, "u1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/courses/c2"
    );
}

#[test]
fn http_get_assignment_parse_detail() {
    let rec = Rec::new(200, DETAIL_BODY);
    let port = http(rec.clone());
    let got = run(port.get_assignment("a1")).expect("assignment");
    let item = got.expect("some assignment");
    assert_eq!(item.state, "completed");
    assert_eq!(item.score_bps, Some(9050));
    assert_eq!(item.learner_name, "Niran");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/assignments/a1"
    );
}

#[test]
fn http_401_and_403_map_to_auth_errors() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_courses()).expect_err("must be unauthorized");
    assert_eq!(err, LearnError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_assignment("a1")).expect_err("must be unauthorized");
    assert_eq!(err, LearnError::Forbidden);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"LEARNING_ASSIGNMENT_NOT_FOUND","message":"Learning assignment not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_assignment("a9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_assignments()).expect_err("list 404 must fail");
    assert_eq!(err, LearnError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_assignments()).expect_err("must be unavailable");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"LEARNING_READ_UNAVAILABLE","message":"The workspace is unavailable."}}"#,
    ));
    let err = run(port.list_courses()).expect_err("must be unavailable");
    assert_eq!(
        err,
        LearnError::Unavailable("The workspace is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpLearnPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_courses()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        LearnError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_course("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        LearnError::Invalid("course id is required".to_owned())
    );
    let err = run(port.get_assignment("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        LearnError::Invalid("assignment id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_list_courses_missing_key_is_unavailable_not_empty() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"assignments":[],"people":[]},"context":{}}"#,
    ));
    let err = run(port.list_courses()).expect_err("missing courses must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("missing courses in Learning response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"courses":[],"people":[]},"context":{}}"#,
    ));
    let err = run(port.list_assignments()).expect_err("missing assignments must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("missing assignments in Learning response".to_owned())
    );
}

#[test]
fn http_list_courses_malformed_row_is_unavailable_not_partial() {
    let alias_body = r#"{"data":{"courses":[{"id":"c1","title":"Safety basics","description":"Shop floor safety","provider":"Acme Learn","durationMinutes":45,"required_for":"All staff","status":"published"}],"assignments":[]},"context":{}}"#;
    let port = http(Rec::new(200, alias_body));
    let err = run(port.list_courses()).expect_err("camelCase alias row must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed course row".to_owned())
    );
    let mixed_body = r#"{"data":{"courses":[{"id":"c1","title":"Safety basics","description":"Shop floor safety","provider":"Acme Learn","duration_minutes":45,"required_for":"All staff","status":"published"},{"id":"c2","description":"Data handling","provider":"Northstar","duration_minutes":30,"required_for":null,"status":"draft"}],"assignments":[]},"context":{}}"#;
    let port = http(Rec::new(200, mixed_body));
    let err = run(port.list_courses()).expect_err("titleless row must fail the whole list");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed course row".to_owned())
    );
}

#[test]
fn http_get_course_not_found_and_malformed_are_not_workspace() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"LEARNING_COURSE_NOT_FOUND","message":"Learning course not found in this Company."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(run(port.get_course("gone")).expect("read"), None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/courses/gone"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_course("c1")).expect_err("generic 404 must fail");
    assert_eq!(err, LearnError::NotFound);
    let port = http(Rec::new(200, WS_BODY));
    let err = run(port.get_course("c2")).expect_err("workspace shape must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed course row".to_owned())
    );
    let mismatched = COURSE_BODY.replace(r#""id":"c2""#, r#""id":"c1""#);
    assert_ne!(mismatched, COURSE_BODY);
    let port = http(Rec::new(200, &mismatched));
    let err = run(port.get_course("c2")).expect_err("mismatched id must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("course id mismatch".to_owned())
    );
}

#[test]
fn http_assignment_null_learner_name_is_empty_not_id() {
    let body = r#"{"data":{"courses":[],"assignments":[{"id":"a1","course_id":"c1","course_title":"Safety basics","learner_id":"p1","learner_name":null,"due_date":"2026-01-15","status":"assigned","score_bps":null}]},"context":{}}"#;
    let port = http(Rec::new(200, body));
    let page = run(port.list_assignments()).expect("page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].learner_name, "");
    assert_eq!(page.items[0].score_bps, None);
}

#[test]
fn http_assignment_missing_or_aliased_fields_are_unavailable() {
    let missing_name = r#"{"data":{"courses":[],"assignments":[{"id":"a1","course_id":"c1","course_title":"Safety basics","learner_id":"p1","due_date":"2026-01-15","status":"assigned","score_bps":9000}]},"context":{}}"#;
    let port = http(Rec::new(200, missing_name));
    let err = run(port.list_assignments()).expect_err("missing learner_name must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed assignment row".to_owned())
    );
    let aliased = r#"{"data":{"courses":[],"assignments":[{"id":"a1","courseId":"c1","courseTitle":"Safety basics","learnerName":"Niran","dueDate":"2026-01-15","state":"assigned","scoreBps":9000}]},"context":{}}"#;
    let port = http(Rec::new(200, aliased));
    let err = run(port.list_assignments()).expect_err("camelCase aliases must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed assignment row".to_owned())
    );
}

#[test]
fn http_get_assignment_generic_404_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_assignment("a1")).expect_err("generic 404 must fail");
    assert_eq!(err, LearnError::NotFound);
}

#[test]
fn http_get_assignment_missing_assignment_is_unavailable_not_none() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"courses":[],"assignments":[],"people":[]},"context":{}}"#,
    ));
    let err = run(port.get_assignment("a1")).expect_err("missing assignment must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("missing assignment".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"assignment":null},"context":{}}"#,
    ));
    let err = run(port.get_assignment("a1")).expect_err("null assignment must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("missing assignment".to_owned())
    );
}

#[test]
fn http_get_assignment_id_mismatch_is_unavailable() {
    let body = r#"{"data":{"assignment":{"id":"a2","course_id":"c1","course_title":"Safety basics","learner_name":"Niran","due_date":"2026-01-15","status":"completed","score_bps":9050}},"context":{}}"#;
    let port = http(Rec::new(200, body));
    let err = run(port.get_assignment("a1")).expect_err("mismatched id must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("assignment id mismatch".to_owned())
    );
}

#[test]
fn http_denied_list_is_package_required_not_empty() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"This Learning work requires its purchased capability or retained history."}}"#,
    ));
    let err = run(port.list_courses()).expect_err("denied list must fail");
    assert_eq!(err, LearnError::PackageRequired);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"LEARNING_PURCHASE_REQUIRED","message":"Your current Company package does not include this Learning command."}}"#,
    ));
    let err = run(port.list_courses()).expect_err("purchase denied list must fail");
    assert_eq!(err, LearnError::PackageRequired);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.list_courses()).expect_err("generic forbidden list must fail");
    assert_eq!(err, LearnError::Forbidden);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_assignment("a1")).expect_err("transport failure must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
}

const DETAIL_FULL_BODY: &str = r#"{"data":{"courses":[],"assignments":[],"people":[],"canWrite":true,"canReview":false,"actorId":"u1","assignment":{"id":"a1","company_id":"co1","branch_id":"b1","department_id":null,"course_id":"c1","course_version":2,"learner_id":"p1","due_date":"2026-01-15","status":"completed","attendance":"attended","score_bps":9050,"result_evidence":"sheet","completion_reason":"done","created_by":"u2","version":3,"created_at":1,"updated_at":3,"course_title":"Safety basics","required_for":"All staff","learner_name":"Niran","learner_eligible":1},"history":[{"id":"ev1","assignment_id":"a1","version":2,"action":"complete","actor_id":"u2","reason":"done","status":"completed","created_at":10}],"handoff":{"id":"h1","assignment_id":"a1","company_id":"co1","person_id":"p1","eligibility_code":"BC1","source_assignment_version":3,"status":"open","created_at":9},"certificate":{"id":"cert1","handoff_id":"h1","company_id":"co1","branch_id":"b1","department_id":null,"person_id":"p1","assignment_id":"a1","source_assignment_version":3,"eligibility_code":"BC1","valid_from":"2026-01-15","expires_on":null,"completion_kind":"completed","evidence_ref":"sheet-1","issued_by":"u2","created_at":11,"revocation_id":null},"canReadDocuments":true,"canManageDocuments":true,"benefitContinuation":{"eligibilityCode":"BC1"}},"context":{}}"#;

#[test]
fn http_get_assignment_detail_full_fidelity() {
    let rec = Rec::new(200, DETAIL_FULL_BODY);
    let port = http(rec.clone());
    let got = run(port.get_assignment_detail("a1")).expect("detail read");
    let detail = got.expect("some detail");
    assert_eq!(detail.assignment.id, "a1");
    assert_eq!(detail.assignment.state, "completed");
    assert_eq!(detail.assignment.score_bps, Some(9050));
    assert_eq!(detail.assignment.learner_name, "Niran");
    assert_eq!(detail.attendance, "attended");
    assert_eq!(detail.result_evidence, "sheet");
    assert_eq!(detail.completion_reason, "done");
    assert_eq!(detail.required_for, "All staff");
    assert_eq!(detail.version, 3);
    assert_eq!(detail.learner_id, "p1");
    assert!(detail.learner_eligible);
    assert!(detail.can_write);
    assert!(!detail.can_review);
    assert!(detail.can_read_documents);
    assert!(detail.can_manage_documents);
    assert_eq!(detail.actor_id, "u1");
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.history[0].id, "ev1");
    assert_eq!(detail.history[0].action, "complete");
    assert_eq!(detail.history[0].actor_id, "u2");
    assert_eq!(detail.history[0].reason, "done");
    assert_eq!(detail.history[0].state, "completed");
    assert_eq!(detail.history[0].created_at, 10);
    let handoff = detail.handoff.expect("some handoff");
    assert_eq!(handoff.id, "h1");
    assert_eq!(handoff.status, "open");
    assert_eq!(handoff.eligibility_code, "BC1");
    assert_eq!(handoff.source_assignment_version, 3);
    let cert = detail.certificate.expect("some certificate");
    assert_eq!(cert.id, "cert1");
    assert_eq!(cert.completion_kind, "completed");
    assert_eq!(cert.eligibility_code, "BC1");
    assert_eq!(cert.valid_from, "2026-01-15");
    assert_eq!(cert.expires_on, "");
    assert_eq!(cert.evidence_ref, "sheet-1");
    assert_eq!(cert.source_assignment_version, 3);
    assert_eq!(cert.revocation_id, "");
    assert_eq!(detail.benefit_code.as_deref(), Some("BC1"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/assignments/a1"
    );
}

#[test]
fn http_get_assignment_detail_not_found_and_errors() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"LEARNING_ASSIGNMENT_NOT_FOUND","message":"Learning assignment not found in this scope."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_assignment_detail("a9")).expect("read"),
        None
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/assignments/a9"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_assignment_detail("a1")).expect_err("generic 404 must fail");
    assert_eq!(err, LearnError::NotFound);
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.get_assignment_detail("a1")).expect_err("transport must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_assignment_detail("a1")).expect_err("denied detail must fail");
    assert_eq!(err, LearnError::Forbidden);
    let rec = Rec::new(200, DETAIL_FULL_BODY);
    let port = http(rec.clone());
    let err = run(port.get_assignment_detail("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        LearnError::Invalid("assignment id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_assignment_detail_missing_fields_are_unavailable_not_fabricated() {
    let cases: Vec<(String, LearnError)> = vec![
        (
            DETAIL_FULL_BODY.replace(r#""attendance":"attended","#, ""),
            LearnError::Unavailable("malformed assignment row".to_owned()),
        ),
        (
            DETAIL_FULL_BODY.replace(r#","benefitContinuation":{"eligibilityCode":"BC1"}"#, ""),
            LearnError::Unavailable(
                "missing benefit continuation in Learning detail".to_owned(),
            ),
        ),
        (
            DETAIL_FULL_BODY.replace(r#""benefitContinuation":{"eligibilityCode":"BC1"}"#, r#""benefitContinuation":{"eligibilityCode":""}"#),
            LearnError::Unavailable("malformed benefit continuation".to_owned()),
        ),
        (
            DETAIL_FULL_BODY.replace(r#""handoff":{"id":"h1","assignment_id":"a1","company_id":"co1","person_id":"p1","eligibility_code":"BC1","source_assignment_version":3,"status":"open","created_at":9},"#, ""),
            LearnError::Unavailable("missing handoff in Learning detail".to_owned()),
        ),
        (
            DETAIL_FULL_BODY.replace(r#""canWrite":true,"#, ""),
            LearnError::Unavailable("missing canWrite in Learning detail".to_owned()),
        ),
        (
            DETAIL_FULL_BODY.replace(r#""canReadDocuments":true,"#, r#""canReadDocuments":"yes","#),
            LearnError::Unavailable("malformed document flags in Learning detail".to_owned()),
        ),
        (
            DETAIL_FULL_BODY.replace(r#""canManageDocuments":true,"#, r#""canManageDocuments":1,"#),
            LearnError::Unavailable("malformed document flags in Learning detail".to_owned()),
        ),
        (
            DETAIL_FULL_BODY.replace(r#""reason":"done","#, ""),
            LearnError::Unavailable("malformed history event".to_owned()),
        ),
        (
            DETAIL_FULL_BODY.replace(r#""expires_on":null,"#, ""),
            LearnError::Unavailable("malformed certificate".to_owned()),
        ),
        (
            DETAIL_FULL_BODY.replace(r#""source_assignment_version":3,"status":"open""#, r#""source_assignment_version":0,"status":"open""#),
            LearnError::Unavailable("malformed handoff".to_owned()),
        ),
    ];
    for (body, want) in cases {
        assert_ne!(body, DETAIL_FULL_BODY);
        let port = http(Rec::new(200, &body));
        let err = run(port.get_assignment_detail("a1")).expect_err("malformed detail must fail");
        assert_eq!(err, want);
    }
}

#[test]
fn http_get_course_transport_and_denied_are_errors_not_none() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.get_course("c1")).expect_err("transport must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/courses/c1"
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"This Learning work requires its purchased capability or retained history."}}"#,
    ));
    let err = run(port.get_course("c1")).expect_err("denied course must fail");
    assert_eq!(err, LearnError::PackageRequired);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"LEARNING_PURCHASE_REQUIRED","message":"Your current Company package does not include this Learning command."}}"#,
    ));
    let err = run(port.get_course("c1")).expect_err("purchase denied course must fail");
    assert_eq!(err, LearnError::PackageRequired);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_course("c1")).expect_err("generic forbidden course must fail");
    assert_eq!(err, LearnError::Forbidden);
}

#[test]
fn http_get_assignment_malformed_row_is_unavailable() {
    let body = r#"{"data":{"assignment":{"id":"a1","course_id":"c1","course_title":"Safety basics","learner_id":"p1","due_date":"2026-01-15","status":"completed","score_bps":9050}},"context":{}}"#;
    let port = http(Rec::new(200, body));
    let err = run(port.get_assignment("a1")).expect_err("missing learner_name must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed assignment row".to_owned())
    );
}

#[test]
fn http_get_workspace_access_request_and_strictness() {
    let body = r#"{"data":{"courses":[],"assignments":[],"people":[{"id":"p1","name":"Niran","branch_id":"b1","department_id":null},{"id":"p2","name":"Mali","branch_id":null,"department_id":null}],"canWrite":true,"canReview":true,"actorId":"u1"},"context":{}}"#;
    let rec = Rec::new(200, body);
    let port = http(rec.clone());
    let access = run(port.get_workspace_access()).expect("access read");
    assert!(access.can_write);
    assert!(access.can_review);
    assert_eq!(access.actor_id, "u1");
    assert_eq!(access.people.len(), 2);
    assert_eq!(access.people[0].id, "p1");
    assert_eq!(access.people[0].name, "Niran");
    assert_eq!(access.people[1].name, "Mali");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/workspace"
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"courses":[],"assignments":[],"people":[],"canReview":false,"actorId":"u1"},"context":{}}"#,
    ));
    let err = run(port.get_workspace_access()).expect_err("missing canWrite must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("missing canWrite in Learning workspace".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"courses":[],"assignments":[],"people":[{"id":"p1"}],"canWrite":true,"canReview":false,"actorId":"u1"},"context":{}}"#,
    ));
    let err = run(port.get_workspace_access()).expect_err("malformed person must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed person row".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_workspace_access()).expect_err("transport must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_workspace_access()).expect_err("denied access must fail");
    assert_eq!(err, LearnError::Forbidden);
}

#[test]
fn http_list_assignments_personal_request_shape() {
    let rec = Rec::new(200, WS_BODY);
    let port = http(rec.clone());
    let page = run(port.list_assignments_personal(true)).expect("personal page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "a1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/workspace?personal=true"
    );
    let rec = Rec::new(200, WS_BODY);
    let port = http(rec.clone());
    let page = run(port.list_assignments_personal(false)).expect("workspace page");
    assert_eq!(page.items.len(), 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/workspace"
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_assignments_personal(true)).expect_err("transport must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
}

fn eligibility_query() -> EligibilityQuery {
    EligibilityQuery {
        person_id: "p1".to_owned(),
        eligibility_code: "BC1".to_owned(),
        effective_date: "2026-12-01".to_owned(),
    }
}

const ELIGIBILITY_BODY: &str = r#"{"data":{"person_id":"p1","eligibility_code":"BC1","effective_date":"2026-12-01","eligible":true,"certificates":[{"id":"cert1","valid_from":"2026-01-15","expires_on":null,"completion_kind":"completed","current":true,"consumptions":[{"id":"cons1","election_id":"e1","purpose":"Benefits eligibility at election creation","created_at":5}]}]},"context":{}}"#;

#[test]
fn http_get_eligibility_facts_full_fidelity() {
    let rec = Rec::new(200, ELIGIBILITY_BODY);
    let port = http(rec.clone());
    let got = run(port.get_eligibility_facts(&eligibility_query())).expect("eligibility read");
    let facts = got.expect("some facts");
    assert_eq!(facts.person_id, "p1");
    assert_eq!(facts.eligibility_code, "BC1");
    assert_eq!(facts.effective_date, "2026-12-01");
    assert!(facts.eligible);
    assert_eq!(facts.certificates.len(), 1);
    let cert = &facts.certificates[0];
    assert_eq!(cert.id, "cert1");
    assert_eq!(cert.valid_from, "2026-01-15");
    assert_eq!(cert.expires_on, "");
    assert_eq!(cert.completion_kind, "completed");
    assert!(cert.current);
    assert_eq!(cert.consumptions.len(), 1);
    assert_eq!(cert.consumptions[0].id, "cons1");
    assert_eq!(cert.consumptions[0].election_id, "e1");
    assert_eq!(
        cert.consumptions[0].purpose,
        "Benefits eligibility at election creation"
    );
    assert_eq!(cert.consumptions[0].created_at, 5);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/eligibility/p1?code=BC1&effectiveDate=2026-12-01"
    );
}

#[test]
fn http_get_eligibility_facts_not_found_and_errors() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"LEARNING_ELIGIBILITY_NOT_FOUND","message":"Learning eligibility handoff not found in this scope."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_eligibility_facts(&eligibility_query())).expect("read"),
        None
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/eligibility/p1?code=BC1&effectiveDate=2026-12-01"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_eligibility_facts(&eligibility_query())).expect_err("generic 404 must fail");
    assert_eq!(err, LearnError::NotFound);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_eligibility_facts(&eligibility_query())).expect_err("transport must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_eligibility_facts(&eligibility_query())).expect_err("denied must fail");
    assert_eq!(err, LearnError::Forbidden);
}

#[test]
fn http_get_eligibility_facts_mismatch_and_malformed_are_unavailable() {
    let mismatched = ELIGIBILITY_BODY.replace(r#""person_id":"p1""#, r#""person_id":"p2""#);
    assert_ne!(mismatched, ELIGIBILITY_BODY);
    let port = http(Rec::new(200, &mismatched));
    let err = run(port.get_eligibility_facts(&eligibility_query())).expect_err("mismatch must fail");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Eligibility response did not match this learner, code and date. Check again."
                .to_owned()
        )
    );
    let missing_expires = ELIGIBILITY_BODY.replace(r#""expires_on":null,"#, "");
    assert_ne!(missing_expires, ELIGIBILITY_BODY);
    let port = http(Rec::new(200, &missing_expires));
    let err = run(port.get_eligibility_facts(&eligibility_query())).expect_err("missing expires_on must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed eligibility response".to_owned())
    );
    let empty = r#"{"data":{"person_id":"p1","eligibility_code":"BC1","effective_date":"2026-12-01","eligible":false,"certificates":[]},"context":{}}"#;
    let port = http(Rec::new(200, empty));
    let err = run(port.get_eligibility_facts(&eligibility_query())).expect_err("empty certificates must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed eligibility response".to_owned())
    );
}

#[test]
fn http_get_eligibility_facts_validation_stays_local() {
    let cases: Vec<(EligibilityQuery, LearnError)> = vec![
        (
            EligibilityQuery {
                person_id: String::new(),
                eligibility_code: "BC1".to_owned(),
                effective_date: "2026-12-01".to_owned(),
            },
            LearnError::Invalid(
                "Open an enrollment before checking eligibility.".to_owned(),
            ),
        ),
        (
            EligibilityQuery {
                person_id: "p1".to_owned(),
                eligibility_code: String::new(),
                effective_date: "2026-12-01".to_owned(),
            },
            LearnError::Invalid(
                "No benefit eligibility code is available for this enrollment.".to_owned(),
            ),
        ),
        (
            EligibilityQuery {
                person_id: "p1".to_owned(),
                eligibility_code: "BC1".to_owned(),
                effective_date: "2026-13-01".to_owned(),
            },
            LearnError::Invalid("Enter an effective date as YYYY-MM-DD.".to_owned()),
        ),
    ];
    for (query, want) in cases {
        let rec = Rec::new(200, ELIGIBILITY_BODY);
        let port = http(rec.clone());
        let err = run(port.get_eligibility_facts(&query)).expect_err("invalid query must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
}

#[test]
fn mock_detail_and_access_defaults_are_unavailable_not_fabricated() {
    let mock = Mock::sample();
    let err = run(mock.get_assignment_detail("a1")).expect_err("detail default must fail");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Assignment detail is not available in this workspace.".to_owned()
        )
    );
    let err = run(mock.get_workspace_access()).expect_err("access default must fail");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Learning workspace access is not available in this workspace.".to_owned()
        )
    );
    let err = run(mock.list_assignments_personal(true))
        .expect_err("personal default must fail closed");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Personal assignment list is not available in this workspace.".to_owned()
        )
    );
    let page = run(mock.list_assignments_personal(false)).expect("workspace list");
    assert_eq!(page.items.len(), 2);
}

fn detail(state: &str, learner: &str, actor: &str, eligible: bool, write: bool, review: bool) -> AssignmentDetail {
    AssignmentDetail {
        assignment: Assignment {
            id: "a1".to_owned(),
            course_id: "c1".to_owned(),
            course_title: "Safety basics".to_owned(),
            learner_name: "Niran".to_owned(),
            due_date: "2026-01-15".to_owned(),
            state: state.to_owned(),
            score_bps: None,
        },
        attendance: String::new(),
        result_evidence: String::new(),
        completion_reason: String::new(),
        required_for: String::new(),
        history: Vec::new(),
        handoff: None,
        certificate: None,
        benefit_code: None,
        version: 2,
        learner_id: learner.to_owned(),
        learner_eligible: eligible,
        can_write: write,
        can_review: review,
        can_read_documents: true,
        can_manage_documents: true,
        actor_id: actor.to_owned(),
    }
}

#[test]
fn actions_match_learner_and_reviewer_gates() {
    let own = detail("assigned", "p1", "p1", true, true, false);
    assert_eq!(actions_for(&own), vec![AssignmentAction::Start]);
    let own_progress = detail("in_progress", "p1", "p1", true, true, false);
    assert_eq!(actions_for(&own_progress), vec![AssignmentAction::Complete]);
    let reviewer = detail("assigned", "p2", "p1", true, true, true);
    assert_eq!(
        actions_for(&reviewer),
        vec![AssignmentAction::Waive, AssignmentAction::Cancel]
    );
    let ineligible = detail("assigned", "p1", "p1", false, true, true);
    assert_eq!(
        actions_for(&ineligible),
        vec![AssignmentAction::Waive, AssignmentAction::Cancel]
    );
    let read_only = detail("assigned", "p1", "p1", true, false, true);
    assert!(actions_for(&read_only).is_empty());
    let finished = detail("completed", "p1", "p1", true, true, true);
    assert!(actions_for(&finished).is_empty());
}

#[test]
fn effective_pick_advances_stale_default_to_allowed_action() {
    let own = detail("assigned", "p1", "p1", true, true, false);
    assert_eq!(
        effective_pick(&own, AssignmentAction::Start),
        AssignmentAction::Start
    );
    let own_progress = detail("in_progress", "p1", "p1", true, true, false);
    assert_eq!(
        effective_pick(&own_progress, AssignmentAction::Start),
        AssignmentAction::Complete
    );
    let reviewer = detail("assigned", "p2", "p1", true, true, true);
    assert_eq!(
        effective_pick(&reviewer, AssignmentAction::Complete),
        AssignmentAction::Waive
    );
    let finished = detail("completed", "p1", "p1", true, true, true);
    assert_eq!(
        effective_pick(&finished, AssignmentAction::Start),
        AssignmentAction::Start
    );
}

#[test]
fn plan_draft_reuses_held_key_for_same_change_only() {
    let own_progress = detail("in_progress", "p1", "p1", true, true, false);
    let first = plan_draft(
        &None,
        &own_progress,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "done reason",
        "",
        "",
        "",
    )
    .expect("complete draft");
    let held = Some(first.clone());
    let again = plan_draft(
        &held,
        &own_progress,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "done reason",
        "",
        "",
        "",
    )
    .expect("held draft");
    assert_eq!(again.key, first.key);
    let changed = plan_draft(
        &held,
        &own_progress,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "other reason",
        "",
        "",
        "",
    )
    .expect("changed draft");
    assert_ne!(changed.key, first.key);
    assert!(plan_draft(
        &None,
        &own_progress,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "no",
        "",
        "",
        "",
    )
    .is_none());
}

#[test]
fn css_fallbacks_are_canonical_horizon_pulse_values() {
    let css = include_str!("../src/learn.css");
    for want in [
        "var(--ui-brand,#2f69f5)",
        "var(--ui-brand-strong,#2457d6)",
        "var(--ui-brand-soft,#eaf0ff)",
        "var(--ui-ink-strong,#182534)",
        "var(--ui-muted,#586577)",
        "var(--ui-line,#dce2e9)",
        "var(--ui-line-strong,#b9c4d1)",
        "var(--ui-red,#a43f39)",
        "var(--ui-radius-md,9px)",
        "var(--ui-ease-standard,cubic-bezier(0.2,0,0,1))",
    ] {
        assert!(css.contains(want), "{want}");
    }
    for legacy in [
        "#1d5fb8", "#17202b", "#62748a", "#d8e0ea", "#e6ecf2", "#b9cbdf", "#eef4fc", "#b3261e",
    ] {
        assert!(!css.contains(legacy), "{legacy}");
    }
    assert!(css.contains("@media (prefers-reduced-motion: reduce)"));
    assert!(css.contains(":focus-visible"));
}

fn completions_query() -> ExecutiveMetricQuery {
    ExecutiveMetricQuery {
        kind: ExecutiveMetricKind::Completions,
        breakdown: MetricBreakdown::Month,
        from_ms: Some(1_767_225_600_000),
        to_ms: Some(1_775_001_600_000),
    }
}

#[test]
fn http_executive_metric_completions_request_and_parse() {
    let body = r#"{"data":[{"label":"2026-01","value":"2"},{"label":"2026-02","value":"5"}],"context":{}}"#;
    let rec = Rec::posting(200, body);
    let port = http(rec.clone());
    let page = run(port.get_executive_metric(&completions_query())).expect("metric page");
    assert_eq!(
        page.rows,
        vec![
            MetricRow {
                label: "2026-01".to_owned(),
                value: "2".to_owned(),
            },
            MetricRow {
                label: "2026-02".to_owned(),
                value: "5".to_owned(),
            },
        ]
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/executive-metric"
    );
    assert!(calls[0].0.contains(r#""metric":"learning-completions""#));
    assert!(calls[0].0.contains(r#""breakdown":"month""#));
    assert!(calls[0].0.contains(r#""from":1767225600000"#));
    assert!(calls[0].0.contains(r#""toExclusive":1775001600000"#));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
}

#[test]
fn http_executive_metric_overdue_parse_and_empty() {
    let query = ExecutiveMetricQuery {
        kind: ExecutiveMetricKind::OverdueRequired,
        breakdown: MetricBreakdown::Default,
        from_ms: None,
        to_ms: None,
    };
    let body = r#"{"data":[{"label":"Safety basics","value":"3"}],"context":{}}"#;
    let rec = Rec::posting(200, body);
    let port = http(rec.clone());
    let page = run(port.get_executive_metric(&query)).expect("metric page");
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].label, "Safety basics");
    assert_eq!(page.rows[0].value, "3");
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""metric":"overdue-required-learning""#));
    assert!(calls[0].0.contains(r#""breakdown":"default""#));
    assert!(!calls[0].0.contains("from"));
    let port = http(Rec::posting(200, r#"{"data":[],"context":{}}"#));
    let page = run(port.get_executive_metric(&query)).expect("empty metric page");
    assert!(page.rows.is_empty());
}

#[test]
fn http_executive_metric_validation_stays_local() {
    let cases: Vec<(ExecutiveMetricQuery, LearnError)> = vec![
        (
            ExecutiveMetricQuery {
                kind: ExecutiveMetricKind::Completions,
                breakdown: MetricBreakdown::Month,
                from_ms: None,
                to_ms: None,
            },
            LearnError::Invalid("Enter From and To dates for completions.".to_owned()),
        ),
        (
            ExecutiveMetricQuery {
                kind: ExecutiveMetricKind::Completions,
                breakdown: MetricBreakdown::Month,
                from_ms: Some(2_000),
                to_ms: Some(1_000),
            },
            LearnError::Invalid("Enter From before To for completions.".to_owned()),
        ),
        (
            ExecutiveMetricQuery {
                kind: ExecutiveMetricKind::Completions,
                breakdown: MetricBreakdown::Status,
                from_ms: Some(1_000),
                to_ms: Some(2_000),
            },
            LearnError::Invalid(
                "Status breakdown is not available for completions.".to_owned(),
            ),
        ),
        (
            ExecutiveMetricQuery {
                kind: ExecutiveMetricKind::OverdueRequired,
                breakdown: MetricBreakdown::Month,
                from_ms: None,
                to_ms: None,
            },
            LearnError::Invalid(
                "Month breakdown is not available for overdue learning.".to_owned(),
            ),
        ),
        (
            ExecutiveMetricQuery {
                kind: ExecutiveMetricKind::OverdueRequired,
                breakdown: MetricBreakdown::Default,
                from_ms: Some(1_000),
                to_ms: None,
            },
            LearnError::Invalid("Overdue learning does not take a date range.".to_owned()),
        ),
    ];
    for (query, want) in cases {
        let rec = Rec::posting(200, r#"{"data":[],"context":{}}"#);
        let port = http(rec.clone());
        let err = run(port.get_executive_metric(&query)).expect_err("invalid metric must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
}

#[test]
fn http_executive_metric_denied_transport_and_malformed() {
    let port = http(Rec::posting(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_executive_metric(&completions_query())).expect_err("denied must fail");
    assert_eq!(err, LearnError::Forbidden);
    let port = http(Rec::down("connection refused"));
    let err =
        run(port.get_executive_metric(&completions_query())).expect_err("transport must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::posting(
        200,
        r#"{"data":[{"label":"2026-01"}],"context":{}}"#,
    ));
    let err = run(port.get_executive_metric(&completions_query())).expect_err("malformed must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed learning metric response".to_owned())
    );
    let port = http(Rec::posting(200, r#"{"data":{},"context":{}}"#));
    let err =
        run(port.get_executive_metric(&completions_query())).expect_err("non-array must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed learning metric response".to_owned())
    );
}

#[test]
fn http_evidence_search_scope_and_detail_identity() {
    let completions = EvidenceSearchQuery {
        kind: ExecutiveMetricKind::Completions,
        query: " saf ".to_owned(),
        from_ms: Some(1_700_000_000_000),
        to_ms: Some(1_700_000_002_000),
        limit: 25,
        cursor: None,
    };
    let valid = r#"{"rows":[{"id":"evt-screen-1","assignment_id":"a1","event_version":2,"status":"completed","created_at":1700000001000,"course_title":"Safety"}]}"#;
    let rec = Rec::posting(200, valid);
    let port = http(rec.clone());
    let rows = run(port.search_evidence(&completions)).expect("in-scope completions");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "evt-screen-1");
    assert_eq!(rows[0].created_at, Some(1_700_000_001_000));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/evidence-search"
    );
    assert!(calls[0].0.contains(r#""kind":"learning-completions""#));
    assert!(calls[0].0.contains(r#""query":"saf""#));
    assert!(calls[0].0.contains(r#""limit":25"#));
    assert!(calls[0].0.contains(r#""from":1700000000000"#));
    assert!(calls[0].0.contains(r#""toExclusive":1700000002000"#));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let at_bound = r#"{"rows":[{"id":"evt-screen-2","assignment_id":"a1","event_version":2,"status":"completed","created_at":1700000002000,"course_title":"Safety"}]}"#;
    let port = http(Rec::posting(200, at_bound));
    let err =
        run(port.search_evidence(&completions)).expect_err("row at exclusive bound must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed learning evidence response".to_owned())
    );
    let overdue = EvidenceSearchQuery {
        kind: ExecutiveMetricKind::OverdueRequired,
        query: String::new(),
        from_ms: None,
        to_ms: None,
        limit: 25,
        cursor: Some(EvidenceCursor {
            created_at: None,
            due_date: Some("2026-11-20".to_owned()),
            id: "a-screen-0".to_owned(),
        }),
    };
    let before_cursor = r#"{"rows":[{"id":"a-screen-1","version":3,"status":"assigned","due_date":"2026-11-19","updated_at":1700000000000,"course_title":"Safety","required_for":"Staff"}]}"#;
    let port = http(Rec::posting(200, before_cursor));
    let err = run(port.search_evidence(&overdue)).expect_err("row before cursor must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed learning evidence response".to_owned())
    );
    let detail = EvidenceQuery {
        kind: ExecutiveMetricKind::Completions,
        id: "evt-screen-9".to_owned(),
        from_ms: Some(1_700_000_000_000),
        to_ms: Some(1_700_000_002_000),
    };
    let mismatched = r#"{"row":{"id":"evt-screen-8","assignment_id":"a1","event_version":2,"status":"completed","created_at":1700000001000,"course_title":"Safety"}}"#;
    let port = http(Rec::posting(200, mismatched));
    let err = run(port.get_evidence(&detail)).expect_err("mismatched detail id must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("evidence id mismatch".to_owned())
    );
    let matched = r#"{"row":{"id":"evt-screen-9","assignment_id":"a1","event_version":2,"status":"completed","created_at":1700000001000,"course_title":"Safety"}}"#;
    let port = http(Rec::posting(200, matched));
    let row = run(port.get_evidence(&detail))
        .expect("matching detail")
        .expect("row present");
    assert_eq!(row.id, "evt-screen-9");
}

#[test]
fn day_ms_knows_epoch_and_leap_days() {
    assert_eq!(day_ms("1970-01-01"), Some(0));
    assert_eq!(day_ms("2026-01-01"), Some(1_767_225_600_000));
    assert_eq!(day_ms("2026-04-01"), Some(1_775_001_600_000));
    assert_eq!(day_ms("2024-02-29"), Some(1_709_164_800_000));
    assert_eq!(day_ms("2026-02-29"), None);
    assert_eq!(day_ms("2026-13-01"), None);
    assert_eq!(day_ms(""), None);
    assert_eq!(day_ms("01/01/2026"), None);
}

#[test]
fn plan_metric_gates_ranges_and_breakdowns() {
    let planned = plan_metric(
        &None,
        ExecutiveMetricKind::Completions,
        MetricBreakdown::Month,
        "2026-01-01",
        "2026-04-01",
    )
    .expect("completions plan");
    assert_eq!(planned.from_ms, Some(1_767_225_600_000));
    assert_eq!(planned.to_ms, Some(1_775_001_600_000));
    let held = Some(planned.clone());
    let again = plan_metric(
        &held,
        ExecutiveMetricKind::Completions,
        MetricBreakdown::Month,
        "2026-01-01",
        "2026-04-01",
    )
    .expect("held plan");
    assert_eq!(again, planned);
    assert!(plan_metric(
        &None,
        ExecutiveMetricKind::Completions,
        MetricBreakdown::Month,
        "2026-04-01",
        "2026-01-01",
    )
    .is_none());
    assert!(plan_metric(
        &None,
        ExecutiveMetricKind::Completions,
        MetricBreakdown::Status,
        "2026-01-01",
        "2026-04-01",
    )
    .is_none());
    assert!(plan_metric(
        &None,
        ExecutiveMetricKind::Completions,
        MetricBreakdown::Month,
        "",
        "",
    )
    .is_none());
    let overdue = plan_metric(
        &None,
        ExecutiveMetricKind::OverdueRequired,
        MetricBreakdown::Default,
        "",
        "",
    )
    .expect("overdue plan");
    assert_eq!(overdue.from_ms, None);
    assert_eq!(overdue.to_ms, None);
    assert!(plan_metric(
        &None,
        ExecutiveMetricKind::OverdueRequired,
        MetricBreakdown::Month,
        "",
        "",
    )
    .is_none());
}

#[test]
fn metric_lines_and_mock_default_fail_closed() {
    let page = MetricPage {
        rows: vec![
            MetricRow {
                label: "2026-01".to_owned(),
                value: "2".to_owned(),
            },
            MetricRow {
                label: "Safety basics".to_owned(),
                value: "3".to_owned(),
            },
        ],
    };
    assert_eq!(
        metric_lines(&page),
        vec![
            "2026-01: 2".to_owned(),
            "Safety basics: 3".to_owned(),
        ]
    );
    let mock = Mock::sample();
    let err = run(mock.get_executive_metric(&completions_query()))
        .expect_err("metric default must fail");
    assert_eq!(
        err,
        LearnError::Invalid("This workspace cannot read learning metrics.".to_owned())
    );
}

fn worker_ctx() -> String {
    "a".repeat(64)
}

fn worker_view_body(readiness: &str) -> String {
    format!(
        r#"{{"data":{{"companyId":"co1","available":true,"schemaAvailable":true,"contextKey":"{}","account":{{"id":"acct-1","name":"Ada","email":"ada@example.com"}},"person":{{"id":"p-1","legalName":"Ada Lovelace","version":2}},"engagement":{{"id":"e-1","version":3,"status":"onboarding","branchId":"br-1","departmentId":null,"positionId":null,"levelId":"lvl-1","managerPersonId":null,"startDate":"2026-01-05","currency":"THB","jobTitle":"Engineer"}},"placement":null,"readiness":"{}","canPrepare":false,"canLink":false,"canPreviewPlacement":true,"canSubmitPlacement":true,"canCancelPlacement":false,"branches":[{{"id":"br-1","name":"Bangkok"}}],"departments":[{{"id":"dep-1","branchId":"br-1","name":"Ops"}}],"levels":[{{"id":"lvl-1","name":"Senior"}}],"positions":[{{"id":"pos-1","title":"Engineer","branchId":"br-1","departmentId":null,"levelId":"lvl-1","isCeo":false}}],"managers":[{{"id":"p-9","name":"Mali"}}]}},"context":{{}}}}"#,
        worker_ctx(),
        readiness
    )
}

fn worker_view() -> WorkerView {
    WorkerView {
        company_id: "co1".to_owned(),
        available: true,
        schema_available: true,
        context_key: Some(worker_ctx()),
        account: Some(WorkerAccount {
            id: "acct-1".to_owned(),
            name: "Ada".to_owned(),
            email: "ada@example.com".to_owned(),
        }),
        person: Some(erpx_learn_product_ui::port::WorkerPersonRef {
            id: "p-1".to_owned(),
            legal_name: "Ada Lovelace".to_owned(),
            version: 2,
        }),
        engagement: Some(WorkerEngagement {
            id: "e-1".to_owned(),
            version: 3,
            status: "onboarding".to_owned(),
            branch_id: Some("br-1".to_owned()),
            department_id: None,
            position_id: None,
            level_id: Some("lvl-1".to_owned()),
            manager_person_id: None,
            start_date: "2026-01-05".to_owned(),
            currency: "THB".to_owned(),
            job_title: "Engineer".to_owned(),
        }),
        placement: None,
        readiness: "placement-required".to_owned(),
        can_prepare: false,
        can_link: false,
        can_preview_placement: true,
        can_submit_placement: true,
        can_cancel_placement: false,
        branches: vec![WorkerNamed {
            id: "br-1".to_owned(),
            name: "Bangkok".to_owned(),
        }],
        departments: vec![WorkerDepartment {
            id: "dep-1".to_owned(),
            name: "Ops".to_owned(),
            branch_id: Some("br-1".to_owned()),
        }],
        levels: vec![WorkerNamed {
            id: "lvl-1".to_owned(),
            name: "Senior".to_owned(),
        }],
        positions: vec![WorkerPosition {
            id: "pos-1".to_owned(),
            title: "Engineer".to_owned(),
            branch_id: Some("br-1".to_owned()),
            department_id: None,
            level_id: "lvl-1".to_owned(),
            is_ceo: false,
        }],
        managers: vec![WorkerNamed {
            id: "p-9".to_owned(),
            name: "Mali".to_owned(),
        }],
    }
}

fn worker_create_form() -> WorkerForm {
    WorkerForm {
        legal_name: "Ada Lovelace".to_owned(),
        preferred_name: "Ada".to_owned(),
        phone: "0812345678".to_owned(),
        country_code: "TH".to_owned(),
        branch_id: "br-1".to_owned(),
        department_id: "dep-1".to_owned(),
        job_title: "Engineer".to_owned(),
        employment_type: "salaried".to_owned(),
        start_date: "2026-01-05".to_owned(),
        currency: "THB".to_owned(),
        level_id: "lvl-1".to_owned(),
        manager_person_id: "p-9".to_owned(),
        position_id: "pos-1".to_owned(),
        effective_at: "1798761600000".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        reason: "Prepare the learner for training".to_owned(),
    }
}

fn worker_profile() -> WorkerProfile {
    WorkerProfile {
        legal_name: "Ada Lovelace".to_owned(),
        preferred_name: "Ada".to_owned(),
        email: "ada@example.com".to_owned(),
        phone: "0812345678".to_owned(),
        country_code: "TH".to_owned(),
        branch_id: "br-1".to_owned(),
        department_id: Some("dep-1".to_owned()),
        job_title: "Engineer".to_owned(),
        employment_type: "salaried".to_owned(),
        start_date: "2026-01-05".to_owned(),
        currency: "THB".to_owned(),
        manager_person_id: Some("p-9".to_owned()),
        level_id: Some("lvl-1".to_owned()),
        reason: "Prepare the learner for training".to_owned(),
    }
}

fn worker_placement_request() -> WorkerPlacementRequest {
    WorkerPlacementRequest {
        position_id: "pos-1".to_owned(),
        manager_person_id: Some("p-9".to_owned()),
        effective_at: 1798761600000,
        timezone: "Asia/Bangkok".to_owned(),
        reason: "Prepare the learner for training".to_owned(),
        context_key: worker_ctx(),
    }
}

#[test]
fn http_get_worker_startup_request_and_parse() {
    let rec = Rec::new(200, &worker_view_body("placement-required"));
    let port = http(rec.clone());
    let view = run(port.get_worker_startup(&WorkerSelection::default()))
        .expect("worker view");
    assert_eq!(view.company_id, "co1");
    assert!(view.available && view.schema_available);
    assert_eq!(view.context_key, Some(worker_ctx()));
    assert_eq!(view.account.as_ref().map(|item| item.id.as_str()), Some("acct-1"));
    assert_eq!(view.person.as_ref().map(|item| item.legal_name.as_str()), Some("Ada Lovelace"));
    assert_eq!(view.engagement.as_ref().map(|item| item.version), Some(3));
    assert!(view.can_preview_placement && view.can_submit_placement);
    assert!(!view.can_prepare && !view.can_link && !view.can_cancel_placement);
    assert_eq!(view.branches.len(), 1);
    assert_eq!(view.departments[0].branch_id.as_deref(), Some("br-1"));
    assert_eq!(view.positions[0].title, "Engineer");
    assert!(!view.positions[0].is_ceo);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_worker_actor_constructor_spoof_stripped() {
    let rec = Rec::new(200, &worker_view_body("placement-required"));
    let port = HttpLearnPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "spoofed".to_owned()),
            (
                "x-erpx-context-permissions".to_owned(),
                "people.manage".to_owned(),
            ),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    run(port.get_worker_startup(&WorkerSelection::default())).expect("worker view");
    let calls = rec.calls();
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-permissions"), None);
}

#[test]
fn http_get_worker_startup_selection_and_mismatch() {
    let rec = Rec::new(200, &worker_view_body("placement-required"));
    let port = http(rec.clone());
    let selection = WorkerSelection {
        account_id: Some("acct-1".to_owned()),
        person_id: Some("p-1".to_owned()),
    };
    let view = run(port.get_worker_startup(&selection)).expect("selected view");
    assert_eq!(view.person.as_ref().map(|item| item.id.as_str()), Some("p-1"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup?accountId=acct-1&personId=p-1"
    );
    let wrong_person = WorkerSelection {
        account_id: None,
        person_id: Some("p-9".to_owned()),
    };
    let port = http(Rec::new(200, &worker_view_body("placement-required")));
    let err = run(port.get_worker_startup(&wrong_person))
        .expect_err("person mismatch must fail");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Worker setup did not match this learner. Check again.".to_owned()
        )
    );
    let wrong_account = WorkerSelection {
        account_id: Some("acct-9".to_owned()),
        person_id: None,
    };
    let port = http(Rec::new(200, &worker_view_body("placement-required")));
    let err = run(port.get_worker_startup(&wrong_account))
        .expect_err("account mismatch must fail");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Worker setup did not match this account. Check again.".to_owned()
        )
    );
}

#[test]
fn http_get_worker_startup_strictness() {
    let empty = r#"{"data":{"companyId":"co1","available":false,"schemaAvailable":false,"contextKey":null,"account":null,"person":null,"engagement":null,"placement":null,"readiness":"authority-required","canPrepare":false,"canLink":false,"canPreviewPlacement":false,"canSubmitPlacement":false,"canCancelPlacement":false,"branches":[],"departments":[],"levels":[],"positions":[],"managers":[]},"context":{}}"#;
    let port = http(Rec::new(200, empty));
    let view = run(port.get_worker_startup(&WorkerSelection::default()))
        .expect("unavailable view");
    assert!(!view.available && view.context_key.is_none() && view.account.is_none());
    let broken = empty.replace("\"canPrepare\":false", "\"canPrepare\":true");
    let port = http(Rec::new(200, &broken));
    let err = run(port.get_worker_startup(&WorkerSelection::default()))
        .expect_err("broken unavailable invariant must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed worker setup response".to_owned())
    );
    let bad_readiness = worker_view_body("mystery-state");
    let port = http(Rec::new(200, &bad_readiness));
    let err = run(port.get_worker_startup(&WorkerSelection::default()))
        .expect_err("unknown readiness must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed worker setup response".to_owned())
    );
    let bad_context = worker_view_body("ready").replace(&worker_ctx(), "xyz");
    let port = http(Rec::new(200, &bad_context));
    let err = run(port.get_worker_startup(&WorkerSelection::default()))
        .expect_err("bad context key must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed worker setup response".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_worker_startup(&WorkerSelection::default()))
        .expect_err("denied view must fail");
    assert_eq!(err, LearnError::Forbidden);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_worker_startup(&WorkerSelection::default()))
        .expect_err("transport must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_select_work_role_scoped_request_and_receipt_denials() {
    let receipt = r#"{"data":{"assignmentId":"asg-1","revision":8,"href":"/holdings/acme/home","companyId":"co1","userId":"u1","appliesToWorkspace":true}}"#;
    let rec = Rec::posting(200, receipt);
    let port = http(rec.clone());
    let selected = run(port.select_work_role("co1", "asg-1", 3, 7)).expect("role selected");
    assert_eq!(selected.assignment_id, "asg-1");
    assert_eq!(selected.revision, 8);
    assert_eq!(selected.href, "/holdings/acme/home");
    assert_eq!(selected.company_id, "co1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assignments/active"
    );
    assert!(calls[0].0.contains(r#""assignmentId":"asg-1""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""assignmentVersion":3"#),
        "{}",
        calls[0].0
    );
    assert!(calls[0].0.contains(r#""revision":7"#), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
    assert_eq!(
        stamp_values(&calls[0].2, "x-erpx-context-company"),
        vec!["co1"]
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-requested-company"),
        Some("co1")
    );
    assert!(stamp_values(&calls[0].2, "x-erpx-context-assignment").is_empty());
    assert!(stamp_values(&calls[0].2, "x-erpx-context-revision").is_empty());
    assert!(
        stamp_values(&calls[0].2, "x-erpx-context-assignment-version").is_empty()
    );
    let foreign = receipt.replace(r#""companyId":"co1""#, r#""companyId":"co2""#);
    let port = http(Rec::posting(200, &foreign));
    let err = run(port.select_work_role("co1", "asg-1", 3, 7))
        .expect_err("foreign company receipt must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed work role selection".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.select_work_role("co1", "asg-1", 3, 7))
        .expect_err("lost write outcome must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_list_worker_accounts_and_people() {
    let accounts_body = r#"{"data":{"companyId":"co1","accounts":[{"id":"acct-1","name":"Ada","email":"ada@example.com"},{"id":"acct-2","name":"Bo","email":"bo@example.com"}]},"context":{}}"#;
    let rec = Rec::new(200, accounts_body);
    let port = http(rec.clone());
    let page = run(port.list_worker_accounts(" ada ")).expect("accounts page");
    assert_eq!(page.company_id, "co1");
    assert_eq!(page.accounts.len(), 2);
    assert_eq!(page.accounts[1].email, "bo@example.com");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup/accounts?query=ada"
    );
    let people_body = r#"{"data":{"companyId":"co1","people":[{"id":"p-1","legalName":"Ada Lovelace","version":2,"engagementId":"e-1","engagementVersion":3}]},"context":{}}"#;
    let rec = Rec::new(200, people_body);
    let port = http(rec.clone());
    let page = run(port.list_worker_people("")).expect("people page");
    assert_eq!(page.people.len(), 1);
    assert_eq!(page.people[0].engagement_version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup/people"
    );
    let malformed = r#"{"data":{"companyId":"co1","accounts":[{"id":"acct-1","name":"Ada"}]},"context":{}}"#;
    let port = http(Rec::new(200, malformed));
    let err = run(port.list_worker_accounts("")).expect_err("malformed account must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed worker accounts response".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.list_worker_people("")).expect_err("denied people must fail");
    assert_eq!(err, LearnError::Forbidden);
}

#[test]
fn http_prepare_worker_create_receipt_and_reread() {
    let key = "worker-prepare-key-1";
    let receipt = format!(r#"{{"data":{{"id":"person-{key}","version":1}},"context":{{}}}}"#);
    let created_view = worker_view_body("link-required")
        .replace("\"id\":\"p-1\"", "\"id\":\"person-worker-prepare-key-1\"");
    let rec = Rec::split(200, &created_view, 201, &receipt);
    let port = http(rec.clone());
    let request = WorkerPrepare::Create {
        account_id: "acct-1".to_owned(),
        context_key: worker_ctx(),
        profile: worker_profile(),
    };
    let outcome = run(port.prepare_worker(&request, key)).expect("prepare outcome");
    assert_eq!(outcome.receipt.id, format!("person-{key}"));
    assert_eq!(outcome.receipt.version, Some(1));
    assert_eq!(
        outcome.view.person.as_ref().map(|item| item.id.as_str()),
        Some("person-worker-prepare-key-1")
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains("\"mode\":\"create\""), "prepare body: {}", calls[0].0);
    assert!(calls[0].0.contains("\"expectedVersion\":0"), "prepare body: {}", calls[0].0);
    assert!(calls[0].0.contains("\"workerType\":\"employee\""), "prepare body: {}", calls[0].0);
    assert!(calls[0].0.contains("\"acceptRecommendedPay\":false"), "prepare body: {}", calls[0].0);
    assert!(calls[0].0.contains("\"email\":\"ada@example.com\""), "prepare body: {}", calls[0].0);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup/prepare"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    assert_eq!(calls[1].0, "GET");
    assert!(calls[1].1.contains("personId=person-worker-prepare-key-1"), "reread url: {}", calls[1].1);
    let wrong = r#"{"data":{"id":"person-other","version":1},"context":{}}"#;
    let port = http(Rec::split(
        200,
        &worker_view_body("link-required"),
        201,
        wrong,
    ));
    let err = run(port.prepare_worker(&request, key))
        .expect_err("wrong create receipt must fail");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the preparation receipt did not match after saving. Refresh learner setup."
                .to_owned()
        )
    );
}

#[test]
fn http_prepare_worker_link_receipt_checks() {
    let key = "worker-link-key-1";
    let ok = r#"{"data":{"id":"p-1","version":3},"context":{}}"#;
    let rec = Rec::split(200, &worker_view_body("placement-required"), 201, ok);
    let port = http(rec.clone());
    let request = WorkerPrepare::Link {
        account_id: "acct-1".to_owned(),
        person_id: "p-1".to_owned(),
        expected_version: 2,
        expected_engagement_version: 3,
        context_key: worker_ctx(),
        reason: "Link the prepared worker".to_owned(),
    };
    let outcome = run(port.prepare_worker(&request, key)).expect("link outcome");
    assert_eq!(outcome.receipt.version, Some(3));
    assert_eq!(outcome.view.readiness, "placement-required");
    let calls = rec.calls();
    assert!(calls[0].0.contains("\"mode\":\"link\""), "link body: {}", calls[0].0);
    assert!(calls[0].0.contains("\"expectedEngagementVersion\":3"), "link body: {}", calls[0].0);
    let stale = r#"{"data":{"id":"p-1","version":2},"context":{}}"#;
    let port = http(Rec::split(
        200,
        &worker_view_body("placement-required"),
        201,
        stale,
    ));
    let err = run(port.prepare_worker(&request, key))
        .expect_err("stale link receipt must fail");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the preparation receipt did not match after saving. Refresh learner setup."
                .to_owned()
        )
    );
}

#[test]
fn http_preview_worker_placement() {
    let token = "b".repeat(64);
    let body = format!(
        r#"{{"data":{{"token":"{token}","ready":true,"blockers":[]}},"context":{{}}}}"#
    );
    let rec = Rec::split(200, &body, 200, &body);
    let port = http(rec.clone());
    let preview = run(port.preview_worker_placement("p-1", &worker_placement_request()))
        .expect("preview");
    assert!(preview.ready);
    assert_eq!(preview.token, token);
    assert!(preview.blockers.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup/p-1/placement/preview"
    );
    assert!(calls[0].0.starts_with("POST {"), "preview body: {}", calls[0].0);
    assert!(calls[0].0.contains("\"effectiveAt\":1798761600000"), "preview body: {}", calls[0].0);
    assert!(!calls[0].0.contains("\"token\""), "preview must not send token: {}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    let bad = r#"{"data":{"token":"short","ready":true,"blockers":[]},"context":{}}"#;
    let port = http(Rec::split(200, bad, 200, bad));
    let err = run(port.preview_worker_placement("p-1", &worker_placement_request()))
        .expect_err("malformed token must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("malformed placement preview response".to_owned())
    );
    let blocked = format!(
        r#"{{"data":{{"token":"{}","ready":false,"blockers":["Assign an active position."]}},"context":{{}}}}"#,
        "a".repeat(64)
    );
    let blocked = blocked.as_str();
    let port = http(Rec::split(200, blocked, 200, blocked));
    let preview = run(port.preview_worker_placement("p-1", &worker_placement_request()))
        .expect("blocked preview");
    assert!(!preview.ready);
    assert_eq!(preview.blockers, vec!["Assign an active position.".to_owned()]);
}

#[test]
fn http_submit_and_cancel_worker_placement() {
    let key = "worker-submit-key-1";
    let token = "b".repeat(64);
    let receipt = format!(
        r#"{{"data":{{"id":"lifecycle-{key}","version":1,"status":"scheduled"}},"context":{{}}}}"#
    );
    let pending = worker_view_body("placement-pending");
    let rec = Rec::split(200, &pending, 201, &receipt);
    let port = http(rec.clone());
    let outcome = run(port.submit_worker_placement(
        "p-1",
        &worker_placement_request(),
        &token,
        key,
    ))
    .expect("submit outcome");
    assert_eq!(outcome.receipt.status.as_deref(), Some("scheduled"));
    assert_eq!(outcome.view.readiness, "placement-pending");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.contains(&format!("\"token\":\"{token}\"")), "submit body: {}", calls[0].0);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup/p-1/placement/submit"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let wrong = format!(
        r#"{{"data":{{"id":"lifecycle-{key}","version":1,"status":"completed"}},"context":{{}}}}"#
    );
    let port = http(Rec::split(200, &pending, 201, &wrong));
    let err = run(port.submit_worker_placement(
        "p-1",
        &worker_placement_request(),
        &token,
        key,
    ))
    .expect_err("wrong submit receipt must fail");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the placement receipt did not match after saving. Refresh learner setup."
                .to_owned()
        )
    );
    let cancel_key = "worker-cancel-key-1";
    let cancel_receipt = r#"{"data":{"id":"case-1","status":"cancelled"},"context":{}}"#;
    let rec = Rec::split(200, &worker_view_body("placement-required"), 201, cancel_receipt);
    let port = http(rec.clone());
    let outcome = run(port.cancel_worker_placement("p-1", "case-1", 2, cancel_key))
        .expect("cancel outcome");
    assert_eq!(outcome.receipt.status.as_deref(), Some("cancelled"));
    assert_eq!(outcome.receipt.version, None);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup/p-1/placements/case-1/cancel"
    );
    assert!(calls[0].0.contains("\"expectedVersion\":2"), "cancel body: {}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(cancel_key));
}

#[test]
fn http_worker_validation_stays_local() {
    let rec = Rec::new(200, &worker_view_body("ready"));
    let port = http(rec.clone());
    let bad_create = WorkerPrepare::Create {
        account_id: "acct-1".to_owned(),
        context_key: "short".to_owned(),
        profile: worker_profile(),
    };
    let err = run(port.prepare_worker(&bad_create, "worker-prepare-key-9"))
        .expect_err("bad context key must stay local");
    assert_eq!(
        err,
        LearnError::Invalid("Review the worker preparation before saving.".to_owned())
    );
    let mut bad_profile = worker_profile();
    bad_profile.country_code = "th".to_owned();
    let bad_create = WorkerPrepare::Create {
        account_id: "acct-1".to_owned(),
        context_key: worker_ctx(),
        profile: bad_profile,
    };
    let err = run(port.prepare_worker(&bad_create, "worker-prepare-key-9"))
        .expect_err("bad country must stay local");
    assert_eq!(
        err,
        LearnError::Invalid("Review the employee profile before saving.".to_owned())
    );
    let mut bad_placement = worker_placement_request();
    bad_placement.effective_at = 0;
    let err = run(port.preview_worker_placement("p-1", &bad_placement))
        .expect_err("bad effective time must stay local");
    assert_eq!(
        err,
        LearnError::Invalid("Review the placement before continuing.".to_owned())
    );
    let err = run(port.submit_worker_placement(
        "p-1",
        &worker_placement_request(),
        "short-token",
        "worker-submit-key-9",
    ))
    .expect_err("bad token must stay local");
    assert_eq!(
        err,
        LearnError::Invalid("Review the placement before continuing.".to_owned())
    );
    let err = run(port.cancel_worker_placement("p-1", "case-1", 0, "worker-cancel-key-9"))
        .expect_err("bad cancel version must stay local");
    assert_eq!(
        err,
        LearnError::Invalid(
            "Refresh learner setup before cancelling placement.".to_owned()
        )
    );
    assert!(rec.calls().is_empty(), "local validation must not call transport");
}

#[test]
fn worker_gates_and_modes() {
    let mut view = worker_view();
    assert!(can_preview_worker(&view));
    assert!(can_submit_worker(&view));
    assert!(!can_prepare(&view));
    assert!(!can_link(&view));
    assert!(!can_cancel_worker(&view));
    assert_eq!(worker_modes_for(&view), vec![WorkerMode::Placement]);
    view.can_link = true;
    view.can_prepare = true;
    view.person = None;
    assert!(can_prepare(&view));
    assert!(!can_link(&view));
    assert!(!can_preview_worker(&view));
    assert_eq!(worker_modes_for(&view), vec![WorkerMode::Create]);
    view.person = Some(erpx_learn_product_ui::port::WorkerPersonRef {
        id: "p-1".to_owned(),
        legal_name: "Ada Lovelace".to_owned(),
        version: 2,
    });
    view.placement = Some(erpx_learn_product_ui::port::WorkerPlacement {
        id: "case-1".to_owned(),
        status: "scheduled".to_owned(),
        version: 2,
        effective_at: 1798761600000,
    });
    view.can_cancel_placement = true;
    assert!(can_link(&view));
    assert!(can_cancel_worker(&view));
    assert_eq!(
        worker_modes_for(&view),
        vec![
            WorkerMode::Create,
            WorkerMode::Link,
            WorkerMode::Placement,
            WorkerMode::Cancel
        ]
    );
    let mut unavailable = worker_view();
    unavailable.available = false;
    unavailable.can_prepare = true;
    unavailable.can_link = true;
    unavailable.can_preview_placement = true;
    unavailable.can_submit_placement = true;
    unavailable.can_cancel_placement = true;
    unavailable.placement = Some(erpx_learn_product_ui::port::WorkerPlacement {
        id: "case-1".to_owned(),
        status: "scheduled".to_owned(),
        version: 2,
        effective_at: 1798761600000,
    });
    assert!(!can_prepare(&unavailable));
    assert!(!can_submit_worker(&unavailable));
    assert!(!can_cancel_worker(&unavailable));
    assert!(worker_modes_for(&unavailable).is_empty());
    let source = worker_source_of(&worker_view());
    assert_eq!(source.company_id, "co1");
    assert_eq!(source.account_id.as_deref(), Some("acct-1"));
    assert_eq!(source.person_version, Some(2));
    assert_eq!(source.engagement_version, Some(3));
    assert_eq!(source.placement_id, None);
    assert!(same_company(&worker_view(), "co1"));
    assert!(!same_company(&worker_view(), "co2"));
    assert!(!same_company(&worker_view(), ""));
    assert_eq!(
        readiness_text("authority-required"),
        "Ask a current Company HR and organization administrator to prepare the worker. An ordinary Learning role cannot edit personnel records."
    );
    assert_eq!(readiness_text("ready"), "The worker is ready for Learning.");
    assert_eq!(readiness_text("mystery"), "mystery");
}

#[test]
fn worker_create_ok_and_plan_prepare() {
    let mut view = worker_view();
    view.can_prepare = true;
    view.person = None;
    view.engagement = None;
    let form = worker_create_form();
    assert!(worker_create_ok(&view, &form));
    let mut bad = form.clone();
    bad.country_code = "th".to_owned();
    assert!(!worker_create_ok(&view, &bad));
    let mut bad = form.clone();
    bad.branch_id = "br-9".to_owned();
    assert!(!worker_create_ok(&view, &bad));
    let mut bad = form.clone();
    bad.department_id = "dep-9".to_owned();
    assert!(!worker_create_ok(&view, &bad));
    let mut bad = form.clone();
    bad.employment_type = "intern".to_owned();
    assert!(!worker_create_ok(&view, &bad));
    let mut bad = form.clone();
    bad.reason = "no".to_owned();
    assert!(!worker_create_ok(&view, &bad));
    let mut bad = form.clone();
    bad.start_date = "2026-02-30".to_owned();
    assert!(!worker_create_ok(&view, &bad));
    let planned = plan_prepare(&None, &view, &form, WorkerMode::Create)
        .expect("create plan");
    assert!(!planned.key.is_empty());
    match &planned.request {
        WorkerPrepare::Create {
            account_id,
            context_key,
            profile,
        } => {
            assert_eq!(account_id, "acct-1");
            assert_eq!(context_key, &worker_ctx());
            assert_eq!(profile.email, "ada@example.com");
            assert_eq!(profile.department_id.as_deref(), Some("dep-1"));
            assert_eq!(profile.manager_person_id.as_deref(), Some("p-9"));
        }
        WorkerPrepare::Link { .. } => panic!("create expected"),
    }
    let held = Some(planned.clone());
    let replayed = plan_prepare(&held, &view, &form, WorkerMode::Create)
        .expect("held create replays");
    assert_eq!(replayed.key, planned.key);
    let mut changed_form = form.clone();
    changed_form.job_title = "Engineer II".to_owned();
    let replanned = plan_prepare(&held, &view, &changed_form, WorkerMode::Create)
        .expect("changed create replans");
    assert_ne!(replanned.key, planned.key);
    assert!(plan_prepare(&None, &view, &form, WorkerMode::Placement).is_none());
    let mut link_view = worker_view();
    link_view.can_link = true;
    let link_form = WorkerForm {
        reason: "Link the prepared worker".to_owned(),
        ..WorkerForm::default()
    };
    let linked = plan_prepare(&None, &link_view, &link_form, WorkerMode::Link)
        .expect("link plan");
    match &linked.request {
        WorkerPrepare::Link {
            person_id,
            expected_version,
            expected_engagement_version,
            ..
        } => {
            assert_eq!(person_id, "p-1");
            assert_eq!(*expected_version, 2);
            assert_eq!(*expected_engagement_version, 3);
        }
        WorkerPrepare::Create { .. } => panic!("link expected"),
    }
}

#[test]
fn worker_placement_preview_binding_and_plan_submit() {
    let view = worker_view();
    let form = worker_create_form();
    assert_eq!(effective_at_ms("1798761600000"), Some(1798761600000));
    assert_eq!(effective_at_ms("0"), None);
    assert_eq!(effective_at_ms("-5"), None);
    assert_eq!(effective_at_ms(""), None);
    let request = placement_request_of(&view, &form, false)
        .expect("preview request");
    assert_eq!(request, worker_placement_request());
    assert!(placement_request_of(&view, &form, true).is_some());
    let mut no_submit = worker_view();
    no_submit.can_submit_placement = false;
    assert!(placement_request_of(&no_submit, &form, false).is_some());
    assert!(placement_request_of(&no_submit, &form, true).is_none());
    let preview = WorkerPreview {
        token: "b".repeat(64),
        ready: true,
        blockers: Vec::new(),
    };
    let state = worker_preview_state(&view, &form, &preview).expect("preview state");
    assert!(plan_submit(&None, &view, &form, None).is_none());
    let planned = plan_submit(&None, &view, &form, Some(&state)).expect("submit plan");
    assert_eq!(planned.person_id, "p-1");
    assert_eq!(planned.token, preview.token);
    assert!(!planned.key.is_empty());
    let held = Some(planned.clone());
    let replayed = plan_submit(&held, &view, &form, Some(&state))
        .expect("held submit replays");
    assert_eq!(replayed.key, planned.key);
    let mut edited = form.clone();
    edited.reason = "Changed reason for placement".to_owned();
    assert!(plan_submit(&None, &view, &edited, Some(&state)).is_none());
    let blocked = WorkerPreview {
        ready: false,
        blockers: vec!["Assign an active position.".to_owned()],
        ..preview.clone()
    };
    let blocked_state = worker_preview_state(&view, &form, &blocked)
        .expect("blocked preview state");
    assert!(plan_submit(&None, &view, &form, Some(&blocked_state)).is_none());
    let mut other_view = worker_view();
    other_view.person = Some(erpx_learn_product_ui::port::WorkerPersonRef {
        id: "p-2".to_owned(),
        legal_name: "Bo".to_owned(),
        version: 1,
    });
    assert!(plan_submit(&None, &other_view, &form, Some(&state)).is_none());
}

#[test]
fn worker_plan_cancel_review_and_selection() {
    let mut view = worker_view();
    assert!(plan_cancel(&None, &view).is_none());
    view.can_cancel_placement = true;
    view.placement = Some(erpx_learn_product_ui::port::WorkerPlacement {
        id: "case-1".to_owned(),
        status: "scheduled".to_owned(),
        version: 2,
        effective_at: 1798761600000,
    });
    let planned = plan_cancel(&None, &view).expect("cancel plan");
    assert_eq!(planned.person_id, "p-1");
    assert_eq!(planned.case_id, "case-1");
    assert_eq!(planned.expected_version, 2);
    assert!(!planned.key.is_empty());
    let held = Some(planned.clone());
    assert_eq!(plan_cancel(&held, &view).expect("cancel replay").key, planned.key);
    let accounts = vec![WorkerAccount {
        id: "acct-2".to_owned(),
        name: "Bo".to_owned(),
        email: "bo@example.com".to_owned(),
    }];
    let people = vec![WorkerPersonOption {
        id: "p-2".to_owned(),
        legal_name: "Bo Worker".to_owned(),
        version: 1,
        engagement_id: "e-2".to_owned(),
        engagement_version: 1,
    }];
    let base = worker_view();
    assert!(review_selection(Some(&base), &accounts, &people, "", "").is_none());
    assert_eq!(
        review_selection(Some(&base), &accounts, &people, "acct-2", ""),
        Some(WorkerSelection {
            account_id: Some("acct-2".to_owned()),
            person_id: None
        })
    );
    assert_eq!(
        review_selection(Some(&base), &accounts, &people, "acct-2", "p-2"),
        Some(WorkerSelection {
            account_id: Some("acct-2".to_owned()),
            person_id: Some("p-2".to_owned())
        })
    );
    assert!(review_selection(Some(&base), &accounts, &people, "acct-9", "").is_none());
    assert!(review_selection(Some(&base), &accounts, &people, "acct-2", "p-9").is_none());
    assert_eq!(
        review_selection(Some(&base), &accounts, &people, "acct-1", "p-1"),
        Some(WorkerSelection {
            account_id: Some("acct-1".to_owned()),
            person_id: Some("p-1".to_owned())
        })
    );
    assert!(!worker_selection_changed(&base, "", ""));
    assert!(!worker_selection_changed(&base, "acct-1", "p-1"));
    assert!(worker_selection_changed(&base, "acct-2", ""));
    assert!(worker_selection_changed(&base, "acct-1", ""));
    assert!(worker_selection_changed(&base, "", "p-2"));
}

#[test]
fn mock_worker_defaults_fail_closed() {
    let mock = Mock::sample();
    let selection = WorkerSelection::default();
    let err = run(mock.get_worker_startup(&selection))
        .expect_err("worker default must fail");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Learning worker setup is not available in this workspace.".to_owned()
        )
    );
    let err = run(mock.list_worker_accounts("")).expect_err("accounts default must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("Eligible Company accounts are unavailable.".to_owned())
    );
    let err = run(mock.list_worker_people("")).expect_err("people default must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("Eligible employee profiles are unavailable.".to_owned())
    );
    let request = WorkerPrepare::Link {
        account_id: "acct-1".to_owned(),
        person_id: "p-1".to_owned(),
        expected_version: 2,
        expected_engagement_version: 3,
        context_key: worker_ctx(),
        reason: "Link the prepared worker".to_owned(),
    };
    let err = run(mock.prepare_worker(&request, "worker-link-key-1"))
        .expect_err("prepare default must fail");
    assert_eq!(
        err,
        LearnError::Invalid("This workspace cannot prepare learners.".to_owned())
    );
    let err = run(mock.preview_worker_placement("p-1", &worker_placement_request()))
        .expect_err("preview default must fail");
    assert_eq!(
        err,
        LearnError::Invalid("This workspace cannot preview placement.".to_owned())
    );
    let err = run(mock.cancel_worker_placement("p-1", "case-1", 2, "worker-cancel-key-1"))
        .expect_err("cancel default must fail");
    assert_eq!(
        err,
        LearnError::Invalid("This workspace cannot cancel placement.".to_owned())
    );
}

const FORBIDDEN_BODY: &str = r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#;
const ACK_BODY: &str = r#"{"data":{"id":"a1"},"context":{}}"#;
const COMPLETE_RECEIPT: &str = r#"{"data":{"id":"a1","status":"completed","version":3},"context":{}}"#;
const WAIVE_RECEIPT: &str = r#"{"data":{"id":"a1","status":"waived","version":3},"context":{}}"#;
const START_RECEIPT: &str = r#"{"data":{"id":"a1","status":"in_progress","version":3},"context":{}}"#;

fn complete_change() -> AssignmentChange {
    AssignmentChange {
        action: AssignmentAction::Complete,
        expected_version: 2,
        reason: "Learner finished the course".to_owned(),
        attendance: Some("attended".to_owned()),
        score_bps: Some(9050),
        evidence: Some("score sheet".to_owned()),
        attachment_set_ids: Vec::new(),
        certificate_valid_from: None,
        certificate_expires_on: None,
    }
}

fn start_change() -> AssignmentChange {
    AssignmentChange {
        action: AssignmentAction::Start,
        expected_version: 2,
        reason: "Learner started the course".to_owned(),
        attendance: None,
        score_bps: None,
        evidence: None,
        attachment_set_ids: Vec::new(),
        certificate_valid_from: None,
        certificate_expires_on: None,
    }
}

fn revocation() -> CertificateRevocation {
    CertificateRevocation {
        expected_assignment_version: 3,
        reason: "Certificate was issued in error".to_owned(),
    }
}

fn enroll_request() -> AssignmentRequest {
    AssignmentRequest {
        course_id: "c1".to_owned(),
        course_version: 1,
        learner_id: "p1".to_owned(),
        due_date: "2026-03-01".to_owned(),
        reason: "Required safety training".to_owned(),
    }
}

fn new_course_request() -> CourseRequest {
    CourseRequest {
        title: "Forklift safety".to_owned(),
        description: "Safe forklift operation".to_owned(),
        provider: "Acme Learn".to_owned(),
        duration_minutes: 60,
        required_for: Some("All staff".to_owned()),
    }
}

fn publish_change() -> CourseChange {
    CourseChange {
        action: CourseAction::Publish,
        expected_version: 1,
        reason: "Ready to publish now".to_owned(),
    }
}

fn benefit_request() -> BenefitConsumption {
    BenefitConsumption {
        person_id: "p1".to_owned(),
        required_code: "BC1".to_owned(),
        effective_date: "2026-12-01".to_owned(),
        election_id: "e1".to_owned(),
    }
}

#[test]
fn http_change_assignment_success_posts_then_rereads() {
    let rec = Rec::split(200, DETAIL_FULL_BODY, 200, COMPLETE_RECEIPT);
    let port = http(rec.clone());
    let detail = run(port.change_assignment("a1", &complete_change(), "learn-change-key-1"))
        .expect("completed detail");
    assert_eq!(detail.assignment.id, "a1");
    assert_eq!(detail.assignment.state, "completed");
    assert_eq!(detail.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/assignments/a1"
    );
    assert!(calls[0].0.contains(r#""action":"complete""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""expectedVersion":2"#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""attendance":"attended""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""scoreBps":9050"#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""evidence":"score sheet""#), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-change-key-1"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(calls[1].1, calls[0].1);
}

#[test]
fn http_change_assignment_complete_binds_attachments_and_cert_dates() {
    let rec = Rec::split(200, DETAIL_FULL_BODY, 200, COMPLETE_RECEIPT);
    let port = http(rec.clone());
    let mut change = complete_change();
    change.attachment_set_ids = vec!["set-1".to_owned(), "set-2".to_owned()];
    change.certificate_valid_from = Some("2026-01-15".to_owned());
    change.certificate_expires_on = Some("2028-01-15".to_owned());
    let detail = run(port.change_assignment("a1", &change, "learn-change-key-1"))
        .expect("completed detail");
    assert_eq!(detail.assignment.state, "completed");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[0].0.contains(r#""attachmentSetIds":["set-1","set-2"]"#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""certificateValidFrom":"2026-01-15""#),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains(r#""certificateExpiresOn":"2028-01-15""#),
        "{}",
        calls[0].0
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-change-key-1"));
}

#[test]
fn http_change_assignment_waive_binds_attachments() {
    let waived_body = DETAIL_FULL_BODY.replace("completed", "waived");
    let rec = Rec::split(200, &waived_body, 200, WAIVE_RECEIPT);
    let port = http(rec.clone());
    let change = AssignmentChange {
        action: AssignmentAction::Waive,
        expected_version: 2,
        reason: "Learner excused from this course".to_owned(),
        attendance: None,
        score_bps: None,
        evidence: None,
        attachment_set_ids: vec!["set-9".to_owned()],
        certificate_valid_from: None,
        certificate_expires_on: None,
    };
    let detail = run(port.change_assignment("a1", &change, "learn-change-key-1"))
        .expect("waived detail");
    assert_eq!(detail.assignment.state, "waived");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[0].0.contains(r#""attachmentSetIds":["set-9"]"#),
        "{}",
        calls[0].0
    );
    assert!(!calls[0].0.contains("certificateValidFrom"), "{}", calls[0].0);
}

#[test]
fn http_change_assignment_binding_validation_stays_local() {
    let rec = Rec::split(200, DETAIL_FULL_BODY, 200, ACK_BODY);
    let port = http(rec.clone());
    let mut too_many = complete_change();
    too_many.attachment_set_ids = (0..21).map(|index| format!("set-{index}")).collect();
    let err = run(port.change_assignment("a1", &too_many, "learn-change-key-1"))
        .expect_err("too many sets");
    assert_eq!(
        err,
        LearnError::Invalid("Attach up to 20 valid evidence files.".to_owned())
    );
    let mut bad_id = complete_change();
    bad_id.attachment_set_ids = vec!["bad\u{1}id".to_owned()];
    let err = run(port.change_assignment("a1", &bad_id, "learn-change-key-1"))
        .expect_err("control id");
    assert_eq!(
        err,
        LearnError::Invalid("Attach up to 20 valid evidence files.".to_owned())
    );
    let mut start_bound = start_change();
    start_bound.attachment_set_ids = vec!["set-1".to_owned()];
    let err = run(port.change_assignment("a1", &start_bound, "learn-change-key-1"))
        .expect_err("start bound");
    assert_eq!(
        err,
        LearnError::Invalid(
            "This action does not take attendance, score, evidence or certificate dates."
                .to_owned()
        )
    );
    let mut waive_dated = complete_change();
    waive_dated.action = AssignmentAction::Waive;
    waive_dated.attendance = None;
    waive_dated.score_bps = None;
    waive_dated.evidence = None;
    waive_dated.certificate_valid_from = Some("2026-01-15".to_owned());
    let err = run(port.change_assignment("a1", &waive_dated, "learn-change-key-1"))
        .expect_err("waive dated");
    assert_eq!(
        err,
        LearnError::Invalid(
            "Waiving does not take attendance, score, evidence or certificate dates.".to_owned()
        )
    );
    let mut reversed = complete_change();
    reversed.certificate_valid_from = Some("2028-01-15".to_owned());
    reversed.certificate_expires_on = Some("2026-01-15".to_owned());
    let err = run(port.change_assignment("a1", &reversed, "learn-change-key-1"))
        .expect_err("reversed dates");
    assert_eq!(
        err,
        LearnError::Invalid(
            "Certificate dates must be valid, with the end on or after the start.".to_owned()
        )
    );
    let mut impossible = complete_change();
    impossible.certificate_valid_from = Some("2026-02-30".to_owned());
    let err = run(port.change_assignment("a1", &impossible, "learn-change-key-1"))
        .expect_err("impossible date");
    assert_eq!(
        err,
        LearnError::Invalid(
            "Certificate dates must be valid, with the end on or after the start.".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_change_assignment_bound_forbidden_is_forbidden() {
    let rec = Rec::posting(403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let mut change = complete_change();
    change.attachment_set_ids = vec!["set-1".to_owned()];
    let err = run(port.change_assignment("a1", &change, "learn-change-key-1"))
        .expect_err("forbidden");
    assert_eq!(err, LearnError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn plan_draft_binds_attachments_and_cert_dates_with_replay() {
    let own_progress = detail("in_progress", "p1", "p1", true, true, false);
    let first = plan_draft(
        &None,
        &own_progress,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "done reason",
        "set-1, set-2",
        "2026-01-15",
        "2028-01-15",
    )
    .expect("bound complete draft");
    assert_eq!(
        first.change.attachment_set_ids,
        vec!["set-1".to_owned(), "set-2".to_owned()]
    );
    assert_eq!(
        first.change.certificate_valid_from.as_deref(),
        Some("2026-01-15")
    );
    assert_eq!(first.change.certificate_expires_on.as_deref(), Some("2028-01-15"));
    assert_eq!(first.change.expected_version, 2);
    let held = Some(first.clone());
    let again = plan_draft(
        &held,
        &own_progress,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "done reason",
        "set-1, set-2",
        "2026-01-15",
        "2028-01-15",
    )
    .expect("held bound draft");
    assert_eq!(again.key, first.key);
    let changed = plan_draft(
        &held,
        &own_progress,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "done reason",
        "set-3",
        "2026-01-15",
        "2028-01-15",
    )
    .expect("changed bound draft");
    assert_ne!(changed.key, first.key);
    assert!(plan_draft(
        &None,
        &own_progress,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "done reason",
        "set-1",
        "2028-01-15",
        "2026-01-15",
    )
    .is_none());
    let reviewer_view = detail("assigned", "p2", "p1", false, true, true);
    let waived = plan_draft(
        &None,
        &reviewer_view,
        AssignmentAction::Waive,
        "",
        "",
        "",
        "excused reason",
        "set-9",
        "2026-01-15",
        "",
    )
    .expect("bound waive draft");
    assert_eq!(waived.change.attachment_set_ids, vec!["set-9".to_owned()]);
    assert_eq!(waived.change.certificate_valid_from, None);
    assert_eq!(waived.change.certificate_expires_on, None);
    let own_assigned = detail("assigned", "p1", "p1", true, true, false);
    let started = plan_draft(
        &None,
        &own_assigned,
        AssignmentAction::Start,
        "",
        "",
        "",
        "starting now",
        "set-1",
        "2026-01-15",
        "",
    )
    .expect("start draft");
    assert!(started.change.attachment_set_ids.is_empty());
    assert_eq!(started.change.certificate_valid_from, None);
}

#[test]
fn attachment_ids_parser_bounds() {
    assert_eq!(attachment_ids_of(""), Some(Vec::new()));
    assert_eq!(
        attachment_ids_of("set-1, set-2;set-3\nset-4"),
        Some(vec![
            "set-1".to_owned(),
            "set-2".to_owned(),
            "set-3".to_owned(),
            "set-4".to_owned(),
        ])
    );
    let many = (0..21)
        .map(|index| format!("set-{index}"))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(attachment_ids_of(&many), None);
    assert_eq!(attachment_ids_of("bad\u{7}id"), None);
}

#[test]
fn http_change_assignment_validation_stays_local() {
    let rec = Rec::split(200, DETAIL_FULL_BODY, 200, ACK_BODY);
    let port = http(rec.clone());
    let change = complete_change();
    let err = run(port.change_assignment("", &change, "learn-change-key-1"))
        .expect_err("empty id");
    assert_eq!(err, LearnError::Invalid("assignment id is required".to_owned()));
    let err = run(port.change_assignment("a1", &change, "bad")).expect_err("bad key");
    assert_eq!(
        err,
        LearnError::Invalid("Use a valid action key. Retry the action.".to_owned())
    );
    let mut stale = complete_change();
    stale.expected_version = 0;
    let err = run(port.change_assignment("a1", &stale, "learn-change-key-1"))
        .expect_err("stale version");
    assert_eq!(
        err,
        LearnError::Invalid("Refresh the enrollment before continuing.".to_owned())
    );
    let mut short_reason = complete_change();
    short_reason.reason = "no".to_owned();
    let err = run(port.change_assignment("a1", &short_reason, "learn-change-key-1"))
        .expect_err("short reason");
    assert_eq!(
        err,
        LearnError::Invalid("Give a reason of at least 3 characters.".to_owned())
    );
    let mut no_attendance = complete_change();
    no_attendance.attendance = None;
    let err = run(port.change_assignment("a1", &no_attendance, "learn-change-key-1"))
        .expect_err("attendance");
    assert_eq!(
        err,
        LearnError::Invalid("Choose whether the learner attended.".to_owned())
    );
    let mut bad_score = complete_change();
    bad_score.score_bps = Some(10_001);
    let err = run(port.change_assignment("a1", &bad_score, "learn-change-key-1"))
        .expect_err("score");
    assert_eq!(
        err,
        LearnError::Invalid("Enter a score from 0% to 100%.".to_owned())
    );
    let mut short_evidence = complete_change();
    short_evidence.evidence = Some("no".to_owned());
    let err = run(port.change_assignment("a1", &short_evidence, "learn-change-key-1"))
        .expect_err("evidence");
    assert_eq!(
        err,
        LearnError::Invalid("Give result evidence of at least 3 characters.".to_owned())
    );
    let mut start_with_score = start_change();
    start_with_score.score_bps = Some(5000);
    let err = run(port.change_assignment("a1", &start_with_score, "learn-change-key-1"))
        .expect_err("start with score");
    assert_eq!(
        err,
        LearnError::Invalid(
            "This action does not take attendance, score, evidence or certificate dates."
                .to_owned()
        )
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(
        400,
        r#"{"error":{"code":"VALIDATION","message":"Server rejected the action."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_assignment("a1", &complete_change(), "learn-change-key-1"))
        .expect_err("server validation");
    assert_eq!(err, LearnError::Invalid("Server rejected the action.".to_owned()));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_change_assignment_forbidden_is_forbidden() {
    let rec = Rec::posting(403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let err = run(port.change_assignment("a1", &complete_change(), "learn-change-key-1"))
        .expect_err("forbidden change");
    assert_eq!(err, LearnError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/assignments/a1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-change-key-1"));
}

#[test]
fn http_change_assignment_result_unknown_lock_holds_draft() {
    let held = Some(ChangeDraft {
        id: "a1".to_owned(),
        change: complete_change(),
        key: "learn-change-key-1".to_owned(),
    });
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_assignment("a1", &complete_change(), "learn-change-key-1"))
        .expect_err("transport change");
    assert_eq!(err, LearnError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert!(replay_held(&held, Some(&err)));
    assert!(!replay_held(&None::<ChangeDraft>, Some(&err)));
    assert!(!replay_held(&held, Some(&LearnError::Invalid("bad".to_owned()))));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::split(200, DETAIL_FULL_BODY, 200, START_RECEIPT);
    let port = http(rec.clone());
    let err = run(port.change_assignment("a1", &start_change(), "learn-change-key-1"))
        .expect_err("reread state mismatch");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the enrollment state did not become in_progress after saving. Refresh the enrollment."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
    let rec = Rec::split(
        404,
        r#"{"error":{"code":"LEARNING_ASSIGNMENT_NOT_FOUND","message":"Learning assignment not found in this scope."}}"#,
        200,
        COMPLETE_RECEIPT,
    );
    let port = http(rec.clone());
    let err = run(port.change_assignment("a1", &complete_change(), "learn-change-key-1"))
        .expect_err("reread missing");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the updated enrollment could not be re-read. Refresh the enrollment."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_revoke_certificate_success_posts_then_rereads() {
    let revoked = DETAIL_FULL_BODY.replace(r#""revocation_id":null"#, r#""revocation_id":"rev-1""#);
    assert_ne!(revoked, DETAIL_FULL_BODY);
    let rec = Rec::split(200, &revoked, 200, ACK_BODY);
    let port = http(rec.clone());
    let detail = run(port.revoke_certificate("a1", "cert1", &revocation(), "learn-revoke-key-1"))
        .expect("revoked detail");
    let cert = detail.certificate.expect("some certificate");
    assert_eq!(cert.id, "cert1");
    assert_eq!(cert.revocation_id, "rev-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/certificates/cert1/revoke"
    );
    assert!(calls[0].0.contains(r#""expectedAssignmentVersion":3"#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""reason":"Certificate was issued in error""#),
        "{}",
        calls[0].0
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-revoke-key-1"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/assignments/a1"
    );
}

#[test]
fn http_revoke_certificate_validation_stays_local() {
    let rec = Rec::split(200, DETAIL_FULL_BODY, 200, ACK_BODY);
    let port = http(rec.clone());
    let err = run(port.revoke_certificate("", "cert1", &revocation(), "learn-revoke-key-1"))
        .expect_err("empty assignment");
    assert_eq!(err, LearnError::Invalid("assignment id is required".to_owned()));
    let err = run(port.revoke_certificate("a1", "", &revocation(), "learn-revoke-key-1"))
        .expect_err("empty certificate");
    assert_eq!(err, LearnError::Invalid("certificate id is required".to_owned()));
    let err = run(port.revoke_certificate("a1", "cert1", &revocation(), "bad"))
        .expect_err("bad key");
    assert_eq!(
        err,
        LearnError::Invalid("Use a valid action key. Retry the action.".to_owned())
    );
    let stale = CertificateRevocation {
        expected_assignment_version: 0,
        reason: "Certificate was issued in error".to_owned(),
    };
    let err = run(port.revoke_certificate("a1", "cert1", &stale, "learn-revoke-key-1"))
        .expect_err("stale version");
    assert_eq!(
        err,
        LearnError::Invalid("Refresh the enrollment before continuing.".to_owned())
    );
    let short = CertificateRevocation {
        expected_assignment_version: 3,
        reason: "short".to_owned(),
    };
    let err = run(port.revoke_certificate("a1", "cert1", &short, "learn-revoke-key-1"))
        .expect_err("short reason");
    assert_eq!(
        err,
        LearnError::Invalid("Give a revocation reason of at least 8 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(
        422,
        r#"{"error":{"code":"VALIDATION","message":"Server rejected the revocation."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.revoke_certificate("a1", "cert1", &revocation(), "learn-revoke-key-1"))
        .expect_err("server validation");
    assert_eq!(
        err,
        LearnError::Invalid("Server rejected the revocation.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_revoke_certificate_forbidden_is_forbidden() {
    let rec = Rec::posting(403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let err = run(port.revoke_certificate("a1", "cert1", &revocation(), "learn-revoke-key-1"))
        .expect_err("forbidden revoke");
    assert_eq!(err, LearnError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/certificates/cert1/revoke"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-revoke-key-1"));
}

#[test]
fn http_revoke_certificate_result_unknown_lock_holds_draft() {
    let held = Some(RevokeDraft {
        id: "a1".to_owned(),
        certificate_id: "cert1".to_owned(),
        revocation: revocation(),
        key: "learn-revoke-key-1".to_owned(),
    });
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.revoke_certificate("a1", "cert1", &revocation(), "learn-revoke-key-1"))
        .expect_err("transport revoke");
    assert_eq!(err, LearnError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert!(replay_held(&held, Some(&err)));
    assert!(!replay_held(&None::<RevokeDraft>, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::split(200, DETAIL_FULL_BODY, 200, ACK_BODY);
    let port = http(rec.clone());
    let err = run(port.revoke_certificate("a1", "cert1", &revocation(), "learn-revoke-key-1"))
        .expect_err("reread not revoked");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the certificate did not become revoked after saving. Refresh the enrollment."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
    let rec = Rec::split(
        404,
        r#"{"error":{"code":"LEARNING_ASSIGNMENT_NOT_FOUND","message":"Learning assignment not found in this scope."}}"#,
        200,
        ACK_BODY,
    );
    let port = http(rec.clone());
    let err = run(port.revoke_certificate("a1", "cert1", &revocation(), "learn-revoke-key-1"))
        .expect_err("reread missing");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the updated enrollment could not be re-read. Refresh the enrollment."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
}

const ENROLL_RECEIPT: &str = r#"{"data":{"id":"a9","status":"assigned","version":1},"context":{}}"#;

#[test]
fn http_create_assignment_success_posts_then_rereads() {
    let detail = DETAIL_FULL_BODY
        .replace(r#""id":"a1","company_id""#, r#""id":"a9","company_id""#)
        .replace(r#""due_date":"2026-01-15""#, r#""due_date":"2026-03-01""#)
        .replace(r#""status":"completed","attendance""#, r#""status":"assigned","attendance""#);
    assert_ne!(detail, DETAIL_FULL_BODY);
    let rec = Rec::split(200, &detail, 201, ENROLL_RECEIPT);
    let port = http(rec.clone());
    let assignment = run(port.create_assignment(&enroll_request(), "learn-enroll-key-1"))
        .expect("enrolled assignment");
    assert_eq!(assignment.id, "a9");
    assert_eq!(assignment.course_id, "c1");
    assert_eq!(assignment.learner_name, "Niran");
    assert_eq!(assignment.due_date, "2026-03-01");
    assert_eq!(assignment.state, "assigned");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/assignments"
    );
    assert!(calls[0].0.contains(r#""courseId":"c1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""courseVersion":1"#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""learnerId":"p1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""dueDate":"2026-03-01""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""reason":"Required safety training""#),
        "{}",
        calls[0].0
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-enroll-key-1"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/assignments/a9"
    );
}

#[test]
fn http_create_assignment_validation_stays_local() {
    let rec = Rec::split(200, DETAIL_FULL_BODY, 201, ENROLL_RECEIPT);
    let port = http(rec.clone());
    let mut request = enroll_request();
    request.course_id = String::new();
    let err = run(port.create_assignment(&request, "learn-enroll-key-1")).expect_err("course");
    assert_eq!(err, LearnError::Invalid("course id is required".to_owned()));
    let err = run(port.create_assignment(&enroll_request(), "bad")).expect_err("bad key");
    assert_eq!(
        err,
        LearnError::Invalid("Use a valid enrollment key. Retry enrolling.".to_owned())
    );
    let mut stale = enroll_request();
    stale.course_version = 0;
    let err = run(port.create_assignment(&stale, "learn-enroll-key-1")).expect_err("version");
    assert_eq!(
        err,
        LearnError::Invalid("Refresh the course before enrolling.".to_owned())
    );
    let mut no_learner = enroll_request();
    no_learner.learner_id = "  ".to_owned();
    let err = run(port.create_assignment(&no_learner, "learn-enroll-key-1")).expect_err("learner");
    assert_eq!(
        err,
        LearnError::Invalid("Choose a learner to enroll.".to_owned())
    );
    let mut bad_due = enroll_request();
    bad_due.due_date = "2026-02-30".to_owned();
    let err = run(port.create_assignment(&bad_due, "learn-enroll-key-1")).expect_err("due date");
    assert_eq!(
        err,
        LearnError::Invalid("Enter a due date as YYYY-MM-DD.".to_owned())
    );
    let mut short_reason = enroll_request();
    short_reason.reason = "no".to_owned();
    let err = run(port.create_assignment(&short_reason, "learn-enroll-key-1"))
        .expect_err("reason");
    assert_eq!(
        err,
        LearnError::Invalid("Give a reason of at least 3 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(
        400,
        r#"{"error":{"code":"VALIDATION","message":"Server rejected the enrollment."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_assignment(&enroll_request(), "learn-enroll-key-1"))
        .expect_err("server validation");
    assert_eq!(
        err,
        LearnError::Invalid("Server rejected the enrollment.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_create_assignment_forbidden_is_forbidden() {
    let rec = Rec::posting(403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let err = run(port.create_assignment(&enroll_request(), "learn-enroll-key-1"))
        .expect_err("forbidden enroll");
    assert_eq!(err, LearnError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/assignments"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-enroll-key-1"));
}

#[test]
fn http_create_assignment_result_unknown_lock_holds_draft() {
    let held = Some(EnrollDraft {
        course_id: "c1".to_owned(),
        request: enroll_request(),
        key: "learn-enroll-key-1".to_owned(),
    });
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_assignment(&enroll_request(), "learn-enroll-key-1"))
        .expect_err("transport enroll");
    assert_eq!(err, LearnError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert!(replay_held(&held, Some(&err)));
    assert!(!replay_held(&None::<EnrollDraft>, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::posting(
        201,
        r#"{"data":{"id":"a9","status":"in_progress","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_assignment(&enroll_request(), "learn-enroll-key-1"))
        .expect_err("receipt status");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the enrollment receipt was not assigned at version 1. Refresh the course."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::split(200, DETAIL_FULL_BODY, 201, ENROLL_RECEIPT);
    let port = http(rec.clone());
    let err = run(port.create_assignment(&enroll_request(), "learn-enroll-key-1"))
        .expect_err("reread id mismatch");
    assert_eq!(
        err,
        LearnError::Unavailable("assignment id mismatch".to_owned())
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
    let wrong_due = DETAIL_FULL_BODY
        .replace(r#""id":"a1","company_id""#, r#""id":"a9","company_id""#)
        .replace(r#""status":"completed","attendance""#, r#""status":"assigned","attendance""#);
    assert_ne!(wrong_due, DETAIL_FULL_BODY);
    let rec = Rec::split(200, &wrong_due, 201, ENROLL_RECEIPT);
    let port = http(rec.clone());
    let err = run(port.create_assignment(&enroll_request(), "learn-enroll-key-1"))
        .expect_err("reread mismatch");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the new enrollment did not match after saving. Refresh the course."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
    let rec = Rec::split(
        404,
        r#"{"error":{"code":"LEARNING_ASSIGNMENT_NOT_FOUND","message":"Learning assignment not found in this scope."}}"#,
        201,
        ENROLL_RECEIPT,
    );
    let port = http(rec.clone());
    let err = run(port.create_assignment(&enroll_request(), "learn-enroll-key-1"))
        .expect_err("reread missing");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the new enrollment could not be re-read. Refresh the course.".to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
}

const COURSE_RECEIPT: &str = r#"{"data":{"id":"c9","status":"draft","version":1},"context":{}}"#;

fn created_course_body() -> String {
    COURSE_BODY
        .replace(r#""id":"c2""#, r#""id":"c9""#)
        .replace(r#""title":"Privacy""#, r#""title":"Forklift safety""#)
        .replace(r#""description":"Data handling""#, r#""description":"Safe forklift operation""#)
        .replace(r#""provider":"Northstar""#, r#""provider":"Acme Learn""#)
        .replace(r#""duration_minutes":30"#, r#""duration_minutes":60"#)
        .replace(r#""required_for":null"#, r#""required_for":"All staff""#)
}

#[test]
fn http_create_course_success_posts_then_rereads() {
    let body = created_course_body();
    assert_ne!(body, COURSE_BODY);
    let rec = Rec::split(200, &body, 201, COURSE_RECEIPT);
    let port = http(rec.clone());
    let course = run(port.create_course(&new_course_request(), "learn-course-key-1"))
        .expect("created course");
    assert_eq!(course.id, "c9");
    assert_eq!(course.title, "Forklift safety");
    assert_eq!(course.description, "Safe forklift operation");
    assert_eq!(course.provider, "Acme Learn");
    assert_eq!(course.duration_min, 60);
    assert_eq!(course.required_for, "All staff");
    assert_eq!(course.state, "draft");
    assert_eq!(course.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/courses"
    );
    assert!(calls[0].0.contains(r#""title":"Forklift safety""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""durationMinutes":60"#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""requiredFor":"All staff""#), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-course-key-1"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/courses/c9"
    );
}

#[test]
fn http_create_course_validation_stays_local() {
    let rec = Rec::split(200, COURSE_BODY, 201, COURSE_RECEIPT);
    let port = http(rec.clone());
    let err = run(port.create_course(&new_course_request(), "bad")).expect_err("bad key");
    assert_eq!(
        err,
        LearnError::Invalid("Use a valid course key. Retry creating the course.".to_owned())
    );
    let mut short_title = new_course_request();
    short_title.title = "ab".to_owned();
    let err = run(port.create_course(&short_title, "learn-course-key-1")).expect_err("title");
    assert_eq!(
        err,
        LearnError::Invalid("Give a course title of at least 3 characters.".to_owned())
    );
    let mut short_desc = new_course_request();
    short_desc.description = "ab".to_owned();
    let err = run(port.create_course(&short_desc, "learn-course-key-1")).expect_err("description");
    assert_eq!(
        err,
        LearnError::Invalid("Give a course description of at least 3 characters.".to_owned())
    );
    let mut short_provider = new_course_request();
    short_provider.provider = "A".to_owned();
    let err = run(port.create_course(&short_provider, "learn-course-key-1")).expect_err("provider");
    assert_eq!(
        err,
        LearnError::Invalid("Give a course provider of at least 2 characters.".to_owned())
    );
    let mut no_duration = new_course_request();
    no_duration.duration_minutes = 0;
    let err = run(port.create_course(&no_duration, "learn-course-key-1")).expect_err("duration");
    assert_eq!(
        err,
        LearnError::Invalid("Enter a duration of at least 1 minute.".to_owned())
    );
    let mut short_required = new_course_request();
    short_required.required_for = Some("x".to_owned());
    let err = run(port.create_course(&short_required, "learn-course-key-1"))
        .expect_err("required for");
    assert_eq!(
        err,
        LearnError::Invalid(
            "Give a required-for code of at least 2 characters, or leave it empty.".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(
        400,
        r#"{"error":{"code":"VALIDATION","message":"Server rejected the course."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_course(&new_course_request(), "learn-course-key-1"))
        .expect_err("server validation");
    assert_eq!(
        err,
        LearnError::Invalid("Server rejected the course.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_create_course_forbidden_is_forbidden() {
    let rec = Rec::posting(403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let err = run(port.create_course(&new_course_request(), "learn-course-key-1"))
        .expect_err("forbidden create");
    assert_eq!(err, LearnError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/courses"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-course-key-1"));
}

#[test]
fn http_create_course_result_unknown_lock_holds_draft() {
    let held = Some(CourseCreateDraft {
        actor_id: "u1".to_owned(),
        request: new_course_request(),
        key: "learn-course-key-1".to_owned(),
    });
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.create_course(&new_course_request(), "learn-course-key-1"))
        .expect_err("transport create");
    assert_eq!(err, LearnError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert!(replay_held(&held, Some(&err)));
    assert!(!replay_held(&None::<CourseCreateDraft>, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::posting(
        201,
        r#"{"data":{"id":"c9","status":"published","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_course(&new_course_request(), "learn-course-key-1"))
        .expect_err("receipt status");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the course receipt did not match after saving. Refresh the courses."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::split(200, COURSE_BODY, 201, COURSE_RECEIPT);
    let port = http(rec.clone());
    let err = run(port.create_course(&new_course_request(), "learn-course-key-1"))
        .expect_err("reread id mismatch");
    assert_eq!(
        err,
        LearnError::Unavailable("course id mismatch".to_owned())
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
    let wrong_title = created_course_body().replace(
        r#""title":"Forklift safety""#,
        r#""title":"Privacy essentials""#,
    );
    assert_ne!(wrong_title, created_course_body());
    let rec = Rec::split(200, &wrong_title, 201, COURSE_RECEIPT);
    let port = http(rec.clone());
    let err = run(port.create_course(&new_course_request(), "learn-course-key-1"))
        .expect_err("reread mismatch");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the new course did not match after saving. Refresh the courses.".to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
    let rec = Rec::split(
        404,
        r#"{"error":{"code":"LEARNING_COURSE_NOT_FOUND","message":"Learning course not found in this Company."}}"#,
        201,
        COURSE_RECEIPT,
    );
    let port = http(rec.clone());
    let err = run(port.create_course(&new_course_request(), "learn-course-key-1"))
        .expect_err("reread missing");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the new course could not be re-read. Refresh the courses.".to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
}

const PUBLISH_RECEIPT: &str = r#"{"data":{"id":"c2","status":"published","version":2},"context":{}}"#;

#[test]
fn http_change_course_success_posts_then_rereads() {
    let body = COURSE_BODY
        .replace(r#""status":"draft""#, r#""status":"published""#)
        .replace(
            r#""reviewed_at":null,"version":1"#,
            r#""reviewed_at":null,"version":2"#,
        );
    assert_ne!(body, COURSE_BODY);
    let rec = Rec::split(200, &body, 200, PUBLISH_RECEIPT);
    let port = http(rec.clone());
    let course = run(port.change_course("c2", &publish_change(), "learn-review-key-1"))
        .expect("published course");
    assert_eq!(course.id, "c2");
    assert_eq!(course.state, "published");
    assert_eq!(course.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/courses/c2"
    );
    assert!(calls[0].0.contains(r#""action":"publish""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""expectedVersion":1"#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""reason":"Ready to publish now""#), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-review-key-1"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(calls[1].1, calls[0].1);
}

#[test]
fn http_change_course_validation_stays_local() {
    let rec = Rec::split(200, COURSE_BODY, 200, PUBLISH_RECEIPT);
    let port = http(rec.clone());
    let err = run(port.change_course("", &publish_change(), "learn-review-key-1"))
        .expect_err("empty id");
    assert_eq!(err, LearnError::Invalid("course id is required".to_owned()));
    let err = run(port.change_course("c2", &publish_change(), "bad")).expect_err("bad key");
    assert_eq!(
        err,
        LearnError::Invalid("Use a valid review key. Retry reviewing the course.".to_owned())
    );
    let mut stale = publish_change();
    stale.expected_version = 0;
    let err = run(port.change_course("c2", &stale, "learn-review-key-1")).expect_err("stale");
    assert_eq!(
        err,
        LearnError::Invalid("Refresh the course before continuing.".to_owned())
    );
    let mut short_reason = publish_change();
    short_reason.reason = "no".to_owned();
    let err = run(port.change_course("c2", &short_reason, "learn-review-key-1"))
        .expect_err("reason");
    assert_eq!(
        err,
        LearnError::Invalid("Give a reason of at least 3 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(
        400,
        r#"{"error":{"code":"VALIDATION","message":"Server rejected the review."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_course("c2", &publish_change(), "learn-review-key-1"))
        .expect_err("server validation");
    assert_eq!(
        err,
        LearnError::Invalid("Server rejected the review.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_change_course_forbidden_is_forbidden() {
    let rec = Rec::posting(403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let err = run(port.change_course("c2", &publish_change(), "learn-review-key-1"))
        .expect_err("forbidden review");
    assert_eq!(err, LearnError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/courses/c2"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-review-key-1"));
}

#[test]
fn http_change_course_result_unknown_lock_holds_draft() {
    let held = Some(CourseChangeDraft {
        course_id: "c2".to_owned(),
        change: publish_change(),
        key: "learn-review-key-1".to_owned(),
    });
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.change_course("c2", &publish_change(), "learn-review-key-1"))
        .expect_err("transport review");
    assert_eq!(err, LearnError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert!(replay_held(&held, Some(&err)));
    assert!(!replay_held(&None::<CourseChangeDraft>, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"c2","status":"published","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_course("c2", &publish_change(), "learn-review-key-1"))
        .expect_err("receipt version");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the course receipt did not match after saving. Refresh the courses."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"c9","status":"published","version":2},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.change_course("c2", &publish_change(), "learn-review-key-1"))
        .expect_err("receipt id");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the reviewed course did not match after saving. Refresh the course."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::split(200, COURSE_BODY, 200, PUBLISH_RECEIPT);
    let port = http(rec.clone());
    let err = run(port.change_course("c2", &publish_change(), "learn-review-key-1"))
        .expect_err("reread mismatch");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the course review did not match after saving. Refresh the course.".to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
    let rec = Rec::split(
        404,
        r#"{"error":{"code":"LEARNING_COURSE_NOT_FOUND","message":"Learning course not found in this Company."}}"#,
        200,
        PUBLISH_RECEIPT,
    );
    let port = http(rec.clone());
    let err = run(port.change_course("c2", &publish_change(), "learn-review-key-1"))
        .expect_err("reread missing");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the reviewed course could not be re-read. Refresh the course.".to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 2);
}

const BENEFIT_RECEIPT: &str = r#"{"data":{"id":"cons1","certificateId":"cert1","electionId":"e1","personId":"p1","eligibilityCode":"BC1","purpose":"Benefits eligibility at election creation","commandId":"cmd1","createdAt":5},"context":{}}"#;

#[test]
fn http_consume_benefit_success_receipt() {
    let rec = Rec::posting(201, BENEFIT_RECEIPT);
    let port = http(rec.clone());
    let receipt = run(port.consume_benefit(&benefit_request(), "learn-consume-key-1"))
        .expect("benefit receipt");
    assert_eq!(receipt.id, "cons1");
    assert_eq!(receipt.certificate_id, "cert1");
    assert_eq!(receipt.election_id, "e1");
    assert_eq!(receipt.person_id, "p1");
    assert_eq!(receipt.eligibility_code, "BC1");
    assert_eq!(receipt.purpose, "Benefits eligibility at election creation");
    assert_eq!(receipt.command_id, "cmd1");
    assert_eq!(receipt.created_at, 5);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/benefits/consumption"
    );
    assert!(calls[0].0.contains(r#""personId":"p1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""requiredCode":"BC1""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""effectiveDate":"2026-12-01""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""electionId":"e1""#), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-consume-key-1"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
}

#[test]
fn http_consume_benefit_validation_stays_local() {
    let rec = Rec::posting(201, BENEFIT_RECEIPT);
    let port = http(rec.clone());
    let mut no_person = benefit_request();
    no_person.person_id = String::new();
    let err = run(port.consume_benefit(&no_person, "learn-consume-key-1")).expect_err("person");
    assert_eq!(err, LearnError::Invalid("learner id is required".to_owned()));
    let err = run(port.consume_benefit(&benefit_request(), "bad")).expect_err("bad key");
    assert_eq!(
        err,
        LearnError::Invalid(
            "Use a valid continuation key. Retry recording the continuation.".to_owned()
        )
    );
    let mut no_code = benefit_request();
    no_code.required_code = "  ".to_owned();
    let err = run(port.consume_benefit(&no_code, "learn-consume-key-1")).expect_err("code");
    assert_eq!(
        err,
        LearnError::Invalid(
            "No benefit eligibility code is available for this enrollment.".to_owned()
        )
    );
    let mut bad_date = benefit_request();
    bad_date.effective_date = "2026-02-30".to_owned();
    let err = run(port.consume_benefit(&bad_date, "learn-consume-key-1")).expect_err("date");
    assert_eq!(
        err,
        LearnError::Invalid("Enter an effective date as YYYY-MM-DD.".to_owned())
    );
    let mut bad_election = benefit_request();
    bad_election.election_id = "e 1".to_owned();
    let err = run(port.consume_benefit(&bad_election, "learn-consume-key-1"))
        .expect_err("election");
    assert_eq!(
        err,
        LearnError::Invalid("Enter the Benefits election ID to continue.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(
        400,
        r#"{"error":{"code":"VALIDATION","message":"Server rejected the continuation."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.consume_benefit(&benefit_request(), "learn-consume-key-1"))
        .expect_err("server validation");
    assert_eq!(
        err,
        LearnError::Invalid("Server rejected the continuation.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_consume_benefit_forbidden_is_forbidden() {
    let rec = Rec::posting(403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let err = run(port.consume_benefit(&benefit_request(), "learn-consume-key-1"))
        .expect_err("forbidden consume");
    assert_eq!(err, LearnError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/learning/benefits/consumption"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("learn-consume-key-1"));
}

#[test]
fn http_consume_benefit_result_unknown_lock_holds_draft() {
    let held = Some(ConsumeDraft {
        request: benefit_request(),
        key: "learn-consume-key-1".to_owned(),
    });
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.consume_benefit(&benefit_request(), "learn-consume-key-1"))
        .expect_err("transport consume");
    assert_eq!(err, LearnError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert!(replay_held(&held, Some(&err)));
    assert!(!replay_held(&None::<ConsumeDraft>, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let mismatched = BENEFIT_RECEIPT.replace(r#""personId":"p1""#, r#""personId":"p9""#);
    assert_ne!(mismatched, BENEFIT_RECEIPT);
    let rec = Rec::posting(201, &mismatched);
    let port = http(rec.clone());
    let err = run(port.consume_benefit(&benefit_request(), "learn-consume-key-1"))
        .expect_err("receipt mismatch");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the benefit receipt did not match after saving. Check eligibility again."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::posting(201, r#"{"data":{},"context":{}}"#);
    let port = http(rec.clone());
    let err = run(port.consume_benefit(&benefit_request(), "learn-consume-key-1"))
        .expect_err("receipt missing");
    assert_eq!(
        err,
        LearnError::Unavailable("missing benefit receipt after saving".to_owned())
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::posting(
        503,
        r#"{"error":{"code":"UNAVAILABLE","message":"Benefit service unavailable."}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.consume_benefit(&benefit_request(), "learn-consume-key-1"))
        .expect_err("server unavailable");
    assert_eq!(
        err,
        LearnError::Unavailable("Benefit service unavailable.".to_owned())
    );
    assert!(replay_held(&held, Some(&err)));
}

fn worker_create_request() -> WorkerPrepare {
    WorkerPrepare::Create {
        account_id: "acct-1".to_owned(),
        context_key: worker_ctx(),
        profile: worker_profile(),
    }
}

#[test]
fn http_prepare_worker_forbidden_is_forbidden() {
    let rec = Rec::split(200, &worker_view_body("link-required"), 403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let err = run(port.prepare_worker(&worker_create_request(), "worker-prepare-key-1"))
        .expect_err("forbidden prepare");
    assert_eq!(err, LearnError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup/prepare"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("worker-prepare-key-1"));
}

#[test]
fn http_prepare_worker_result_unknown_lock_holds_draft() {
    let held = Some(WorkerPrepareDraft {
        source: worker_source_of(&worker_view()),
        request: worker_create_request(),
        key: "worker-prepare-key-1".to_owned(),
    });
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.prepare_worker(&worker_create_request(), "worker-prepare-key-1"))
        .expect_err("transport prepare");
    assert_eq!(err, LearnError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert!(replay_held(&held, Some(&err)));
    assert!(!replay_held(&None::<WorkerPrepareDraft>, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::split(
        200,
        &worker_view_body("link-required"),
        201,
        r#"{"data":{"id":"person-other","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.prepare_worker(&worker_create_request(), "worker-prepare-key-1"))
        .expect_err("receipt mismatch");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the preparation receipt did not match after saving. Refresh learner setup."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_submit_worker_forbidden_is_forbidden() {
    let rec = Rec::split(200, &worker_view_body("placement-pending"), 403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let token = "b".repeat(64);
    let err = run(port.submit_worker_placement(
        "p-1",
        &worker_placement_request(),
        &token,
        "worker-submit-key-1",
    ))
    .expect_err("forbidden submit");
    assert_eq!(err, LearnError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup/p-1/placement/submit"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("worker-submit-key-1"));
}

#[test]
fn http_submit_worker_result_unknown_lock_holds_draft() {
    let token = "b".repeat(64);
    let held = Some(WorkerSubmitDraft {
        source: worker_source_of(&worker_view()),
        person_id: "p-1".to_owned(),
        request: worker_placement_request(),
        token: token.clone(),
        key: "worker-submit-key-1".to_owned(),
    });
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.submit_worker_placement(
        "p-1",
        &worker_placement_request(),
        &token,
        "worker-submit-key-1",
    ))
    .expect_err("transport submit");
    assert_eq!(err, LearnError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert!(replay_held(&held, Some(&err)));
    assert!(!replay_held(&None::<WorkerSubmitDraft>, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let wrong = r#"{"data":{"id":"lifecycle-worker-submit-key-1","version":1,"status":"completed"},"context":{}}"#;
    let rec = Rec::split(200, &worker_view_body("placement-pending"), 201, wrong);
    let port = http(rec.clone());
    let err = run(port.submit_worker_placement(
        "p-1",
        &worker_placement_request(),
        &token,
        "worker-submit-key-1",
    ))
    .expect_err("receipt mismatch");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the placement receipt did not match after saving. Refresh learner setup."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_cancel_worker_forbidden_is_forbidden() {
    let rec = Rec::split(200, &worker_view_body("placement-required"), 403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let err = run(port.cancel_worker_placement("p-1", "case-1", 2, "worker-cancel-key-1"))
        .expect_err("forbidden cancel");
    assert_eq!(err, LearnError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/learning-worker-startup/p-1/placements/case-1/cancel"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("worker-cancel-key-1"));
}

#[test]
fn http_cancel_worker_result_unknown_lock_holds_draft() {
    let held = Some(WorkerCancelDraft {
        source: worker_source_of(&worker_view()),
        person_id: "p-1".to_owned(),
        case_id: "case-1".to_owned(),
        expected_version: 2,
        key: "worker-cancel-key-1".to_owned(),
    });
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.cancel_worker_placement("p-1", "case-1", 2, "worker-cancel-key-1"))
        .expect_err("transport cancel");
    assert_eq!(err, LearnError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert!(replay_held(&held, Some(&err)));
    assert!(!replay_held(&None::<WorkerCancelDraft>, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::split(
        200,
        &worker_view_body("placement-required"),
        201,
        r#"{"data":{"id":"case-1","status":"scheduled"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.cancel_worker_placement("p-1", "case-1", 2, "worker-cancel-key-1"))
        .expect_err("receipt mismatch");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Saved, but the cancellation receipt did not match after saving. Refresh learner setup."
                .to_owned()
        )
    );
    assert!(replay_held(&held, Some(&err)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_preview_worker_forbidden_and_transport() {
    let rec = Rec::split(200, &worker_view_body("ready"), 403, FORBIDDEN_BODY);
    let port = http(rec.clone());
    let err = run(port.preview_worker_placement("p-1", &worker_placement_request()))
        .expect_err("forbidden preview");
    assert_eq!(err, LearnError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.preview_worker_placement("p-1", &worker_placement_request()))
        .expect_err("transport preview");
    assert_eq!(err, LearnError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_worker_write_validation_keys_and_ids_stay_local() {
    let rec = Rec::split(200, &worker_view_body("ready"), 201, ACK_BODY);
    let port = http(rec.clone());
    let token = "b".repeat(64);
    let err = run(port.prepare_worker(&worker_create_request(), "bad")).expect_err("prepare key");
    assert_eq!(
        err,
        LearnError::Invalid("Use a valid preparation key. Retry preparing the learner.".to_owned())
    );
    let err = run(port.preview_worker_placement("", &worker_placement_request()))
        .expect_err("preview empty person");
    assert_eq!(err, LearnError::Invalid("learner id is required".to_owned()));
    let err = run(port.preview_worker_placement("bad id", &worker_placement_request()))
        .expect_err("preview person shape");
    assert_eq!(
        err,
        LearnError::Invalid("Review the actual worker before previewing placement.".to_owned())
    );
    let err = run(port.submit_worker_placement(
        "",
        &worker_placement_request(),
        &token,
        "worker-submit-key-9",
    ))
    .expect_err("submit empty person");
    assert_eq!(err, LearnError::Invalid("learner id is required".to_owned()));
    let err = run(port.submit_worker_placement(
        "bad id",
        &worker_placement_request(),
        &token,
        "worker-submit-key-9",
    ))
    .expect_err("submit person shape");
    assert_eq!(
        err,
        LearnError::Invalid("Review the actual worker before submitting placement.".to_owned())
    );
    let err = run(port.submit_worker_placement(
        "p-1",
        &worker_placement_request(),
        &token,
        "bad",
    ))
    .expect_err("submit key");
    assert_eq!(
        err,
        LearnError::Invalid("Use a valid placement key. Retry submitting placement.".to_owned())
    );
    let err = run(port.cancel_worker_placement("bad id", "case-1", 2, "worker-cancel-key-9"))
        .expect_err("cancel person shape");
    assert_eq!(
        err,
        LearnError::Invalid("Review the actual placement before cancelling.".to_owned())
    );
    let err = run(port.cancel_worker_placement("p-1", "bad case", 2, "worker-cancel-key-9"))
        .expect_err("cancel case shape");
    assert_eq!(
        err,
        LearnError::Invalid("Review the actual placement before cancelling.".to_owned())
    );
    let err = run(port.cancel_worker_placement("p-1", "case-1", 2, "bad"))
        .expect_err("cancel key");
    assert_eq!(
        err,
        LearnError::Invalid(
            "Use a valid cancellation key. Retry cancelling placement.".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

const DOC_BODY: &str = r#"{"data":[{"id":"set-1","targetType":"learning_course","targetId":"c1","componentKind":"record","componentRef":null,"purposeKey":"course_material","expectedTargetVersion":1,"policyVersion":1,"classification":"confidential","requiredCount":0,"maxFiles":50,"state":"bound","createdAt":1,"updatedAt":1,"sanitizationAttested":null,"links":[{"id":"link-1","sourceId":"src-1","filename":"workbook.pdf","mediaType":"application/pdf","bytes":2048,"sourceState":"available","linkState":"bound","caption":null,"previewAvailable":true,"createdAt":10,"expiresAt":999,"boundAt":11},{"id":"link-2","sourceId":null,"filename":"draft-notes.pdf","mediaType":"application/pdf","bytes":null,"sourceState":"scanning","linkState":"draft","caption":null,"previewAvailable":false,"createdAt":12,"expiresAt":999,"boundAt":null}]}],"context":{}}"#;

const DOC_EMPTY_BODY: &str = r#"{"data":[],"context":{}}"#;

const DOC_CERT_BODY: &str = r#"{"data":[{"id":"set-9","targetType":"learning_assignment","targetId":"a1","componentKind":"record","componentRef":null,"purposeKey":"certificate","expectedTargetVersion":3,"policyVersion":1,"classification":"confidential","requiredCount":0,"maxFiles":10,"state":"bound","createdAt":1,"updatedAt":1,"sanitizationAttested":null,"links":[{"id":"link-9","sourceId":"src-9","filename":"certificate.pdf","mediaType":"application/pdf","bytes":512,"sourceState":"available","linkState":"bound","caption":null,"previewAvailable":false,"createdAt":10,"expiresAt":999,"boundAt":11}]}],"context":{}}"#;

#[test]
fn http_list_course_documents_populated() {
    let rec = Rec::new(200, DOC_BODY);
    let port = http(rec.clone());
    let page = run(port.list_course_documents("c1", 1)).expect("documents");
    assert_eq!(page.items.len(), 1);
    let set = &page.items[0];
    assert_eq!(set.id, "set-1");
    assert_eq!(set.state, "bound");
    assert_eq!(set.required_count, 0);
    assert_eq!(set.expected_target_version, 1);
    assert_eq!(set.links.len(), 2);
    let first = &set.links[0];
    assert_eq!(first.id, "link-1");
    assert_eq!(first.filename, "workbook.pdf");
    assert_eq!(first.media_type, "application/pdf");
    assert_eq!(first.bytes, Some(2048));
    assert_eq!(first.source_state.as_deref(), Some("available"));
    assert_eq!(first.link_state, "bound");
    assert!(first.preview_available);
    assert!(first.ready());
    assert_eq!(first.created_at, 10);
    assert_eq!(first.expires_at, 999);
    let second = &set.links[1];
    assert_eq!(second.bytes, None);
    assert_eq!(second.source_state.as_deref(), Some("scanning"));
    assert_eq!(second.link_state, "draft");
    assert!(!second.ready());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-sets?targetType=learning_course&purposeKey=course_material&componentKind=record&targetId=c1&expectedTargetVersion=1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let lines = document_lines(&page);
    assert_eq!(
        lines,
        vec![
            "workbook.pdf · application/pdf · 2 KB · Ready".to_owned(),
            "draft-notes.pdf · application/pdf · — · draft".to_owned(),
        ]
    );
}

#[test]
fn http_list_course_documents_empty_is_empty_not_error() {
    let port = http(Rec::new(200, DOC_EMPTY_BODY));
    let page = run(port.list_course_documents("c1", 1)).expect("empty documents");
    assert!(page.items.is_empty());
    assert!(document_lines(&page).is_empty());
}

#[test]
fn http_list_certificate_documents_request_shape() {
    let rec = Rec::new(200, DOC_CERT_BODY);
    let port = http(rec.clone());
    let page = run(port.list_certificate_documents("a1", 3)).expect("certificate documents");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].links.len(), 1);
    assert_eq!(page.items[0].links[0].filename, "certificate.pdf");
    assert!(page.items[0].links[0].ready());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-sets?targetType=learning_assignment&purposeKey=certificate&componentKind=record&targetId=a1&expectedTargetVersion=3"
    );
}

#[test]
fn http_list_documents_denied_maps_401_and_403_not_empty() {
    for (status, expected) in [(401, LearnError::Unauthorized), (403, LearnError::Forbidden)] {
        let port = http(Rec::new(
            status,
            r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
        ));
        let err = run(port.list_course_documents("c1", 1)).expect_err("denied documents");
        assert_eq!(err, expected, "status {status}");
        let err = run(port.list_certificate_documents("a1", 3)).expect_err("denied certificates");
        assert_eq!(err, expected, "status {status}");
    }
}

#[test]
fn http_list_course_documents_malformed_is_unavailable_not_partial() {
    let bodies = [
        DOC_BODY.replace("\"targetId\":\"c1\"", "\"targetId\":\"c2\""),
        DOC_BODY.replace("\"purposeKey\":\"course_material\"", "\"purposeKey\":\"other\""),
        DOC_BODY.replace("\"targetType\":\"learning_course\"", "\"targetType\":\"other\""),
        DOC_BODY.replace("\"componentKind\":\"record\"", "\"componentKind\":\"action\""),
        DOC_BODY.replace("\"expectedTargetVersion\":1", "\"expectedTargetVersion\":2"),
        DOC_BODY.replace("\"filename\":\"workbook.pdf\"", "\"filename\":\"\""),
        DOC_BODY.replace("\"bytes\":2048", "\"bytes\":\"2048\""),
        DOC_BODY.replace("\"previewAvailable\":true", "\"previewAvailable\":\"yes\""),
        DOC_BODY.replace("\"id\":\"link-2\"", "\"id\":\"link-1\""),
        DOC_BODY.replace("\"id\":\"set-1\"", "\"id\":\"\""),
        r#"{"data":{},"context":{}}"#.to_owned(),
    ];
    for body in &bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.list_course_documents("c1", 1)).expect_err("malformed documents");
        assert_eq!(
            err,
            LearnError::Unavailable("malformed document response".into()),
            "body: {body}"
        );
    }
    let port = http(Rec::new(200, r#"{"context":{}}"#));
    let err = run(port.list_course_documents("c1", 1)).expect_err("missing envelope");
    assert_eq!(
        err,
        LearnError::Unavailable("missing data envelope".into())
    );
}

#[test]
fn http_list_documents_invalid_version_is_invalid_without_call() {
    let rec = Rec::new(200, DOC_BODY);
    let port = http(rec.clone());
    let err = run(port.list_course_documents("c1", 0)).expect_err("course version");
    assert_eq!(
        err,
        LearnError::Invalid("Refresh the course before viewing its documents.".into())
    );
    let err = run(port.list_certificate_documents("a1", 0)).expect_err("assignment version");
    assert_eq!(
        err,
        LearnError::Invalid("Refresh the enrollment before viewing its documents.".into())
    );
    let err = run(port.list_course_documents("", 1)).expect_err("course id");
    assert_eq!(err, LearnError::Invalid("course id is required".into()));
    assert!(rec.calls().is_empty());
}

#[test]
fn default_port_document_reads_fail_closed() {
    let mock = Mock::sample();
    let err = run(mock.list_course_documents("c1", 1)).expect_err("course default");
    assert_eq!(
        err,
        LearnError::Unavailable("Course documents are not available in this workspace.".into())
    );
    let err = run(mock.list_certificate_documents("a1", 3)).expect_err("certificate default");
    assert_eq!(
        err,
        LearnError::Unavailable(
            "Certificate documents are not available in this workspace.".into()
        )
    );
}

#[test]
fn document_gates_match_record_state() {
    let mut course = sample_course();
    course.version = 1;
    assert!(can_read_course_documents(&course));
    course.id = String::new();
    assert!(!can_read_course_documents(&course));
    course.id = "c1".to_owned();
    course.version = 0;
    assert!(!can_read_course_documents(&course));
    course.version = 1;
    course.can_read_documents = false;
    assert!(!can_read_course_documents(&course));

    let own_completed = detail("completed", "p1", "p1", true, true, false);
    assert!(can_read_certificate_documents(&own_completed));
    let other_completed = detail("completed", "p1", "u1", true, true, true);
    assert!(can_read_certificate_documents(&other_completed));
    let own_progress = detail("in_progress", "p1", "p1", true, true, false);
    assert!(can_read_certificate_documents(&own_progress));
    let own_assigned = detail("assigned", "p1", "p1", true, true, false);
    assert!(can_read_certificate_documents(&own_assigned));
    let mut no_read = detail("completed", "p1", "p1", true, true, false);
    no_read.can_read_documents = false;
    assert!(!can_read_certificate_documents(&no_read));
    let mut stale = detail("completed", "p1", "p1", true, true, false);
    stale.version = 0;
    assert!(!can_read_certificate_documents(&stale));
}

fn sample_course() -> Course {
    Course {
        id: "c1".to_owned(),
        title: "Safety basics".to_owned(),
        description: "Shop floor safety".to_owned(),
        provider: "Acme Learn".to_owned(),
        duration_min: 45,
        required_for: "All staff".to_owned(),
        state: "published".to_owned(),
        version: 1,
        created_by: "u1".to_owned(),
        can_read_documents: true,
        can_manage_documents: true,
    }
}

#[test]
fn document_size_text_bounds() {
    assert_eq!(size_text(None), "—");
    assert_eq!(size_text(Some(-1)), "—");
    assert_eq!(size_text(Some(0)), "0 B");
    assert_eq!(size_text(Some(512)), "512 B");
    assert_eq!(size_text(Some(1024)), "1 KB");
    assert_eq!(size_text(Some(2048)), "2 KB");
    assert_eq!(size_text(Some(1536)), "2 KB");
    assert_eq!(size_text(Some(1_048_576)), "1 MB");
    assert_eq!(size_text(Some(1_572_864)), "2 MB");
    assert_eq!(size_text(Some(i64::MAX)), "8796093022207 MB");
}

#[test]
fn document_page_without_links_has_no_lines() {
    let page = DocumentPage {
        items: vec![DocumentSet {
            id: "set-1".to_owned(),
            state: "draft".to_owned(),
            required_count: 0,
            expected_target_version: 1,
            links: vec![DocumentLink {
                id: "link-1".to_owned(),
                filename: "workbook.pdf".to_owned(),
                media_type: "application/pdf".to_owned(),
                bytes: Some(512),
                source_state: Some("available".to_owned()),
                link_state: "draft".to_owned(),
                preview_available: false,
                created_at: 10,
                expires_at: 999,
            }],
        }],
    };
    assert!(!page.items[0].links[0].ready());
    assert_eq!(
        document_lines(&page),
        vec!["workbook.pdf · application/pdf · 512 B · draft".to_owned()]
    );
    let empty = DocumentPage { items: Vec::new() };
    assert!(document_lines(&empty).is_empty());
}

#[test]
fn record_section_only_resolves_absent_empty_or_exact_overview() {
    assert_eq!(record_section(None), Some("overview"));
    assert_eq!(record_section(Some("")), Some("overview"));
    assert_eq!(record_section(Some("overview")), Some("overview"));
    for denied in [
        "courses",
        "assignments",
        "mine",
        "settings",
        "learners",
        "home",
        "documents",
        "profile",
        "OVERVIEW",
        "overview ",
        "overview\t",
        "overview/",
        "/overview",
        "overview/extra",
        "../overview",
        "..",
        ".",
        "overview?tab=history",
        "overview#top",
        "%6fverview",
        "overview%2fextra",
        "\u{043e}verview",
    ] {
        assert_eq!(record_section(Some(denied)), None, "{denied:?}");
    }
}

#[test]
fn http_document_href_is_holding_scoped_and_escapes_delimiters() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        port.document_href("link-9", true),
        Some(
            "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-links/link-9/content?variant=preview"
                .to_owned()
        )
    );
    assert_eq!(
        port.document_href("link-9", false),
        Some(
            "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-links/link-9/content?variant=original"
                .to_owned()
        )
    );
    assert_eq!(
        port.document_href("a?b#c%d&e=f+g", true),
        Some(
            "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-links/a%3Fb%23c%25d%26e%3Df%2Bg/content?variant=preview"
                .to_owned()
        )
    );
    assert_eq!(
        port.document_href("café-1", true),
        Some(
            "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-links/caf%C3%A9-1/content?variant=preview"
                .to_owned()
        )
    );
    let foreign = HttpLearnPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        Vec::new(),
        Rec::new(200, "{}"),
    );
    assert_eq!(
        foreign.document_href("link-9", false),
        Some(
            "http://127.0.0.1:4100/api/v1/holdings/northstar/attachment-links/link-9/content?variant=original"
                .to_owned()
        )
    );
    for denied in ["a\nb", "a\rb"] {
        assert_eq!(port.document_href(denied, true), None, "{denied:?}");
        assert_eq!(port.document_href(denied, false), None, "{denied:?}");
    }
    assert_eq!(
        port.document_href(&"\u{1F600}".repeat(100), true),
        Some(format!(
            "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-links/{}/content?variant=preview",
            "%F0%9F%98%80".repeat(100)
        ))
    );
    assert_eq!(port.document_href(&"\u{1F600}".repeat(101), true), None);
    assert!(rec.calls().is_empty());
}

#[test]
fn course_and_assignment_dirty_restore_to_clean_when_reverted() {
    let course_base = LearnCourseDraft::default();
    let mut course = course_base.clone();
    course.enroll_learner = "p9".to_owned();
    course.enroll_due = "2026-03-01".to_owned();
    course.enroll_reason = "Sprint goals".to_owned();
    course.review_pick = CourseAction::Reject;
    course.review_reason = "Needs sources".to_owned();
    course.doc_picked = true;
    assert!(learn_course_dirty(&course, &course_base, false));
    course.enroll_learner = course_base.enroll_learner.clone();
    course.enroll_due = course_base.enroll_due.clone();
    course.enroll_reason = course_base.enroll_reason.clone();
    course.review_pick = course_base.review_pick;
    course.review_reason = course_base.review_reason.clone();
    course.doc_picked = course_base.doc_picked;
    assert!(!learn_course_dirty(&course, &course_base, false));
    assert!(learn_course_dirty(&course, &course_base, true));
    let assignment_base = LearnAssignmentDraft::default();
    let mut assignment = assignment_base.clone();
    assignment.action = AssignmentAction::Complete;
    assignment.attendance = "absent".to_owned();
    assignment.score = "8500".to_owned();
    assignment.evidence = "sheet-2".to_owned();
    assignment.reason = "Redo lab".to_owned();
    assignment.attach = "f9".to_owned();
    assignment.cert_from = "2026-01-01".to_owned();
    assignment.cert_until = "2027-01-01".to_owned();
    assignment.revoke_reason = "Wrong issue".to_owned();
    assignment.benefit_date = "2026-02-02".to_owned();
    assignment.benefit_election = "course".to_owned();
    assignment.doc_picked = true;
    assignment.course_doc_picked = true;
    assert!(learn_assignment_dirty(
        &assignment,
        &assignment_base,
        false
    ));
    assignment.action = assignment_base.action;
    assignment.attendance = assignment_base.attendance.clone();
    assignment.score = assignment_base.score.clone();
    assignment.evidence = assignment_base.evidence.clone();
    assignment.reason = assignment_base.reason.clone();
    assignment.attach = assignment_base.attach.clone();
    assignment.cert_from = assignment_base.cert_from.clone();
    assignment.cert_until = assignment_base.cert_until.clone();
    assignment.revoke_reason = assignment_base.revoke_reason.clone();
    assignment.benefit_date = assignment_base.benefit_date.clone();
    assignment.benefit_election = assignment_base.benefit_election.clone();
    assignment.doc_picked = assignment_base.doc_picked;
    assignment.course_doc_picked = assignment_base.course_doc_picked;
    assert!(!learn_assignment_dirty(
        &assignment,
        &assignment_base,
        false
    ));
    assert!(learn_assignment_dirty(&assignment, &assignment_base, true));
}

#[test]
fn list_rows_carry_record_ids_for_navigation() {
    let mock = Mock::sample();
    let courses = run(mock.list_courses()).expect("course page");
    let course_ids: Vec<String> = course_rows(&courses)
        .into_iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(course_ids, vec!["c1".to_owned(), "c2".to_owned()]);
    let assignments = run(mock.list_assignments()).expect("assignment page");
    let assignment_ids: Vec<String> = assignment_rows(&assignments)
        .into_iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(assignment_ids, vec!["a1".to_owned(), "a2".to_owned()]);
    let narrowed_courses: Vec<String> = course_rows(&CoursePage {
        items: filter_courses(&courses.items, "privacy"),
    })
    .into_iter()
    .map(|row| row.id)
    .collect();
    assert_eq!(narrowed_courses, vec!["c2".to_owned()]);
    let narrowed_assignments: Vec<String> = assignment_rows(&AssignmentPage {
        items: search_assignments(&assignments.items, "mali"),
    })
    .into_iter()
    .map(|row| row.id)
    .collect();
    assert_eq!(narrowed_assignments, vec!["a2".to_owned()]);
}

#[test]
fn course_record_scope_tag_hides_wrong_holding_id_and_port_results() {
    let mock = Mock::sample();
    let course = run(mock.get_course("c1"))
        .expect("course read")
        .expect("c1 present");
    let port: Arc<dyn LearnPort> = Arc::new(Mock::sample());
    let scope_now = learn_scope(&port, "acme", "c1");
    assert_eq!(learn_scope(&port, "acme", "c1"), scope_now);
    let other_port: Arc<dyn LearnPort> = Arc::new(Mock::sample());
    for wrong in [
        learn_scope(&port, "northstar", "c1"),
        learn_scope(&port, "acme", "c2"),
        learn_scope(&other_port, "acme", "c1"),
    ] {
        assert_ne!(wrong, scope_now);
        let tagged = (wrong.clone(), Ok(course.clone()));
        match scoped_view(Some(&tagged), &scope_now) {
            View::Ready(shown) => panic!("wrong-scope course exposed: {}", shown.title),
            View::Fail(_) => panic!("wrong-scope result surfaced as failure"),
            View::Wait => {}
        }
        let tagged_err: (String, Result<Course, LearnError>) =
            (wrong, Err(LearnError::Unauthorized));
        match scoped_view(Some(&tagged_err), &scope_now) {
            View::Wait => {}
            _ => panic!("wrong-scope error exposed"),
        }
    }
    let current = (scope_now.clone(), Ok(course.clone()));
    match scoped_view(Some(&current), &scope_now) {
        View::Ready(shown) => {
            assert_eq!(shown.id, "c1");
            assert_eq!(shown.title, "Safety basics");
            assert_eq!(shown.description, "Shop floor safety");
        }
        _ => panic!("current-scope course must render"),
    }
    let current_err: (String, Result<Course, LearnError>) =
        (scope_now.clone(), Err(LearnError::Unauthorized));
    match scoped_view(Some(&current_err), &scope_now) {
        View::Fail(error) => assert_eq!(*error, LearnError::Unauthorized),
        _ => panic!("current-scope error must surface"),
    }
}

#[test]
fn course_record_stale_fetch_never_settles_but_current_scope_settles() {
    let mock = Mock::sample();
    let course = run(mock.get_course("c1"))
        .expect("course read")
        .expect("c1 present");
    let port: Arc<dyn LearnPort> = Arc::new(Mock::sample());
    let scope_now = learn_scope(&port, "acme", "c1");
    let fetched = scope_now.clone();
    let stale_now = learn_scope(&port, "acme", "c2");
    let mut stale = Box::pin(settle_scope(
        move || stale_now.clone(),
        fetched.clone(),
        Ok::<Option<Course>, LearnError>(Some(course.clone())),
    ));
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    assert!(matches!(stale.as_mut().poll(&mut cx), Poll::Pending));
    let settled_now = scope_now.clone();
    let (tag, out) = run(settle_scope(
        move || settled_now,
        fetched,
        Ok::<Option<Course>, LearnError>(Some(course.clone())),
    ));
    assert_eq!(tag, scope_now);
    assert_eq!(
        out.expect("settled course").expect("course present").title,
        "Safety basics"
    );
}

#[derive(Clone, Default)]
struct CountingDetailPort {
    detail_ids: Arc<Mutex<Vec<String>>>,
    total: Arc<Mutex<usize>>,
}

impl CountingDetailPort {
    fn tick(&self) {
        *self.total.lock().expect("total lock") += 1;
    }

    fn detail_ids(&self) -> Vec<String> {
        self.detail_ids.lock().expect("detail ids lock").clone()
    }

    fn total(&self) -> usize {
        *self.total.lock().expect("total lock")
    }
}

impl LearnPort for CountingDetailPort {
    fn list_courses<'a>(&'a self) -> Fut<'a, CoursePage> {
        self.tick();
        Box::pin(async move { Ok(CoursePage { items: Vec::new() }) })
    }

    fn get_course<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Course>> {
        self.tick();
        Box::pin(async move { Ok(None) })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        self.tick();
        Box::pin(async move { Ok(AssignmentPage { items: Vec::new() }) })
    }

    fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
        self.tick();
        Box::pin(async move { Ok(None) })
    }

    fn get_assignment_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<AssignmentDetail>> {
        self.tick();
        self.detail_ids
            .lock()
            .expect("detail ids lock")
            .push(id.to_owned());
        let mut found = detail("in_progress", "p1", "p1", true, true, false);
        found.assignment.id = id.to_owned();
        found.attendance = "attended-private".to_owned();
        found.result_evidence = "evidence-private-42".to_owned();
        found.completion_reason = "reason-private-42".to_owned();
        Box::pin(async move { Ok(Some(found)) })
    }
}

#[derive(Clone)]
struct AssignSectionPort(Arc<dyn LearnPort>);

impl PartialEq for AssignSectionPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct AssignSectionProps {
    port: AssignSectionPort,
    holding_slug: String,
    id: String,
    section: Option<String>,
}

fn assign_section_root(props: AssignSectionProps) -> Element {
    AssignmentRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn render_assign_section(port: CountingDetailPort, section: Option<String>) -> Vec<String> {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    fn collect(out: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    out.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => out.push(value.clone()),
                _ => {}
            }
        }
    }
    let mut dom = VirtualDom::new_with_props(
        assign_section_root,
        AssignSectionProps {
            port: AssignSectionPort(Arc::new(port)),
            holding_slug: "acme".to_owned(),
            id: "a1".to_owned(),
            section,
        },
    );
    let mut out = Vec::new();
    collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

#[test]
fn assignment_record_section_invalid_never_fetches_detail_valid_scope_settles() {
    fn has(texts: &[String], needle: &str) -> bool {
        texts.iter().any(|text| text.contains(needle))
    }
    for denied in [
        "documents",
        "history",
        "../overview",
        "OVERVIEW",
        "overview/extra",
        "overview?tab=history",
    ] {
        assert_eq!(record_section(Some(denied)), None, "{denied:?}");
        let counter = CountingDetailPort::default();
        let texts = render_assign_section(counter.clone(), Some(denied.to_owned()));
        assert!(has(&texts, "Assignment not found"), "{denied:?}: {texts:?}");
        assert!(!has(&texts, "evidence-private-42"), "{denied:?}");
        assert!(!has(&texts, "Safety basics"), "{denied:?}");
        assert!(counter.detail_ids().is_empty(), "{denied:?}");
        assert_eq!(counter.total(), 0, "{denied:?}");
    }
    for valid in [None, Some(""), Some("overview")] {
        assert_eq!(record_section(valid), Some("overview"));
        let counter = CountingDetailPort::default();
        let texts = render_assign_section(counter.clone(), valid.map(str::to_owned));
        assert!(has(&texts, "Safety basics"), "{valid:?}: {texts:?}");
        assert!(has(&texts, "evidence-private-42"), "{valid:?}");
        assert!(!has(&texts, "Assignment not found"), "{valid:?}");
        let ids = counter.detail_ids();
        assert!(!ids.is_empty(), "{valid:?}");
        assert!(ids.iter().all(|id| id == "a1"), "{valid:?}: {ids:?}");
    }
    let mut private = detail("in_progress", "p1", "p1", true, true, false);
    private.attendance = "attended-private".to_owned();
    private.result_evidence = "evidence-private-42".to_owned();
    let port: Arc<dyn LearnPort> = Arc::new(CountingDetailPort::default());
    let scope_now = learn_scope(&port, "acme", "a1");
    let other_port: Arc<dyn LearnPort> = Arc::new(CountingDetailPort::default());
    for wrong in [
        learn_scope(&port, "northstar", "a1"),
        learn_scope(&port, "acme", "a2"),
        learn_scope(&other_port, "acme", "a1"),
    ] {
        assert_ne!(wrong, scope_now);
        let tagged = (wrong.clone(), Ok(private.clone()));
        match scoped_view(Some(&tagged), &scope_now) {
            View::Ready(shown) => {
                panic!("wrong-scope detail exposed: {}", shown.result_evidence)
            }
            View::Fail(_) => panic!("wrong-scope result surfaced as failure"),
            View::Wait => {}
        }
        let tagged_err: (String, Result<AssignmentDetail, LearnError>) =
            (wrong, Err(LearnError::Unauthorized));
        match scoped_view(Some(&tagged_err), &scope_now) {
            View::Wait => {}
            _ => panic!("wrong-scope error exposed"),
        }
    }
    let current = (scope_now.clone(), Ok(private.clone()));
    match scoped_view(Some(&current), &scope_now) {
        View::Ready(shown) => {
            assert_eq!(shown.assignment.id, "a1");
            assert_eq!(shown.result_evidence, "evidence-private-42");
            assert_eq!(shown.attendance, "attended-private");
        }
        _ => panic!("current-scope detail must render"),
    }
    let current_err: (String, Result<AssignmentDetail, LearnError>) =
        (scope_now.clone(), Err(LearnError::Unauthorized));
    match scoped_view(Some(&current_err), &scope_now) {
        View::Fail(error) => assert_eq!(*error, LearnError::Unauthorized),
        _ => panic!("current-scope error must surface"),
    }
    let fetched = scope_now.clone();
    let stale_now = learn_scope(&port, "acme", "a2");
    let mut stale = Box::pin(settle_scope(
        move || stale_now.clone(),
        fetched.clone(),
        Ok::<Option<AssignmentDetail>, LearnError>(Some(private.clone())),
    ));
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    assert!(matches!(stale.as_mut().poll(&mut cx), Poll::Pending));
    let settled_now = scope_now.clone();
    let (tag, out) = run(settle_scope(
        move || settled_now,
        fetched,
        Ok::<Option<AssignmentDetail>, LearnError>(Some(private)),
    ));
    assert_eq!(tag, scope_now);
    assert_eq!(
        out.expect("settled detail")
            .expect("detail present")
            .result_evidence,
        "evidence-private-42"
    );
}

#[derive(Clone, Default)]
struct RecordPanePort {
    course_gets: Arc<Mutex<Vec<String>>>,
    detail_ids: Arc<Mutex<Vec<String>>>,
    startup_ids: Arc<Mutex<Vec<Option<String>>>>,
    total: Arc<Mutex<usize>>,
    denied: bool,
}

impl RecordPanePort {
    fn tick(&self) {
        *self.total.lock().expect("total lock") += 1;
    }

    fn course_gets(&self) -> Vec<String> {
        self.course_gets.lock().expect("course gets lock").clone()
    }

    fn detail_ids(&self) -> Vec<String> {
        self.detail_ids.lock().expect("detail ids lock").clone()
    }

    fn startup_ids(&self) -> Vec<Option<String>> {
        self.startup_ids.lock().expect("startup ids lock").clone()
    }

    fn total(&self) -> usize {
        *self.total.lock().expect("total lock")
    }
}

fn pane_worker_view() -> WorkerView {
    WorkerView {
        company_id: "co1".to_owned(),
        available: false,
        schema_available: false,
        context_key: None,
        account: None,
        person: None,
        engagement: None,
        placement: None,
        readiness: "ready-private".to_owned(),
        can_prepare: false,
        can_link: false,
        can_preview_placement: false,
        can_submit_placement: false,
        can_cancel_placement: false,
        branches: Vec::new(),
        departments: Vec::new(),
        levels: Vec::new(),
        positions: Vec::new(),
        managers: Vec::new(),
    }
}

impl LearnPort for RecordPanePort {
    fn list_courses<'a>(&'a self) -> Fut<'a, CoursePage> {
        self.tick();
        let denied = self.denied;
        Box::pin(async move {
            if denied {
                Err(LearnError::Unauthorized)
            } else {
                Ok(CoursePage { items: Vec::new() })
            }
        })
    }

    fn get_course<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Course>> {
        self.tick();
        self.course_gets
            .lock()
            .expect("course gets lock")
            .push(id.to_owned());
        let denied = self.denied;
        let mut found = sample_course();
        found.id = id.to_owned();
        Box::pin(async move {
            if denied {
                Err(LearnError::Unauthorized)
            } else {
                Ok(Some(found))
            }
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        self.tick();
        Box::pin(async move { Ok(AssignmentPage { items: Vec::new() }) })
    }

    fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
        self.tick();
        let denied = self.denied;
        Box::pin(async move {
            if denied {
                Err(LearnError::Unauthorized)
            } else {
                Ok(None)
            }
        })
    }

    fn get_assignment_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<AssignmentDetail>> {
        self.tick();
        self.detail_ids
            .lock()
            .expect("detail ids lock")
            .push(id.to_owned());
        let denied = self.denied;
        let mut found = detail("in_progress", "p1", "p1", true, true, false);
        found.assignment.id = id.to_owned();
        found.attendance = "attended-private".to_owned();
        found.result_evidence = "evidence-private-42".to_owned();
        found.completion_reason = "reason-private-42".to_owned();
        Box::pin(async move {
            if denied {
                Err(LearnError::Unauthorized)
            } else {
                Ok(Some(found))
            }
        })
    }

    fn get_worker_startup<'a>(
        &'a self,
        selection: &'a WorkerSelection,
    ) -> Fut<'a, WorkerView> {
        self.tick();
        self.startup_ids
            .lock()
            .expect("startup ids lock")
            .push(selection.person_id.clone());
        let denied = self.denied;
        Box::pin(async move {
            if denied {
                Err(LearnError::Unauthorized)
            } else {
                Ok(pane_worker_view())
            }
        })
    }
}

fn course_pane_root(props: AssignSectionProps) -> Element {
    CourseRecordPane(props.port.0, props.holding_slug, props.id)
}

fn course_pane_section_root(props: AssignSectionProps) -> Element {
    CourseRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn assignment_pane_section_root(props: AssignSectionProps) -> Element {
    AssignmentRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn learner_pane_section_root(props: AssignSectionProps) -> Element {
    LearnerRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn learner_settings_root(props: AssignSectionProps) -> Element {
    LearnerSettings(
        props.port.0,
        props.holding_slug,
        if props.id.is_empty() {
            None
        } else {
            Some(props.id)
        },
    )
}

fn pane_props(port: RecordPanePort, id: &str, section: Option<String>) -> AssignSectionProps {
    AssignSectionProps {
        port: AssignSectionPort(Arc::new(port)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        section,
    }
}

fn render_pane_texts<P: Clone + PartialEq + 'static>(
    root: fn(P) -> Element,
    props: P,
) -> Vec<String> {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    fn collect(out: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    out.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => out.push(value.clone()),
                _ => {}
            }
        }
    }
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Vec::new();
    collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

fn texts_have(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|text| text.contains(needle))
}

#[test]
fn course_record_pane_section_identity_visible_section_and_denied_fallback() {
    for denied in ["history", "OVERVIEW", "../overview", "overview/extra"] {
        let counter = RecordPanePort::default();
        let texts = render_pane_texts(
            course_pane_section_root,
            pane_props(counter.clone(), "c1", Some(denied.to_owned())),
        );
        assert!(texts_have(&texts, "Course not found"), "{denied:?}: {texts:?}");
        assert!(!texts_have(&texts, "Safety basics"), "{denied:?}");
        assert!(counter.course_gets().is_empty(), "{denied:?}");
        assert_eq!(counter.total(), 0, "{denied:?}");
    }
    for valid in [None, Some("overview")] {
        let counter = RecordPanePort::default();
        let texts = render_pane_texts(
            course_pane_section_root,
            pane_props(counter.clone(), "c1", valid.map(str::to_owned)),
        );
        assert!(texts_have(&texts, "Safety basics"), "{valid:?}: {texts:?}");
        assert!(!texts_have(&texts, "Course not found"), "{valid:?}");
        assert!(!texts_have(&texts, "Enroll a learner"), "{valid:?}");
        let gets = counter.course_gets();
        assert!(!gets.is_empty(), "{valid:?}");
        assert!(gets.iter().all(|id| id == "c1"), "{valid:?}: {gets:?}");
    }
    let counter = RecordPanePort::default();
    let texts = render_pane_texts(
        course_pane_root,
        pane_props(counter.clone(), "c1", None),
    );
    assert!(texts_have(&texts, "Safety basics"), "{texts:?}");
    assert!(!texts_have(&texts, "Enroll a learner"), "{texts:?}");
    let gets = counter.course_gets();
    assert!(!gets.is_empty());
    assert!(gets.iter().all(|id| id == "c1"), "{gets:?}");
    let denied_port = RecordPanePort {
        denied: true,
        ..RecordPanePort::default()
    };
    let texts = render_pane_texts(
        course_pane_section_root,
        pane_props(denied_port, "c1", None),
    );
    assert!(texts_have(&texts, "Sign-in required"), "{texts:?}");
    assert!(!texts_have(&texts, "Safety basics"), "{texts:?}");
    assert!(!texts_have(&texts, "Enroll a learner"), "{texts:?}");
}

#[test]
fn assignment_record_pane_section_identity_visible_section_and_denied_fallback() {
    for denied in ["documents", "overview/extra", "../overview"] {
        let counter = RecordPanePort::default();
        let texts = render_pane_texts(
            assignment_pane_section_root,
            pane_props(counter.clone(), "a1", Some(denied.to_owned())),
        );
        assert!(
            texts_have(&texts, "Assignment not found"),
            "{denied:?}: {texts:?}"
        );
        assert!(!texts_have(&texts, "evidence-private-42"), "{denied:?}");
        assert!(counter.detail_ids().is_empty(), "{denied:?}");
        assert_eq!(counter.total(), 0, "{denied:?}");
    }
    for valid in [None, Some("overview")] {
        let counter = RecordPanePort::default();
        let texts = render_pane_texts(
            assignment_pane_section_root,
            pane_props(counter.clone(), "a1", valid.map(str::to_owned)),
        );
        assert!(texts_have(&texts, "Safety basics"), "{valid:?}: {texts:?}");
        assert!(texts_have(&texts, "evidence-private-42"), "{valid:?}");
        assert!(!texts_have(&texts, "Assignment not found"), "{valid:?}");
        let ids = counter.detail_ids();
        assert!(!ids.is_empty(), "{valid:?}");
        assert!(ids.iter().all(|id| id == "a1"), "{valid:?}: {ids:?}");
    }
    let denied_port = RecordPanePort {
        denied: true,
        ..RecordPanePort::default()
    };
    let texts = render_pane_texts(
        assignment_pane_section_root,
        pane_props(denied_port, "a1", Some("overview".to_owned())),
    );
    assert!(texts_have(&texts, "Sign-in required"), "{texts:?}");
    assert!(!texts_have(&texts, "Safety basics"), "{texts:?}");
    assert!(!texts_have(&texts, "evidence-private-42"), "{texts:?}");
}

#[test]
fn learner_record_pane_identity_denied_fallback_and_stale_scope() {
    for denied in ["history", "overview/extra", "../overview"] {
        let counter = RecordPanePort::default();
        let texts = render_pane_texts(
            learner_pane_section_root,
            pane_props(counter.clone(), "p9", Some(denied.to_owned())),
        );
        assert!(texts_have(&texts, "Learner not found"), "{denied:?}: {texts:?}");
        assert!(counter.startup_ids().is_empty(), "{denied:?}");
        assert_eq!(counter.total(), 0, "{denied:?}");
    }
    let counter = RecordPanePort::default();
    let texts = render_pane_texts(
        learner_pane_section_root,
        pane_props(counter.clone(), "p9", Some("overview".to_owned())),
    );
    assert!(
        texts_have(&texts, "Prepare a Learning learner"),
        "{texts:?}"
    );
    assert!(!texts_have(&texts, "Learner not found"), "{texts:?}");
    let starts = counter.startup_ids();
    assert!(!starts.is_empty());
    assert!(
        starts.iter().all(|id| id.as_deref() == Some("p9")),
        "{starts:?}"
    );
    let counter = RecordPanePort::default();
    let texts = render_pane_texts(
        learner_settings_root,
        pane_props(counter.clone(), "", None),
    );
    assert!(
        texts_have(&texts, "Prepare a Learning learner"),
        "{texts:?}"
    );
    let starts = counter.startup_ids();
    assert!(!starts.is_empty());
    assert!(starts.iter().all(|id| id.is_none()), "{starts:?}");
    let denied_port = RecordPanePort {
        denied: true,
        ..RecordPanePort::default()
    };
    let texts = render_pane_texts(
        learner_settings_root,
        pane_props(denied_port, "p9", None),
    );
    assert!(texts_have(&texts, "Sign-in required"), "{texts:?}");
    assert!(!texts_have(&texts, "Search eligible accounts"), "{texts:?}");
    assert!(!texts_have(&texts, "Refresh worker status"), "{texts:?}");
    assert!(!texts_have(&texts, "ready-private"), "{texts:?}");
    let view = pane_worker_view();
    let port: Arc<dyn LearnPort> = Arc::new(RecordPanePort::default());
    let scope_now = learn_scope(&port, "acme", "p9");
    let other_port: Arc<dyn LearnPort> = Arc::new(RecordPanePort::default());
    for wrong in [
        learn_scope(&port, "northstar", "p9"),
        learn_scope(&port, "acme", "p10"),
        learn_scope(&other_port, "acme", "p9"),
    ] {
        assert_ne!(wrong, scope_now);
        let tagged = (wrong.clone(), Ok(view.clone()));
        match scoped_view(Some(&tagged), &scope_now) {
            View::Ready(shown) => {
                panic!("wrong-scope learner view exposed: {}", shown.readiness)
            }
            View::Fail(_) => panic!("wrong-scope result surfaced as failure"),
            View::Wait => {}
        }
        let tagged_err: (String, Result<WorkerView, LearnError>) =
            (wrong, Err(LearnError::Unauthorized));
        match scoped_view(Some(&tagged_err), &scope_now) {
            View::Wait => {}
            _ => panic!("wrong-scope error exposed"),
        }
    }
    let current = (scope_now.clone(), Ok(view.clone()));
    match scoped_view(Some(&current), &scope_now) {
        View::Ready(shown) => {
            assert_eq!(shown.company_id, "co1");
            assert_eq!(shown.readiness, "ready-private");
        }
        _ => panic!("current-scope learner view must render"),
    }
    let fetched = scope_now.clone();
    let stale_now = learn_scope(&port, "acme", "p10");
    let mut stale = Box::pin(settle_scope(
        move || stale_now.clone(),
        fetched.clone(),
        Ok::<WorkerView, LearnError>(view.clone()),
    ));
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    assert!(matches!(stale.as_mut().poll(&mut cx), Poll::Pending));
    let settled_now = scope_now.clone();
    let (tag, out) = run(settle_scope(
        move || settled_now,
        fetched,
        Ok::<WorkerView, LearnError>(view),
    ));
    assert_eq!(tag, scope_now);
    assert_eq!(
        out.expect("settled learner view").readiness,
        "ready-private"
    );
}

#[derive(Clone, Default)]
struct NavPanePort {
    course_gets: Arc<Mutex<Vec<String>>>,
    startup_ids: Arc<Mutex<Vec<Option<String>>>>,
}

impl NavPanePort {
    fn course_gets(&self) -> Vec<String> {
        self.course_gets.lock().expect("course gets lock").clone()
    }

    fn startup_ids(&self) -> Vec<Option<String>> {
        self.startup_ids.lock().expect("startup ids lock").clone()
    }
}

impl LearnPort for NavPanePort {
    fn list_courses<'a>(&'a self) -> Fut<'a, CoursePage> {
        Box::pin(async move { Ok(CoursePage { items: Vec::new() }) })
    }

    fn get_course<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Course>> {
        self.course_gets
            .lock()
            .expect("course gets lock")
            .push(id.to_owned());
        let mut found = sample_course();
        found.id = id.to_owned();
        found.title = format!("NavCourse-{id}");
        Box::pin(async move { Ok(Some(found)) })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        Box::pin(async move { Ok(AssignmentPage { items: Vec::new() }) })
    }

    fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_assignment_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<AssignmentDetail>> {
        let mut found = detail("in_progress", "p1", "p1", true, true, false);
        found.assignment.id = id.to_owned();
        Box::pin(async move { Ok(Some(found)) })
    }

    fn get_worker_startup<'a>(
        &'a self,
        selection: &'a WorkerSelection,
    ) -> Fut<'a, WorkerView> {
        self.startup_ids
            .lock()
            .expect("startup ids lock")
            .push(selection.person_id.clone());
        Box::pin(async move { Ok(pane_worker_view()) })
    }
}

#[derive(Clone)]
struct NavGateProps {
    port: AssignSectionPort,
    holding_slug: String,
    id: String,
    gate: Arc<Mutex<Option<dioxus::signals::Signal<String>>>>,
}

fn nav_course_pane_root(props: NavGateProps) -> Element {
    use dioxus::prelude::use_signal;
    use dioxus::signals::ReadableExt;
    let current = use_signal(|| props.id.clone());
    {
        let mut gate = props.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(current);
        }
    }
    CourseRecordPane(
        props.port.0,
        props.holding_slug.clone(),
        current.read().clone(),
    )
}

fn nav_learner_pane_root(props: NavGateProps) -> Element {
    use dioxus::prelude::use_signal;
    use dioxus::signals::ReadableExt;
    let current = use_signal(|| props.id.clone());
    {
        let mut gate = props.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(current);
        }
    }
    LearnerRecordPaneSection(
        props.port.0,
        props.holding_slug.clone(),
        current.read().clone(),
        None,
    )
}

fn collect_mutation_texts(out: &mut Vec<String>, mutations: &dioxus::dioxus_vdom::Mutations) {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation};
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.push(value.clone());
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.push(value.clone()),
            _ => {}
        }
    }
}

fn settle_gate_texts(dom: &mut VirtualDom) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_mutation_texts(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

fn mount_gate_texts(dom: &mut VirtualDom) -> Vec<String> {
    let mut out = Vec::new();
    let mutations = dom.rebuild_to_vec();
    collect_mutation_texts(&mut out, &mutations);
    out.extend(settle_gate_texts(dom));
    out
}

fn set_gate_id(
    dom: &VirtualDom,
    gate: &Arc<Mutex<Option<dioxus::signals::Signal<String>>>>,
    value: &str,
) {
    use dioxus::signals::WritableExt;
    dom.in_runtime(|| {
        let mut signal = gate.lock().expect("gate lock").expect("gate signal");
        signal.set(value.to_owned());
    });
}

#[test]
fn course_record_pane_navigation_replaces_identity_without_stale_title() {
    let counter = NavPanePort::default();
    let gate: Arc<Mutex<Option<dioxus::signals::Signal<String>>>> =
        Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        nav_course_pane_root,
        NavGateProps {
            port: AssignSectionPort(Arc::new(counter.clone())),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            gate: gate.clone(),
        },
    );
    let first = mount_gate_texts(&mut dom);
    assert!(texts_have(&first, "NavCourse-c1"), "{first:?}");
    assert!(!texts_have(&first, "Course not found"), "{first:?}");
    assert!(!texts_have(&first, "Enroll a learner"), "{first:?}");
    let first_gets = counter.course_gets();
    assert!(!first_gets.is_empty());
    assert!(first_gets.iter().all(|id| id == "c1"), "{first_gets:?}");
    set_gate_id(&dom, &gate, "c2");
    let second = settle_gate_texts(&mut dom);
    assert!(texts_have(&second, "NavCourse-c2"), "{second:?}");
    assert!(!texts_have(&second, "NavCourse-c1"), "{second:?}");
    assert!(!texts_have(&second, "Course not found"), "{second:?}");
    assert!(!texts_have(&second, "Enroll a learner"), "{second:?}");
    let all_gets = counter.course_gets();
    let later = &all_gets[first_gets.len()..];
    assert!(!later.is_empty(), "{all_gets:?}");
    assert!(later.iter().all(|id| id == "c2"), "{all_gets:?}");
    let counter = RecordPanePort::default();
    let texts = render_pane_texts(
        course_pane_section_root,
        pane_props(counter.clone(), "c1", Some(String::new())),
    );
    assert!(texts_have(&texts, "Safety basics"), "{texts:?}");
    assert!(!texts_have(&texts, "Course not found"), "{texts:?}");
    let gets = counter.course_gets();
    assert!(!gets.is_empty());
    assert!(gets.iter().all(|id| id == "c1"), "{gets:?}");
}

#[test]
fn learner_record_pane_navigation_and_denied_fallbacks() {
    let counter = NavPanePort::default();
    let gate: Arc<Mutex<Option<dioxus::signals::Signal<String>>>> =
        Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        nav_learner_pane_root,
        NavGateProps {
            port: AssignSectionPort(Arc::new(counter.clone())),
            holding_slug: "acme".to_owned(),
            id: "p9".to_owned(),
            gate: gate.clone(),
        },
    );
    let first = mount_gate_texts(&mut dom);
    assert!(
        texts_have(&first, "Prepare a Learning learner"),
        "{first:?}"
    );
    assert!(!texts_have(&first, "Learner not found"), "{first:?}");
    let first_starts = counter.startup_ids();
    assert!(!first_starts.is_empty());
    assert!(
        first_starts.iter().all(|id| id.as_deref() == Some("p9")),
        "{first_starts:?}"
    );
    set_gate_id(&dom, &gate, "p10");
    let second = settle_gate_texts(&mut dom);
    assert!(
        texts_have(&second, "Prepare a Learning learner"),
        "{second:?}"
    );
    assert!(!texts_have(&second, "Learner not found"), "{second:?}");
    let all_starts = counter.startup_ids();
    let later = &all_starts[first_starts.len()..];
    assert!(!later.is_empty(), "{all_starts:?}");
    assert!(
        later.iter().all(|id| id.as_deref() == Some("p10")),
        "{all_starts:?}"
    );
    let counter = RecordPanePort::default();
    let texts = render_pane_texts(
        learner_pane_section_root,
        pane_props(counter.clone(), "p9", Some(String::new())),
    );
    assert!(
        texts_have(&texts, "Prepare a Learning learner"),
        "{texts:?}"
    );
    let starts = counter.startup_ids();
    assert!(!starts.is_empty());
    assert!(
        starts.iter().all(|id| id.as_deref() == Some("p9")),
        "{starts:?}"
    );
    for section in [None, Some(String::new())] {
        let denied_port = RecordPanePort {
            denied: true,
            ..RecordPanePort::default()
        };
        let texts = render_pane_texts(
            learner_pane_section_root,
            pane_props(denied_port, "p9", section.clone()),
        );
        assert!(
            texts_have(&texts, "Sign-in required"),
            "{section:?}: {texts:?}"
        );
        assert!(
            texts_have(&texts, "Prepare a Learning learner"),
            "{section:?}: {texts:?}"
        );
        assert!(
            !texts_have(&texts, "Search eligible accounts"),
            "{section:?}: {texts:?}"
        );
        assert!(
            !texts_have(&texts, "Refresh worker status"),
            "{section:?}: {texts:?}"
        );
        assert!(!texts_have(&texts, "ready-private"), "{section:?}");
    }
    let denied_port = RecordPanePort {
        denied: true,
        ..RecordPanePort::default()
    };
    let texts = render_pane_texts(
        learner_settings_root,
        pane_props(denied_port, "", None),
    );
    assert!(texts_have(&texts, "Sign-in required"), "{texts:?}");
    assert!(texts_have(&texts, "Prepare a Learning learner"), "{texts:?}");
    assert!(!texts_have(&texts, "Search eligible accounts"), "{texts:?}");
    assert!(!texts_have(&texts, "Refresh worker status"), "{texts:?}");
    assert!(!texts_have(&texts, "ready-private"), "{texts:?}");
}

#[test]
fn failed_mutation_retry_after_permission_change_reuses_held_key_and_selection() {
    let allowed = detail("in_progress", "p1", "p1", true, true, false);
    let first = plan_draft(
        &None,
        &allowed,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "done reason",
        "",
        "",
        "",
    )
    .expect("complete draft");
    let held = Some(first.clone());
    assert!(replay_held(
        &held,
        Some(&LearnError::Unavailable("down".to_owned()))
    ));
    assert!(replay_held(&held, Some(&LearnError::Unauthorized)));
    assert!(!replay_held(
        &held,
        Some(&LearnError::Conflict("stale".to_owned()))
    ));
    assert!(!replay_held(&held, None));
    assert!(submit_busy(true));
    assert!(!submit_busy(false));
    let revoked = detail("in_progress", "p1", "p1", true, false, false);
    assert!(actions_for(&revoked).is_empty());
    assert!(plan_draft(
        &held,
        &revoked,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "done reason",
        "",
        "",
        "",
    )
    .is_none());
    assert_eq!(
        effective_pick(&revoked, AssignmentAction::Complete),
        AssignmentAction::Complete
    );
    assert_eq!(
        held.as_ref().map(|draft| draft.key.clone()),
        Some(first.key.clone())
    );
    let restored = plan_draft(
        &held,
        &allowed,
        AssignmentAction::Complete,
        "attended",
        "90",
        "evidence sheet",
        "done reason",
        "",
        "",
        "",
    )
    .expect("held draft after permission restore");
    assert_eq!(restored.key, first.key);
    assert_eq!(restored.id, first.id);
    assert_eq!(restored.change, first.change);
    assert_eq!(
        effective_pick(&allowed, AssignmentAction::Complete),
        AssignmentAction::Complete
    );
}

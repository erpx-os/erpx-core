use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_learn_product_ui::port::{
    Assignment, AssignmentAction, AssignmentDetail, AssignmentPage, Course, CoursePage,
    EligibilityQuery, ExecutiveMetricKind, ExecutiveMetricQuery, Fut, HttpLearnPort, LearnError,
    LearnPort, MetricBreakdown, MetricPage, MetricRow,
};
use erpx_learn_product_ui::screens::{
    actions_for, assignment_rows, course_rows, day_ms, dur_text, effective_pick, error_line,
    metric_lines, plan_draft, plan_metric, retryable, score_text,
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
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            writes: Arc::new(None),
        }
    }

    fn posting(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            writes: Arc::new(Some(Ok((status, body.to_owned())))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
            writes: Arc::new(None),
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

const WS_BODY: &str = r#"{"data":{"courses":[{"id":"c1","company_id":"co1","title":"Safety basics","description":"Shop floor safety","provider":"Acme Learn","duration_minutes":45,"required_for":"All staff","status":"published","created_by":"u1","reviewed_by":"u2","reviewed_at":1,"version":1,"created_at":1,"updated_at":1},{"id":"c2","company_id":"co1","title":"Privacy","description":"Data handling","provider":"Northstar","duration_minutes":30,"required_for":null,"status":"draft","created_by":"u1","reviewed_by":null,"reviewed_at":null,"version":1,"created_at":1,"updated_at":1}],"assignments":[{"id":"a1","company_id":"co1","branch_id":"b1","department_id":null,"course_id":"c1","course_version":1,"learner_id":"p1","due_date":"2026-01-15","status":"in_progress","attendance":null,"score_bps":9000,"result_evidence":null,"completion_reason":null,"created_by":"u2","version":2,"created_at":1,"updated_at":2,"course_title":"Safety basics","required_for":"All staff","learner_name":"Niran","learner_eligible":1}],"people":[],"canWrite":true,"canReview":false,"actorId":"u1"},"context":{}}"#;

const COURSE_BODY: &str = r#"{"data":{"id":"c2","company_id":"co1","title":"Privacy","description":"Data handling","provider":"Northstar","duration_minutes":30,"required_for":null,"status":"draft","created_by":"u1","reviewed_by":null,"reviewed_at":null,"version":1,"created_at":1,"updated_at":1},"context":{}}"#;

const DETAIL_BODY: &str = r#"{"data":{"courses":[],"assignments":[],"people":[],"canWrite":true,"canReview":false,"actorId":"u1","assignment":{"id":"a1","company_id":"co1","branch_id":"b1","department_id":null,"course_id":"c1","course_version":2,"learner_id":"p1","due_date":"2026-01-15","status":"completed","attendance":"attended","score_bps":9050,"result_evidence":"sheet","completion_reason":"done","created_by":"u2","version":3,"created_at":1,"updated_at":3,"course_title":"Safety basics","required_for":"All staff","learner_name":"Niran","learner_eligible":1},"history":[],"handoff":null,"certificate":null,"benefitContinuation":null},"context":{}}"#;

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
fn http_unauthorized_maps_to_error() {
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
    assert_eq!(err, LearnError::Unauthorized);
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
fn http_denied_list_is_unauthorized_not_empty() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"This Learning work requires its purchased capability or retained history."}}"#,
    ));
    let err = run(port.list_courses()).expect_err("denied list must fail");
    assert_eq!(err, LearnError::Unauthorized);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_assignment("a1")).expect_err("transport failure must fail");
    assert_eq!(
        err,
        LearnError::Unavailable("connection refused".to_owned())
    );
}

const DETAIL_FULL_BODY: &str = r#"{"data":{"courses":[],"assignments":[],"people":[],"canWrite":true,"canReview":false,"actorId":"u1","assignment":{"id":"a1","company_id":"co1","branch_id":"b1","department_id":null,"course_id":"c1","course_version":2,"learner_id":"p1","due_date":"2026-01-15","status":"completed","attendance":"attended","score_bps":9050,"result_evidence":"sheet","completion_reason":"done","created_by":"u2","version":3,"created_at":1,"updated_at":3,"course_title":"Safety basics","required_for":"All staff","learner_name":"Niran","learner_eligible":1},"history":[{"id":"ev1","assignment_id":"a1","version":2,"action":"complete","actor_id":"u2","reason":"done","status":"completed","created_at":10}],"handoff":{"id":"h1","assignment_id":"a1","company_id":"co1","person_id":"p1","eligibility_code":"BC1","source_assignment_version":3,"status":"open","created_at":9},"certificate":{"id":"cert1","handoff_id":"h1","company_id":"co1","branch_id":"b1","department_id":null,"person_id":"p1","assignment_id":"a1","source_assignment_version":3,"eligibility_code":"BC1","valid_from":"2026-01-15","expires_on":null,"completion_kind":"completed","evidence_ref":"sheet-1","issued_by":"u2","created_at":11,"revocation_id":null},"benefitContinuation":{"eligibilityCode":"BC1"}},"context":{}}"#;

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
    assert_eq!(err, LearnError::Unauthorized);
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
    assert_eq!(err, LearnError::Unauthorized);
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
    assert_eq!(err, LearnError::Unauthorized);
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
    assert_eq!(err, LearnError::Unauthorized);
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
    assert_eq!(err, LearnError::Unauthorized);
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

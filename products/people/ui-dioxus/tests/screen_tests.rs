use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_people_product_ui::port::{
    Fut, HttpPeoplePort, PeopleError, PeoplePort, Person, PersonPage, Run, RunPage,
};
use erpx_people_product_ui::screens::{
    Pick, error_line, find_person, find_run, money, net_text, person_rows, pick_person, pick_run,
    retryable, run_range, run_rows, run_title,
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

struct Mock {
    people: Vec<Person>,
    runs: Vec<Run>,
    fail: Option<PeopleError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            people: vec![
                Person {
                    id: "person-1".to_owned(),
                    name: "Ada Lovelace".to_owned(),
                    email: "ada@example.test".to_owned(),
                    job_title: "Engineer".to_owned(),
                    branch: "Bangkok".to_owned(),
                    state: "active".to_owned(),
                },
                Person {
                    id: "person-2".to_owned(),
                    name: "Grace Hopper".to_owned(),
                    email: "grace@example.test".to_owned(),
                    job_title: "Manager".to_owned(),
                    branch: "Chiang Mai".to_owned(),
                    state: "active".to_owned(),
                },
            ],
            runs: vec![Run {
                id: "run-1".to_owned(),
                period_start: "2026-01-01".to_owned(),
                period_end: "2026-01-31".to_owned(),
                pay_date: "2026-02-10".to_owned(),
                currency: "THB".to_owned(),
                state: "posted".to_owned(),
                net_minor: Some(428_050_000),
            }],
            fail: None,
        }
    }
}

impl PeoplePort for Mock {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage> {
        let page = PersonPage {
            items: self.people.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>> {
        let found = self.people.iter().find(|person| person.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage> {
        let page = RunPage {
            items: self.runs.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>> {
        let found = self.runs.iter().find(|run| run.id == id).cloned();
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
fn mock_people_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_people()).expect("people page");
    let rows = person_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Ada Lovelace");
    assert_eq!(rows[0].sub, "Engineer · Bangkok · active");
    assert_eq!(rows[0].amount, "ada@example.test");
    assert_eq!(
        pick_person(&page, "person-2"),
        Pick::Show("person-2".to_owned())
    );
    assert_eq!(pick_person(&page, "gone"), Pick::Missing("gone".to_owned()));
    let found = run(mock.get_person("person-2")).expect("person read");
    assert_eq!(
        found.map(|person| person.name),
        Some("Grace Hopper".to_owned())
    );
    let absent = run(mock.get_person("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_person(&page, "person-1").is_some());
}

#[test]
fn mock_run_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_runs()).expect("run page");
    let rows = run_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "2026-02-10");
    assert_eq!(rows[0].sub, "posted · 2026-01-01 – 2026-01-31");
    assert_eq!(rows[0].amount, "4,280,500.00 THB");
    assert_eq!(pick_run(&page, "run-1"), Pick::Show("run-1".to_owned()));
    assert_eq!(pick_run(&page, "nope"), Pick::Missing("nope".to_owned()));
    assert!(find_run(&page, "run-1").is_some());
    let found = run(mock.get_run("run-1")).expect("run read");
    assert_eq!(found.map(|run| run.state), Some("posted".to_owned()));
}

#[test]
fn run_title_falls_back_to_period_range() {
    let mut entry = Mock::sample().runs[0].clone();
    assert_eq!(run_range(&entry), "2026-01-01 – 2026-01-31");
    entry.pay_date.clear();
    assert_eq!(run_title(&entry), "2026-01-01 – 2026-01-31");
    entry.period_start.clear();
    entry.period_end.clear();
    assert_eq!(run_title(&entry), "run-1");
}

#[test]
fn empty_pages_have_no_rows() {
    let people = PersonPage { items: Vec::new() };
    let runs = RunPage { items: Vec::new() };
    assert!(person_rows(&people).is_empty());
    assert!(run_rows(&runs).is_empty());
    assert_eq!(pick_person(&people, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(pick_run(&runs, "x"), Pick::Missing("x".to_owned()));
}

#[test]
fn money_formats_minor_units() {
    assert_eq!(money(428_050_000, "THB"), "4,280,500.00 THB");
    assert_eq!(money(0, "THB"), "0.00 THB");
    assert_eq!(money(5, ""), "0.05");
    assert_eq!(money(-500, "USD"), "-5.00 USD");
    assert_eq!(money(1_234_567_890, "THB"), "12,345,678.90 THB");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&PeopleError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&PeopleError::Unauthorized));
    assert_eq!(
        error_line(&PeopleError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&PeopleError::NotFound));
    assert_eq!(
        error_line(&PeopleError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&PeopleError::Unavailable("down".to_owned())));
    assert!(!retryable(&PeopleError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(PeopleError::Unavailable("down".to_owned()));
    let err = run(mock.list_people()).expect_err("page must fail");
    assert_eq!(err, PeopleError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpPeoplePort<Rec> {
    HttpPeoplePort::new(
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
fn http_list_people_request_shape() {
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = http(rec.clone());
    let page = run(port.list_people()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people-payroll/people-list"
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
fn http_list_people_parse_array() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"person-1","user_id":"usr-1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","status":"active","job_title":"Engineer","branch_name":"Bangkok"}]}"#,
    );
    let port = http(rec);
    let page = run(port.list_people()).expect("page");
    assert_eq!(page.items.len(), 1);
    let person = &page.items[0];
    assert_eq!(person.id, "person-1");
    assert_eq!(person.name, "Ada Lovelace");
    assert_eq!(person.email, "ada@example.test");
    assert_eq!(person.job_title, "Engineer");
    assert_eq!(person.branch, "Bangkok");
    assert_eq!(person.state, "active");
}

#[test]
fn http_list_runs_parse_array() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","revision":1,"version":3,"net_payable_minor":428050000}],"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_runs()).expect("page");
    assert_eq!(page.items.len(), 1);
    let entry = &page.items[0];
    assert_eq!(entry.id, "run-1");
    assert_eq!(entry.period_start, "2026-01-01");
    assert_eq!(entry.period_end, "2026-01-31");
    assert_eq!(entry.pay_date, "2026-02-10");
    assert_eq!(entry.currency, "THB");
    assert_eq!(entry.state, "posted");
    assert_eq!(entry.net_minor, Some(428_050_000));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs"
    );
}

#[test]
fn http_list_runs_parse_totals_net() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"run-2","pay_group_id":"group-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"preview","mode":"standard","revision":1,"version":3,"totals_json":"{\"net\":12345}","payment_batch_id":null,"payment_status":null,"net_payable_minor":null}],"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_runs()).expect("page");
    assert_eq!(page.items[0].net_minor, Some(12_345));
}

#[test]
fn http_get_person_parse_nested() {
    let rec = Rec::new(
        200,
        r#"{"data":{"person":{"id":"person-1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","job_title":"Engineer","branch_id":"branch-1","status":"active"},"leave":[],"time":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_person("person-1")).expect("person");
    let person = got.expect("some person");
    assert_eq!(person.name, "Ada Lovelace");
    assert_eq!(person.branch, "branch-1");
    assert_eq!(person.state, "active");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/person-1"
    );
}

#[test]
fn http_get_person_parse_trimmed() {
    let rec = Rec::new(
        200,
        r#"{"data":{"person":{"id":"person-1","engagement_id":"eng-1","engagement_version":3,"pay_group_id":"group-1","currency":"THB"}}}"#,
    );
    let port = http(rec);
    let got = run(port.get_person("person-1")).expect("person");
    let person = got.expect("some person");
    assert_eq!(person.name, "");
    assert_eq!(person.job_title, "");
    assert_eq!(person.email, "");
    assert_eq!(person.branch, "");
    assert_eq!(person.state, "");
}

#[test]
fn http_get_run_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"run":{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","revision":1,"version":3,"totals_json":"{\"net\":5000}"},"items":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_run("run-1")).expect("run");
    let entry = got.expect("some run");
    assert_eq!(entry.net_minor, Some(5_000));
    assert_eq!(entry.state, "posted");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1"
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_people()).expect_err("must be unauthorized");
    assert_eq!(err, PeopleError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.get_run("run-1")).expect_err("must be unauthorized");
    assert_eq!(err, PeopleError::Unauthorized);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PERSON_NOT_FOUND","message":"Person not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_person("person-9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PAYROLL_RUN_NOT_FOUND","message":"Payroll run not found."}}"#,
    ));
    assert_eq!(run(port.get_run("run-9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_runs()).expect_err("list 404 must fail");
    assert_eq!(err, PeopleError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_runs()).expect_err("must be unavailable");
    assert_eq!(
        err,
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PEOPLE_PAYROLL_PEOPLE_LIST_READ_UNAVAILABLE","message":"The native People Payroll people-list service is unavailable."}}"#,
    ));
    let err = run(port.list_people()).expect_err("must be unavailable");
    assert_eq!(
        err,
        PeopleError::Unavailable(
            "The native People Payroll people-list service is unavailable.".to_owned()
        )
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpPeoplePort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_people()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        PeopleError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_person("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        PeopleError::Invalid("person id is required".to_owned())
    );
    let err = run(port.get_run("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        PeopleError::Invalid("payroll run id is required".to_owned())
    );
}

#[test]
fn http_list_people_malformed_is_unavailable() {
    for body in [
        r#"{"data":{}}"#,
        r#"{"data":{"items":[{"id":"person-1"}]}}"#,
        r#"{"data":[{"id":"person-1","legal_name":"Ada"}]}"#,
        r#"{"data":[{"id":null,"legal_name":"Ada","preferred_name":null,"email":null,"status":null,"job_title":null,"branch_name":null}]}"#,
        r#"{"data":[{"id":"person-1","legal_name":7,"preferred_name":null,"email":null,"status":null,"job_title":null,"branch_name":null}]}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.list_people()).expect_err("malformed list must fail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_list_people_null_names_are_not_the_id() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"person-1","legal_name":null,"preferred_name":null,"email":null,"status":null,"job_title":null,"branch_name":null},{"id":"person-2","legal_name":null,"preferred_name":"Bee","email":null,"status":null,"job_title":null,"branch_name":null}]}"#,
    );
    let port = http(rec);
    let page = run(port.list_people()).expect("page");
    assert_eq!(page.items[0].name, "");
    assert_eq!(page.items[1].name, "Bee");
}

#[test]
fn http_list_runs_malformed_is_unavailable() {
    for body in [
        r#"{"data":{}}"#,
        r#"{"data":{"runs":[]}}"#,
        r#"{"data":[{"id":"run-1","currency":"THB","status":"draft","totals_json":"{}"}]}"#,
        r#"{"data":[{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"draft","totals_json":{"net":5}}]}"#,
        r#"{"data":[{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"draft","totals_json":"not json"}]}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.list_runs()).expect_err("malformed list must fail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_list_runs_net_presence_rules() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"draft","totals_json":"{}","net_payable_minor":null},{"id":"run-2","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","totals_json":"{\"net\":999}","net_payable_minor":0},{"id":"run-3","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","totals_json":null,"net_payable_minor":null}]}"#,
    );
    let port = http(rec);
    let page = run(port.list_runs()).expect("page");
    assert_eq!(page.items[0].net_minor, None);
    assert_eq!(net_text(&page.items[0]), "");
    assert_eq!(page.items[1].net_minor, Some(0));
    assert_eq!(page.items[2].net_minor, None);
    assert_eq!(run_rows(&page)[1].amount, "0.00 THB");
}

#[test]
fn http_get_person_malformed_is_unavailable() {
    for body in [
        r#"{"data":{}}"#,
        r#"{"data":{"person":{"id":"person-2","legal_name":"Ada","preferred_name":null,"email":null,"job_title":null,"branch_id":null,"status":null}}}"#,
        r#"{"data":{"person":{"id":"person-1","legal_name":"Ada","preferred_name":null,"job_title":null,"branch_id":null,"status":null}}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_person("person-1")).expect_err("malformed detail must fail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
}

#[test]
fn http_get_run_malformed_is_unavailable() {
    for body in [
        r#"{"data":{}}"#,
        r#"{"data":{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","totals_json":"{\"net\":5}"}}"#,
        r#"{"data":{"run":{"id":"run-2","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","totals_json":"{\"net\":5}"}}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_run("run-1")).expect_err("malformed detail must fail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let rec = Rec::new(
        200,
        r#"{"data":{"run":{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"draft","totals_json":"{}"}}}"#,
    );
    let port = http(rec);
    let got = run(port.get_run("run-1")).expect("draft run");
    assert_eq!(got.expect("some run").net_minor, None);
}

#[test]
fn http_detail_generic_404_is_not_none() {
    for code in ["NOT_FOUND", "SOME_OTHER_CODE"] {
        let body = format!(r#"{{"error":{{"code":"{code}","message":"gone"}}}}"#);
        let port = http(Rec::new(404, &body));
        assert_eq!(
            run(port.get_person("person-9")).expect_err("generic 404 must fail"),
            PeopleError::NotFound
        );
        let port = http(Rec::new(404, &body));
        assert_eq!(
            run(port.get_run("run-9")).expect_err("generic 404 must fail"),
            PeopleError::NotFound
        );
    }
    let port = http(Rec::new(404, "not json"));
    assert_eq!(
        run(port.get_person("person-9")).expect_err("codeless 404 must fail"),
        PeopleError::NotFound
    );
}

#[test]
fn http_detail_denied_is_unauthorized_not_none() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERSON_DETAILS_FORBIDDEN","message":"Open the Holding directory."}}"#,
    ));
    assert_eq!(
        run(port.get_person("person-1")).expect_err("denied must fail"),
        PeopleError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_run("run-1")).expect_err("denied must fail"),
        PeopleError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_people()).expect_err("denied list must fail"),
        PeopleError::Unauthorized
    );
}

#[test]
fn http_detail_transport_is_unavailable() {
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_person("person-1")).expect_err("transport must fail"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_run("run-1")).expect_err("transport must fail"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

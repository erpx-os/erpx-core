use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_people_product_ui::port::{
    Fut, HttpPeoplePort, LeaveCancel, LeaveCommand, LeaveCreate, LeavePreviewRequest,
    OvertimeCommand, OvertimeDetails, OvertimePreviewRequest, PayslipComponent, PayslipDetail,
    PayslipItem, PayslipPage, PeopleError, PeoplePort, Person, PersonPage, Run, RunPage,
    valid_local_time,
};
use erpx_people_product_ui::screens::{
    OvertimeForm, can_decide_overtime, can_export, can_leave_decide, can_overtime,
    component_rows, employees_of, error_line, filter_overtime, filter_payslips,
    leave_decide_actions, money, net_text, overtime_row, overtime_rows, payment_text,
    payslip_period, payslip_row, payslip_rows, person_rows, plan_leave_decide,
    plan_overtime_command, plan_overtime_create, retryable, run_range, run_rows, run_title,
    selected_payslip, statutory_text,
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
    replies: Arc<Mutex<VecDeque<Result<(u16, String), String>>>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self::queued(vec![Ok((status, body.to_owned()))])
    }

    fn down(message: &str) -> Self {
        Self::queued(vec![Err(message.to_owned())])
    }

    fn queued(replies: Vec<Result<(u16, String), String>>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }

    fn step(&self) -> Result<TransportResponse, String> {
        let next = self
            .replies
            .lock()
            .expect("replies lock")
            .pop_front()
            .unwrap_or_else(|| Err("no reply queued".to_owned()));
        next.map(|(status, body)| TransportResponse { status, body })
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        self.step()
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
        self.step()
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
        self.step()
    }
}

struct Mock {
    people: Vec<Person>,
    runs: Vec<Run>,
    payslips: Vec<PayslipItem>,
    details: Vec<PayslipDetail>,
    fail: Option<PeopleError>,
}

fn sample_payslip(id: &str, run_id: &str, employee: &str, net: i64) -> PayslipItem {
    PayslipItem {
        id: id.to_owned(),
        run_id: run_id.to_owned(),
        run_revision: 2,
        pay_date: "2026-01-31".to_owned(),
        currency: "THB".to_owned(),
        gross_minor: net + 10_000,
        deductions_minor: 10_000,
        net_minor: net,
        source_digest: "digest-1".to_owned(),
        checksum: "cafe1234".to_owned(),
        issued_at: 1769900000000,
        employee_name: employee.to_owned(),
    }
}

fn sample_payslip_detail(item: &PayslipItem) -> PayslipDetail {
    PayslipDetail {
        id: item.id.clone(),
        checksum: item.checksum.clone(),
        company_name: "Acme Co".to_owned(),
        employee_name: item.employee_name.clone(),
        job_title: "Engineer".to_owned(),
        run_id: item.run_id.clone(),
        run_revision: item.run_revision,
        run_version: 3,
        run_mode: "standard".to_owned(),
        period_start: "2026-01-01".to_owned(),
        period_end: "2026-01-31".to_owned(),
        pay_date: item.pay_date.clone(),
        currency: item.currency.clone(),
        journal_id: "journal-1".to_owned(),
        gross_minor: item.gross_minor,
        deductions_minor: item.deductions_minor,
        net_minor: item.net_minor,
        statutory: true,
        statutory_adapter_id: Some("thai-payroll-v1".to_owned()),
        statutory_source_digest: Some("rule-digest-1".to_owned()),
        source_digest: item.source_digest.clone(),
        components: vec![PayslipComponent {
            label: "Base wages".to_owned(),
            kind: "earning".to_owned(),
            amount_minor: item.gross_minor,
        }],
        payment_status: Some("settled".to_owned()),
        payment_settled_at: Some("2026-02-01T09:00:00Z".to_owned()),
        payment_batch_status: Some("confirmed".to_owned()),
    }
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
            payslips: vec![
                sample_payslip("payslip-1", "run-1", "Ada Lovelace", 90_000),
                sample_payslip("payslip-2", "run-1", "Grace Hopper", 180_000),
                sample_payslip("payslip-3", "run-2", "Ada Lovelace", 95_000),
            ],
            details: Vec::new(),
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

    fn list_payslips<'a>(&'a self) -> Fut<'a, PayslipPage> {
        let page = PayslipPage {
            items: self.payslips.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_run_payslips<'a>(&'a self, run_id: &'a str) -> Fut<'a, PayslipPage> {
        let page = PayslipPage {
            items: self
                .payslips
                .iter()
                .filter(|item| item.run_id == run_id)
                .cloned()
                .collect(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_payslip<'a>(&'a self, id: &'a str) -> Fut<'a, PayslipDetail> {
        let found = self
            .details
            .iter()
            .find(|detail| detail.id == id)
            .cloned()
            .or_else(|| {
                self.payslips
                    .iter()
                    .find(|item| item.id == id)
                    .map(sample_payslip_detail)
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => found.ok_or(PeopleError::NotFound),
            }
        })
    }

    fn get_payslip_export<'a>(&'a self, id: &'a str) -> Fut<'a, String> {
        let found = self.payslips.iter().any(|item| item.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => {
                    if found {
                        Ok("<!doctype html><html>payslip</html>".to_owned())
                    } else {
                        Err(PeopleError::NotFound)
                    }
                }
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
    let found = run(mock.get_person("person-2")).expect("person read");
    assert_eq!(
        found.map(|person| person.name),
        Some("Grace Hopper".to_owned())
    );
    let absent = run(mock.get_person("gone")).expect("missing read");
    assert_eq!(absent, None);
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
    let found = run(mock.get_run("run-1")).expect("run read");
    assert_eq!(found.map(|run| run.state), Some("posted".to_owned()));
    let absent = run(mock.get_run("nope")).expect("missing read");
    assert_eq!(absent, None);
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

const PERSON_FULL: &str = r#"{"id":"person-1","user_id":"usr-1","company_id":"co1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","phone":null,"work_email":"ada@work.test","work_phone":null,"status":"active","version":2,"job_title":"Engineer","branch_id":"branch-1","department_id":"dept-1","engagement_id":"eng-1","engagement_version":3,"worker_type":"employee","employment_type":"full_time","start_date":"2026-01-01","end_date":null,"currency":"THB","engagement_status":"active","pay_group_id":"group-1","level_name":"L5"}"#;

fn person_leg(person: &str) -> String {
    format!(r#"{{"data":{{"person":{person},"leave":[],"time":[]}},"context":{{}}}}"#)
}

fn explorer_leg(private_person: &str) -> String {
    format!(
        r#"{{"data":{{"selection":{{"kind":"person","id":"eng-1"}},"tab":"Profile","tabs":["Profile","Employment","History"],"privatePerson":{private_person},"organization":null,"groups":[],"editorNodes":[],"staffOptions":null,"lifecycle":null,"history":[],"branding":null,"authority":null}},"context":{{}}}}"#
    )
}

fn ok(body: String) -> Result<(u16, String), String> {
    Ok((200, body))
}

fn header_on<'a>(call: &'a (String, String, Vec<(String, String)>), name: &str) -> Option<&'a str> {
    header(&call.2, name)
}

fn posted_body(call: &(String, String, Vec<(String, String)>)) -> serde_json::Value {
    let body = call.0.strip_prefix("POST ").expect("post call");
    serde_json::from_str(body).expect("post body json")
}

#[test]
fn http_get_person_profile_full_two_leg() {
    let private = format!(
        r#"{{"person":{PERSON_FULL},"leave":[],"time":[],"revisions":[],"recommendedPay":null}}"#
    );
    let rec = Rec::queued(vec![
        ok(person_leg(PERSON_FULL)),
        ok(explorer_leg(&private)),
    ]);
    let port = http(rec.clone());
    let profile = run(port.get_person_profile("person-1")).expect("profile");
    assert_eq!(profile.person_id, "person-1");
    assert_eq!(profile.engagement_id, "eng-1");
    assert_eq!(profile.tabs, vec!["Profile", "Employment", "History"]);
    let fields = profile.fields.expect("full fields");
    assert_eq!(fields.name, "Ada Lovelace");
    assert_eq!(fields.email, "ada@example.test");
    assert_eq!(fields.work_email, "ada@work.test");
    assert_eq!(fields.phone, "");
    assert_eq!(fields.job_title, "Engineer");
    assert_eq!(fields.worker_type, "employee");
    assert_eq!(fields.employment_type, "full_time");
    assert_eq!(fields.start_date, "2026-01-01");
    assert_eq!(fields.end_date, "");
    assert_eq!(fields.level_name, "L5");
    assert_eq!(fields.engagement_status, "active");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/person-1"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/explorer-detail?kind=person&id=eng-1&tab=Profile"
    );
    assert_eq!(header_on(&calls[1], "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_person_profile_archived_flag_from_status() {
    for (status, engagement_status) in [("archived", "ended"), ("active", "ended")] {
        let person = PERSON_FULL
            .replace(r#""status":"active""#, &format!(r#""status":"{status}""#))
            .replace(
                r#""engagement_status":"active""#,
                &format!(r#""engagement_status":"{engagement_status}""#),
            );
        let rec = Rec::queued(vec![ok(person_leg(&person)), ok(explorer_leg("null"))]);
        let port = http(rec.clone());
        let profile = run(port.get_person_profile("person-1")).expect("profile");
        assert!(profile.fields.is_none());
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert!(
            calls[1].1.ends_with("&tab=Profile&archived=true"),
            "url {}",
            calls[1].1
        );
    }
}

#[test]
fn http_get_person_profile_trimmed_leg_and_restricted_private() {
    let trimmed = r#"{"id":"person-1","engagement_id":"eng-1","engagement_version":3,"pay_group_id":"group-1","currency":"THB"}"#;
    let rec = Rec::queued(vec![ok(person_leg(trimmed)), ok(explorer_leg("null"))]);
    let port = http(rec.clone());
    let profile = run(port.get_person_profile("person-1")).expect("profile");
    assert!(profile.fields.is_none());
    assert_eq!(profile.engagement_id, "eng-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        !calls[1].1.contains("archived"),
        "trimmed leg has no status to claim archived: {}",
        calls[1].1
    );
    let pay_only = r#"{"person":{"id":"person-1","engagement_id":"eng-1","engagement_version":3,"pay_group_id":"group-1","currency":"THB"},"leave":[],"time":[]}"#;
    let rec = Rec::queued(vec![ok(person_leg(trimmed)), ok(explorer_leg(pay_only))]);
    let port = http(rec);
    let profile = run(port.get_person_profile("person-1")).expect("profile");
    assert!(profile.fields.is_none());
    assert_eq!(profile.tabs.len(), 3);
}

#[test]
fn http_get_person_profile_not_found_legs() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"PERSON_NOT_FOUND","message":"Person not found in this workspace."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_person_profile("person-9")).expect_err("leg1 missing"),
        PeopleError::NotFound
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::queued(vec![
        ok(person_leg(PERSON_FULL)),
        Err("connection refused".to_owned()),
    ]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_person_profile("person-1")).expect_err("leg2 transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 2);
    for code in ["EXPLORER_ITEM_NOT_FOUND", "NOT_FOUND"] {
        let body = format!(r#"{{"error":{{"code":"{code}","message":"gone"}}}}"#);
        let rec = Rec::queued(vec![ok(person_leg(PERSON_FULL)), Ok((404, body))]);
        let port = http(rec.clone());
        assert_eq!(
            run(port.get_person_profile("person-1")).expect_err("leg2 missing"),
            PeopleError::NotFound
        );
        assert_eq!(rec.calls().len(), 2);
    }
    let rec = Rec::queued(vec![Err("connection refused".to_owned())]);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_person_profile("person-1")).expect_err("leg1 transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_get_person_profile_denied_and_malformed_legs() {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"PERSON_DETAILS_FORBIDDEN","message":"Open the Holding directory."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_person_profile("person-1")).expect_err("leg1 denied"),
        PeopleError::Unauthorized
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::queued(vec![
        ok(person_leg(PERSON_FULL)),
        Ok((
            403,
            r#"{"error":{"code":"EXPLORER_TAB_FORBIDDEN","message":"No section."}}"#.to_owned(),
        )),
    ]);
    let port = http(rec);
    assert_eq!(
        run(port.get_person_profile("person-1")).expect_err("leg2 denied"),
        PeopleError::Unauthorized
    );
    let no_engagement =
        PERSON_FULL.replace(r#""engagement_id":"eng-1","engagement_version":3,"#, "");
    let rec = Rec::new(200, &person_leg(&no_engagement));
    let port = http(rec.clone());
    let err = run(port.get_person_profile("person-1")).expect_err("missing engagement");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    assert_eq!(rec.calls().len(), 1);
    let bad_selection = explorer_leg("null").replace(r#""id":"eng-1""#, r#""id":"eng-9""#);
    let bad_tab = explorer_leg("null").replace(r#""tab":"Profile""#, r#""tab":"Overview""#);
    let bad_tabs = explorer_leg("null").replace(
        r#""tabs":["Profile","Employment","History"]"#,
        r#""tabs":["Overview"]"#,
    );
    let bad_person = format!(
        r#"{{"person":{{"id":"person-9","engagement_id":"eng-1","legal_name":"Ada","preferred_name":null}}}}"#
    );
    for body in [bad_selection, bad_tab, bad_tabs, explorer_leg(&bad_person)] {
        let rec = Rec::queued(vec![ok(person_leg(PERSON_FULL)), ok(body.clone())]);
        let port = http(rec);
        let err = run(port.get_person_profile("person-1")).expect_err("malformed profile");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_person_profile("")).expect_err("empty id");
    assert_eq!(
        err,
        PeopleError::Invalid("person id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

const LEAVE_ITEM: &str = r#"{"id":"leave-1","number":"LV-1","start_date":"2026-12-20","end_date":"2026-12-22","start_segment":null,"end_segment":null,"calculated_units":3.0,"days":3,"state":"approved","cancellation_state":null,"version":2,"created_at":1763000000000,"updated_at":1763000000000,"decision_note":null,"leave_type_name":"Annual leave"}"#;

#[test]
fn http_get_leave_summary_parse_and_setup() {
    let body = format!(
        r#"{{"data":{{"asOf":1763000000000,"setupRequired":false,"setupMessage":null,"policy":{{"id":"polver-1","name":"Annual Policy","version":4,"timezone":"Asia/Bangkok"}},"balances":[{{"type":{{"id":"type-1","code":"ANNUAL","name":"Annual leave","tracked":true}},"available":10.0,"reserved":2.0,"used":3.0,"accrued":15.0}}],"upcoming":[{LEAVE_ITEM}],"pending":[],"history":[],"holidays":[{{"holiday_date":"2026-12-25","name":"Founders Day"}}]}},"context":{{}}}}"#
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let summary = run(port.get_leave_summary()).expect("summary");
    assert!(!summary.setup_required);
    assert_eq!(summary.setup_message, None);
    assert_eq!(summary.policy_id.as_deref(), Some("polver-1"));
    assert_eq!(summary.policy_name, "Annual Policy");
    assert_eq!(summary.policy_version, 4);
    assert_eq!(summary.balances.len(), 1);
    assert_eq!(summary.balances[0].code, "ANNUAL");
    assert!(summary.balances[0].tracked);
    assert_eq!(summary.balances[0].available, 10.0);
    assert_eq!(summary.upcoming.len(), 1);
    assert_eq!(summary.upcoming[0].id, "leave-1");
    assert_eq!(summary.upcoming[0].units, Some(3.0));
    assert_eq!(summary.holidays[0].date, "2026-12-25");
    assert_eq!(summary.holidays[0].name, "Founders Day");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave/summary"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"asOf":1,"setupRequired":true,"setupMessage":"Finish setup.","policy":null,"balances":[],"upcoming":[],"pending":[],"history":[],"holidays":[]}}"#,
    );
    let port = http(rec);
    let summary = run(port.get_leave_summary()).expect("setup summary");
    assert!(summary.setup_required);
    assert_eq!(summary.setup_message.as_deref(), Some("Finish setup."));
    assert_eq!(summary.policy_id, None);
    assert_eq!(summary.policy_version, 0);
}

#[test]
fn http_get_leave_summary_errors() {
    for body in [
        r#"{"data":{"balances":[]}}"#,
        r#"{"data":{"setupRequired":false,"balances":[{"type":{"id":"t","code":"A","name":"A"},"available":1.0,"reserved":0.0,"used":0.0,"accrued":1.0}],"upcoming":[],"pending":[],"history":[],"holidays":[]}}"#,
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_leave_summary()).expect_err("malformed summary");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_leave_summary()).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.get_leave_summary()).expect_err("denied"),
        PeopleError::Unauthorized
    );
}

const LEAVE_DETAIL: &str = r#"{"id":"leave-1","number":"LV-1","start_date":"2026-12-20","end_date":"2026-12-22","calculated_units":3.0,"days":3,"state":"approved","cancellation_state":null,"decision_note":"ok","version":2,"approval":{"canView":true,"canDecide":false,"canOverride":false,"blockedReason":null},"permittedActions":["cancel"]}"#;

#[test]
fn http_get_leave_parse_detail() {
    let body = format!(r#"{{"data":{LEAVE_DETAIL},"context":{{}}}}"#);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let detail = run(port.get_leave("leave-1")).expect("detail");
    assert_eq!(detail.id, "leave-1");
    assert_eq!(detail.number, "LV-1");
    assert_eq!(detail.start_date, "2026-12-20");
    assert_eq!(detail.end_date.as_deref(), Some("2026-12-22"));
    assert_eq!(detail.units, Some(3.0));
    assert_eq!(detail.days, 3);
    assert_eq!(detail.state, "approved");
    assert_eq!(detail.cancellation_state, None);
    assert_eq!(detail.decision_note.as_deref(), Some("ok"));
    assert_eq!(detail.version, 2);
    assert_eq!(detail.permitted_actions, vec!["cancel"]);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/leave-1"
    );
}

#[test]
fn http_get_leave_errors() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_leave("leave-9")).expect_err("missing leave"),
        PeopleError::NotFound
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_leave("leave-1")).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_leave("leave-1")).expect_err("denied"),
        PeopleError::Unauthorized
    );
    for body in [
        LEAVE_DETAIL.replace(r#""version":2"#, r#""version":0"#),
        LEAVE_DETAIL.replace(
            r#""permittedActions":["cancel"]"#,
            r#""permittedActions":["explode"]"#,
        ),
        LEAVE_DETAIL.replace(r#""days":3,"#, ""),
        LEAVE_DETAIL.replace(r#""id":"leave-1""#, r#""id":"leave-2""#),
    ] {
        let wrapped = format!(r#"{{"data":{body}}}"#);
        let port = http(Rec::new(200, &wrapped));
        let err = run(port.get_leave("leave-1")).expect_err("malformed detail");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.get_leave("")).expect_err("empty id");
    assert_eq!(err, PeopleError::Invalid("leave id is required".to_owned()));
    assert!(rec.calls().is_empty());
}

fn preview_request() -> LeavePreviewRequest {
    LeavePreviewRequest {
        leave_type_id: "type-1".to_owned(),
        start_date: "2026-12-20".to_owned(),
        end_date: "2026-12-22".to_owned(),
        start_segment: "full".to_owned(),
        end_segment: "full".to_owned(),
    }
}

const PREVIEW_OK: &str = r#"{"data":{"accounts":[{"year":2026,"units":15.0,"available":10.0,"reserved":2.0,"used":3.0,"accrued":15.0}],"leaveType":{"id":"type-1","code":"ANNUAL","name":"Annual leave","tracked":true},"policy":{"id":"polver-1","name":"Annual Policy","version":4,"timezone":"Asia/Bangkok"},"days":[{"date":"2026-12-20","segment":"full","units":1.0,"source":"workday"},{"date":"2026-12-21","segment":"full","units":1.0,"source":"workday"},{"date":"2026-12-22","segment":"full","units":1.0,"source":"workday"}],"units":3.0,"balanceBefore":10.0,"balanceAfter":7.0,"evidence":{"required":true,"minimumUnits":null,"purposeKey":null,"minimumCount":1,"dueStage":"before_final_approval","graceDays":0,"privacy":"requester_approvers_hr","note":""},"evidenceRequired":true,"evidenceNote":"","overlaps":[],"approverRoute":[{"stage":"Manager review","userId":"u-9","name":"Boss"}],"blockers":[],"canSubmit":true}}"#;

#[test]
fn http_preview_leave_request_shape_and_parse() {
    let rec = Rec::new(200, PREVIEW_OK);
    let port = http(rec.clone());
    let preview = run(port.preview_leave(&preview_request())).expect("preview");
    assert_eq!(preview.units, 3.0);
    assert_eq!(preview.days.len(), 3);
    assert_eq!(preview.accounts.len(), 1);
    assert_eq!(preview.balance_before, Some(10.0));
    assert_eq!(preview.balance_after, Some(7.0));
    assert!(preview.can_submit);
    assert!(preview.blockers.is_empty());
    assert!(preview.evidence_required);
    assert_eq!(preview.evidence_due_stage, "before_final_approval");
    assert_eq!(preview.policy_id, "polver-1");
    assert_eq!(preview.policy_version, 4);
    assert_eq!(preview.leave_type_id, "type-1");
    assert!(preview.tracked);
    assert_eq!(preview.approvers.len(), 1);
    assert_eq!(preview.approvers[0].stage, "Manager review");
    assert_eq!(preview.approvers[0].name, "Boss");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/preview"
    );
    assert_eq!(
        header_on(&calls[0], "content-type"),
        Some("application/json")
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), None);
    let body = posted_body(&calls[0]);
    assert_eq!(body["leaveTypeId"], "type-1");
    assert_eq!(body["startDate"], "2026-12-20");
    assert_eq!(body["endDate"], "2026-12-22");
    assert_eq!(body["startSegment"], "full");
    assert_eq!(body["endSegment"], "full");
}

#[test]
fn http_preview_leave_errors() {
    let short_days = PREVIEW_OK.replace(
        r#"{"date":"2026-12-22","segment":"full","units":1.0,"source":"workday"}"#,
        r#"{"date":"2026-12-22","segment":"full","units":0.5,"source":"workday"}"#,
    );
    let wrong_type = PREVIEW_OK.replace(
        r#""leaveType":{"id":"type-1""#,
        r#""leaveType":{"id":"type-9""#,
    );
    for body in [short_days, wrong_type] {
        let port = http(Rec::new(200, &body));
        let err = run(port.preview_leave(&preview_request())).expect_err("malformed preview");
        assert!(
            matches!(err, PeopleError::Unavailable(_)),
            "body {body} gave {err:?}"
        );
    }
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let mut bad = preview_request();
    bad.end_date = "2026-12-19".to_owned();
    let err = run(port.preview_leave(&bad)).expect_err("reversed range");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.preview_leave(&preview_request())).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"LEAVE_DATE_RANGE","message":"End date must be on or after the start date."}}"#,
    ));
    assert_eq!(
        run(port.preview_leave(&preview_request())).expect_err("server invalid"),
        PeopleError::Invalid("End date must be on or after the start date.".to_owned())
    );
}

fn create_request(submit: bool) -> LeaveCreate {
    LeaveCreate {
        leave_type_id: "type-1".to_owned(),
        start_date: "2026-12-20".to_owned(),
        end_date: "2026-12-22".to_owned(),
        start_segment: "full".to_owned(),
        end_segment: "full".to_owned(),
        handover_note: "handoff done".to_owned(),
        days: 3,
        calculated_units: 3.0,
        policy_version_id: "polver-1".to_owned(),
        evidence: serde_json::json!({"required": false}),
        submit,
    }
}

#[test]
fn http_create_leave_request_shape_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-9","state":"pending_approval","version":1}}"#,
    );
    let port = http(rec.clone());
    let created = run(port.create_leave(&create_request(true), "cmd-key-1")).expect("created");
    assert_eq!(created.id, "leave-9");
    assert_eq!(created.state, "pending_approval");
    assert_eq!(created.version, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-1"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["leaveTypeId"], "type-1");
    assert_eq!(body["days"], 3);
    assert_eq!(body["calculatedUnits"], 3.0);
    assert_eq!(body["policyVersionId"], "polver-1");
    assert_eq!(body["evidencePolicy"]["required"], false);
    assert_eq!(body["submit"], true);
    assert_eq!(body["saveOnly"], false);
    assert_eq!(body["handoverNote"], "handoff done");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-10","state":"draft","version":1}}"#,
    );
    let port = http(rec.clone());
    let created = run(port.create_leave(&create_request(false), "cmd-key-2")).expect("draft");
    assert_eq!(created.state, "draft");
    let calls = rec.calls();
    let body = posted_body(&calls[0]);
    assert_eq!(body["submit"], false);
    assert_eq!(body["saveOnly"], true);
}

#[test]
fn http_create_leave_errors() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"leave-9","state":"pending_approval","version":0}}"#,
    ));
    let err = run(port.create_leave(&create_request(true), "cmd-key-1")).expect_err("bad version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-9","state":"draft","version":1}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.create_leave(&create_request(true), "bad key")).expect_err("bad key");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.create_leave(&create_request(true), "cmd-key-1")).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_cancel_leave_request_shape_and_parse() {
    let req = LeaveCancel {
        id: "leave-1".to_owned(),
        reason: "plans changed".to_owned(),
        expected_version: 2,
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"cancelled","version":3,"cancellationState":"approved"}}"#,
    );
    let port = http(rec.clone());
    let cancelled = run(port.cancel_leave(&req, "cmd-key-9")).expect("cancelled");
    assert_eq!(cancelled.id, "leave-1");
    assert_eq!(cancelled.state, "cancelled");
    assert_eq!(cancelled.cancellation_state.as_deref(), Some("approved"));
    assert_eq!(cancelled.version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/leave-1/transition"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-9"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["action"], "cancel");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["note"], "plans changed");
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"cancelled","version":3}}"#,
    );
    let port = http(rec);
    let cancelled = run(port.cancel_leave(&req, "cmd-key-9")).expect("cancelled without state");
    assert_eq!(cancelled.cancellation_state, None);
}

#[test]
fn http_cancel_leave_errors() {
    let req = LeaveCancel {
        id: "leave-1".to_owned(),
        reason: "plans changed".to_owned(),
        expected_version: 2,
    };
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"cancelled","version":2,"cancellationState":"approved"}}"#,
    ));
    let err = run(port.cancel_leave(&req, "cmd-key-9")).expect_err("stale version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let stale = LeaveCancel {
        expected_version: 0,
        ..req.clone()
    };
    let err = run(port.cancel_leave(&stale, "cmd-key-9")).expect_err("no version");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.cancel_leave(&req, "cmd-key-9")).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.cancel_leave(&req, "cmd-key-9")).expect_err("missing leave"),
        PeopleError::NotFound
    );
}

#[test]
fn http_decide_leave_shapes_and_parse() {
    let base = "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/leave-1";
    let approve = LeaveCommand {
        id: "leave-1".to_owned(),
        action: "approve".to_owned(),
        expected_version: 2,
        note: "Go ahead".to_owned(),
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"approved","version":3}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.decide_leave(&approve, "cmd-key-9")).expect("approved");
    assert_eq!(done.id, "leave-1");
    assert_eq!(done.state, "approved");
    assert_eq!(done.cancellation_state, None);
    assert_eq!(done.version, 3);
    let calls = rec.calls();
    assert_eq!(calls[0].1, format!("{base}/approve"));
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-9"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["note"], "Go ahead");
    assert_eq!(body["override"], false);
    assert!(body.get("action").is_none());
    let override_reject = LeaveCommand {
        action: "override_reject".to_owned(),
        ..approve.clone()
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"rejected","version":3}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.decide_leave(&override_reject, "cmd-key-10")).expect("rejected");
    assert_eq!(done.state, "rejected");
    let calls = rec.calls();
    assert_eq!(calls[0].1, format!("{base}/transition"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["action"], "reject");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["override"], true);
    let approve_cancellation = LeaveCommand {
        action: "approve_cancellation".to_owned(),
        ..approve.clone()
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"cancelled","version":3,"cancellationState":"approved"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.decide_leave(&approve_cancellation, "cmd-key-11"))
        .expect("cancellation approved");
    assert_eq!(done.cancellation_state.as_deref(), Some("approved"));
    assert_eq!(done.version, 3);
    let calls = rec.calls();
    assert_eq!(calls[0].1, format!("{base}/cancellation-review"));
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-11"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["decision"], "approve");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["note"], "Go ahead");
    let reject_cancellation = LeaveCommand {
        action: "reject_cancellation".to_owned(),
        ..approve.clone()
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"approved","version":3,"cancellationState":"rejected"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.decide_leave(&reject_cancellation, "cmd-key-12"))
        .expect("cancellation rejected");
    assert_eq!(done.cancellation_state.as_deref(), Some("rejected"));
    assert_eq!(posted_body(&rec.calls()[0])["decision"], "reject");
}

#[test]
fn http_decide_leave_errors() {
    let req = LeaveCommand {
        id: "leave-1".to_owned(),
        action: "approve".to_owned(),
        expected_version: 2,
        note: String::new(),
    };
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"leave-1","state":"approved","version":2}}"#,
    ));
    let err = run(port.decide_leave(&req, "cmd-key-9")).expect_err("stale version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"leave-2","state":"approved","version":3}}"#,
    ));
    let err = run(port.decide_leave(&req, "cmd-key-9")).expect_err("wrong id");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"leave-1","version":3}}"#,
    ));
    let err = run(port.decide_leave(&req, "cmd-key-9")).expect_err("missing state");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let not_decide = LeaveCommand {
        action: "cancel".to_owned(),
        ..req.clone()
    };
    let err = run(port.decide_leave(&not_decide, "cmd-key-9")).expect_err("not a decision");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let stale = LeaveCommand {
        expected_version: 0,
        ..req.clone()
    };
    let err = run(port.decide_leave(&stale, "cmd-key-9")).expect_err("no version");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.decide_leave(&req, "cmd-key-9")).expect_err("denied decision"),
        PeopleError::Unauthorized
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.decide_leave(&req, "cmd-key-9")).expect_err("transport decision"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn leave_decide_plan_gates() {
    let mut detail = erpx_people_product_ui::port::LeaveDetail {
        id: "leave-1".to_owned(),
        number: "LV-1".to_owned(),
        start_date: "2026-02-02".to_owned(),
        end_date: Some("2026-02-03".to_owned()),
        units: Some(2.0),
        days: 2,
        state: "pending_approval".to_owned(),
        cancellation_state: None,
        decision_note: None,
        version: 2,
        permitted_actions: vec![
            "approve".to_owned(),
            "override_reject".to_owned(),
            "cancel".to_owned(),
        ],
    };
    assert!(can_leave_decide(&detail, "approve"));
    assert!(!can_leave_decide(&detail, "reject"));
    assert!(!can_leave_decide(&detail, "cancel"));
    assert!(!can_leave_decide(&detail, "save"));
    assert_eq!(
        leave_decide_actions(&detail),
        vec!["approve", "override_reject"]
    );
    let draft =
        plan_leave_decide(&None, &detail, "leave-1", "approve", " Go ").expect("approve plan");
    assert_eq!(draft.req.id, "leave-1");
    assert_eq!(draft.req.action, "approve");
    assert_eq!(draft.req.note, "Go");
    assert_eq!(draft.req.expected_version, 2);
    assert!(erpx_people_product_ui::port::key_ok(&draft.key));
    assert_eq!(
        plan_leave_decide(&Some(draft.clone()), &detail, "leave-1", "approve", "Go"),
        Some(draft)
    );
    assert_eq!(
        plan_leave_decide(&None, &detail, "leave-1", "reject", ""),
        None
    );
    assert_eq!(
        plan_leave_decide(&None, &detail, "leave-1", "cancel", ""),
        None
    );
    assert_eq!(
        plan_leave_decide(&None, &detail, "leave-2", "approve", ""),
        None
    );
    assert_eq!(
        plan_leave_decide(&None, &detail, "leave-1", "approve", &"x".repeat(2049)),
        None
    );
    detail.version = 0;
    assert_eq!(
        plan_leave_decide(&None, &detail, "leave-1", "approve", ""),
        None
    );
}

#[test]
fn http_record_reads_are_by_id_only() {
    let rec = Rec::new(
        200,
        r#"{"data":{"person":{"id":"person-1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","job_title":"Engineer","branch_id":"branch-1","status":"active"},"leave":[],"time":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_person("person-1")).expect("person");
    assert_eq!(got.expect("some person").name, "Ada Lovelace");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/person-1"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"run":{"id":"run-1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","revision":1,"version":3,"totals_json":"{\"net\":5000}"},"items":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_run("run-1")).expect("run");
    assert_eq!(got.expect("some run").net_minor, Some(5_000));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1"
    );
    let body = format!(r#"{{"data":{LEAVE_DETAIL},"context":{{}}}}"#);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let detail = run(port.get_leave("leave-1")).expect("leave");
    assert_eq!(detail.id, "leave-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/leave-requests/leave-1"
    );
}

#[test]
fn http_record_reads_preserve_error_semantics() {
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
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_leave("leave-9")).expect_err("missing leave"),
        PeopleError::NotFound
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERSON_DETAILS_FORBIDDEN","message":"Open the Holding directory."}}"#,
    ));
    assert_eq!(
        run(port.get_person("person-1")).expect_err("denied person"),
        PeopleError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_run("run-1")).expect_err("denied run"),
        PeopleError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_leave("leave-1")).expect_err("denied leave"),
        PeopleError::Unauthorized
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_person("person-1")).expect_err("transport person"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_run("run-1")).expect_err("transport run"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_leave("leave-1")).expect_err("transport leave"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

fn http_ot(transport: Rec) -> HttpPeoplePort<Rec> {
    HttpPeoplePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-user".to_owned(), "u-1".to_owned()),
            ("x-erpx-context-permissions".to_owned(), "people.read".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        transport,
    )
    .with_context(ctx())
}

fn overtime_details() -> OvertimeDetails {
    OvertimeDetails {
        mode: "advance".to_owned(),
        start_local: "2026-11-28T08:00".to_owned(),
        end_local: "2026-11-28T10:00".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        break_minutes: 30,
        reason: "Release work".to_owned(),
        late_explanation: String::new(),
        roster_shift_id: None,
    }
}

const OT_ROW: &str = r#"{"id":"ot-1","company_id":"co1","engagement_id":"e-1","person_id":"p-1","branch_id":null,"department_id":null,"created_by":"u-1","mode":"advance","state":"draft","timezone":"Asia/Bangkok","start_local":"2026-11-28T08:00","end_local":"2026-11-28T10:00","starts_at":1796457600000,"ends_at":1796464800000,"break_minutes":30,"minutes":90,"reason":"Release work","late_explanation":"","roster_shift_id":null,"planned_snapshot":null,"actuals_snapshot":null,"decision_note":"","version":1,"created_at":1796400000000,"updated_at":1796400000000,"approval":{"canDecide":false,"canOverride":false,"currentApprover":null,"blockedReason":null},"permittedActions":["save","submit","withdraw"],"handoff":null,"details":{"mode":"advance","startLocal":"2026-11-28T08:00","endLocal":"2026-11-28T10:00","timezone":"Asia/Bangkok","breakMinutes":30,"reason":"Release work","lateExplanation":"","rosterShiftId":null}}"#;

#[test]
fn http_list_overtime_parse_and_shape() {
    let body = format!(r#"{{"data":[{OT_ROW}]}}"#);
    let rec = Rec::new(200, &body);
    let port = http_ot(rec.clone());
    let page = run(port.list_overtime()).expect("overtime page");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.id, "ot-1");
    assert_eq!(item.state, "draft");
    assert_eq!(item.minutes, 90);
    assert_eq!(item.version, 1);
    assert_eq!(item.details, overtime_details());
    assert_eq!(item.permitted_actions, ["save", "submit", "withdraw"]);
    assert!(!item.can_decide);
    assert!(!item.can_override);
    assert_eq!(overtime_rows(&page).len(), 1);
    assert_eq!(overtime_row(item).title, "Release work");
    assert_eq!(overtime_row(item).amount, "90 min");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/overtime-requests"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-user"), Some("u-1"));
    assert_eq!(
        header_on(&calls[0], "x-erpx-context-permissions"),
        Some("people.read")
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_overtime_parse_decide_detail() {
    let decide_row = OT_ROW
        .replace(r#""state":"draft""#, r#""state":"pending_authorization""#)
        .replace(
            r#""canDecide":false,"canOverride":false"#,
            r#""canDecide":true,"canOverride":true"#,
        )
        .replace(
            r#""permittedActions":["save","submit","withdraw"]"#,
            r#""permittedActions":["authorize","reject"]"#,
        );
    let rec = Rec::new(200, &format!(r#"{{"data":{decide_row}}}"#));
    let port = http_ot(rec.clone());
    let item = run(port.get_overtime("ot-1")).expect("overtime detail");
    assert!(item.can_decide);
    assert!(item.can_override);
    assert!(can_overtime(&item, "authorize"));
    assert!(can_decide_overtime(&item, "authorize"));
    assert!(!can_overtime(&item, "submit"));
    assert!(!can_decide_overtime(&item, "submit"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/overtime-requests/ot-1"
    );
}

#[test]
fn http_overtime_errors() {
    let malformed: Vec<String> = vec![
        OT_ROW.replace(
            r#""permittedActions":["save","submit","withdraw"]"#,
            r#""permittedActions":["fly"]"#,
        ),
        OT_ROW.replace(r#""minutes":90"#, r#""minutes":91"#),
        OT_ROW.replace(
            r#""details":{"mode":"advance""#,
            r#""details":{"mode":"retrospective""#,
        ),
        OT_ROW.replace(r#""id":"ot-1""#, r#""id":"ot-9""#),
    ];
    for row in malformed {
        let port = http_ot(Rec::new(200, &format!(r#"{{"data":{row}}}"#)));
        let err = run(port.get_overtime("ot-1")).expect_err("malformed overtime");
        assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    }
    let port = http_ot(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Overtime request not found."}}"#,
    ));
    assert_eq!(
        run(port.get_overtime("ot-1")).expect_err("missing overtime"),
        PeopleError::NotFound
    );
    let port = http_ot(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_overtime()).expect_err("denied overtime"),
        PeopleError::Unauthorized
    );
    let port = http_ot(Rec::down("connection refused"));
    assert_eq!(
        run(port.list_overtime()).expect_err("transport overtime"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http_ot(rec.clone());
    assert_eq!(
        run(port.get_overtime("")).expect_err("empty id"),
        PeopleError::Invalid("overtime id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

fn overtime_preview_request() -> OvertimePreviewRequest {
    OvertimePreviewRequest {
        details: overtime_details(),
        actual: false,
        id: None,
    }
}

const OT_PREVIEW_OK: &str = r#"{"data":{"mode":"advance","startLocal":"2026-11-28T08:00","endLocal":"2026-11-28T10:00","timezone":"Asia/Bangkok","breakMinutes":30,"reason":"Release work","lateExplanation":"","rosterShiftId":null,"startsAt":1796457600000,"endsAt":1796464800000,"minutes":90,"hours":1.5,"blockers":[],"canSubmit":true,"reviewers":[{"stage":"Reporting manager","userId":"u-9","name":"Head User"}]}}"#;

#[test]
fn http_preview_overtime_shape_and_parse() {
    let rec = Rec::new(200, OT_PREVIEW_OK);
    let port = http_ot(rec.clone());
    let preview = run(port.preview_overtime(&overtime_preview_request())).expect("preview");
    assert_eq!(preview.minutes, 90);
    assert!((preview.hours - 1.5).abs() < 0.001);
    assert!(preview.can_submit);
    assert!(preview.blockers.is_empty());
    assert_eq!(preview.reviewers.len(), 1);
    assert_eq!(preview.reviewers[0].name, "Head User");
    assert_eq!(preview.details, overtime_details());
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/overtime-requests/preview"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), None);
    let body = posted_body(&calls[0]);
    assert_eq!(body["mode"], "advance");
    assert_eq!(body["startLocal"], "2026-11-28T08:00");
    assert_eq!(body["breakMinutes"], 30);
    assert_eq!(body["actual"], false);
    assert!(body["id"].is_null());
}

#[test]
fn http_preview_overtime_errors() {
    let echoes: Vec<String> = vec![
        OT_PREVIEW_OK.replace(r#""reason":"Release work""#, r#""reason":"Other work""#),
        OT_PREVIEW_OK.replace(r#""hours":1.5"#, r#""hours":2.5"#),
        OT_PREVIEW_OK.replace(r#""minutes":90"#, r#""minutes":60"#),
    ];
    for body in echoes {
        let port = http_ot(Rec::new(200, &body));
        let err = run(port.preview_overtime(&overtime_preview_request())).expect_err("malformed preview");
        assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    }
    let rec = Rec::new(200, OT_PREVIEW_OK);
    let port = http_ot(rec.clone());
    let mut bad = overtime_preview_request();
    bad.details.start_local = "2026-11-28 08:00".to_owned();
    let err = run(port.preview_overtime(&bad)).expect_err("bad local time");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http_ot(Rec::down("connection refused"));
    assert_eq!(
        run(port.preview_overtime(&overtime_preview_request())).expect_err("transport preview"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_create_overtime_shape_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ot-9","version":1,"state":"draft"}}"#,
    );
    let port = http_ot(rec.clone());
    let created = run(port.create_overtime(&overtime_details(), "cmd-key-1")).expect("created");
    assert_eq!(created.id, "ot-9");
    assert_eq!(created.state, "draft");
    assert_eq!(created.version, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/overtime-requests"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-1"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["timezone"], "Asia/Bangkok");
    assert_eq!(body["reason"], "Release work");
    let rec = Rec::new(200, "{}");
    let port = http_ot(rec.clone());
    let err = run(port.create_overtime(&overtime_details(), "bad key")).expect_err("bad key");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http_ot(Rec::new(
        200,
        r#"{"data":{"id":"","version":1,"state":"draft"}}"#,
    ));
    let err = run(port.create_overtime(&overtime_details(), "cmd-key-1")).expect_err("malformed create");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
}

#[test]
fn http_command_overtime_shape_and_parse() {
    let req = OvertimeCommand {
        id: "ot-1".to_owned(),
        action: "submit".to_owned(),
        expected_version: 1,
        note: "Ready".to_owned(),
        override_decision: false,
        details: None,
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ot-1","state":"pending_authorization","version":2}}"#,
    );
    let port = http_ot(rec.clone());
    let done = run(port.command_overtime(&req, "cmd-key-9")).expect("submitted");
    assert_eq!(done.state, "pending_authorization");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/overtime-requests/ot-1"
    );
    assert_eq!(header_on(&calls[0], "idempotency-key"), Some("cmd-key-9"));
    let body = posted_body(&calls[0]);
    assert_eq!(body["action"], "submit");
    assert_eq!(body["expectedVersion"], 1);
    assert_eq!(body["note"], "Ready");
    assert_eq!(body["override"], false);
    assert!(body.get("details").is_none());
    let decide = OvertimeCommand {
        action: "authorize".to_owned(),
        override_decision: true,
        ..req.clone()
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ot-1","state":"authorized","version":2}}"#,
    );
    let port = http_ot(rec.clone());
    let done = run(port.command_overtime(&decide, "cmd-key-10")).expect("authorized");
    assert_eq!(done.state, "authorized");
    assert_eq!(posted_body(&rec.calls()[0])["override"], true);
}

#[test]
fn http_command_overtime_errors() {
    let req = OvertimeCommand {
        id: "ot-1".to_owned(),
        action: "submit".to_owned(),
        expected_version: 1,
        note: String::new(),
        override_decision: false,
        details: None,
    };
    let port = http_ot(Rec::new(
        200,
        r#"{"data":{"id":"ot-1","state":"pending_authorization","version":5}}"#,
    ));
    let err = run(port.command_overtime(&req, "cmd-key-9")).expect_err("stale version");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    let rec = Rec::new(200, "{}");
    let port = http_ot(rec.clone());
    let bad_action = OvertimeCommand {
        action: "fly".to_owned(),
        ..req.clone()
    };
    let err = run(port.command_overtime(&bad_action, "cmd-key-9")).expect_err("bad action");
    assert!(matches!(err, PeopleError::Invalid(_)), "gave {err:?}");
    assert!(rec.calls().is_empty());
    let port = http_ot(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.command_overtime(&req, "cmd-key-9")).expect_err("denied command"),
        PeopleError::Unauthorized
    );
    let port = http_ot(Rec::down("connection refused"));
    assert_eq!(
        run(port.command_overtime(&req, "cmd-key-9")).expect_err("transport command"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn overtime_form_and_plan_gates() {
    assert!(valid_local_time("2024-02-29T23:59"));
    assert!(!valid_local_time("2026-02-29T08:00"));
    assert!(!valid_local_time("2026-11-28T24:00"));
    assert!(!valid_local_time("2026-11-28"));
    let mut form = OvertimeForm {
        mode: "advance".to_owned(),
        start_local: "2026-11-28T08:00".to_owned(),
        end_local: "2026-11-28T10:00".to_owned(),
        timezone: "Asia/Bangkok".to_owned(),
        break_minutes: "30".to_owned(),
        reason: "Release work".to_owned(),
        late_explanation: String::new(),
    };
    assert!(form.error().is_none());
    assert!(form.ok());
    assert_eq!(form.details(), Some(overtime_details()));
    form.reason = "ab".to_owned();
    assert!(form.error().is_some());
    form.reason = "Release work".to_owned();
    form.break_minutes = "1440".to_owned();
    assert!(form.error().is_some());
    form.break_minutes = "x".to_owned();
    assert!(form.error().is_some());
    assert_eq!(form.details(), None);
    form.break_minutes = "30".to_owned();
    form.end_local = "2026-11-28T08:00".to_owned();
    assert!(form.error().is_some());
    form.end_local = "2026-11-28T10:00".to_owned();

    let details = overtime_details();
    let mut preview = erpx_people_product_ui::port::OvertimePreview {
        details: details.clone(),
        starts_at: 1796457600000,
        ends_at: 1796464800000,
        minutes: 90,
        hours: 1.5,
        blockers: Vec::new(),
        can_submit: true,
        reviewers: Vec::new(),
    };
    let draft = plan_overtime_create(&None, &details, &preview).expect("create draft");
    assert!(erpx_people_product_ui::port::key_ok(&draft.key));
    let held = Some(draft.clone());
    assert_eq!(plan_overtime_create(&held, &details, &preview), held);
    preview.can_submit = false;
    assert_eq!(plan_overtime_create(&None, &details, &preview), None);
    preview.can_submit = true;
    let mut shifted = details.clone();
    shifted.reason = "Other work".to_owned();
    assert_eq!(plan_overtime_create(&None, &shifted, &preview), None);

    let mut item = erpx_people_product_ui::port::OvertimeItem {
        id: "ot-1".to_owned(),
        state: "draft".to_owned(),
        minutes: 90,
        version: 2,
        details: details.clone(),
        decision_note: String::new(),
        permitted_actions: vec!["save".to_owned(), "submit".to_owned(), "withdraw".to_owned()],
        can_decide: false,
        can_override: false,
    };
    let submit = plan_overtime_command(&None, &item, "submit", " Go ", false).expect("submit plan");
    assert_eq!(submit.req.note, "Go");
    assert_eq!(submit.req.expected_version, 2);
    assert!(erpx_people_product_ui::port::key_ok(&submit.key));
    assert_eq!(plan_overtime_command(&Some(submit.clone()), &item, "submit", "Go", false), Some(submit));
    assert_eq!(plan_overtime_command(&None, &item, "approve", "", false), None);
    item.permitted_actions = vec!["authorize".to_owned()];
    assert_eq!(plan_overtime_command(&None, &item, "authorize", "", false), None);
    item.can_decide = true;
    assert!(plan_overtime_command(&None, &item, "authorize", "", false).is_some());
    assert_eq!(plan_overtime_command(&None, &item, "authorize", "", true), None);
    item.can_override = true;
    assert!(plan_overtime_command(&None, &item, "authorize", "", true).is_some());
}

#[test]
fn overtime_filter_and_rows() {
    let port = http_ot(Rec::new(
        200,
        &format!(r#"{{"data":[{OT_ROW}]}}"#),
    ));
    let page = run(port.list_overtime()).expect("page");
    assert_eq!(filter_overtime(&page, "release", "").len(), 1);
    assert_eq!(filter_overtime(&page, "", "draft").len(), 1);
    assert_eq!(filter_overtime(&page, "", "approved").len(), 0);
    assert_eq!(filter_overtime(&page, "missing", "").len(), 0);
    let rows = overtime_rows(&page);
    assert_eq!(rows[0].sub, "draft · 2026-11-28T08:00 – 2026-11-28T10:00 · advance");
}

const PAYSLIP_ROW: &str = r#"{"id":"payslip-1","runId":"run-1","runRevision":2,"payDate":"2026-01-31","currency":"THB","grossMinor":100000,"deductionsMinor":10000,"netMinor":90000,"sourceDigest":"digest-1","checksum":"cafe1234","issuedAt":1769900000000,"employeeName":"Ada Lovelace"}"#;

const PAYSLIP_DETAIL: &str = r#"{"data":{"id":"payslip-1","checksum":"cafe1234","snapshot":{"schema":"payroll.payslip.v1","company":{"id":"co1","name":"Acme Co"},"employee":{"personId":"person-1","engagementId":"eng-1","name":"Ada Lovelace","jobTitle":"Engineer"},"run":{"id":"run-1","revision":2,"version":3,"mode":"standard","periodStart":"2026-01-01","periodEnd":"2026-01-31","payDate":"2026-01-31","currency":"THB","inputDigest":"in-1","journalId":"journal-1","issuedAt":1769900000000},"grossMinor":100000,"deductionsMinor":10000,"employerCostMinor":105000,"netMinor":90000,"input":{},"result":{"explanation":{"components":[{"label":"Base wages","kind":"earning","amountMinor":100000,"includedInTotals":true},{"label":"Tax","kind":"deduction","amountMinor":-5000,"includedInTotals":true},{"label":"Memo only","kind":"memo","amountMinor":1,"includedInTotals":false}]},"statutory":{"adapterId":"thai-payroll-v1","sourceDigest":"rule-digest-1"}},"statutory":true,"sourceDigest":"digest-1"},"payment":{"status":"settled","settled_at":"2026-02-01T09:00:00Z","batch_status":"confirmed"}},"context":{}}"#;

const PAYSLIP_DETAIL_COMPANY: &str = r#"{"data":{"id":"payslip-1","checksum":"cafe1234","snapshot":{"schema":"payroll.payslip.v1","company":{"id":"co1","name":"Acme Co"},"employee":{"personId":"person-1","engagementId":"eng-1","name":"Ada Lovelace","jobTitle":"Engineer"},"run":{"id":"run-1","revision":2,"version":3,"mode":"standard","periodStart":"2026-01-01","periodEnd":"2026-01-31","payDate":"2026-01-31","currency":"THB","inputDigest":"in-1","journalId":"journal-1","issuedAt":1769900000000},"grossMinor":100000,"deductionsMinor":10000,"employerCostMinor":105000,"netMinor":90000,"input":{},"result":{},"statutory":false,"sourceDigest":"digest-1"},"payment":null},"context":{}}"#;

#[test]
fn http_list_payslips_parse_and_shape() {
    let rec = Rec::new(200, &format!(r#"{{"data":[{PAYSLIP_ROW}]}}"#));
    let port = http(rec.clone());
    let page = run(port.list_payslips()).expect("page");
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.id, "payslip-1");
    assert_eq!(item.run_id, "run-1");
    assert_eq!(item.run_revision, 2);
    assert_eq!(item.pay_date, "2026-01-31");
    assert_eq!(item.currency, "THB");
    assert_eq!(item.net_minor, 90_000);
    assert_eq!(item.checksum, "cafe1234");
    assert_eq!(item.employee_name, "Ada Lovelace");
    let rows = payslip_rows(&page);
    assert_eq!(rows[0].title, "Ada Lovelace");
    assert_eq!(rows[0].sub, "2026-01-31 · Revision 2");
    assert_eq!(rows[0].amount, "900.00 THB");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/payslips"
    );
    assert_eq!(header_on(&calls[0], "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_list_run_payslips_parse_and_shape() {
    let rec = Rec::new(200, &format!(r#"{{"data":[{PAYSLIP_ROW}]}}"#));
    let port = http(rec.clone());
    let page = run(port.list_run_payslips("run-1")).expect("page");
    assert_eq!(page.items.len(), 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/runs/run-1/payslips"
    );
    let other = PAYSLIP_ROW.replace(r#""runId":"run-1""#, r#""runId":"run-2""#);
    let port = http(Rec::new(200, &format!(r#"{{"data":[{other}]}}"#)));
    let err = run(port.list_run_payslips("run-1")).expect_err("foreign run row must fail");
    assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
}

#[test]
fn http_get_payslip_parse_statutory_detail() {
    let rec = Rec::new(200, PAYSLIP_DETAIL);
    let port = http(rec.clone());
    let detail = run(port.get_payslip("payslip-1")).expect("detail");
    assert_eq!(detail.id, "payslip-1");
    assert_eq!(detail.checksum, "cafe1234");
    assert_eq!(detail.company_name, "Acme Co");
    assert_eq!(detail.employee_name, "Ada Lovelace");
    assert_eq!(detail.job_title, "Engineer");
    assert_eq!(detail.run_id, "run-1");
    assert_eq!(detail.run_revision, 2);
    assert_eq!(detail.run_version, 3);
    assert_eq!(detail.journal_id, "journal-1");
    assert_eq!(detail.gross_minor, 100_000);
    assert_eq!(detail.deductions_minor, 10_000);
    assert_eq!(detail.net_minor, 90_000);
    assert!(detail.statutory);
    assert_eq!(detail.statutory_adapter_id.as_deref(), Some("thai-payroll-v1"));
    assert_eq!(
        detail.statutory_source_digest.as_deref(),
        Some("rule-digest-1")
    );
    assert_eq!(detail.source_digest, "digest-1");
    assert_eq!(detail.components.len(), 2);
    assert_eq!(
        component_rows(&detail),
        vec![
            (
                "Base wages".to_owned(),
                "earning".to_owned(),
                "1,000.00 THB".to_owned()
            ),
            ("Tax".to_owned(), "deduction".to_owned(), "-50.00 THB".to_owned()),
        ]
    );
    assert_eq!(detail.payment_status.as_deref(), Some("settled"));
    assert_eq!(
        detail.payment_settled_at.as_deref(),
        Some("2026-02-01T09:00:00Z")
    );
    assert_eq!(detail.payment_batch_status.as_deref(), Some("confirmed"));
    assert_eq!(payment_text(&detail), "settled");
    assert_eq!(payslip_period(&detail), "2026-01-01 – 2026-01-31");
    assert!(statutory_text(&detail).contains("thai-payroll-v1"));
    assert!(selected_payslip(&detail, "payslip-1"));
    assert!(can_export(&detail, "payslip-1"));
    assert!(!can_export(&detail, "payslip-2"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/payslips/payslip-1"
    );
}

#[test]
fn http_get_payslip_parse_company_detail() {
    let port = http(Rec::new(200, PAYSLIP_DETAIL_COMPANY));
    let detail = run(port.get_payslip("payslip-1")).expect("detail");
    assert!(!detail.statutory);
    assert_eq!(detail.statutory_adapter_id, None);
    assert!(detail.components.is_empty());
    assert_eq!(detail.payment_status, None);
    assert_eq!(payment_text(&detail), "Not prepared");
    assert_eq!(statutory_text(&detail), "Company payroll calculation · standard.");
}

#[test]
fn http_get_payslip_export_raw_bytes() {
    let rec = Rec::new(200, "<!doctype html><html>payslip</html>");
    let port = http(rec.clone());
    let body = run(port.get_payslip_export("payslip-1")).expect("export");
    assert_eq!(body, "<!doctype html><html>payslip</html>");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/payroll/payslips/payslip-1/export"
    );
    for body in ["not html", ""] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_payslip_export("payslip-1")).expect_err("bad export");
        assert_eq!(err, PeopleError::Unavailable("malformed payslip export".to_owned()));
    }
}

#[test]
fn http_payslip_errors_map_honestly() {
    let not_found = r#"{"error":{"code":"PAYSLIP_NOT_FOUND","message":"The retained employee payslip was not found."}}"#;
    let port = http(Rec::new(404, not_found));
    assert_eq!(
        run(port.get_payslip("payslip-9")).expect_err("detail missing"),
        PeopleError::NotFound
    );
    let port = http(Rec::new(404, not_found));
    assert_eq!(
        run(port.list_payslips()).expect_err("own list denied"),
        PeopleError::NotFound
    );
    let port = http(Rec::new(404, not_found));
    assert_eq!(
        run(port.get_payslip_export("payslip-9")).expect_err("export missing"),
        PeopleError::NotFound
    );
    let port = http(Rec::new(
        409,
        r#"{"error":{"code":"PAYSLIP_EXPORT_CHECKSUM_INVALID","message":"The retained payslip bytes failed their issued checksum."}}"#,
    ));
    assert_eq!(
        run(port.get_payslip_export("payslip-1")).expect_err("checksum"),
        PeopleError::Unavailable(
            "The retained payslip bytes failed their issued checksum.".to_owned()
        )
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.get_payslip("payslip-1")).expect_err("signed out"),
        PeopleError::Unauthorized
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.list_payslips()).expect_err("transport"),
        PeopleError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_payslip_malformed_is_unavailable() {
    let port = http(Rec::new(200, r#"{"data":{}}"#));
    assert!(matches!(
        run(port.list_payslips()).expect_err("malformed list"),
        PeopleError::Unavailable(_)
    ));
    let bad_net = PAYSLIP_ROW.replace(r#""netMinor":90000"#, r#""netMinor":90001"#);
    let port = http(Rec::new(200, &format!(r#"{{"data":[{bad_net}]}}"#)));
    assert!(matches!(
        run(port.list_payslips()).expect_err("net mismatch"),
        PeopleError::Unavailable(_)
    ));
    let no_checksum = PAYSLIP_ROW.replace(r#""checksum":"cafe1234","#, "");
    let port = http(Rec::new(200, &format!(r#"{{"data":[{no_checksum}]}}"#)));
    assert!(matches!(
        run(port.list_payslips()).expect_err("missing checksum"),
        PeopleError::Unavailable(_)
    ));
    let bad_date = PAYSLIP_ROW.replace("2026-01-31", "2026-13-31");
    let port = http(Rec::new(200, &format!(r#"{{"data":[{bad_date}]}}"#)));
    assert!(matches!(
        run(port.list_payslips()).expect_err("bad pay date"),
        PeopleError::Unavailable(_)
    ));
    let variants = [
        PAYSLIP_DETAIL.replace(r#""id":"payslip-1","checksum""#, r#""id":"payslip-9","checksum""#),
        PAYSLIP_DETAIL.replace(r#""schema":"payroll.payslip.v1""#, r#""schema":"payroll.payslip.v0""#),
        PAYSLIP_DETAIL.replace(r#""netMinor":90000"#, r#""netMinor":90001"#),
        PAYSLIP_DETAIL.replace(r#""checksum":"cafe1234","#, ""),
        PAYSLIP_DETAIL.replace(r#""periodEnd":"2026-01-31""#, r#""periodEnd":"2025-12-31""#),
        r#"{"data":{"id":"payslip-1","checksum":"cafe1234"}}"#.to_owned(),
    ];
    for body in variants {
        let port = http(Rec::new(200, &body));
        let err = run(port.get_payslip("payslip-1")).expect_err("malformed detail");
        assert!(matches!(err, PeopleError::Unavailable(_)), "gave {err:?}");
    }
}

#[test]
fn http_payslip_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpPeoplePort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    assert_eq!(
        run(port.list_payslips()).expect_err("empty slug"),
        PeopleError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    assert_eq!(
        run(port.get_payslip("")).expect_err("empty id"),
        PeopleError::Invalid("payslip id is required".to_owned())
    );
    let port = http(Rec::new(200, "{}"));
    assert_eq!(
        run(port.get_payslip("bad id!")).expect_err("bad id"),
        PeopleError::Invalid("payslip id is required".to_owned())
    );
    let port = http(Rec::new(200, "{}"));
    assert_eq!(
        run(port.list_run_payslips("")).expect_err("empty run"),
        PeopleError::Invalid("payroll run id is required".to_owned())
    );
    let port = http(Rec::new(200, "{}"));
    assert_eq!(
        run(port.get_payslip_export("x y")).expect_err("bad export id"),
        PeopleError::Invalid("payslip id is required".to_owned())
    );
}

#[test]
fn mock_payslip_list_detail_export_and_gates() {
    let mock = Mock::sample();
    let page = run(mock.list_payslips()).expect("page");
    let rows = payslip_rows(&page);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].title, "Ada Lovelace");
    assert_eq!(rows[0].sub, "2026-01-31 · Revision 2");
    assert_eq!(rows[0].amount, "900.00 THB");
    assert_eq!(employees_of(&page), vec!["Ada Lovelace", "Grace Hopper"]);
    assert_eq!(filter_payslips(&page, "grace", "").len(), 1);
    assert_eq!(filter_payslips(&page, "", "Ada Lovelace").len(), 2);
    assert_eq!(filter_payslips(&page, "run-2", "").len(), 1);
    assert_eq!(filter_payslips(&page, "missing", "").len(), 0);
    let run_page = run(mock.list_run_payslips("run-1")).expect("run page");
    assert_eq!(run_page.items.len(), 2);
    let detail = run(mock.get_payslip("payslip-1")).expect("detail");
    assert!(selected_payslip(&detail, "payslip-1"));
    assert!(can_export(&detail, "payslip-1"));
    assert!(!can_export(&detail, "payslip-2"));
    let mut blank = detail.clone();
    blank.checksum = "  ".to_owned();
    assert!(!can_export(&blank, "payslip-1"));
    assert_eq!(payment_text(&detail), "settled");
    assert!(statutory_text(&detail).contains("thai-payroll-v1"));
    let body = run(mock.get_payslip_export("payslip-1")).expect("export");
    assert!(body.starts_with("<!doctype html>"));
    assert_eq!(
        run(mock.get_payslip("gone")).expect_err("missing detail"),
        PeopleError::NotFound
    );
    assert_eq!(
        run(mock.get_payslip_export("gone")).expect_err("missing export"),
        PeopleError::NotFound
    );
    let mut item = page.items[0].clone();
    item.employee_name.clear();
    assert_eq!(payslip_row(&item).title, "2026-01-31");
}


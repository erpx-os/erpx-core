use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_service_product_ui::port::{
    DispatchAction, DispatchRoster, Exception, ExceptionAction, ExceptionDetail, ExceptionPage,
    Fut, HttpServicePort, Job, JobDetail, JobPage, OpenContext, Person, Policy, Reservation,
    ServiceError, ServicePort, Support, SupportDetail,
};
use erpx_service_product_ui::screens::{
    actions_for, error_line, exception_actions_for, exception_rows, job_rows, quantity_milli_of,
    reserve_draft_ok, reserve_open, retryable, spare_choices, stamp,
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

struct Mock {
    jobs: Vec<Job>,
    exceptions: Vec<Exception>,
    people: Vec<Person>,
    policies: Vec<Policy>,
    supports: Vec<SupportDetail>,
    can_write: bool,
    fail: Option<ServiceError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            jobs: vec![
                Job {
                    id: "job1".to_owned(),
                    issue: "Compressor fault".to_owned(),
                    site: "Plant 2".to_owned(),
                    status: "open".to_owned(),
                    technician: "tech1".to_owned(),
                    scheduled_at: Some(1_700_003_600_000),
                    version: 3,
                    exception_reason: String::new(),
                    can_work: true,
                    can_release_billing: false,
                },
                Job {
                    id: "job2".to_owned(),
                    issue: String::new(),
                    site: "Depot".to_owned(),
                    status: "assigned".to_owned(),
                    technician: "tech2".to_owned(),
                    scheduled_at: None,
                    version: 1,
                    exception_reason: "late".to_owned(),
                    can_work: false,
                    can_release_billing: false,
                },
            ],
            exceptions: vec![Exception {
                id: "exc1".to_owned(),
                title: "Visit overdue".to_owned(),
                issue: "No visit recorded".to_owned(),
                status: "open".to_owned(),
                priority: "high".to_owned(),
                area: "field_service".to_owned(),
                source_id: "job1".to_owned(),
                version: 2,
                resolved_by: None,
            }],
            people: vec![Person {
                id: "tech1".to_owned(),
                name: "Tech One".to_owned(),
            }],
            policies: vec![Policy {
                id: "pol1".to_owned(),
                name: "Field response".to_owned(),
                area: "field".to_owned(),
                version: 2,
            }],
            supports: vec![SupportDetail {
                support: Support {
                    id: "t1".to_owned(),
                    title: "Gate locked".to_owned(),
                    issue: "Gate locked on arrival".to_owned(),
                    status: "open".to_owned(),
                    source_kind: "field_service".to_owned(),
                    version: 2,
                },
                managed_in_field_service: true,
                history: vec![serde_json::json!({"event": "opened"})],
            }],
            can_write: true,
            fail: None,
        }
    }
}

impl ServicePort for Mock {
    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
        let page = JobPage {
            items: self.jobs.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>> {
        let found = self.jobs.iter().find(|job| job.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
        let page = ExceptionPage {
            items: self.exceptions.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>> {
        let found = self.exceptions.iter().find(|exc| exc.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_job_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JobDetail>> {
        let found = self.jobs.iter().find(|job| job.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found.map(|job| JobDetail {
                    job,
                    can_use_parts: true,
                    can_edit_visit_files: false,
                    parts: Vec::new(),
                    consumptions: Vec::new(),
                    history: Vec::new(),
                    stock: Vec::new(),
                    lots: Vec::new(),
                    billing: None,
                })),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn reserve_part<'a>(
        &'a self,
        id: &'a str,
        _expected_version: i64,
        warehouse_id: &'a str,
        product_id: &'a str,
        quantity_milli: i64,
        expires_at: i64,
        _reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Reservation> {
        let reservation = Reservation {
            id: format!("field-part-{key}"),
            order_id: id.to_owned(),
            warehouse_id: warehouse_id.to_owned(),
            product_id: product_id.to_owned(),
            quantity_milli,
            consumed_milli: 0,
            released_milli: 0,
            expires_at,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(reservation),
            }
        })
    }

    fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
        let roster = DispatchRoster {
            people: self.people.clone(),
            can_write: self.can_write,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(roster),
            }
        })
    }

    fn get_exception_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ExceptionDetail>> {
        let found = self.exceptions.iter().find(|exc| exc.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found.map(|exception| {
                    let source = serde_json::json!({
                        "kind": "field_service_order",
                        "id": exception.source_id,
                    });
                    ExceptionDetail {
                        exception,
                        owner_id: None,
                        policy_id: None,
                        actor_id: None,
                        can_write: false,
                        can_review: false,
                        history: Vec::new(),
                        source,
                    }
                })),
            }
        })
    }

    fn get_support<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SupportDetail>> {
        let found = self
            .supports
            .iter()
            .find(|detail| detail.support.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
        let ctx = OpenContext {
            policies: self.policies.clone(),
            people: self.people.clone(),
            can_write: self.can_write,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(ctx),
            }
        })
    }
}

#[test]
fn mock_list_then_by_id_record() {
    let mock = Mock::sample();
    let page = run(mock.list_jobs()).expect("job page");
    let rows = job_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Compressor fault");
    assert_eq!(rows[0].sub, "Plant 2 · tech1");
    assert_eq!(rows[0].tag, "open");
    assert_eq!(rows[1].title, "");
    let found = run(mock.get_job("job1")).expect("job read");
    assert_eq!(found.map(|job| job.site), Some("Plant 2".to_owned()));
    let second = run(mock.get_job_detail("job2")).expect("job detail read");
    assert_eq!(second.map(|detail| detail.job.id), Some("job2".to_owned()));
    let absent = run(mock.get_job("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert_eq!(
        run(mock.get_job_detail("gone")).expect("missing detail"),
        None
    );
}

#[test]
fn mock_exception_list_then_by_id_record() {
    let mock = Mock::sample();
    let page = run(mock.list_exceptions()).expect("exception page");
    let rows = exception_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Visit overdue");
    assert_eq!(rows[0].sub, "No visit recorded · field_service · open");
    assert_eq!(rows[0].tag, "high");
    let found = run(mock.get_exception("exc1")).expect("exception read");
    assert_eq!(found.map(|exc| exc.source_id), Some("job1".to_owned()));
    let detail = run(mock.get_exception_detail("exc1")).expect("exception detail read");
    assert_eq!(
        detail.map(|detail| detail.exception.id),
        Some("exc1".to_owned())
    );
    assert_eq!(run(mock.get_exception("nope")).expect("missing read"), None);
    assert_eq!(
        run(mock.get_exception_detail("nope")).expect("missing detail"),
        None
    );
}

#[test]
fn empty_pages_have_no_rows() {
    let jobs = JobPage { items: Vec::new() };
    let exceptions = ExceptionPage { items: Vec::new() };
    assert!(job_rows(&jobs).is_empty());
    assert!(exception_rows(&exceptions).is_empty());
    let mock = Mock {
        jobs: Vec::new(),
        exceptions: Vec::new(),
        people: Vec::new(),
        policies: Vec::new(),
        supports: Vec::new(),
        can_write: false,
        fail: None,
    };
    assert_eq!(run(mock.get_job("x")).expect("missing read"), None);
    assert_eq!(run(mock.get_exception("x")).expect("missing read"), None);
    assert_eq!(run(mock.get_support("x")).expect("missing read"), None);
}

#[test]
fn stamp_formats_schedule() {
    assert_eq!(stamp(&Some(1_700_003_600_000)), "2023-11-14T23:13:20");
    assert_eq!(stamp(&None), "—");
    assert_eq!(stamp(&Some(0)), "—");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&ServiceError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&ServiceError::Unauthorized));
    assert!(error_line(&ServiceError::Forbidden).contains("don't have permission"));
    assert!(!error_line(&ServiceError::Forbidden).contains("Sign-in required"));
    assert!(retryable(&ServiceError::Forbidden));
    assert_eq!(
        error_line(&ServiceError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&ServiceError::NotFound));
    assert_eq!(
        error_line(&ServiceError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&ServiceError::Unavailable("down".to_owned())));
    assert!(!retryable(&ServiceError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(ServiceError::Unavailable("down".to_owned()));
    let err = run(mock.list_jobs()).expect_err("page must fail");
    assert_eq!(err, ServiceError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpServicePort<Rec> {
    HttpServicePort::new(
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
fn http_list_jobs_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"agreements":[],"orders":[],"customers":[],"assets":[],"tickets":[],"people":[],"nodes":[],"referenceScope":{},"workspaceKey":"k","canWrite":true,"canCreateAgreement":false,"canCreateOrder":false,"canUseParts":false,"canUseAssetReferences":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_jobs()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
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
fn http_list_jobs_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"orders":[{"id":"job1","version":3,"status":"open","technician_id":"tech1","created_by":"u1","updated_at":1700000000000,"scheduled_at":1700003600000,"technician_eligible":1,"can_review":0,"can_work":1,"can_release_billing":0,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_jobs()).expect("page");
    assert_eq!(page.items.len(), 1);
    let job = &page.items[0];
    assert_eq!(job.id, "job1");
    assert_eq!(job.issue, "Compressor fault");
    assert_eq!(job.site, "Plant 2");
    assert_eq!(job.status, "open");
    assert_eq!(job.technician, "tech1");
    assert_eq!(job.scheduled_at, Some(1_700_003_600_000));
    assert_eq!(job.version, 3);
    assert_eq!(job.exception_reason, "");
    assert!(job.can_work);
}

#[test]
fn http_list_jobs_can_work_defaults_fail_closed() {
    let rec = Rec::new(
        200,
        r#"{"data":{"orders":[{"id":"job1","version":3,"status":"open","technician_id":"tech1","issue":"No flag","site":"Plant 2","scheduled_at":null,"exception_reason":null},{"id":"job2","version":1,"status":"open","technician_id":"tech2","issue":"Zero flag","site":"Depot","scheduled_at":null,"exception_reason":null,"can_work":0}]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_jobs()).expect("page");
    assert_eq!(page.items.len(), 2);
    assert!(!page.items[0].can_work);
    assert!(!page.items[1].can_work);
}

#[test]
fn http_list_jobs_can_release_billing_defaults_fail_closed() {
    let rec = Rec::new(
        200,
        r#"{"data":{"orders":[{"id":"job1","version":5,"status":"completed","technician_id":"tech1","issue":"No flag","site":"Plant 2","scheduled_at":null,"exception_reason":null},{"id":"job2","version":5,"status":"completed","technician_id":"tech2","issue":"Zero flag","site":"Depot","scheduled_at":null,"exception_reason":null,"can_release_billing":0},{"id":"job3","version":5,"status":"completed","technician_id":"tech3","issue":"One flag","site":"Yard","scheduled_at":null,"exception_reason":null,"can_release_billing":1},{"id":"job4","version":5,"status":"completed","technician_id":"tech4","issue":"Bool flag","site":"Port","scheduled_at":null,"exception_reason":null,"can_release_billing":true}]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_jobs()).expect("page");
    assert_eq!(page.items.len(), 4);
    assert!(!page.items[0].can_release_billing);
    assert!(!page.items[1].can_release_billing);
    assert!(page.items[2].can_release_billing);
    assert!(page.items[3].can_release_billing);
}

#[test]
fn http_exception_detail_actor_and_resolver() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"awaiting_review","source_id":"job1","version":4,"owner_id":"user1","policy_id":"pol1","resolved_by":"user2"},"source":{"kind":"field_service_order","id":"job1"},"history":[],"canWrite":true,"canReview":true,"actorId":"user2"},"context":{}}"#,
    );
    let port = http(rec);
    let detail = run(port.get_exception_detail("exc1"))
        .expect("detail")
        .expect("some detail");
    assert_eq!(detail.actor_id.as_deref(), Some("user2"));
    assert_eq!(detail.exception.resolved_by.as_deref(), Some("user2"));
    assert_eq!(detail.owner_id.as_deref(), Some("user1"));
}

#[test]
fn http_list_exceptions_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2}],"actorId":"u1","canWrite":true,"canReview":false,"summary":{"active":1,"awaitingReview":0,"escalated":0,"overdue":0,"byArea":{}}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_exceptions()).expect("page");
    assert_eq!(page.items.len(), 1);
    let exc = &page.items[0];
    assert_eq!(exc.title, "Visit overdue");
    assert_eq!(exc.priority, "high");
    assert_eq!(exc.source_id, "job1");
    assert_eq!(exc.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations"
    );
}

#[test]
fn http_get_job_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"order":{"id":"job1","version":3,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_job("job1")).expect("job");
    let job = got.expect("some job");
    assert_eq!(job.issue, "Compressor fault");
    assert_eq!(job.technician, "tech1");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
}

#[test]
fn http_get_exception_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2,"owner_id":"user1","policy_id":"pol1"},"source":{"kind":"field_service_order","id":"job1"},"history":[],"canWrite":true,"canReview":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_exception("exc1")).expect("exception");
    let exc = got.expect("some exception");
    assert_eq!(exc.title, "Visit overdue");
    assert_eq!(exc.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/exc1"
    );
}

#[test]
fn http_unauthenticated_and_forbidden_map_to_errors() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_jobs()).expect_err("must be unauthorized");
    assert_eq!(err, ServiceError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_exception("exc1")).expect_err("must be forbidden");
    assert_eq!(err, ServiceError::Forbidden);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Service order not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_job("job9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"OPERATIONS_EXCEPTION_NOT_FOUND","message":"Exception not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_exception("exc9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_exceptions()).expect_err("list 404 must fail");
    assert_eq!(err, ServiceError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_exceptions()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ServiceError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"FIELD_SERVICE_READ_UNAVAILABLE","message":"The Service workspace could not be read."}}"#,
    ));
    let err = run(port.list_jobs()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ServiceError::Unavailable("The Service workspace could not be read.".to_owned())
    );
}

#[test]
fn http_generic_404_detail_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_job("job9")).expect_err("generic 404 must fail"),
        ServiceError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Service order not found in this scope."}}"#,
    ));
    assert_eq!(
        run(port.get_exception("exc9")).expect_err("foreign code must fail"),
        ServiceError::NotFound
    );
    let port = http(Rec::new(404, r#"{"error":{"message":"gone"}}"#));
    assert_eq!(
        run(port.get_exception("exc9")).expect_err("codeless 404 must fail"),
        ServiceError::NotFound
    );
}

#[test]
fn http_denied_and_invalid_details_stay_errors() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"denied"}}"#,
    ));
    assert_eq!(
        run(port.get_job("job1")).expect_err("denied job must fail"),
        ServiceError::Forbidden
    );
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"FIELD_SERVICE_WORKSPACE_DETAIL_INVALID","message":"bad request"}}"#,
    ));
    assert_eq!(
        run(port.get_exception("exc1")).expect_err("invalid exception must fail"),
        ServiceError::Invalid("bad request".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_job("job1")).expect_err("transport must fail"),
        ServiceError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_jobs()).expect_err("denied list must fail"),
        ServiceError::Forbidden
    );
}

#[test]
fn http_list_jobs_malformed_is_unavailable() {
    let job = r#"{"id":"job1","version":3,"status":"open","technician_id":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}"#;
    let cases = [
        r#"{"data":{}}"#.to_owned(),
        r#"{"data":{"items":[]}}"#.to_owned(),
        r#"{"data":{"orders":{}}}"#.to_owned(),
        r#"{"data":[]}"#.to_owned(),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":3,"state":"open","technician_id":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":3,"status":"open","technicianId":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":3,"status":"open","technician_id":"tech1","scheduledAt":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":3,"status":"open","technician_id":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exceptionReason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":"3","status":"open","technician_id":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"","version":3,"status":"open","technician_id":"tech1","scheduled_at":1700003600000,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{{"id":"job1","version":3,"status":"open","technician_id":"tech1","scheduled_at":"soon","issue":"Compressor fault","site":"Plant 2","exception_reason":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"orders":[{job},{{"id":"job2","version":1,"status":"open","technician_id":"tech2","scheduled_at":null,"site":"Depot","exception_reason":null}}]}}}}"#
        ),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        let err = run(port.list_jobs()).expect_err("malformed job list must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_list_exceptions_malformed_is_unavailable() {
    let cases = [
        r#"{"data":{}}"#,
        r#"{"data":{"items":[]}}"#,
        r#"{"data":{"exceptions":{}}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","state":"open","source_id":"job1","version":2}]}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","sourceId":"job1","version":2}]}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2}]}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2}]}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1"}]}}"#,
        r#"{"data":{"exceptions":[{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":7,"status":"open","source_id":"job1","version":2}]}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        let err = run(port.list_exceptions()).expect_err("malformed exception list must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_get_job_malformed_is_unavailable() {
    let order = r#"{"id":"job1","version":3,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null}"#;
    let tail = r#""spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null"#;
    let cases = [
        r#"{"data":{}}"#.to_owned(),
        format!(
            r#"{{"data":{{"order":{{"id":"other","version":3,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null}},{tail}}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{order},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{order},"spares":{{"stock":[]}},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{order},"spares":{{"stock":[],"lots":[]}},"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{order},"spares":{{"stock":[],"lots":[]}},"parts":[],"consumptions":[],"history":[],"billing":null}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{order},"spares":{{"stock":[],"lots":[]}},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":"none"}}}}"#
        ),
        format!(
            r#"{{"data":{{"order":{{"id":"job1","version":3,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000}},{tail}}}}}"#
        ),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        let err = run(port.get_job("job1")).expect_err("malformed job detail must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_get_exception_malformed_is_unavailable() {
    let row = r#"{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2,"owner_id":"user1","policy_id":"pol1"}"#;
    let cases = [
        r#"{"data":{}}"#.to_owned(),
        format!(
            r#"{{"data":{{"row":{{"id":"other","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2,"owner_id":"user1","policy_id":"pol1"}},"history":[],"source":{{"kind":"field_service_order","id":"job1"}},"canWrite":true,"canReview":false}}}}"#
        ),
        format!(
            r#"{{"data":{{"row":{row},"source":{{"kind":"field_service_order","id":"job1"}},"canWrite":true,"canReview":false}}}}"#
        ),
        format!(r#"{{"data":{{"row":{row},"history":[],"canWrite":true,"canReview":false}}}}"#),
        format!(
            r#"{{"data":{{"row":{row},"history":[],"source":{{"kind":"field_service_order","id":"job1"}},"canReview":false}}}}"#
        ),
        format!(
            r#"{{"data":{{"row":{row},"history":[],"source":{{"kind":"field_service_order","id":"job1"}},"canWrite":"yes","canReview":false}}}}"#
        ),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        let err =
            run(port.get_exception("exc1")).expect_err("malformed exception detail must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpServicePort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_jobs()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        ServiceError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_job("")).expect_err("empty id must fail");
    assert_eq!(err, ServiceError::Invalid("job id is required".to_owned()));
    let err = run(port.get_exception("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ServiceError::Invalid("exception id is required".to_owned())
    );
}

#[test]
fn mock_detail_roster_and_open_context_derive_from_records() {
    let mock = Mock::sample();
    let detail = run(mock.get_job_detail("job1"))
        .expect("job detail")
        .expect("some detail");
    assert_eq!(detail.job.id, "job1");
    assert_eq!(detail.job.version, 3);
    assert_eq!(
        run(mock.get_job_detail("gone")).expect("missing detail"),
        None
    );
    let exc = run(mock.get_exception_detail("exc1"))
        .expect("exception detail")
        .expect("some detail");
    assert_eq!(exc.exception.source_id, "job1");
    assert_eq!(exc.source["kind"], "field_service_order");
    assert_eq!(
        run(mock.get_exception_detail("gone")).expect("missing detail"),
        None
    );
    let roster = run(mock.dispatch_roster()).expect("roster");
    assert!(roster.can_write);
    assert_eq!(roster.people.len(), 1);
    assert_eq!(roster.people[0].name, "Tech One");
    let ctx = run(mock.open_context()).expect("open context");
    assert!(ctx.can_write);
    assert_eq!(ctx.policies.len(), 1);
    assert_eq!(ctx.policies[0].id, "pol1");
    assert_eq!(ctx.people.len(), 1);
}

#[test]
fn mock_reserve_part_uses_detail_stock_and_role_gate() {
    let mock = Mock::sample();
    let detail = run(mock.get_job_detail("job1"))
        .expect("job detail")
        .expect("some detail");
    assert!(detail.can_use_parts);
    assert!(reserve_open(&detail.job, detail.can_use_parts));
    let stock = vec![serde_json::json!({
        "warehouse_id": "wh1",
        "warehouse_name": "Main",
        "product_id": "p1",
        "sku": "VLV-1",
        "product_name": "Valve",
        "unit": "pcs",
        "tracking_mode": "none",
        "available_milli": 2500
    })];
    let choices = spare_choices(&stock);
    assert_eq!(choices.len(), 1);
    assert!(reserve_draft_ok(
        choices.first(),
        "2.5",
        "2030-01-01T09:00:00",
        "Needed for repair"
    ));
    let milli = quantity_milli_of("2.5").expect("milli");
    let reservation = run(mock.reserve_part(
        &detail.job.id,
        detail.job.version,
        &choices[0].warehouse_id,
        &choices[0].product_id,
        milli,
        1_800_000_000_000,
        "Needed for repair",
        "k1",
    ))
    .expect("reservation");
    assert_eq!(reservation.id, "field-part-k1");
    assert_eq!(reservation.order_id, "job1");
    assert_eq!(reservation.warehouse_id, "wh1");
    assert_eq!(reservation.product_id, "p1");
    assert_eq!(reservation.quantity_milli, 2500);
    assert_eq!(reservation.consumed_milli, 0);
    let mut denied = Mock::sample();
    denied.fail = Some(ServiceError::Forbidden);
    let err = run(denied.reserve_part(
        "job1",
        3,
        "wh1",
        "p1",
        1000,
        1_800_000_000_000,
        "Needed for repair",
        "k2",
    ))
    .expect_err("denied reserve");
    assert_eq!(err, ServiceError::Forbidden);
}

#[test]
fn http_get_job_detail_full_fidelity() {
    let rec = Rec::new(
        200,
        r#"{"data":{"order":{"id":"job1","version":4,"status":"in_visit","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[{"id":"stock1","product_name":"Valve","available_milli":42000}],"lots":[{"id":"lot1","lot_code":"L7"}]},"parts":[{"id":"part1","product_name":"Gasket","quantity_milli":2000}],"consumptions":[{"id":"cons1","invoice_id":"inv1"}],"history":[{"id":"hist1","action":"schedule","version":2}],"canEditVisitFiles":true,"billing":{"id":"bill1","status":"open"}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let detail = run(port.get_job_detail("job1"))
        .expect("job detail")
        .expect("some detail");
    assert_eq!(detail.job.id, "job1");
    assert_eq!(detail.job.version, 4);
    assert_eq!(detail.job.status, "in_visit");
    assert!(detail.can_edit_visit_files);
    assert_eq!(detail.parts.len(), 1);
    assert_eq!(detail.parts[0]["product_name"], "Gasket");
    assert_eq!(detail.consumptions.len(), 1);
    assert_eq!(detail.consumptions[0]["invoice_id"], "inv1");
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.history[0]["action"], "schedule");
    assert_eq!(detail.stock.len(), 1);
    assert_eq!(detail.stock[0]["available_milli"], 42000);
    assert_eq!(detail.lots.len(), 1);
    assert_eq!(detail.lots[0]["lot_code"], "L7");
    let billing = detail.billing.expect("billing");
    assert_eq!(billing["id"], "bill1");
    assert_eq!(billing["status"], "open");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_exception_detail_full_fidelity() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"acknowledged","source_id":"job1","version":3,"owner_id":"user1","policy_id":"pol1"},"history":[{"id":"hist1","action":"acknowledge","version":2}],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault"},"canWrite":true,"canReview":true,"actorId":"user1"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let detail = run(port.get_exception_detail("exc1"))
        .expect("exception detail")
        .expect("some detail");
    assert_eq!(detail.exception.id, "exc1");
    assert_eq!(detail.exception.status, "acknowledged");
    assert_eq!(detail.exception.version, 3);
    assert_eq!(detail.owner_id.as_deref(), Some("user1"));
    assert_eq!(detail.policy_id.as_deref(), Some("pol1"));
    assert_eq!(detail.actor_id.as_deref(), Some("user1"));
    assert!(detail.can_write);
    assert!(detail.can_review);
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.history[0]["action"], "acknowledge");
    assert_eq!(detail.source["title"], "Compressor fault");
    assert_eq!(detail.source["kind"], "field_service_order");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/exc1"
    );
}

#[test]
fn http_dispatch_roster_from_workspace() {
    let rec = Rec::new(
        200,
        r#"{"data":{"people":[{"id":"tech1","name":"Tech One"},{"id":"user1","name":"User One"}],"canWrite":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    let roster = run(port.dispatch_roster()).expect("roster");
    assert!(roster.can_write);
    assert_eq!(roster.people.len(), 2);
    assert_eq!(roster.people[0].id, "tech1");
    assert_eq!(roster.people[1].name, "User One");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
    );
}

#[test]
fn http_open_context_filters_to_published_field_policies() {
    let rec = Rec::new(
        200,
        r#"{"data":{"exceptions":[],"policies":[{"id":"pol1","name":"Field response","area":"field","version":2,"status":"published","source_kinds_json":"[\"field_service_order\"]"},{"id":"pol2","name":"Draft rule","area":"field","version":1,"status":"draft","source_kinds_json":"[\"field_service_order\"]"}],"people":[{"id":"user1","name":"User One"}],"canWrite":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    let ctx = run(port.open_context()).expect("open context");
    assert!(ctx.can_write);
    assert_eq!(ctx.policies.len(), 1);
    assert_eq!(ctx.policies[0].id, "pol1");
    assert_eq!(ctx.policies[0].version, 2);
    assert_eq!(ctx.people.len(), 1);
    assert_eq!(ctx.people[0].name, "User One");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations"
    );
}

#[test]
fn http_detail_reads_preserve_not_found_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Service order not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_job_detail("job9")).expect("read"), None);
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"OPERATIONS_EXCEPTION_NOT_FOUND","message":"Exception not found in this scope."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_job_detail("exc9")).expect_err("foreign code must fail"),
        ServiceError::NotFound
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/exc9/detail"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"OPERATIONS_EXCEPTION_NOT_FOUND","message":"Exception not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_exception_detail("exc9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Service order not found in this scope."}}"#,
    ));
    assert_eq!(
        run(port.get_exception_detail("job9")).expect_err("foreign code must fail"),
        ServiceError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_job_detail("job9")).expect_err("generic 404 must fail"),
        ServiceError::NotFound
    );
    let port = http(Rec::new(404, r#"{"error":{"message":"gone"}}"#));
    assert_eq!(
        run(port.get_exception_detail("exc9")).expect_err("codeless 404 must fail"),
        ServiceError::NotFound
    );
}

#[test]
fn http_detail_reads_map_transport_and_denied_errors() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_job_detail("job1")).expect_err("transport must fail"),
        ServiceError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_exception_detail("exc1")).expect_err("transport must fail"),
        ServiceError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations/exc1"
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"denied"}}"#,
    ));
    assert_eq!(
        run(port.get_job_detail("job1")).expect_err("denied detail must fail"),
        ServiceError::Forbidden
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"OPERATIONS_READ_UNAVAILABLE","message":"The operations workspace could not be read."}}"#,
    ));
    assert_eq!(
        run(port.get_exception_detail("exc1")).expect_err("server error must fail"),
        ServiceError::Unavailable("The operations workspace could not be read.".to_owned())
    );
}

#[test]
fn http_workspace_reads_map_transport_denied_and_not_found() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.dispatch_roster()).expect_err("transport must fail"),
        ServiceError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
    );
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.open_context()).expect_err("transport must fail"),
        ServiceError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations"
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.dispatch_roster()).expect_err("denied roster must fail"),
        ServiceError::Unauthorized
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.open_context()).expect_err("denied context must fail"),
        ServiceError::Unauthorized
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.dispatch_roster()).expect_err("missing workspace must fail"),
        ServiceError::NotFound
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"FIELD_SERVICE_READ_UNAVAILABLE","message":"The Service workspace could not be read."}}"#,
    ));
    assert_eq!(
        run(port.open_context()).expect_err("server error must fail"),
        ServiceError::Unavailable("The Service workspace could not be read.".to_owned())
    );
}

#[test]
fn http_open_context_malformed_is_unavailable() {
    let cases = [
        r#"{"data":{"people":[],"canWrite":true}}"#,
        r#"{"data":{"policies":[],"canWrite":true}}"#,
        r#"{"data":{"policies":[],"people":[]}}"#,
        r#"{"data":{"policies":[{"id":"pol1","name":"Field response","area":"field","version":2,"status":"published","source_kinds_json":"[\"invoice\"]"}],"people":[],"canWrite":true}}"#,
        r#"{"data":{"policies":[],"people":[{"id":"user1"}],"canWrite":true}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        let err = run(port.open_context()).expect_err("malformed context must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[test]
fn http_detail_empty_id_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_job_detail("")).expect_err("empty job id must fail"),
        ServiceError::Invalid("job id is required".to_owned())
    );
    assert_eq!(
        run(port.get_exception_detail("")).expect_err("empty exception id must fail"),
        ServiceError::Invalid("exception id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[derive(Clone)]
struct Map {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    by: Arc<HashMap<String, (u16, String)>>,
    down: Arc<Option<String>>,
}

impl Map {
    fn new(pairs: &[(&str, u16, &str)]) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            by: Arc::new(
                pairs
                    .iter()
                    .map(|(url, status, body)| ((*url).to_owned(), (*status, (*body).to_owned())))
                    .collect(),
            ),
            down: Arc::new(None),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            by: Arc::new(HashMap::new()),
            down: Arc::new(Some(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Map {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        if let Some(message) = self.down.as_ref() {
            return Err(message.clone());
        }
        match self.by.get(url) {
            Some((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            None => Ok(TransportResponse {
                status: 404,
                body: r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.to_owned(),
            }),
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

fn http_map(map: Map) -> HttpServicePort<Map> {
    HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        map,
    )
    .with_context(ctx())
}

fn api(suffix: &str) -> String {
    format!("http://127.0.0.1:4100/api/v1/holdings/acme/field-service{suffix}")
}

const JOB_DETAIL: &str = r#"{"data":{"order":{"id":"job1","version":3,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null},"context":{}}"#;
const JOB_LIST: &str = r#"{"data":{"orders":[{"id":"job-other","version":1,"status":"open","technician_id":"tech9","scheduled_at":null,"issue":"یخچال خراب","site":"Depot","exception_reason":null}]},"context":{}}"#;
const EXC_DETAIL: &str = r#"{"data":{"row":{"id":"exc1","title":"Visit overdue","issue":"No visit recorded","area":"field_service","priority":"high","status":"open","source_id":"job1","version":2,"owner_id":"user1","policy_id":"pol1"},"history":[],"source":{"kind":"field_service_order","id":"job1"},"canWrite":true,"canReview":false},"context":{}}"#;
const EXC_LIST: &str = r#"{"data":{"exceptions":[{"id":"exc-other","title":"Other visit","issue":"Other issue","area":"field_service","priority":"normal","status":"open","source_id":"job9","version":1}],"actorId":"user1"},"context":{}}"#;

fn job_read(port: &HttpServicePort<Map>, detail: bool) -> Result<Option<String>, ServiceError> {
    if detail {
        run(port.get_job_detail("job1")).map(|found| found.map(|item| item.job.id))
    } else {
        run(port.get_job("job1")).map(|found| found.map(|item| item.id))
    }
}

fn exc_read(port: &HttpServicePort<Map>, detail: bool) -> Result<Option<String>, ServiceError> {
    if detail {
        run(port.get_exception_detail("exc1")).map(|found| found.map(|item| item.exception.id))
    } else {
        run(port.get_exception("exc1")).map(|found| found.map(|item| item.id))
    }
}

#[test]
fn http_by_id_job_detail_is_not_bounded_list() {
    let detail_url = api("/orders/job1/detail");
    let list_url = api("/workspace");
    let map = Map::new(&[
        (list_url.as_str(), 200, JOB_LIST),
        (detail_url.as_str(), 200, JOB_DETAIL),
    ]);
    let port = http_map(map.clone());
    let page = run(port.list_jobs()).expect("job page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "job-other");
    let detail = run(port.get_job_detail("job1"))
        .expect("job detail read")
        .expect("some detail");
    assert_eq!(detail.job.id, "job1");
    assert_eq!(detail.job.issue, "Compressor fault");
    let calls = map.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, list_url);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(calls[1].1, detail_url);
    for detail in [true, false] {
        let solo = Map::new(&[(detail_url.as_str(), 200, JOB_DETAIL)]);
        let port = http_map(solo.clone());
        assert_eq!(
            job_read(&port, detail).expect("solo by-id read"),
            Some("job1".to_owned())
        );
        let calls = solo.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[0].1, detail_url);
    }
}

#[test]
fn http_by_id_exception_detail_is_not_bounded_list() {
    let detail_url = api("/operations/exc1");
    let list_url = api("/operations");
    let map = Map::new(&[
        (list_url.as_str(), 200, EXC_LIST),
        (detail_url.as_str(), 200, EXC_DETAIL),
    ]);
    let port = http_map(map.clone());
    let page = run(port.list_exceptions()).expect("exception page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "exc-other");
    let detail = run(port.get_exception_detail("exc1"))
        .expect("exception detail read")
        .expect("some detail");
    assert_eq!(detail.exception.id, "exc1");
    assert_eq!(detail.owner_id.as_deref(), Some("user1"));
    assert_eq!(detail.policy_id.as_deref(), Some("pol1"));
    assert_eq!(detail.actor_id.as_deref(), Some("user1"));
    let calls = map.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].1, list_url);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(calls[1].1, detail_url);
    assert_eq!(calls[2].0, "GET");
    assert_eq!(calls[2].1, list_url);
    for detail in [true, false] {
        let solo = Map::new(&[(detail_url.as_str(), 200, EXC_DETAIL)]);
        let port = http_map(solo.clone());
        assert_eq!(
            exc_read(&port, detail).expect("solo by-id read"),
            Some("exc1".to_owned())
        );
        let calls = solo.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[0].1, detail_url);
        assert_eq!(calls[1].0, "GET");
        assert_eq!(calls[1].1, list_url);
    }
}

#[test]
fn http_by_id_reads_preserve_not_found_denied_and_transport() {
    let job_url = api("/orders/job1/detail");
    let job_not_found = r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Service order not found in this scope."}}"#;
    let exc_not_found = r#"{"error":{"code":"OPERATIONS_EXCEPTION_NOT_FOUND","message":"Exception not found in this scope."}}"#;
    let generic = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    let denied = r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#;
    for detail in [true, false] {
        let map = Map::new(&[(job_url.as_str(), 404, job_not_found)]);
        let port = http_map(map.clone());
        assert_eq!(job_read(&port, detail).expect("job not found read"), None);
        let calls = map.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, job_url);
        let map = Map::new(&[(job_url.as_str(), 404, generic)]);
        let port = http_map(map.clone());
        assert_eq!(
            job_read(&port, detail).expect_err("generic job 404 must fail"),
            ServiceError::NotFound
        );
        assert_eq!(map.calls().len(), 1);
        assert_eq!(map.calls()[0].1, job_url);
        let map = Map::new(&[(job_url.as_str(), 404, exc_not_found)]);
        let port = http_map(map.clone());
        assert_eq!(
            job_read(&port, detail).expect_err("foreign job code must fail"),
            ServiceError::NotFound
        );
        assert_eq!(map.calls().len(), 1);
        let map = Map::new(&[(job_url.as_str(), 403, denied)]);
        let port = http_map(map.clone());
        assert_eq!(
            job_read(&port, detail).expect_err("denied job read must fail"),
            ServiceError::Forbidden
        );
        assert_eq!(map.calls().len(), 1);
        assert_eq!(map.calls()[0].1, job_url);
        let map = Map::down("connection refused");
        let port = http_map(map.clone());
        assert_eq!(
            job_read(&port, detail).expect_err("transport job read must fail"),
            ServiceError::Unavailable("connection refused".to_owned())
        );
        let calls = map.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, job_url);
    }
    let exc_url = api("/operations/exc1");
    for detail in [true, false] {
        let map = Map::new(&[(exc_url.as_str(), 404, exc_not_found)]);
        let port = http_map(map.clone());
        assert_eq!(
            exc_read(&port, detail).expect("exception not found read"),
            None
        );
        let calls = map.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, exc_url);
        let map = Map::new(&[(exc_url.as_str(), 404, generic)]);
        let port = http_map(map.clone());
        assert_eq!(
            exc_read(&port, detail).expect_err("generic exception 404 must fail"),
            ServiceError::NotFound
        );
        assert_eq!(map.calls().len(), 1);
        assert_eq!(map.calls()[0].1, exc_url);
        let map = Map::new(&[(exc_url.as_str(), 404, job_not_found)]);
        let port = http_map(map.clone());
        assert_eq!(
            exc_read(&port, detail).expect_err("foreign exception code must fail"),
            ServiceError::NotFound
        );
        assert_eq!(map.calls().len(), 1);
        let map = Map::new(&[(exc_url.as_str(), 403, denied)]);
        let port = http_map(map.clone());
        assert_eq!(
            exc_read(&port, detail).expect_err("denied exception read must fail"),
            ServiceError::Forbidden
        );
        assert_eq!(map.calls().len(), 1);
        assert_eq!(map.calls()[0].1, exc_url);
        let map = Map::down("connection refused");
        let port = http_map(map.clone());
        assert_eq!(
            exc_read(&port, detail).expect_err("transport exception read must fail"),
            ServiceError::Unavailable("connection refused".to_owned())
        );
        let calls = map.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, exc_url);
    }
}

#[test]
fn http_get_exception_missing_owner_or_policy_is_unavailable() {
    let cases = [
        EXC_DETAIL.replace(",\"owner_id\":\"user1\"", ""),
        EXC_DETAIL.replace(",\"policy_id\":\"pol1\"", ""),
        EXC_DETAIL.replace("\"owner_id\":\"user1\"", "\"owner_id\":null"),
        EXC_DETAIL.replace("\"policy_id\":\"pol1\"", "\"policy_id\":null"),
        EXC_DETAIL.replace("\"owner_id\":\"user1\"", "\"owner_id\":\"\""),
        EXC_DETAIL.replace("\"policy_id\":\"pol1\"", "\"policy_id\":7"),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        let err = run(port.get_exception_detail("exc1"))
            .expect_err("malformed exception detail must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
        let port = http(Rec::new(200, &body));
        let err = run(port.get_exception("exc1")).expect_err("malformed exception must fail");
        assert!(
            matches!(err, ServiceError::Unavailable(_)),
            "{body} gave {err:?}"
        );
    }
}

#[derive(Clone)]
struct Seq {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    replies: Arc<Mutex<Vec<(u16, String)>>>,
}

impl Seq {
    fn new(replies: &[(u16, &str)]) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(
                replies
                    .iter()
                    .map(|(status, body)| (*status, (*body).to_owned()))
                    .collect(),
            )),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }

    fn next(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            method.to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        let mut queue = self.replies.lock().expect("replies lock");
        match queue.first() {
            Some((status, reply)) => {
                let out = TransportResponse {
                    status: *status,
                    body: reply.clone(),
                };
                queue.remove(0);
                Ok(out)
            }
            None => Err("no reply queued".to_owned()),
        }
    }
}

impl Transport for Seq {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<TransportResponse, String> {
        self.next("GET", url, headers, "")
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.next("POST", url, headers, body)
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.next("PATCH", url, headers, body)
    }
}

#[test]
fn standalone_no_context_sends_no_context_headers() {
    let rec = Rec::new(
        200,
        r#"{"data":{"orders":[{"id":"job1","version":3,"status":"open","technician_id":"tech1","created_by":"u1","updated_at":1700000000000,"scheduled_at":1700003600000,"technician_eligible":1,"can_review":0,"can_work":1,"can_release_billing":0,"issue":"Compressor fault","site":"Plant 2","exception_reason":null}]},"context":{}}"#,
    );
    let port = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("cookie".to_owned(), "session=abc".to_owned()),
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale-co".to_owned(),
            ),
            (
                "x-erpx-context-assignment".to_owned(),
                "stale-asg".to_owned(),
            ),
            ("x-erpx-context-revision".to_owned(), "99".to_owned()),
            (
                "x-erpx-context-assignment-version".to_owned(),
                "99".to_owned(),
            ),
            (
                "x-erpx-workspace-branch".to_owned(),
                "stale-branch".to_owned(),
            ),
            (
                "x-erpx-workspace-department".to_owned(),
                "stale-dept".to_owned(),
            ),
        ],
        rec.clone(),
    );
    let page = run(port.list_jobs()).expect("page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].issue, "Compressor fault");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
    );
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=abc"));
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    for name in [
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
    ] {
        assert_eq!(
            header(&calls[0].2, name),
            None,
            "{name} must not be sent without a context"
        );
    }
}

#[test]
fn empty_slug_fails_closed_without_transport() {
    let rec = Rec::new(200, "{}");
    let port = HttpServicePort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    assert!(matches!(
        run(port.list_jobs()).expect_err("list must fail"),
        ServiceError::Invalid(_)
    ));
    assert!(matches!(
        run(port.get_job("job1")).expect_err("read must fail"),
        ServiceError::Invalid(_)
    ));
    assert!(matches!(
        run(port.visit_action(
            "job1",
            DispatchAction::Dispatch,
            1,
            None,
            None,
            "Ready now",
            "key-1",
        ))
        .expect_err("post must fail"),
        ServiceError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn context_department_without_branch_headers() {
    let rec = Rec::new(
        200,
        r#"{"data":{"agreements":[],"orders":[],"customers":[],"assets":[],"tickets":[],"people":[],"nodes":[],"referenceScope":{},"workspaceKey":"k","canWrite":true,"canCreateAgreement":false,"canCreateOrder":false,"canUseParts":false,"canUseAssetReferences":false},"context":{}}"#,
    );
    let context = Context::new(
        "co1",
        "asg1",
        7,
        3,
        None,
        Some("field_ops".to_owned()),
    )
    .expect("context");
    let port =
        HttpServicePort::new("http://127.0.0.1:4100", "acme", vec![], rec.clone())
            .with_context(context);
    let page = run(port.list_jobs()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), None);
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("field_ops")
    );
}

#[test]
fn window_contexts_stay_independent() {
    let body = r#"{"data":{"agreements":[],"orders":[],"customers":[],"assets":[],"tickets":[],"people":[],"nodes":[],"referenceScope":{},"workspaceKey":"k","canWrite":true,"canCreateAgreement":false,"canCreateOrder":false,"canUseParts":false,"canUseAssetReferences":false},"context":{}}"#;
    let rec_a = Rec::new(200, body);
    let rec_b = Rec::new(200, body);
    let port_a = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![],
        rec_a.clone(),
    )
    .with_context(
        Context::new(
            "co-a",
            "asg-a",
            1,
            1,
            Some("bkk".to_owned()),
            None,
        )
        .expect("context a"),
    );
    let port_b = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![],
        rec_b.clone(),
    )
    .with_context(
        Context::new(
            "co-b",
            "asg-b",
            2,
            5,
            Some("cnx".to_owned()),
            Some("field_ops".to_owned()),
        )
        .expect("context b"),
    );
    run(port_a.list_jobs()).expect("page a");
    run(port_b.list_jobs()).expect("page b");
    let calls_a = rec_a.calls();
    let calls_b = rec_b.calls();
    assert_eq!(calls_a.len(), 1);
    assert_eq!(calls_b.len(), 1);
    assert_eq!(
        calls_a[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
    );
    assert_eq!(
        calls_b[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/field-service/workspace"
    );
    assert_eq!(header(&calls_a[0].2, "x-erpx-context-company"), Some("co-a"));
    assert_eq!(
        header(&calls_a[0].2, "x-erpx-workspace-branch"),
        Some("bkk")
    );
    assert_eq!(header(&calls_a[0].2, "x-erpx-workspace-department"), None);
    assert_eq!(header(&calls_b[0].2, "x-erpx-context-company"), Some("co-b"));
    assert_eq!(header(&calls_b[0].2, "x-erpx-context-revision"), Some("2"));
    assert_eq!(
        header(&calls_b[0].2, "x-erpx-context-assignment-version"),
        Some("5")
    );
    assert_eq!(
        header(&calls_b[0].2, "x-erpx-workspace-branch"),
        Some("cnx")
    );
    assert_eq!(
        header(&calls_b[0].2, "x-erpx-workspace-department"),
        Some("field_ops")
    );
}

#[test]
fn post_carries_context_headers_and_idempotency_key() {
    let seq = Seq::new(&[
        (200, r#"{"data":{},"context":{}}"#),
        (
            200,
            r#"{"data":{"order":{"id":"job1","version":4,"status":"dispatched","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null},"context":{}}"#,
        ),
    ]);
    let context = Context::new(
        "co1",
        "asg1",
        7,
        3,
        Some("bkk".to_owned()),
        Some("field_ops".to_owned()),
    )
    .expect("context");
    let port = HttpServicePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-context-company".to_owned(), "stale".to_owned())],
        seq.clone(),
    )
    .with_context(context);
    let job = run(port.visit_action(
        "job1",
        DispatchAction::Dispatch,
        3,
        None,
        None,
        "Ready now",
        "key-9",
    ))
    .expect("job");
    assert_eq!(job.status, "dispatched");
    assert_eq!(job.version, 4);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-branch"),
        Some("bkk")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("field_ops")
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-9"));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
    );
}

fn job_with_status(status: &str) -> Job {
    Job {
        id: "job1".to_owned(),
        issue: "Compressor fault".to_owned(),
        site: "Plant 2".to_owned(),
        status: status.to_owned(),
        technician: "tech1".to_owned(),
        scheduled_at: None,
        version: 1,
        exception_reason: String::new(),
        can_work: true,
        can_release_billing: false,
    }
}

#[test]
fn role_gated_action_sets_follow_status_and_rights() {
    assert_eq!(
        actions_for(&job_with_status("open")),
        vec![DispatchAction::Schedule]
    );
    assert_eq!(
        actions_for(&job_with_status("scheduled")),
        vec![DispatchAction::Schedule, DispatchAction::Dispatch]
    );
    assert_eq!(
        actions_for(&job_with_status("dispatched")),
        vec![DispatchAction::Start]
    );
    assert!(actions_for(&job_with_status("in_visit")).is_empty());
    assert!(actions_for(&job_with_status("exception")).is_empty());
    let denied = exception_actions_for("awaiting_review", false, None, None, None);
    assert!(!denied.contains(&ExceptionAction::Approve));
    assert!(!denied.contains(&ExceptionAction::Reject));
    let allowed =
        exception_actions_for("awaiting_review", true, Some("u2"), Some("u1"), Some("u3"));
    assert!(allowed.contains(&ExceptionAction::Approve));
    assert!(allowed.contains(&ExceptionAction::Reject));
    let self_review =
        exception_actions_for("awaiting_review", true, Some("u1"), Some("u1"), None);
    assert!(!self_review.contains(&ExceptionAction::Approve));
    assert!(!self_review.contains(&ExceptionAction::Reject));
    let resolver_review = exception_actions_for(
        "awaiting_review",
        true,
        Some("u2"),
        Some("u1"),
        Some("u2"),
    );
    assert!(!resolver_review.contains(&ExceptionAction::Approve));
    assert!(!resolver_review.contains(&ExceptionAction::Reject));
    let stranger = exception_actions_for("open", true, Some("u2"), Some("u1"), None);
    assert!(!stranger.contains(&ExceptionAction::Acknowledge));
    let owner = exception_actions_for("open", true, Some("u1"), Some("u1"), None);
    assert!(owner.contains(&ExceptionAction::Acknowledge));
}

#[test]
fn exception_actions_fail_closed_without_proven_actor_or_independence() {
    assert!(exception_actions_for("open", false, None, Some("u1"), None).is_empty());
    assert!(exception_actions_for("open", true, None, Some("u1"), None).is_empty());
    assert!(exception_actions_for("resolved", true, None, Some("u1"), None).is_empty());
    let unknown_owner =
        exception_actions_for("awaiting_review", true, Some("u2"), None, Some("u3"));
    assert!(!unknown_owner.contains(&ExceptionAction::Approve));
    assert!(!unknown_owner.contains(&ExceptionAction::Reject));
    let unknown_resolver =
        exception_actions_for("awaiting_review", true, Some("u2"), Some("u1"), None);
    assert!(!unknown_resolver.contains(&ExceptionAction::Approve));
    assert!(!unknown_resolver.contains(&ExceptionAction::Reject));
    let proven = exception_actions_for("awaiting_review", true, Some("u2"), Some("u1"), Some("u3"));
    assert!(proven.contains(&ExceptionAction::Approve));
    assert!(proven.contains(&ExceptionAction::Reject));
}

#[test]
fn mock_support_read_then_missing() {
    let mock = Mock::sample();
    let found = run(mock.get_support("t1")).expect("support read");
    assert_eq!(
        found.map(|detail| detail.support.title),
        Some("Gate locked".to_owned())
    );
    let detail = run(mock.get_support("t1")).expect("support read");
    assert!(detail.is_some_and(|value| value.managed_in_field_service));
    assert_eq!(run(mock.get_support("nope")).expect("missing read"), None);
}

#[test]
fn http_support_request_shape_and_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"row":{"id":"t1","company_id":"co1","source_kind":"field_service","title":"Gate locked","issue":"Gate locked on arrival","status":"open","version":2},"history":[{"event":"opened"}],"managedInFieldService":true,"canWork":false,"canManage":false,"canReport":false,"canConfirm":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let detail = run(port.get_support("t1"))
        .expect("support read")
        .expect("some support");
    assert_eq!(detail.support.issue, "Gate locked on arrival");
    assert_eq!(detail.support.version, 2);
    assert!(detail.managed_in_field_service);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/support/t1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_support_not_found_denied_and_foreign_company() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_support("t9")).expect("missing read"), None);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"SUPPORT_SCOPE_REQUIRED","message":"Use the current Company."}}"#,
    ));
    assert_eq!(
        run(port.get_support("t9")).expect_err("denied read must fail"),
        ServiceError::Forbidden
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"row":{"id":"t1","company_id":"co2","source_kind":"general","title":"Gate locked","issue":"Gate locked","status":"open","version":1},"history":[],"managedInFieldService":false,"canWork":false,"canManage":false,"canReport":false,"canConfirm":false},"context":{}}"#,
    ));
    let err = run(port.get_support("t1")).expect_err("foreign company must fail");
    assert!(matches!(err, ServiceError::Unavailable(_)));
}

//! Pin tests for the native Planning package-obligations handler.
//!
//! Census origin: the retained TS `manufacturingPlanningPackageObligations`
//! (adapters/package-obligations.ts) had only its SQL registered in Rust
//! (`package.obligations` plan); the scope gate, revision digest, source-lock
//! executor and owner HTTP ingress were missing. These tests pin the Rust
//! successors against the TS contract.
use erpx_planning_server::public::package_obligations::{
    DenyPlanningPackageObligationsSession, PackageObligationFact, PackageObligationFuture,
    PackageObligationInput, PackageObligationReport, PackageObligationRepository,
    PgPlanningPackageObligationsBackend, PlanningPackageObligationsActor,
    PlanningPackageObligationsBackend, PlanningPackageObligationsFuture,
    PlanningPackageObligationsRequest, PlanningPackageObligationsResponse,
    PlanningPackageObligationsSession, PlanningPackageObligationsState,
    PlanningPackageObligationsTarget, PlanningPackageObligationsTx, build_report,
    obligation_revision, planning_package_obligations_router, read_package_obligations,
    source_required,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, StatusCode, header, serde_json, serve,
};
use std::sync::{Arc, Mutex};

const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";
const COMPANY: &str = "company";

struct StubBackend {
    seen: Arc<Mutex<Vec<(String, String, i64, String, i64)>>>,
}

impl PlanningPackageObligationsBackend for StubBackend {
    fn obligations<'a>(
        &'a self,
        request: PlanningPackageObligationsRequest<'a>,
    ) -> PlanningPackageObligationsFuture<'a, PlanningPackageObligationsResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push((
                request.company_id.to_owned(),
                request.package_id.to_owned(),
                request.package_version,
                request.module_id.to_owned(),
                request.now,
            ));
            Ok(PlanningPackageObligationsResponse {
                data: serde_json::json!({
                    "companyId": request.company_id,
                    "packageId": request.package_id,
                    "moduleId": "planning",
                    "observedAt": request.now,
                    "revision": obligation_revision(request.company_id, request.package_version, &[]),
                    "outstanding": 0,
                }),
                context: serde_json::json!({"userId": "planner"}),
            })
        })
    }
}

fn target(backend: Arc<dyn PlanningPackageObligationsBackend>) -> PlanningPackageObligationsTarget {
    PlanningPackageObligationsTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: ORIGIN.into(),
        company_id: COMPANY.into(),
        backend,
    }
}

#[test]
fn router_configuration_fails_closed() {
    let backend: Arc<dyn PlanningPackageObligationsBackend> = Arc::new(StubBackend {
        seen: Arc::new(Mutex::new(Vec::new())),
    });
    assert!(planning_package_obligations_router(vec![target(backend.clone())]).is_ok());
    assert!(
        planning_package_obligations_router(vec![target(backend.clone()), target(backend.clone())])
            .is_err()
    );
    assert!(
        planning_package_obligations_router(vec![PlanningPackageObligationsTarget {
            company_id: String::new(),
            ..target(backend.clone())
        }])
        .is_err()
    );
    assert!(
        planning_package_obligations_router(vec![PlanningPackageObligationsTarget {
            origin: "http://acme.example.test".into(),
            ..target(backend)
        }])
        .is_err()
    );
}

struct FakeRepository {
    calls: Arc<Mutex<Vec<(String, bool)>>>,
    facts: Vec<PackageObligationFact>,
}

impl PackageObligationRepository for FakeRepository {
    fn facts<'a>(
        &'a mut self,
        company_id: &'a str,
        full: bool,
    ) -> PackageObligationFuture<'a, Vec<PackageObligationFact>> {
        Box::pin(async move {
            self.calls
                .lock()
                .unwrap()
                .push((company_id.to_owned(), full));
            Ok(self.facts.clone())
        })
    }
}

fn input(package_id: &str, module_id: &str) -> PackageObligationInput {
    PackageObligationInput {
        company_id: COMPANY.into(),
        package_id: package_id.into(),
        package_version: 1,
        module_id: module_id.into(),
        now: 99,
    }
}

#[tokio::test]
async fn application_binds_full_selector_and_digests_facts() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let facts = vec![
        PackageObligationFact {
            kind: "scenario".into(),
            id: "s1".into(),
            fact: "{\"id\":\"s1\"}".into(),
        },
        PackageObligationFact {
            kind: "capacity".into(),
            id: "a1".into(),
            fact: "{}".into(),
        },
    ];
    let mut repository = FakeRepository {
        calls: calls.clone(),
        facts: facts.clone(),
    };
    let report = read_package_obligations(&input("manufacturing", "planning"), &mut repository)
        .await
        .expect("report");
    assert_eq!(
        calls.lock().unwrap().clone(),
        vec![(COMPANY.to_string(), true)]
    );
    assert_eq!(report.outstanding, 2);
    assert_eq!(report.observed_at, 99);
    assert_eq!(report.revision, obligation_revision(COMPANY, 1, &facts));

    let mut mrp = FakeRepository {
        calls: calls.clone(),
        facts: Vec::new(),
    };
    let _ = read_package_obligations(&input("manufacturing-mrp", "planning"), &mut mrp)
        .await
        .expect("mrp report");
    assert_eq!(calls.lock().unwrap()[1], (COMPANY.to_string(), false));

    let mut wrong_module = FakeRepository {
        calls: calls.clone(),
        facts: Vec::new(),
    };
    let error = read_package_obligations(&input("manufacturing", "finance"), &mut wrong_module)
        .await
        .unwrap_err();
    assert_eq!(
        error.code,
        "MANUFACTURING_PLANNING_PACKAGE_OBLIGATION_SCOPE_REQUIRED"
    );
    assert_eq!(
        calls.lock().unwrap().len(),
        2,
        "scope gate runs before any read"
    );
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (
        status,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        text.to_ascii_lowercase(),
    )
}

fn post(path: &str, body: &str, company: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nx-erpx-context-company: {company}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn actual_router_serves_the_closed_obligations_request() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let backend = StubBackend { seen: seen.clone() };
    let router = planning_package_obligations_router(vec![target(Arc::new(backend))]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let path = "/api/v1/holdings/acme/planning/package-obligations";
    let body = r#"{"packageId":"manufacturing","packageVersion":1,"now":1800000000000}"#;

    let (status, reply, headers) = http(addr, post(path, body, COMPANY)).await;
    assert_eq!(status, 200);
    assert_eq!(reply["data"]["companyId"], COMPANY);
    assert_eq!(reply["data"]["packageId"], "manufacturing");
    assert_eq!(reply["data"]["moduleId"], "planning");
    assert_eq!(reply["data"]["observedAt"], 1800000000000i64);
    assert_eq!(reply["data"]["outstanding"], 0);
    assert_eq!(reply["data"]["revision"].as_str().unwrap().len(), 64);
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(
        seen.lock().unwrap().clone(),
        vec![(
            COMPANY.to_string(),
            "manufacturing".to_string(),
            1,
            "planning".to_string(),
            1800000000000
        )]
    );

    let (status, reply, _) = http(addr, post(path, body, "foreign")).await;
    assert_eq!(status, 403);
    assert_eq!(
        reply["error"]["code"],
        "PLANNING_PACKAGE_OBLIGATIONS_COMPANY_INVALID"
    );

    let foreign_body =
        r#"{"packageId":"manufacturing","packageVersion":1,"now":1,"companyId":"foreign"}"#;
    let (status, reply, _) = http(addr, post(path, foreign_body, COMPANY)).await;
    assert_eq!(status, 422);
    assert_eq!(
        reply["error"]["code"],
        "PLANNING_PACKAGE_OBLIGATIONS_INVALID"
    );

    let (status, _, _) = http(
        addr,
        format!("GET {path} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert_eq!(status, 405);
    server.abort();
}

struct EmptyRepository;

impl PackageObligationRepository for EmptyRepository {
    fn facts<'a>(
        &'a mut self,
        _company_id: &'a str,
        _full: bool,
    ) -> PackageObligationFuture<'a, Vec<PackageObligationFact>> {
        Box::pin(async move { Ok(Vec::new()) })
    }
}

/// Backend that runs the real use case, so the domain scope gate surfaces
/// through the HTTP seam exactly as the composition backend will.
struct GatedBackend;

impl PlanningPackageObligationsBackend for GatedBackend {
    fn obligations<'a>(
        &'a self,
        request: PlanningPackageObligationsRequest<'a>,
    ) -> PlanningPackageObligationsFuture<'a, PlanningPackageObligationsResponse> {
        Box::pin(async move {
            let input = PackageObligationInput {
                company_id: request.company_id.to_owned(),
                package_id: request.package_id.to_owned(),
                package_version: request.package_version,
                module_id: request.module_id.to_owned(),
                now: request.now,
            };
            let report = read_package_obligations(&input, &mut EmptyRepository).await?;
            Ok(PlanningPackageObligationsResponse {
                data: serde_json::json!({
                    "companyId": report.company_id,
                    "packageId": report.package_id,
                    "moduleId": report.module_id,
                    "observedAt": report.observed_at,
                    "revision": report.revision,
                    "outstanding": report.outstanding,
                }),
                context: serde_json::json!({"userId": "planner"}),
            })
        })
    }
}

struct ErrBackend;

impl PlanningPackageObligationsBackend for ErrBackend {
    fn obligations<'a>(
        &'a self,
        _request: PlanningPackageObligationsRequest<'a>,
    ) -> PlanningPackageObligationsFuture<'a, PlanningPackageObligationsResponse> {
        Box::pin(async move { Err(source_required()) })
    }
}

struct ForeignReportBackend;

impl PlanningPackageObligationsBackend for ForeignReportBackend {
    fn obligations<'a>(
        &'a self,
        request: PlanningPackageObligationsRequest<'a>,
    ) -> PlanningPackageObligationsFuture<'a, PlanningPackageObligationsResponse> {
        Box::pin(async move {
            Ok(PlanningPackageObligationsResponse {
                data: serde_json::json!({
                    "companyId": "foreign",
                    "packageId": request.package_id,
                    "moduleId": "planning",
                    "observedAt": request.now,
                    "revision": obligation_revision("foreign", request.package_version, &[]),
                    "outstanding": 0,
                }),
                context: serde_json::json!({"userId": "planner"}),
            })
        })
    }
}

async fn serve_with(
    backend: Arc<dyn PlanningPackageObligationsBackend>,
) -> (std::net::SocketAddr, tokio::task::AbortHandle) {
    let router = planning_package_obligations_router(vec![target(backend)]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    (addr, server.abort_handle())
}

#[tokio::test]
async fn domain_scope_errors_surface_through_the_router() {
    let (addr, abort) = serve_with(Arc::new(GatedBackend)).await;
    let path = "/api/v1/holdings/acme/planning/package-obligations";
    for body in [
        r#"{"packageId":"finance","packageVersion":1,"now":1}"#,
        r#"{"packageId":"manufacturing","packageVersion":2,"now":1}"#,
        r#"{"packageId":"manufacturing","packageVersion":1,"now":1,"moduleId":"finance"}"#,
    ] {
        let (status, reply, _) = http(addr, post(path, body, COMPANY)).await;
        assert_eq!(status, 422, "{body}");
        assert_eq!(
            reply["error"]["code"], "MANUFACTURING_PLANNING_PACKAGE_OBLIGATION_SCOPE_REQUIRED",
            "{body}"
        );
    }
    let (status, reply, _) = http(
        addr,
        post(
            &format!("{path}?x=1"),
            r#"{"packageId":"manufacturing","packageVersion":1,"now":1}"#,
            COMPANY,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        reply["error"]["code"],
        "PLANNING_PACKAGE_OBLIGATIONS_INVALID"
    );
    abort.abort();
}

#[tokio::test]
async fn backend_failure_and_foreign_report_fail_closed() {
    let path = "/api/v1/holdings/acme/planning/package-obligations";
    let body = r#"{"packageId":"manufacturing","packageVersion":1,"now":1}"#;

    let (addr, abort) = serve_with(Arc::new(ErrBackend)).await;
    let (status, reply, _) = http(addr, post(path, body, COMPANY)).await;
    assert_eq!(status, 503);
    assert_eq!(
        reply["error"]["code"],
        "MANUFACTURING_PLANNING_PACKAGE_OBLIGATION_SOURCE_REQUIRED"
    );
    abort.abort();

    let (addr, abort) = serve_with(Arc::new(ForeignReportBackend)).await;
    let (status, reply, _) = http(addr, post(path, body, COMPANY)).await;
    assert_eq!(status, 422);
    assert_eq!(
        reply["error"]["code"],
        "PLANNING_PACKAGE_OBLIGATIONS_RESPONSE_INVALID"
    );
    abort.abort();
}

struct FailingRepository {
    calls: Arc<Mutex<Vec<(String, bool)>>>,
}

impl PackageObligationRepository for FailingRepository {
    fn facts<'a>(
        &'a mut self,
        company_id: &'a str,
        full: bool,
    ) -> PackageObligationFuture<'a, Vec<PackageObligationFact>> {
        Box::pin(async move {
            self.calls
                .lock()
                .unwrap()
                .push((company_id.to_owned(), full));
            Err(source_required())
        })
    }
}

#[tokio::test]
async fn repository_failure_propagates_after_the_scope_gate() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut repository = FailingRepository {
        calls: calls.clone(),
    };
    let error = read_package_obligations(&input("manufacturing-mrp", "planning"), &mut repository)
        .await
        .unwrap_err();
    assert_eq!(
        error.code,
        "MANUFACTURING_PLANNING_PACKAGE_OBLIGATION_SOURCE_REQUIRED"
    );
    assert_eq!(
        calls.lock().unwrap().clone(),
        vec![(COMPANY.to_string(), false)]
    );
}

fn bare_headers() -> HeaderMap {
    HeaderMap::new()
}

fn full_headers() -> HeaderMap {
    let mut map = HeaderMap::new();
    map.insert(header::HOST, HeaderValue::from_str(HOST).unwrap());
    map.insert(header::ORIGIN, HeaderValue::from_str(ORIGIN).unwrap());
    map.insert(
        HeaderName::from_static("x-erpx-context-company"),
        HeaderValue::from_str(COMPANY).unwrap(),
    );
    map
}

#[tokio::test]
async fn state_fails_closed_without_host_on_duplicate_headers_and_oversized_body() {
    let backend: Arc<dyn PlanningPackageObligationsBackend> = Arc::new(GatedBackend);
    let state = PlanningPackageObligationsState::new(vec![target(backend)]).unwrap();
    let body = br#"{"packageId":"manufacturing","packageVersion":1,"now":1}"#;

    let reply = state.obligations(&bare_headers(), "acme", None, body).await;
    assert_eq!(reply.status(), StatusCode::NOT_FOUND);

    let mut duplicated = full_headers();
    duplicated.append(
        HeaderName::from_static("x-erpx-context-company"),
        HeaderValue::from_str(COMPANY).unwrap(),
    );
    let reply = state.obligations(&duplicated, "acme", None, body).await;
    assert_eq!(reply.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let oversized = vec![b'x'; 8 * 1024 + 1];
    let reply = state
        .obligations(&full_headers(), "acme", None, &oversized)
        .await;
    assert_eq!(reply.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

struct StubSession;

impl PlanningPackageObligationsSession for StubSession {
    fn resolve<'a>(
        &'a self,
        _request: PlanningPackageObligationsRequest<'a>,
    ) -> PlanningPackageObligationsFuture<'a, PlanningPackageObligationsActor> {
        Box::pin(async move {
            Ok(PlanningPackageObligationsActor {
                user_id: "planner".into(),
                company_id: COMPANY.into(),
            })
        })
    }
}

struct StubTx;

impl PlanningPackageObligationsTx for StubTx {
    fn obligations<'a>(
        &'a self,
        input: PackageObligationInput,
    ) -> PlanningPackageObligationsFuture<'a, PackageObligationReport> {
        Box::pin(async move {
            build_report(
                &input,
                &[PackageObligationFact {
                    kind: "scenario".into(),
                    id: "s1".into(),
                    fact: "{}".into(),
                }],
            )
        })
    }
}

struct SourceTx;

impl PlanningPackageObligationsTx for SourceTx {
    fn obligations<'a>(
        &'a self,
        _input: PackageObligationInput,
    ) -> PlanningPackageObligationsFuture<'a, PackageObligationReport> {
        Box::pin(async move { Err(source_required()) })
    }
}

#[tokio::test]
async fn pg_backend_shape_serves_through_the_router_and_fails_closed() {
    let path = "/api/v1/holdings/acme/planning/package-obligations";
    let body = r#"{"packageId":"manufacturing","packageVersion":1,"now":1800000000000}"#;
    let backend = Arc::new(PgPlanningPackageObligationsBackend::with_tx(
        Arc::new(StubTx),
        Arc::new(StubSession),
    ));
    let (addr, abort) = serve_with(backend).await;
    let (status, reply, _) = http(addr, post(path, body, COMPANY)).await;
    assert_eq!(status, 200);
    assert_eq!(reply["data"]["outstanding"], 1);
    assert_eq!(reply["context"]["userId"], "planner");
    let (status, reply, _) = http(
        addr,
        post(path, r#"{"packageId":"finance","packageVersion":1,"now":1}"#, COMPANY),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        reply["error"]["code"],
        "MANUFACTURING_PLANNING_PACKAGE_OBLIGATION_SCOPE_REQUIRED"
    );
    abort.abort();

    let denied = Arc::new(PgPlanningPackageObligationsBackend::with_tx(
        Arc::new(StubTx),
        Arc::new(DenyPlanningPackageObligationsSession),
    ));
    let (addr, abort) = serve_with(denied).await;
    let (status, reply, _) = http(addr, post(path, body, COMPANY)).await;
    assert_eq!(status, 401);
    assert_eq!(
        reply["error"]["code"],
        "PLANNING_PACKAGE_OBLIGATIONS_SESSION_REQUIRED"
    );
    abort.abort();

    let sourced = Arc::new(PgPlanningPackageObligationsBackend::with_tx(
        Arc::new(SourceTx),
        Arc::new(StubSession),
    ));
    let (addr, abort) = serve_with(sourced).await;
    let (status, reply, _) = http(addr, post(path, body, COMPANY)).await;
    assert_eq!(status, 503);
    assert_eq!(
        reply["error"]["code"],
        "MANUFACTURING_PLANNING_PACKAGE_OBLIGATION_SOURCE_REQUIRED"
    );
    abort.abort();
}

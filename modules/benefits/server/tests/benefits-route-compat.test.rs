//! Pin/parity tests for the Benefits route families against the retired
//! Next handler and the retained TS clients.
//!
//! The retired Next `GET .../benefits` dispatched on the query only:
//! `?id=<election>` read the detail and a bare request read the workspace.
//! The dev proxy still routes that query form to the native owner, so the
//! workspace router now owns the same dispatch at the exact path. These
//! tests drive the real owner router over HTTP and pin the dispatch, the
//! `{data,context}` envelope, the `private, no-store` cache header and
//! fail-closed errors. Backends are recording probes; session, scope,
//! purchase and PostgreSQL remain composition responsibilities (SQL:
//! `PgBenefitsWorkspaceRead`).
use erpx_benefits_server::public::command_http::{
    BenefitsCommandHttpBackend, BenefitsCommandHttpFuture, BenefitsCommandHttpRequest,
    BenefitsCommandHttpResponse, BenefitsCommandHttpTarget, BenefitsPlanExecuteFuture,
    BenefitsPlanExecutePort, BenefitsPlanExecuteRequest, benefits_command_http_router,
    benefits_command_http_router_with_plan_executor,
};
use erpx_benefits_server::public::executive_evidence::{
    BenefitsExecutiveEvidenceAction, BenefitsExecutiveEvidenceHttpBackend,
    BenefitsExecutiveEvidenceHttpFuture, BenefitsExecutiveEvidenceHttpRequest,
    BenefitsExecutiveEvidenceHttpResponse, BenefitsExecutiveEvidenceHttpTarget,
    benefits_executive_evidence_http_router,
};
use erpx_benefits_server::public::native_lane_32::{
    LaneTarget as PayrollLaneTarget, PayrollInputFact, PayrollInputRead, PayrollInputReadFuture,
    PayrollInputsRequest, router_with_reader as payroll_router_with_reader,
};
use erpx_benefits_server::public::native_settlement_events::{
    LaneTarget as SettlementLaneTarget, SettlementEventFact, SettlementEventRead,
    SettlementEventsFuture, SettlementEventsRequest,
    router_with_reader as settlement_router_with_reader,
};
use erpx_benefits_server::public::workspace_http::{
    BenefitsDetailHttpRequest, BenefitsWorkspaceHttpBackend, BenefitsWorkspaceHttpFuture,
    BenefitsWorkspaceHttpReadRequest, BenefitsWorkspaceHttpResponse, BenefitsWorkspaceHttpTarget,
    benefits_workspace_http_router,
};
use erpx_platform_runtime_server::public::http_support::serve;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Seen {
    kind: &'static str,
    id: Option<String>,
    personal: bool,
}

struct Probe {
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl BenefitsWorkspaceHttpBackend for Probe {
    fn read<'a>(
        &'a self,
        request: BenefitsWorkspaceHttpReadRequest<'a>,
    ) -> BenefitsWorkspaceHttpFuture<'a, BenefitsWorkspaceHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                kind: "workspace",
                id: None,
                personal: request.personal,
            });
            Ok(BenefitsWorkspaceHttpResponse {
                data: serde_json::json!({"plans": [], "elections": []}),
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }

    fn detail<'a>(
        &'a self,
        request: BenefitsDetailHttpRequest<'a>,
    ) -> BenefitsWorkspaceHttpFuture<'a, BenefitsWorkspaceHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                kind: "detail",
                id: Some(request.id.to_owned()),
                personal: false,
            });
            Ok(BenefitsWorkspaceHttpResponse {
                data: serde_json::json!({"election": {"id": request.id}}),
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }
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
        text,
    )
}

fn get(path: &str, host: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
}

fn get_with(path: &str, host: &str, headers: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{headers}Connection: close\r\n\r\n")
}

fn post(path: &str, host: &str, headers: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

async fn spawn(router: erpx_platform_runtime_server::public::http_support::Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    addr
}

const HOST: &str = "acme.example.test";
const PATH: &str = "/api/v1/holdings/acme/benefits";

#[tokio::test]
async fn bare_get_dispatches_workspace_and_query_id_dispatches_detail() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let probe = Arc::new(Probe {
        seen: seen.clone(),
    });
    let router = benefits_workspace_http_router(vec![BenefitsWorkspaceHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: probe,
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body, raw) = http(addr, get(PATH, HOST)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"], serde_json::json!({"plans": [], "elections": []}));
    assert_eq!(body["context"], serde_json::json!({"companyId": "company"}));
    assert!(raw.contains("cache-control: private, no-store"));
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            kind: "workspace",
            id: None,
            personal: false
        })
    );

    // Retired Next query form: `?id=<election>` reads the same detail as
    // the path form and must reach the native owner (dev proxy routes it).
    let (status, body, _) = http(addr, get(&format!("{PATH}?id=election-owner"), HOST)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["election"]["id"], "election-owner");
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            kind: "detail",
            id: Some("election-owner".into()),
            personal: false
        })
    );

    // Path form stays the canonical detail route.
    let (status, body, _) = http(addr, get(&format!("{PATH}/election-owner"), HOST)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["election"]["id"], "election-owner");

    for path in [
        format!("{PATH}?view=mine"),
        format!("{PATH}?"),
        format!("{PATH}?cursor=opaque"),
        format!("{PATH}?id="),
        format!("{PATH}?id=a&id=b"),
        format!("{PATH}?id=a%2Fb"),
        format!("{PATH}?id=%C3%A9"),
        format!("{PATH}?id=a&x=1"),
        format!("{PATH}/election-owner?x=1"),
    ] {
        let (status, body, _) = http(addr, get(&path, HOST)).await;
        assert_eq!(status, 422, "path: {path}");
        assert_eq!(body["error"]["code"], "BENEFITS_WORKSPACE_REQUEST_INVALID");
    }

    // Personal-view flag belongs to the workspace read only.
    let personal_detail = format!(
        "GET {PATH}?id=election-owner HTTP/1.1\r\nHost: {HOST}\r\nx-erpx-benefits-personal: 1\r\nConnection: close\r\n\r\n"
    );
    let (status, body, _) = http(addr, personal_detail).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "BENEFITS_WORKSPACE_REQUEST_INVALID");

    let (status, body, _) = http(addr, get(PATH, "unknown.example.test")).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    assert_eq!(
        seen.lock().unwrap().len(),
        3,
        "only the three valid reads may reach the backend"
    );
    server.abort();
}

#[test]
fn router_requires_exact_distinct_registered_targets() {
    struct Never;
    impl BenefitsWorkspaceHttpBackend for Never {
        fn read<'a>(
            &'a self,
            _: BenefitsWorkspaceHttpReadRequest<'a>,
        ) -> BenefitsWorkspaceHttpFuture<'a, BenefitsWorkspaceHttpResponse> {
            Box::pin(async { Err(BusinessError::invalid("X", "x")) })
        }
        fn detail<'a>(
            &'a self,
            _: BenefitsDetailHttpRequest<'a>,
        ) -> BenefitsWorkspaceHttpFuture<'a, BenefitsWorkspaceHttpResponse> {
            Box::pin(async { Err(BusinessError::invalid("X", "x")) })
        }
    }
    let backend = Arc::new(Never);
    let target = || BenefitsWorkspaceHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    };
    assert!(benefits_workspace_http_router(vec![target()]).is_ok());
    assert!(benefits_workspace_http_router(vec![target(), target()]).is_err());
    assert!(benefits_workspace_http_router(vec![]).is_ok());
}

struct CommandProbe {
    seen: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
}

impl BenefitsCommandHttpBackend for CommandProbe {
    fn command<'a>(
        &'a self,
        request: BenefitsCommandHttpRequest<'a>,
    ) -> BenefitsCommandHttpFuture<'a, BenefitsCommandHttpResponse> {
        Box::pin(async move {
            self.seen
                .lock()
                .unwrap()
                .push((request.key.as_str().to_owned(), request.body.clone()));
            Ok(BenefitsCommandHttpResponse {
                data: serde_json::json!({"id": "plan-family"}),
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }
}

#[tokio::test]
async fn command_and_command_plan_dispatch_over_http() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = benefits_command_http_router(vec![BenefitsCommandHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(CommandProbe {
            seen: seen.clone(),
        }),
    }])
    .unwrap();
    let addr = spawn(router).await;
    let origin = "Origin: https://acme.example.test\r\n";
    let key = "Idempotency-Key: benefits-command-1\r\n";

    let (status, body, raw) = http(
        addr,
        post(PATH, HOST, &format!("{origin}{key}"), r#"{"entity":"plan"}"#),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"], serde_json::json!({"id": "plan-family"}));
    assert_eq!(body["context"], serde_json::json!({"companyId": "company"}));
    assert!(raw.contains("cache-control: private, no-store"));
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [("benefits-command-1".to_owned(), serde_json::json!({"entity": "plan"}))]
    );

    let (status, body, _) = http(addr, post(PATH, HOST, origin, r#"{"entity":"plan"}"#)).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    let (status, body, _) = http(
        addr,
        post(
            PATH,
            HOST,
            &format!("Origin: https://evil.example.test\r\n{key}"),
            r#"{"entity":"plan"}"#,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    // Retained TS bridge (`native-benefit-read`) plans allow-listed kinds.
    let plan = format!("{PATH}/command-plan");
    let (status, body, _) = http(
        addr,
        post(
            &plan,
            HOST,
            origin,
            r#"{"kind":"benefits_lk_package_obligations_share","values":[]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    let sql = body["data"]["statements"][0]["sql"].as_str().expect("planned sql");
    assert!(sql.starts_with("LOCK TABLE "), "{sql}");
    assert_eq!(body["data"]["statements"][0]["values"], serde_json::json!([]));

    let (status, body, _) = http(
        addr,
        post(&plan, HOST, origin, r#"{"kind":"benefits_rd_unknown","values":[]}"#),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "BENEFITS_COMMAND_REQUEST_INVALID");
    assert_eq!(seen.lock().unwrap().len(), 1);
}

struct PlanProbe {
    seen: Arc<Mutex<Vec<String>>>,
    deny: bool,
}

impl BenefitsPlanExecutePort for PlanProbe {
    fn execute_plan<'a>(
        &'a self,
        request: BenefitsPlanExecuteRequest<'a>,
    ) -> BenefitsPlanExecuteFuture<'a> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}",
                request.holding_slug,
                request.kind,
                serde_json::to_string(request.values).unwrap()
            ));
            if self.deny {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "BENEFITS_PLAN_EXECUTE_DENIED",
                    "Denied.",
                ));
            }
            Ok(serde_json::json!([{"label": "Published plans", "value": "2"}]))
        })
    }
}

#[tokio::test]
async fn command_plan_executes_reads_and_guards_and_keeps_locks_writes_fragments_planned() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let plan_seen = Arc::new(Mutex::new(Vec::new()));
    let router = benefits_command_http_router_with_plan_executor(
        vec![BenefitsCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(CommandProbe { seen: seen.clone() }),
        }],
        Some(Arc::new(PlanProbe {
            seen: plan_seen.clone(),
            deny: false,
        })),
    )
    .unwrap();
    let addr = spawn(router).await;
    let origin = "Origin: https://acme.example.test\r\n";
    let plan = format!("{PATH}/command-plan");

    let (status, body, _) = http(
        addr,
        post(
            &plan,
            HOST,
            origin,
            r#"{"kind":"benefits_rd_exec_metric_published_plans_open","values":["company-1"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["rows"][0]["value"], "2");
    assert!(
        body["data"]["statements"][0]["sql"]
            .as_str()
            .expect("planned sql")
            .starts_with("SELECT 'Published plans'")
    );
    assert_eq!(
        body["data"]["statements"][0]["values"],
        serde_json::json!(["company-1"])
    );
    assert_eq!(
        plan_seen.lock().unwrap().as_slice(),
        ["acme|benefits_rd_exec_metric_published_plans_open|[\"company-1\"]"]
    );

    let eng_values: Vec<&str> = std::iter::repeat("x").take(26).chain(["FALSE"]).collect();
    let eng_body = serde_json::json!({
        "kind": "benefits_rd_workspace_record_eng_perm_rev_noauth_nohr",
        "values": eng_values,
    })
    .to_string();
    let (status, body, _) = http(addr, post(&plan, HOST, origin, &eng_body)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["rows"][0]["label"], "Published plans");
    assert_eq!(plan_seen.lock().unwrap().len(), 2);
    assert_eq!(plan_seen.lock().unwrap()[1].matches("\"FALSE\"").count(), 1);

    for (planned_body, sql_prefix, planned_values) in [
        (
            r#"{"kind":"benefits_lk_package_obligations_share","values":[]}"#.to_owned(),
            "LOCK TABLE ",
            serde_json::json!([]),
        ),
        (
            r#"{"kind":"benefits_write_attachment_version_step_plan","values":[123456,"target-1",7]}"#
                .to_owned(),
            "UPDATE benefit_plans",
            serde_json::json!([123456, "target-1", 7]),
        ),
    ] {
        let (status, body, _) = http(addr, post(&plan, HOST, origin, &planned_body)).await;
        assert_eq!(status, 200, "{planned_body}");
        assert!(
            body["data"]["statements"][0]["sql"]
                .as_str()
                .expect("planned sql")
                .starts_with(sql_prefix),
            "{planned_body}"
        );
        assert_eq!(body["data"]["statements"][0]["values"], planned_values, "{planned_body}");
        assert!(body["data"].get("rows").is_none(), "{planned_body}");
        assert!(body["data"].get("affected").is_none(), "{planned_body}");
    }
    assert_eq!(plan_seen.lock().unwrap().len(), 2);

    let (status, body, _) = http(
        addr,
        post(
            &plan,
            HOST,
            origin,
            r#"{"kind":"benefits_guard_attachment_plan_version","values":["target-1","company-1",7]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["rows"][0]["label"], "Published plans");
    assert!(body["data"].get("affected").is_none());
    assert_eq!(plan_seen.lock().unwrap().len(), 3);

    let values = [vec!["x"; 24], vec!["FALSE"]].concat();
    for planned_body in [
        serde_json::json!({
            "kind": "benefits_rd_scope_fragment_records_perm_rev_noauth_nohr",
            "values": vec!["x"; 24],
        })
        .to_string(),
        serde_json::json!({
            "kind": "benefits_rd_scope_fragment_eng_records_perm_rev_noauth_nohr",
            "values": values,
        })
        .to_string(),
        serde_json::json!({
            "sourceScope": {
                "surface": "records",
                "scheduled": "TRUE",
                "actor": {
                    "companyId": "company-1",
                    "branchId": "branch-1",
                    "departmentId": "department-1",
                    "assignmentId": "assignment-1",
                    "userId": "user-1",
                    "role": "benefits_role",
                    "permissions": ["records.read"],
                    "modules": ["benefits"],
                    "authority": null,
                    "queuedAssignmentVersion": null,
                    "roleRevision": null,
                    "identityVersion": null,
                    "emergencyUntil": null,
                    "hrAppointmentVersion": null,
                },
            },
        })
        .to_string(),
    ] {
        let (status, body, _) = http(addr, post(&plan, HOST, origin, &planned_body)).await;
        assert_eq!(status, 200, "{planned_body}");
        assert!(
            body["data"]["statements"][0]["sql"].is_string(),
            "{planned_body}"
        );
        assert!(body["data"].get("rows").is_none(), "{planned_body}");
        assert!(body["data"].get("affected").is_none(), "{planned_body}");
    }
    assert_eq!(plan_seen.lock().unwrap().len(), 3);
    assert!(seen.lock().unwrap().is_empty());

    let (status, body, _) = http(
        addr,
        post(
            &plan,
            "unknown.example.test",
            origin,
            r#"{"kind":"benefits_rd_exec_metric_published_plans_open","values":["company-1"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    let (status, body, _) = http(
        addr,
        post(
            &plan,
            HOST,
            origin,
            r#"{"kind":"benefits_rd_unknown","values":[]}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "BENEFITS_COMMAND_REQUEST_INVALID");
    assert_eq!(plan_seen.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn command_plan_executor_failure_maps_without_planned_fallback() {
    let plan_seen = Arc::new(Mutex::new(Vec::new()));
    let router = benefits_command_http_router_with_plan_executor(
        vec![BenefitsCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(CommandProbe {
                seen: Arc::new(Mutex::new(Vec::new())),
            }),
        }],
        Some(Arc::new(PlanProbe {
            seen: plan_seen.clone(),
            deny: true,
        })),
    )
    .unwrap();
    let addr = spawn(router).await;
    let plan = format!("{PATH}/command-plan");
    let (status, body, _) = http(
        addr,
        post(
            &plan,
            HOST,
            "Origin: https://acme.example.test\r\n",
            r#"{"kind":"benefits_rd_exec_metric_published_plans_open","values":["company-1"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "BENEFITS_PLAN_EXECUTE_DENIED");
    assert!(body.get("data").is_none());
    assert_eq!(plan_seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn command_plan_without_executor_stays_plan_only() {
    let router = benefits_command_http_router(vec![BenefitsCommandHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(CommandProbe {
            seen: Arc::new(Mutex::new(Vec::new())),
        }),
    }])
    .unwrap();
    let addr = spawn(router).await;
    let plan = format!("{PATH}/command-plan");
    let (status, body, _) = http(
        addr,
        post(
            &plan,
            HOST,
            "Origin: https://acme.example.test\r\n",
            r#"{"kind":"benefits_rd_exec_metric_published_plans_open","values":["company-1"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert!(body["data"]["statements"][0]["sql"].is_string());
    assert!(body["data"].get("rows").is_none());
}

struct TaggedPayrollRead;

impl PayrollInputRead for TaggedPayrollRead {
    fn released<'a>(
        &'a self,
        _request: &'a PayrollInputsRequest,
    ) -> PayrollInputReadFuture<'a, Vec<PayrollInputFact>> {
        Box::pin(async {
            Ok(vec![PayrollInputFact {
                id: "input-1".into(),
                plan_name: "Family medical plan".into(),
                employee_deduction_minor: 12550,
                employer_cost_minor: 30000,
                source_election_version: 3,
            }])
        })
    }
}

struct TaggedSettlementRead;

impl SettlementEventRead for TaggedSettlementRead {
    fn history<'a>(
        &'a self,
        _request: &'a SettlementEventsRequest,
    ) -> SettlementEventsFuture<'a, Vec<SettlementEventFact>> {
        Box::pin(async {
            Ok(vec![SettlementEventFact {
                kind: "plan".into(),
                image: "{\"id\":\"plan-family\"}".into(),
            }])
        })
    }
}

#[tokio::test]
async fn payroll_inputs_and_settlement_events_dispatch_over_http() {
    let payroll = payroll_router_with_reader(vec![(
        PayrollLaneTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
        },
        Arc::new(TaggedPayrollRead),
    )])
    .unwrap();
    let addr = spawn(payroll).await;
    let path = format!("{PATH}/payroll-inputs");
    let headers = "x-erpx-context-company: company-1\r\nx-erpx-benefits-engagement: engagement-1\r\nx-erpx-benefits-currency: THB\r\nx-erpx-benefits-period-start: 2026-01-01\r\nx-erpx-benefits-period-end: 2026-12-31\r\n";
    let (status, body, raw) = http(addr, get_with(&path, HOST, headers)).await;
    assert_eq!(status, 200);
    assert_eq!(body["inputs"][0]["plan_name"], "Family medical plan");
    assert_eq!(body["inputs"][0]["employee_deduction_minor"], 12550);
    assert!(raw.contains("cache-control: private, no-store"));

    let missing_currency = headers.replace("x-erpx-benefits-currency: THB\r\n", "");
    let (status, body, _) = http(addr, get_with(&path, HOST, &missing_currency)).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "BENEFIT_PAYROLL_INPUT_READ_INVALID");

    let (status, body, _) = http(addr, get_with(&path, "unknown.example.test", headers)).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    let settlement = settlement_router_with_reader(vec![(
        SettlementLaneTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
        },
        Arc::new(TaggedSettlementRead),
    )])
    .unwrap();
    let addr = spawn(settlement).await;
    let path = format!("{PATH}/settlement-events");
    let (status, body, _) = http(
        addr,
        get_with(&path, HOST, "x-erpx-context-company: company-1\r\n"),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["events"][0]["kind"], "plan");

    let (status, body, _) = http(addr, get_with(&path, HOST, "")).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "BENEFIT_SETTLEMENT_EVENTS_READ_INVALID");
}

struct EvidenceProbe;

impl BenefitsExecutiveEvidenceHttpBackend for EvidenceProbe {
    fn execute<'a>(
        &'a self,
        request: BenefitsExecutiveEvidenceHttpRequest<'a>,
    ) -> BenefitsExecutiveEvidenceHttpFuture<'a, BenefitsExecutiveEvidenceHttpResponse> {
        Box::pin(async move {
            let action = match request.action {
                BenefitsExecutiveEvidenceAction::Search => "search",
                BenefitsExecutiveEvidenceAction::Open => "open",
            };
            Ok(BenefitsExecutiveEvidenceHttpResponse {
                data: serde_json::json!({"action": action, "rows": []}),
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }
}

#[tokio::test]
async fn executive_evidence_search_open_dispatch_over_http() {
    let router = benefits_executive_evidence_http_router(vec![
        BenefitsExecutiveEvidenceHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(EvidenceProbe),
        },
    ])
    .unwrap();
    let addr = spawn(router).await;
    let origin = "Origin: https://acme.example.test\r\n";
    for action in ["search", "open"] {
        let (status, body, raw) = http(
            addr,
            post(
                &format!("{PATH}/executive-evidence/{action}"),
                HOST,
                origin,
                r#"{"metric":"published-benefit-plans"}"#,
            ),
        )
        .await;
        assert_eq!(status, 200, "{action}");
        assert_eq!(body["data"]["action"], action);
        assert_eq!(body["context"], serde_json::json!({"companyId": "company"}));
        assert!(raw.contains("cache-control: private, no-store"));
    }
    let (status, body, _) = http(
        addr,
        post(&format!("{PATH}/executive-evidence/bogus"), HOST, origin, "{}"),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "EVIDENCE_INPUT_INVALID");
}

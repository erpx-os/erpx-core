//! Owner-local HTTP adapter tests for the native POS startup command
//! catch-all (`POST .../pos/startup/{...path}`). The exact owner dispatch
//! is exercised through the router without opening a socket; mounting
//! the router into the shared composition backend remains an
//! integration step for the lead.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, Request, Response, StatusCode, body::Body, body::to_bytes, header,
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::startup_commands_http::{
    AccountResult, ChartResult, MappingResult, MasterResult, PeriodResult,
    PosStartupCommandHttpBackend, PosStartupCommandHttpState, PosStartupCommandHttpTarget,
    RateResult, STARTUP_COMMANDS_PATH, StartupCommand, StartupCommandHttpFuture,
    StartupCommandHttpRequest, StartupCommandResult, pos_startup_commands_router,
};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";
const CTX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const KEY: &str = "startup-key-1";

#[derive(Default)]
struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
    wrong_variant: bool,
}

impl PosStartupCommandHttpBackend for Probe {
    fn company_id(&self) -> &str {
        "company"
    }

    fn execute<'a>(
        &'a self,
        request: StartupCommandHttpRequest<'a>,
    ) -> StartupCommandHttpFuture<'a, StartupCommandResult> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}",
                request.command.operation(),
                request.host,
                request.holding_slug
            ));
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PROBE_FORBIDDEN",
                    "Probe denied.",
                ));
            }
            if self.wrong_variant {
                return Ok(StartupCommandResult::Mapping(MappingResult {
                    id: "company".into(),
                    status: "configured".into(),
                    version: 1,
                }));
            }
            Ok(match &request.command {
                StartupCommand::Chart { request: req, .. } => {
                    StartupCommandResult::Chart(ChartResult {
                        id: "chart-1".into(),
                        name: req.input.name.clone(),
                        base_currency: req.input.base_currency.clone(),
                        accounting_basis: req.input.accounting_basis.clone(),
                        company_id: "company".into(),
                        version: 1,
                    })
                }
                StartupCommand::Account { request: req, .. } => {
                    StartupCommandResult::Account(AccountResult {
                        id: "acct-1".into(),
                        chart_id: req.input.chart_id.clone(),
                        code: req.input.code.clone(),
                        name: req.input.name.clone(),
                        category: req.input.category,
                        parent_id: req.input.parent_id.clone(),
                        currency: req.input.currency.clone().unwrap_or_else(|| "THB".into()),
                        is_control: req.input.is_control,
                        control_kind: req.input.control_kind,
                        company_id: "company".into(),
                        version: 1,
                    })
                }
                StartupCommand::Period { request: req, .. } => {
                    StartupCommandResult::Period(PeriodResult {
                        id: "period-1".into(),
                        name: req.input.name.clone(),
                        start_date: req.input.start_date.clone(),
                        end_date: req.input.end_date.clone(),
                        state: "open".into(),
                        company_id: "company".into(),
                        version: 0,
                    })
                }
                StartupCommand::Rate { request: req, .. } => {
                    StartupCommandResult::Rate(RateResult {
                        id: "rate-1".into(),
                        currency: req.input.currency.clone(),
                        effective_date: req.input.effective_date.clone(),
                        currency_per_usd: req.input.currency_per_usd.clone(),
                        confirmed_at: 1767225600000,
                    })
                }
                StartupCommand::Mapping { .. } => StartupCommandResult::Mapping(MappingResult {
                    id: "company".into(),
                    status: "configured".into(),
                    version: 1,
                }),
                StartupCommand::Product { key, .. } => {
                    StartupCommandResult::Product(MasterResult {
                        id: format!("products-{}", key.as_str()),
                        version: 1,
                    })
                }
                StartupCommand::Warehouse { key, .. } => {
                    StartupCommandResult::Warehouse(MasterResult {
                        id: format!("warehouses-{}", key.as_str()),
                        version: 1,
                    })
                }
            })
        })
    }
}

fn target(backend: Arc<dyn PosStartupCommandHttpBackend>) -> PosStartupCommandHttpTarget {
    PosStartupCommandHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: ORIGIN.into(),
        backend,
    }
}

fn headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("host", HOST),
        ("origin", ORIGIN),
        ("content-type", "application/json"),
        ("x-erpx-context-company", "company"),
        ("idempotency-key", KEY),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
}

fn bodies() -> Vec<(&'static str, serde_json::Value)> {
    vec![
        (
            "charts",
            serde_json::json!({
                "expectedVersion": 0, "contextKey": CTX,
                "input": {"name": "Main", "baseCurrency": "thb"}
            }),
        ),
        (
            "accounts",
            serde_json::json!({
                "expectedVersion": 0, "contextKey": CTX,
                "input": {"chartId": "chart-1", "code": "1000", "name": "Cash",
                          "category": "asset", "controlKind": "bank"}
            }),
        ),
        (
            "periods",
            serde_json::json!({
                "expectedVersion": 0, "contextKey": CTX,
                "input": {"name": "2027", "startDate": "2027-01-01", "endDate": "2027-12-31"}
            }),
        ),
        (
            "rates",
            serde_json::json!({
                "expectedVersion": 0, "contextKey": CTX,
                "input": {"currency": "THB", "effectiveDate": "2027-01-01", "currencyPerUsd": "36.5"}
            }),
        ),
        (
            "mapping",
            serde_json::json!({
                "expectedVersion": 0, "contextKey": CTX,
                "chartId": "chart-1", "currency": "THB", "reason": "Initial company setup",
                "receivableAccountId": "a1", "payableAccountId": "a2", "revenueAccountId": "a3",
                "inventoryAccountId": "a4", "clearingAccountId": "a5", "cogsAccountId": "a6",
                "inputTaxAccountId": "a7", "outputTaxAccountId": "a8", "cashAccountId": "a9",
                "expectedSalesDefaults": null
            }),
        ),
        (
            "warehouses",
            serde_json::json!({"code": "WH1", "name": "Store", "branchId": "branch-1"}),
        ),
        (
            "products",
            serde_json::json!({"sku": "SKU-1", "name": "Rice", "price": "12.50"}),
        ),
    ]
}

async fn read_json(response: Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn path_and_target_configuration_are_exact() {
    assert_eq!(
        STARTUP_COMMANDS_PATH,
        "/api/v1/holdings/{holding_slug}/pos/startup/{*path}"
    );
    let backend: Arc<dyn PosStartupCommandHttpBackend> = Arc::new(Probe::default());
    assert!(pos_startup_commands_router(vec![target(backend.clone())]).is_ok());
    assert!(
        pos_startup_commands_router(vec![target(backend.clone()), target(backend.clone())])
            .is_err()
    );
    for origin in ["http://acme.example.test", "https://acme.example.test:0"] {
        assert!(
            pos_startup_commands_router(vec![PosStartupCommandHttpTarget {
                origin: origin.into(),
                ..target(backend.clone())
            }])
            .is_err(),
            "{origin}"
        );
    }
    for slug in ["", "Bad Slug", "ACME"] {
        assert!(
            pos_startup_commands_router(vec![PosStartupCommandHttpTarget {
                holding_slug: slug.into(),
                ..target(backend.clone())
            }])
            .is_err(),
            "{slug}"
        );
    }
}

#[test]
fn every_action_returns_201_data_envelope() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosStartupCommandHttpState::new(vec![target(probe.clone() as _)]).unwrap();
        for (action, body) in bodies() {
            let response = state
                .execute(
                    &headers(),
                    "acme",
                    &[action.to_owned()],
                    body.to_string().as_bytes(),
                )
                .await;
            assert_eq!(response.status(), StatusCode::CREATED, "{action}");
            assert_eq!(
                response.headers().get(header::CACHE_CONTROL).unwrap(),
                "private, no-store",
                "{action}"
            );
            let value = read_json(response).await;
            assert_eq!(value.as_object().unwrap().len(), 1, "{action}");
            assert!(value["data"].is_object(), "{action}: {value}");
        }
        let seen = probe.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 7);
        assert_eq!(seen[0], format!("finance.chart.create|{HOST}|acme"));
        assert_eq!(
            seen[4],
            format!("commerce.pos-posting-setup.initialize|{HOST}|acme")
        );
        assert_eq!(seen[6], format!("commerce.products.create|{HOST}|acme"));
    });
}

#[test]
fn router_serves_catch_all_and_rejects_other_methods_and_paths() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let router = pos_startup_commands_router(vec![target(probe as _)]).unwrap();
        let chart = bodies()[0].1.to_string();
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/pos/startup/charts")
            .header("host", HOST)
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .header("x-erpx-context-company", "company")
            .header("idempotency-key", KEY)
            .body(Body::from(chart.clone()))
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let value = read_json(response).await;
        assert_eq!(value["data"]["baseCurrency"], "THB");
        assert_eq!(value["data"]["accountingBasis"], "IFRS");
        assert_eq!(value["data"]["companyId"], "company");
        assert_eq!(value["data"]["version"], 1);

        for path in [
            "/api/v1/holdings/acme/pos/startup/facts",
            "/api/v1/holdings/acme/pos/startup/charts/extra",
        ] {
            let request = Request::builder()
                .method("POST")
                .uri(path)
                .header("host", HOST)
                .header("origin", ORIGIN)
                .header("content-type", "application/json")
                .header("x-erpx-context-company", "company")
                .header("idempotency-key", KEY)
                .body(Body::from(chart.clone()))
                .unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
            let value = read_json(response).await;
            assert_eq!(value["error"]["code"], "NOT_FOUND", "{path}");
            assert_eq!(
                value["error"]["message"], "Unknown POS startup action.",
                "{path}"
            );
        }
        // The retained route exports POST only.
        let request = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/pos/startup/charts")
            .header("host", HOST)
            .body(Body::empty())
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    });
}

#[test]
fn transport_failures_are_exact() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosStartupCommandHttpState::new(vec![target(probe.clone() as _)]).unwrap();
        let body = bodies()[0].1.to_string().into_bytes();

        // Wrong origin.
        let mut wrong = headers();
        wrong.insert(
            "origin",
            HeaderValue::from_static("https://evil.example.test"),
        );
        let response = state
            .execute(&wrong, "acme", &["charts".into()], &body)
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            read_json(response).await["error"]["code"],
            "ORIGIN_FORBIDDEN"
        );

        // Absent origin is served (house non-browser transport parity).
        let mut absent = headers();
        absent.remove("origin");
        let response = state
            .execute(&absent, "acme", &["charts".into()], &body)
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);

        // Unknown holding.
        let response = state
            .execute(&headers(), "other", &["charts".into()], &body)
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        // Missing company selector.
        let mut no_company = headers();
        no_company.remove("x-erpx-context-company");
        let response = state
            .execute(&no_company, "acme", &["charts".into()], &body)
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let value = read_json(response).await;
        assert_eq!(value["error"]["code"], "POS_STARTUP_COMMAND_INVALID");

        // Missing idempotency key (retained TS code and message).
        let mut no_key = headers();
        no_key.remove("idempotency-key");
        let response = state
            .execute(&no_key, "acme", &["charts".into()], &body)
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let value = read_json(response).await;
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(value["error"]["message"], "Idempotency-Key is required.");

        // Duplicate idempotency key.
        let mut duplicate = headers();
        duplicate.append("idempotency-key", HeaderValue::from_static("second-key-2"));
        let response = state
            .execute(&duplicate, "acme", &["charts".into()], &body)
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            read_json(response).await["error"]["code"],
            "POS_STARTUP_COMMAND_INVALID"
        );
    });
}

#[test]
fn body_failures_are_exact() {
    sqlx::test_block_on(async {
        let state =
            PosStartupCommandHttpState::new(vec![target(Arc::new(Probe::default()) as _)]).unwrap();

        let response = state
            .execute(&headers(), "acme", &["charts".into()], b"{not json")
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let value = read_json(response).await;
        assert_eq!(value["error"]["code"], "INVALID_JSON");
        assert_eq!(value["error"]["message"], "Invalid JSON.");

        let bad = serde_json::json!({
            "expectedVersion": 1, "contextKey": CTX,
            "input": {"name": "Main", "baseCurrency": "THB"}
        });
        let response = state
            .execute(
                &headers(),
                "acme",
                &["charts".into()],
                bad.to_string().as_bytes(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            read_json(response).await["error"]["code"],
            "VALIDATION_FAILED"
        );

        // Masters forbid expectedVersion (retained z.never()).
        let bad = serde_json::json!({
            "expectedVersion": 1, "sku": "SKU-1", "name": "Rice", "price": "1.00"
        });
        let response = state
            .execute(
                &headers(),
                "acme",
                &["products".into()],
                bad.to_string().as_bytes(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            read_json(response).await["error"]["code"],
            "VALIDATION_FAILED"
        );

        // Oversized body.
        let response = state
            .execute(
                &headers(),
                "acme",
                &["charts".into()],
                &vec![b'x'; 70 * 1024],
            )
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            read_json(response).await["error"]["code"],
            "POS_STARTUP_COMMAND_INVALID"
        );
    });
}

#[test]
fn backend_errors_propagate_and_bad_receipts_fail_closed() {
    sqlx::test_block_on(async {
        let body = bodies()[0].1.to_string().into_bytes();
        let failing = PosStartupCommandHttpState::new(vec![target(Arc::new(Probe {
            fail: true,
            ..Probe::default()
        }) as _)])
        .unwrap();
        let response = failing
            .execute(&headers(), "acme", &["charts".into()], &body)
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            read_json(response).await["error"]["code"],
            "PROBE_FORBIDDEN"
        );

        let wrong = PosStartupCommandHttpState::new(vec![target(Arc::new(Probe {
            wrong_variant: true,
            ..Probe::default()
        }) as _)])
        .unwrap();
        let response = wrong
            .execute(&headers(), "acme", &["charts".into()], &body)
            .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let value = read_json(response).await;
        assert_eq!(value["error"]["code"], "POS_STARTUP_SOURCE_INVALID");
    });
}

//! Owner-local HTTP ingress for native POS commands.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, StatusCode, body::to_bytes, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::commands_http::{
    PosCommandHttpBackend, PosCommandHttpFuture, PosCommandHttpRequest, PosCommandHttpResponse,
    PosCommandHttpState, PosCommandHttpTarget, pos_command_router,
};
use std::sync::{Arc, Mutex};

struct Noop;
struct BadReceipt;
#[derive(Default)]
struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: Option<BusinessError>,
    company: Option<&'static str>,
    wrong_company: bool,
}
impl PosCommandHttpBackend for Probe {
    fn company_id(&self) -> &str {
        self.company.unwrap_or("company")
    }

    fn execute<'a>(
        &'a self,
        request: PosCommandHttpRequest<'a>,
    ) -> PosCommandHttpFuture<'a, PosCommandHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.key,
                request.command.operation()
            ));
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(PosCommandHttpResponse {
                data: serde_json::json!({"id":"0f8fad5b-d9cb-469f-a165-70867728950e"}),
                context: serde_json::json!({"userId":"user","companyId": if self.wrong_company { "wrong" } else { self.company_id() }}),
            })
        })
    }
}
impl PosCommandHttpBackend for BadReceipt {
    fn company_id(&self) -> &str {
        "company"
    }

    fn execute<'a>(
        &'a self,
        _: PosCommandHttpRequest<'a>,
    ) -> PosCommandHttpFuture<'a, PosCommandHttpResponse> {
        Box::pin(async {
            Ok(PosCommandHttpResponse {
                data: serde_json::json!({"id":"not-a-uuid"}),
                context: serde_json::json!({"userId":"user","companyId":"company"}),
            })
        })
    }
}
impl PosCommandHttpBackend for Noop {
    fn company_id(&self) -> &str {
        "company"
    }

    fn execute<'a>(
        &'a self,
        _: PosCommandHttpRequest<'a>,
    ) -> PosCommandHttpFuture<'a, PosCommandHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }
}

fn target(backend: Arc<dyn PosCommandHttpBackend>) -> PosCommandHttpTarget {
    PosCommandHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }
}
fn headers(overrides: &[(&'static str, &'static str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("host", "acme.example.test"),
        ("content-type", "application/json"),
        ("idempotency-key", "pos-command-0001"),
        ("origin", "https://acme.example.test"),
        ("x-erpx-context-company", "company"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    for (name, value) in overrides {
        headers.insert(*name, HeaderValue::from_static(value));
    }
    headers
}
fn body(value: &str) -> Vec<u8> {
    value.as_bytes().to_vec()
}
fn request_body() -> Vec<u8> {
    body(r#"{"registerId":"register","openingMinor":1000}"#)
}
async fn reply(
    state: &PosCommandHttpState,
    headers: &HeaderMap,
    operation: &str,
    body: &[u8],
) -> (StatusCode, serde_json::Value) {
    let response = state.execute(headers, "acme", operation, body).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[test]
fn forwards_exact_operation_key_and_body_and_returns_private_json() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosCommandHttpState::new(vec![target(probe.clone())]).unwrap();
        let response = state
            .execute(&headers(&[]), "acme", "shift.open", &request_body())
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"]["id"], "0f8fad5b-d9cb-469f-a165-70867728950e");
        assert_eq!(value["context"]["userId"], "user");
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|pos-command-0001|shift.open"]
        );
    });
}

#[test]
fn rejects_unknown_targets_origins_operations_headers_and_exact_body_variants() {
    sqlx::test_block_on(async {
        let state = PosCommandHttpState::new(vec![target(Arc::new(Probe::default()))]).unwrap();
        for (view, operation, expected) in [
            (
                headers(&[("host", "evil.example.test")]),
                "shift.open",
                StatusCode::NOT_FOUND,
            ),
            (
                headers(&[("origin", "https://evil.example.test")]),
                "shift.open",
                StatusCode::FORBIDDEN,
            ),
            (headers(&[]), "sale.unknown", StatusCode::NOT_FOUND),
            (
                headers(&[("content-type", "text/plain")]),
                "shift.open",
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                headers(&[("idempotency-key", "short")]),
                "shift.open",
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
        ] {
            let (status, _) = reply(&state, &view, operation, &request_body()).await;
            assert_eq!(status, expected, "{operation}");
        }
        for value in [
            r#"{"registerId":"register","openingMinor":1000,"extra":1}"#,
            r#"{"registerId":"register"}"#,
            r#"{"registerId":"","openingMinor":1000}"#,
            r#"{"registerId":"register","openingMinor":-1}"#,
            r#"{"registerId":"register","openingMinor":100000000000}"#,
            r#"[]"#,
            r#"{"registerId":"register","openingMinor":1000"#,
            r#"{"id":"shift","expectedVersion":1,"countedMinor":1000,"denominations":{"500":1}}"#,
        ] {
            let operation = if value.contains("denominations") {
                "shift.close"
            } else {
                "shift.open"
            };
            let (status, response) = reply(&state, &headers(&[]), operation, &body(value)).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
            let expected = if value.contains("denominations") {
                "POS_CASH_COUNT"
            } else {
                "POS_COMMAND_INVALID"
            };
            assert_eq!(response["error"]["code"], expected);
        }
        let oversized = format!(
            r#"{{"registerId":"register","openingMinor":1000,"reason":"{}"}}"#,
            "x".repeat(70 * 1024)
        );
        let (status, _) = reply(&state, &headers(&[]), "shift.open", &body(&oversized)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    });
}

#[test]
fn maps_owner_failures_and_rejects_a_bad_receipt() {
    sqlx::test_block_on(async {
        for (failure, expected) in [
            (
                BusinessError::new(FailureKind::Unauthenticated, "UNAUTHENTICATED", "Sign in."),
                StatusCode::UNAUTHORIZED,
            ),
            (
                BusinessError::new(FailureKind::Forbidden, "ORIGIN_FORBIDDEN", "Origin."),
                StatusCode::FORBIDDEN,
            ),
            (
                BusinessError::new(FailureKind::Conflict, "POS_VERSION_CONFLICT", "Changed."),
                StatusCode::CONFLICT,
            ),
            (
                BusinessError::new(FailureKind::Unavailable, "POS_SOURCE_INVALID", "Source."),
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ] {
            let probe = Probe {
                seen: Arc::new(Mutex::new(Vec::new())),
                fail: Some(failure.clone()),
                ..Probe::default()
            };
            let state = PosCommandHttpState::new(vec![target(Arc::new(probe))]).unwrap();
            let (status, value) = reply(&state, &headers(&[]), "shift.open", &request_body()).await;
            assert_eq!(status, expected);
            assert_eq!(value["error"]["code"], failure.code);
        }
        let state = PosCommandHttpState::new(vec![target(Arc::new(BadReceipt))]).unwrap();
        let (status, value) = reply(&state, &headers(&[]), "shift.open", &request_body()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "POS_SOURCE_INVALID");
    });
}

#[test]
fn requires_exact_distinct_https_targets() {
    let backend = Arc::new(Noop);
    assert!(pos_command_router(vec![target(backend.clone())]).is_ok());
    assert!(pos_command_router(vec![target(backend.clone()), target(backend.clone())]).is_err());
    assert!(
        pos_command_router(vec![PosCommandHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target(backend)
        }])
        .is_err()
    );
}

#[test]
fn company_routing_is_exact_and_never_defaults_to_another_holding() {
    sqlx::test_block_on(async {
        let acme = Arc::new(Probe {
            company: Some("acme-co"),
            ..Probe::default()
        });
        let restaurant = Arc::new(Probe {
            company: Some("acme-pos-thb"),
            ..Probe::default()
        });
        let ezze = Arc::new(Probe {
            company: Some("ezze-co"),
            ..Probe::default()
        });
        let state = PosCommandHttpState::new(vec![
            target(acme.clone()),
            target(restaurant.clone()),
            PosCommandHttpTarget {
                host: "ezze.example.test".into(),
                holding_slug: "ezze".into(),
                origin: "https://ezze.example.test".into(),
                backend: ezze.clone(),
            },
        ])
        .unwrap();
        for company in ["acme-co", "acme-pos-thb"] {
            let view = headers(&[("x-erpx-context-company", company)]);
            let (status, value) = reply(&state, &view, "shift.open", &request_body()).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(value["context"]["companyId"], company);
        }
        let view = headers(&[
            ("host", "ezze.example.test"),
            ("origin", "https://ezze.example.test"),
            ("x-erpx-context-company", "ezze-co"),
        ]);
        assert_eq!(
            state
                .execute(&view, "ezze", "shift.open", &request_body())
                .await
                .status(),
            StatusCode::OK
        );
        for company in ["ezze-co", "unknown"] {
            let view = headers(&[("x-erpx-context-company", company)]);
            assert_eq!(
                reply(&state, &view, "shift.open", &request_body()).await.0,
                StatusCode::NOT_FOUND
            );
        }
        assert_eq!(acme.seen.lock().unwrap().len(), 1);
        assert_eq!(restaurant.seen.lock().unwrap().len(), 1);
        assert_eq!(ezze.seen.lock().unwrap().len(), 1);
    });
}

#[test]
fn company_selector_and_response_authority_are_required() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosCommandHttpState::new(vec![target(probe.clone())]).unwrap();
        let mut missing = headers(&[]);
        missing.remove("x-erpx-context-company");
        let mut duplicate = headers(&[]);
        duplicate.append(
            "x-erpx-context-company",
            HeaderValue::from_static("company"),
        );
        let mut oversized = headers(&[]);
        oversized.insert(
            "x-erpx-context-company",
            HeaderValue::from_str(&"a".repeat(201)).unwrap(),
        );
        for view in [
            missing,
            duplicate,
            oversized,
            headers(&[("x-erpx-context-company", "")]),
        ] {
            assert_eq!(
                reply(&state, &view, "shift.open", &request_body()).await.0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
        assert!(probe.seen.lock().unwrap().is_empty());
        assert!(
            PosCommandHttpState::new(vec![target(Arc::new(Probe {
                company: Some(""),
                ..Probe::default()
            }))])
            .is_err()
        );
        let state = PosCommandHttpState::new(vec![target(Arc::new(Probe {
            wrong_company: true,
            ..Probe::default()
        }))])
        .unwrap();
        let view = headers(&[]);
        let (status, value) = reply(&state, &view, "shift.open", &request_body()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "POS_SOURCE_INVALID");
    });
}

struct CapturedReceipt(serde_json::Value);
impl PosCommandHttpBackend for CapturedReceipt {
    fn company_id(&self) -> &str {
        "company"
    }
    fn execute<'a>(
        &'a self,
        _: PosCommandHttpRequest<'a>,
    ) -> PosCommandHttpFuture<'a, PosCommandHttpResponse> {
        Box::pin(async move {
            Ok(PosCommandHttpResponse {
                data: self.0.clone(),
                context: serde_json::json!({"userId":"user","companyId":"company"}),
            })
        })
    }
}
#[test]
fn http_preserves_captured_receipts_and_rejects_partial_or_wrong_operation_shapes() {
    sqlx::test_block_on(async {
        let payment = serde_json::json!({"id":"0f8fad5b-d9cb-469f-a165-70867728950e","version":2,"saleId":"sale"});
        let raw = body(
            r#"{"id":"sale","expectedVersion":1,"method":"cash","amountMinor":100,"tenderedMinor":100}"#,
        );
        let state =
            PosCommandHttpState::new(vec![target(Arc::new(CapturedReceipt(payment.clone())))])
                .unwrap();
        let (status, value) = reply(&state, &headers(&[]), "payment.create", &raw).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"], payment);
        for data in [
            serde_json::json!({"id":"0f8fad5b-d9cb-469f-a165-70867728950e","version":2}),
            serde_json::json!({"id":"0f8fad5b-d9cb-469f-a165-70867728950e","version":2,"saleId":"other-sale"}),
            serde_json::json!({"id":"sale","version":2,"state":"completed","invoiceId":null}),
        ] {
            let state =
                PosCommandHttpState::new(vec![target(Arc::new(CapturedReceipt(data)))]).unwrap();
            let (status, value) = reply(&state, &headers(&[]), "payment.create", &raw).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(value["error"]["code"], "POS_SOURCE_INVALID");
        }
    });
}

struct KitchenReceipt(serde_json::Value);
impl PosCommandHttpBackend for KitchenReceipt {
    fn company_id(&self) -> &str {
        "company"
    }
    fn execute<'a>(
        &'a self,
        _: PosCommandHttpRequest<'a>,
    ) -> PosCommandHttpFuture<'a, PosCommandHttpResponse> {
        Box::pin(async move {
            Ok(PosCommandHttpResponse {
                data: self.0.clone(),
                context: serde_json::json!({"userId":"user","companyId":"company"}),
            })
        })
    }
}
#[test]
fn kitchen_http_requires_captured_exact_next_version_state_and_target() {
    sqlx::test_block_on(async {
        for (op, state) in [
            ("kitchen.send", "queued"),
            ("kitchen.start", "preparing"),
            ("kitchen.ready", "ready"),
            ("kitchen.deliver", "delivered"),
            ("kitchen.cancel", "cancelled"),
        ] {
            let input = body(r#"{"id":"food","expectedVersion":2,"reason":"Customer cancelled"}"#);
            for (data, valid) in [
                (
                    serde_json::json!({"id":"food","version":3,"state":state}),
                    true,
                ),
                (serde_json::json!({"id":"food","state":state}), false),
                (
                    serde_json::json!({"id":"food","version":4,"state":state}),
                    false,
                ),
                (
                    serde_json::json!({"id":"other","version":3,"state":state}),
                    false,
                ),
                (serde_json::json!({"id":"food","version":3}), false),
            ] {
                let backend = Arc::new(KitchenReceipt(data));
                let state = PosCommandHttpState::new(vec![target(backend)]).unwrap();
                let (status, _) = reply(&state, &headers(&[]), op, &input).await;
                assert_eq!(status == StatusCode::OK, valid, "{op} {status}");
            }
        }
    });
}

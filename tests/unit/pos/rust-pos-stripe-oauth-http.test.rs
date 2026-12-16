//! Owner-local HTTP adapter tests for the POS Stripe Connect OAuth pair
//! left in the TS `pos/{...path}` catch-all (`POST connection/oauth`,
//! `GET connect/callback`) plus the `GET pos/day/report` alias on the
//! workspace router. Exercised without a socket; composition mounting
//! remains the lead's integration step.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, StatusCode, body::Body, body::to_bytes, header, Request, Response,
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::read_http::{
    PosWorkspaceHttpBackend, PosWorkspaceHttpFuture, PosWorkspaceHttpRequest,
    PosWorkspaceHttpResponse, PosWorkspaceHttpTarget, pos_workspace_router,
};
use erpx_pos_server::public::stripe::{
    OAUTH_STATE_TTL_MS, oauth_authorize_url, parse_connect_callback, valid_oauth_authorize_url,
};
use erpx_pos_server::public::stripe_oauth_http::{
    CONNECT_CALLBACK_PATH, CONNECTION_OAUTH_PATH, PosStripeOAuthBeginReceipt,
    PosStripeOAuthBeginRequest, PosStripeOAuthFinishRequest, PosStripeOAuthHttpBackend,
    PosStripeOAuthHttpFuture, PosStripeOAuthHttpState, PosStripeOAuthHttpTarget,
    pos_stripe_oauth_router,
};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";
const STATE: &str = "123e4567-e89b-42d3-a456-426614174000";
const CALLBACK: &str =
    "https://acme.example.test/api/v1/holdings/acme/pos/connect/callback";
const HANDOFF: &str = "https://admin.example.test/holdings/acme/settings/stripe";

#[derive(Default)]
struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: Option<BusinessError>,
    sandbox: bool,
    receipt_id: Option<String>,
    receipt_livemode: Option<bool>,
    url_state: Option<String>,
    finish_location: Option<String>,
}

fn seen(probe: &Probe) -> Vec<String> {
    probe.seen.lock().unwrap().clone()
}

impl PosStripeOAuthHttpBackend for Probe {
    fn company_id(&self) -> &str {
        "company"
    }

    fn sandbox_native_only(&self) -> bool {
        self.sandbox
    }

    fn begin_oauth<'a>(
        &'a self,
        request: PosStripeOAuthBeginRequest<'a>,
    ) -> PosStripeOAuthHttpFuture<'a, PosStripeOAuthBeginReceipt> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "begin|{}|{}|key={}|live={}",
                request.host, request.holding_slug, request.key, request.livemode
            ));
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            Ok(PosStripeOAuthBeginReceipt {
                state_id: self.receipt_id.clone().unwrap_or_else(|| STATE.to_owned()),
                livemode: self.receipt_livemode.unwrap_or(request.livemode),
            })
        })
    }

    fn oauth_url(
        &self,
        _holding_slug: &str,
        state: &str,
        _livemode: bool,
    ) -> Result<String, BusinessError> {
        oauth_authorize_url(
            "ca_test_123",
            CALLBACK,
            self.url_state.as_deref().unwrap_or(state),
        )
    }

    fn finish_oauth<'a>(
        &'a self,
        request: PosStripeOAuthFinishRequest<'a>,
    ) -> PosStripeOAuthHttpFuture<'a, String> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "finish|{}|{}|{}|{}",
                request.host, request.holding_slug, request.state, request.code
            ));
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            Ok(self
                .finish_location
                .clone()
                .unwrap_or_else(|| HANDOFF.to_owned()))
        })
    }
}

fn target(backend: Arc<dyn PosStripeOAuthHttpBackend>) -> PosStripeOAuthHttpTarget {
    PosStripeOAuthHttpTarget {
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
        ("idempotency-key", "oauth-key-1"),
        ("x-erpx-context-company", "company"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
}

fn browser_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("host", HeaderValue::from_static(HOST));
    headers
}

fn state_for(backend: Arc<Probe>) -> PosStripeOAuthHttpState {
    PosStripeOAuthHttpState::new(vec![target(backend)]).unwrap()
}

async fn body_json(response: Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn error_code(value: &serde_json::Value) -> &str {
    value["error"]["code"].as_str().unwrap()
}

#[test]
fn oauth_domain_parity_pins() {
    assert_eq!(OAUTH_STATE_TTL_MS, 600_000);
    assert_eq!(
        CONNECTION_OAUTH_PATH,
        "/api/v1/holdings/{holding_slug}/pos/connection/oauth"
    );
    assert_eq!(
        CONNECT_CALLBACK_PATH,
        "/api/v1/holdings/{holding_slug}/pos/connect/callback"
    );
    let url = oauth_authorize_url("ca_test_123", CALLBACK, STATE).unwrap();
    assert!(valid_oauth_authorize_url(&url, STATE));
    assert!(!valid_oauth_authorize_url(&url, "123e4567-e89b-42d3-a456-426614174999"));
    assert!(!valid_oauth_authorize_url(
        "https://evil.example.test/oauth/authorize?state=x",
        STATE
    ));
    let missing = oauth_authorize_url("", CALLBACK, STATE).unwrap_err();
    assert_eq!(missing.code, "POS_STRIPE_OAUTH_NOT_CONFIGURED");
    let cancelled = parse_connect_callback(Some(&format!("state={STATE}&code=abc&error=x")))
        .unwrap_err();
    assert_eq!(cancelled.code, "STRIPE_CONNECT_CANCELLED");
    let parsed = parse_connect_callback(Some(&format!("state={STATE}&code=abc"))).unwrap();
    assert_eq!(parsed.state, STATE);
    assert_eq!(parsed.code, "abc");
}

#[tokio::test]
async fn begin_happy_returns_state_livemode_and_validated_url() {
    let probe = Arc::new(Probe::default());
    let state = state_for(probe.clone());
    let response = state.execute_begin(&headers(), "acme", b"{}").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let value = body_json(response).await;
    assert_eq!(value["data"]["id"], STATE);
    assert_eq!(value["data"]["livemode"], false);
    let url = value["data"]["url"].as_str().unwrap();
    assert!(valid_oauth_authorize_url(url, STATE), "{url}");
    assert!(url.contains("client_id=ca_test_123"), "{url}");
    assert_eq!(seen(&probe), [format!("begin|{HOST}|acme|key=oauth-key-1|live=false")]);

    let response = state
        .execute_begin(&headers(), "acme", br#"{"livemode":true}"#)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let value = body_json(response).await;
    assert_eq!(value["data"]["livemode"], true);
}

#[tokio::test]
async fn begin_fences_match_ts_catchall() {
    let probe = Arc::new(Probe::default());
    let state = state_for(probe.clone());

    // Strict input and invalid JSON.
    for (body, code) in [
        (br#"{"livemode":"yes"}"#.as_slice(), "POS_COMMAND_INVALID"),
        (br#"{"surprise":true}"#.as_slice(), "POS_COMMAND_INVALID"),
        (b"not json".as_slice(), "INVALID_JSON"),
    ] {
        let response = state.execute_begin(&headers(), "acme", body).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(error_code(&body_json(response).await), code);
    }
    assert!(seen(&probe).is_empty());

    // Missing Idempotency-Key.
    let mut bare = headers();
    bare.remove("idempotency-key");
    let response = state.execute_begin(&bare, "acme", b"{}").await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error_code(&body_json(response).await), "COMMAND_KEY_REQUIRED");

    // Wrong Origin.
    let mut wrong_origin = headers();
    wrong_origin.insert("origin", HeaderValue::from_static("https://evil.example.test"));
    let response = state.execute_begin(&wrong_origin, "acme", b"{}").await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(error_code(&body_json(response).await), "ORIGIN_FORBIDDEN");

    // Unknown registered target.
    let response = state.execute_begin(&headers(), "other", b"{}").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(seen(&probe).is_empty());
}

#[tokio::test]
async fn begin_sandbox_and_backend_url_fences_fail_closed() {
    let sandbox = Arc::new(Probe {
        sandbox: true,
        ..Default::default()
    });
    let state = state_for(sandbox.clone());
    let response = state.execute_begin(&headers(), "acme", b"{}").await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        error_code(&body_json(response).await),
        "POS_NATIVE_PROVIDER_REQUIRED"
    );
    assert!(seen(&sandbox).is_empty());

    // Backend builds a URL for a different state: router rejects it.
    let probe = Arc::new(Probe {
        url_state: Some("123e4567-e89b-42d3-a456-426614174999".into()),
        ..Default::default()
    });
    let state = state_for(probe);
    let response = state.execute_begin(&headers(), "acme", b"{}").await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        error_code(&body_json(response).await),
        "POS_OAUTH_RESPONSE_INVALID"
    );

    // Backend receipt livemode must echo the requested mode.
    let probe = Arc::new(Probe {
        receipt_livemode: Some(true),
        ..Default::default()
    });
    let state = state_for(probe);
    let response = state.execute_begin(&headers(), "acme", b"{}").await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        error_code(&body_json(response).await),
        "POS_OAUTH_RESPONSE_INVALID"
    );
}

#[tokio::test]
async fn callback_happy_redirects_to_backend_handoff() {
    let probe = Arc::new(Probe::default());
    let state = state_for(probe.clone());
    let query = format!("state={STATE}&code=ac_code_1");
    let response = state
        .read_callback(&browser_headers(), "acme", Some(&query))
        .await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::LOCATION], HANDOFF);
    assert_eq!(seen(&probe), [format!("finish|{HOST}|acme|{STATE}|ac_code_1")]);
}

#[tokio::test]
async fn callback_fences_match_ts_catchall() {
    let probe = Arc::new(Probe::default());
    let state = state_for(probe.clone());

    // Any `error` parameter cancels before finish, even with valid state/code.
    let query = format!("error=access_denied&state={STATE}&code=ac_code_1");
    let response = state
        .read_callback(&browser_headers(), "acme", Some(&query))
        .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error_code(&body_json(response).await), "STRIPE_CONNECT_CANCELLED");

    for query in [
        "state=not-a-uuid&code=ac_code_1".to_owned(),
        format!("state={STATE}"),
        format!("state={STATE}&code="),
        format!("state={STATE}&state={STATE}&code=ac_code_1"),
        format!("state={STATE}&code=ac_code_1&extra=x"),
        String::new(),
    ] {
        let response = state
            .read_callback(&browser_headers(), "acme", Some(&query))
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert_eq!(error_code(&body_json(response).await), "VALIDATION_FAILED");
    }
    assert!(seen(&probe).is_empty());

    // Unknown target and sandbox fence (sandbox precedes query parsing).
    let response = state
        .read_callback(&browser_headers(), "other", Some(&format!("state={STATE}&code=x")))
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let sandbox = Arc::new(Probe {
        sandbox: true,
        ..Default::default()
    });
    let state = state_for(sandbox.clone());
    let response = state
        .read_callback(&browser_headers(), "acme", Some("error=x"))
        .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        error_code(&body_json(response).await),
        "POS_NATIVE_PROVIDER_REQUIRED"
    );
    assert!(seen(&sandbox).is_empty());
}

#[tokio::test]
async fn callback_backend_errors_and_bad_redirects_fail_closed() {
    let probe = Arc::new(Probe {
        fail: Some(BusinessError::new(
            FailureKind::Conflict,
            "POS_OAUTH_STATE",
            "The confirmation link expired. Connect again.",
        )),
        ..Default::default()
    });
    let state = state_for(probe);
    let query = format!("state={STATE}&code=ac_code_1");
    let response = state
        .read_callback(&browser_headers(), "acme", Some(&query))
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(error_code(&body_json(response).await), "POS_OAUTH_STATE");

    let probe = Arc::new(Probe {
        finish_location: Some("javascript:alert(1)".into()),
        ..Default::default()
    });
    let state = state_for(probe);
    let response = state
        .read_callback(&browser_headers(), "acme", Some(&query))
        .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        error_code(&body_json(response).await),
        "POS_OAUTH_RESPONSE_INVALID"
    );
}

fn oauth_router(probe: Arc<Probe>) -> erpx_platform_runtime_server::public::http_support::Router {
    pos_stripe_oauth_router(vec![target(probe)]).unwrap()
}

fn request(method: &str, path: &str, body: &str) -> Request {
    let mut builder = match method {
        "POST" => Request::builder().method("POST"),
        _ => Request::builder().method("GET"),
    };
    builder = builder
        .uri(path)
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("idempotency-key", "oauth-key-1")
        .header("x-erpx-context-company", "company");
    if method == "POST" {
        builder
            .body(Body::from(body.as_bytes().to_vec()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    }
}

#[tokio::test]
async fn oauth_router_serves_exact_routes_only() {
    let probe = Arc::new(Probe::default());
    let router = oauth_router(probe.clone());

    let response = router
        .clone()
        .oneshot(request(
            "POST",
            "/api/v1/holdings/acme/pos/connection/oauth",
            "{}",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let response = router
        .clone()
        .oneshot(request(
            "GET",
            &format!("/api/v1/holdings/acme/pos/connect/callback?state={STATE}&code=ac_1"),
            "",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(seen(&probe).len(), 2);

    // Route-gone: neighbouring catch-all subpaths are not served here
    // (wrong-method matches on the exact paths answer 405, never dispatch).
    for (method, path) in [
        ("POST", "/api/v1/holdings/acme/pos/connection/evil"),
        ("GET", "/api/v1/holdings/acme/pos/connect/evil"),
        ("POST", "/api/v1/holdings/acme/pos/evil/evil"),
        ("GET", "/api/v1/holdings/acme/pos/connection/oauth"),
        ("POST", "/api/v1/holdings/acme/pos/connect/callback"),
    ] {
        let response = router.clone().oneshot(request(method, path, "{}")).await.unwrap();
        assert!(
            matches!(
                response.status(),
                StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
            ),
            "{method} {path} -> {}",
            response.status()
        );
    }
    assert_eq!(seen(&probe).len(), 2);
}

#[derive(Default)]
struct DayProbe {
    seen: Arc<Mutex<Vec<String>>>,
}

impl PosWorkspaceHttpBackend for DayProbe {
    fn company_id(&self) -> &str {
        "company"
    }

    fn read<'a>(
        &'a self,
        _: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async move {
            Ok(PosWorkspaceHttpResponse {
                data: serde_json::json!({}),
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }

    fn read_day_report<'a>(
        &'a self,
        request: erpx_pos_server::public::read::PosDayReportHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "day|{}|{}",
                request.branch_id, request.business_date
            ));
            Ok(PosWorkspaceHttpResponse {
                data: serde_json::json!({
                    "companyId": "company",
                    "branchId": request.branch_id,
                    "businessDate": request.business_date,
                }),
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }
}

fn day_router(probe: Arc<DayProbe>) -> erpx_platform_runtime_server::public::http_support::Router {
    pos_workspace_router(vec![PosWorkspaceHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: ORIGIN.into(),
        backend: probe,
    }])
    .unwrap()
}

fn day_request(path: &str, branch_header: bool) -> Request {
    let mut builder = Request::builder()
        .uri(path)
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("x-erpx-context-company", "company");
    if branch_header {
        builder = builder.header("x-erpx-workspace-branch", "branch-1");
    }
    builder.body(Body::empty()).unwrap()
}

#[tokio::test]
async fn day_report_alias_serves_ts_catchall_path() {
    let probe = Arc::new(DayProbe::default());
    let router = day_router(probe.clone());

    // TS catch-all shape: branch from the forwarded workspace header.
    let response = router
        .clone()
        .oneshot(day_request(
            "/api/v1/holdings/acme/pos/day/report?date=2026-11-28",
            true,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let _ = body_json(response).await;

    // Query branch wins when present.
    let response = router
        .clone()
        .oneshot(day_request(
            "/api/v1/holdings/acme/pos/day/report?branch=branch-2&date=2026-11-28",
            true,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // The hyphenated native route keeps its strict query-only branch.
    let response = router
        .clone()
        .oneshot(day_request(
            "/api/v1/holdings/acme/pos/day-report?date=2026-11-28",
            true,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Alias with no branch anywhere fails closed.
    let response = router
        .oneshot(day_request(
            "/api/v1/holdings/acme/pos/day/report?date=2026-11-28",
            false,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    assert_eq!(
        probe.seen.lock().unwrap().clone(),
        ["day|branch-1|2026-11-28".to_owned(), "day|branch-2|2026-11-28".to_owned()]
    );
}

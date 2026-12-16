use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, Response, StatusCode, body::to_bytes, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::stripe::{
    OAUTH_AUTHORIZE_BASE, oauth_authorize_url, oauth_connection_state, parse_connect_callback,
    parse_oauth_begin_input, valid_oauth_authorize_url, valid_oauth_state,
};
use erpx_pos_server::public::stripe_oauth_http::{
    CONNECT_CALLBACK_PATH, CONNECTION_OAUTH_PATH, PosStripeOAuthBeginReceipt,
    PosStripeOAuthBeginRequest, PosStripeOAuthFinishRequest, PosStripeOAuthHttpBackend,
    PosStripeOAuthHttpFuture, PosStripeOAuthHttpState, PosStripeOAuthHttpTarget,
    pos_stripe_oauth_router,
};
use std::sync::{Arc, Mutex};

const STATE: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";
const OTHER: &str = "7b3d9c1e-5a4f-4e2b-9c8d-1a2b3c4d5e6f";
const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";
const CALLBACK: &str = "https://acme.example.test/api/v1/holdings/acme/pos/connect/callback";
const KEY: &str = "oauth-begin-0001";
const CLIENT: &str = "ca_fixture_client";

struct Probe {
    company: String,
    sandbox: bool,
    state_id: String,
    receipt_livemode: Option<bool>,
    begin_error: Option<BusinessError>,
    finish_error: Option<BusinessError>,
    finish_location: String,
    url_override: Option<String>,
    client_id: String,
    origin: String,
    begin_seen: Arc<Mutex<Vec<String>>>,
    finish_seen: Arc<Mutex<Vec<String>>>,
    url_seen: Arc<Mutex<Vec<String>>>,
}

fn make_probe() -> Probe {
    Probe {
        company: "company".into(),
        sandbox: false,
        state_id: STATE.into(),
        receipt_livemode: None,
        begin_error: None,
        finish_error: None,
        finish_location: "/holdings/acme/settings/stripe".into(),
        url_override: None,
        client_id: CLIENT.into(),
        origin: ORIGIN.into(),
        begin_seen: Arc::new(Mutex::new(Vec::new())),
        finish_seen: Arc::new(Mutex::new(Vec::new())),
        url_seen: Arc::new(Mutex::new(Vec::new())),
    }
}

impl PosStripeOAuthHttpBackend for Probe {
    fn company_id(&self) -> &str {
        &self.company
    }

    fn sandbox_native_only(&self) -> bool {
        self.sandbox
    }

    fn begin_oauth<'a>(
        &'a self,
        request: PosStripeOAuthBeginRequest<'a>,
    ) -> PosStripeOAuthHttpFuture<'a, PosStripeOAuthBeginReceipt> {
        Box::pin(async move {
            self.begin_seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}",
                request.host, request.holding_slug, request.key, request.livemode
            ));
            if let Some(error) = self.begin_error.clone() {
                return Err(error);
            }
            Ok(PosStripeOAuthBeginReceipt {
                state_id: self.state_id.clone(),
                livemode: self.receipt_livemode.unwrap_or(request.livemode),
            })
        })
    }

    fn oauth_url(
        &self,
        holding_slug: &str,
        state: &str,
        livemode: bool,
    ) -> Result<String, BusinessError> {
        self.url_seen
            .lock()
            .unwrap()
            .push(format!("{holding_slug}|{state}|{livemode}"));
        if let Some(url) = self.url_override.clone() {
            return Ok(url);
        }
        let callback = format!(
            "{}/api/v1/holdings/{holding_slug}/pos/connect/callback",
            self.origin
        );
        oauth_authorize_url(&self.client_id, &callback, state)
    }

    fn finish_oauth<'a>(
        &'a self,
        request: PosStripeOAuthFinishRequest<'a>,
    ) -> PosStripeOAuthHttpFuture<'a, String> {
        Box::pin(async move {
            self.finish_seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}",
                request.host, request.holding_slug, request.state, request.code
            ));
            if let Some(error) = self.finish_error.clone() {
                return Err(error);
            }
            Ok(self.finish_location.clone())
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

fn post_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("host", HOST),
        ("origin", ORIGIN),
        ("x-erpx-context-company", "company"),
        ("idempotency-key", KEY),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
}

fn get_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("host", HeaderValue::from_static(HOST));
    headers
}

async fn reply(response: Response) -> (StatusCode, serde_json::Value) {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, value)
}

#[test]
fn paths_and_target_configuration_are_exact() {
    assert_eq!(
        CONNECTION_OAUTH_PATH,
        "/api/v1/holdings/{holding_slug}/pos/connection/oauth"
    );
    assert_eq!(
        CONNECT_CALLBACK_PATH,
        "/api/v1/holdings/{holding_slug}/pos/connect/callback"
    );
    let backend = Arc::new(make_probe());
    assert!(pos_stripe_oauth_router(vec![target(backend.clone())]).is_ok());
    assert!(
        pos_stripe_oauth_router(vec![target(backend.clone()), target(backend.clone())]).is_err()
    );
    for origin in [
        "http://acme.example.test",
        "https://acme.example.test/path",
        "https://acme.example.test:0",
        "https://user@acme.example.test",
    ] {
        assert!(
            pos_stripe_oauth_router(vec![PosStripeOAuthHttpTarget {
                origin: origin.into(),
                ..target(backend.clone())
            }])
            .is_err(),
            "{origin}"
        );
    }
    assert!(
        pos_stripe_oauth_router(vec![PosStripeOAuthHttpTarget {
            origin: "https://acme.example.test:8443".into(),
            ..target(backend.clone())
        }])
        .is_ok()
    );
    for slug in ["", "ACME", "Bad Slug"] {
        assert!(
            pos_stripe_oauth_router(vec![PosStripeOAuthHttpTarget {
                holding_slug: slug.into(),
                ..target(backend.clone())
            }])
            .is_err(),
            "{slug}"
        );
    }
    assert!(
        pos_stripe_oauth_router(vec![PosStripeOAuthHttpTarget {
            host: String::new(),
            ..target(backend.clone())
        }])
        .is_err()
    );
    let bad_company = Arc::new(Probe {
        company: String::new(),
        ..make_probe()
    });
    assert!(pos_stripe_oauth_router(vec![target(bad_company)]).is_err());
}

#[test]
fn begin_returns_minted_state_and_bound_authorize_url() {
    sqlx::test_block_on(async {
        let probe = Arc::new(make_probe());
        let state = PosStripeOAuthHttpState::new(vec![target(probe.clone())]).unwrap();
        let expected_url = oauth_authorize_url(CLIENT, CALLBACK, STATE).unwrap();
        let response = state.execute_begin(&post_headers(), "acme", b"{}").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            response.headers().get(header::REFERRER_POLICY).unwrap(),
            "no-referrer"
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );
        let (_, value) = reply(response).await;
        assert_eq!(
            value,
            serde_json::json!({
                "data": {"id": STATE, "livemode": false, "url": expected_url}
            })
        );
        assert!(valid_oauth_authorize_url(&expected_url, STATE));
        assert_eq!(
            probe.begin_seen.lock().unwrap().as_slice(),
            [format!("{HOST}|acme|{KEY}|false")]
        );
        assert_eq!(
            probe.url_seen.lock().unwrap().as_slice(),
            [format!("acme|{STATE}|false")]
        );

        let mut no_origin = post_headers();
        no_origin.remove("origin");
        let (status, value) = reply(
            state
                .execute_begin(&no_origin, "acme", br#"{"livemode":true}"#)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], STATE);
        assert_eq!(value["data"]["livemode"], true);
        assert!(valid_oauth_authorize_url(
            value["data"]["url"].as_str().unwrap(),
            STATE
        ));
        assert_eq!(probe.begin_seen.lock().unwrap().len(), 2);
        assert_eq!(
            probe.url_seen.lock().unwrap()[1],
            format!("acme|{STATE}|true")
        );
    });
}

#[test]
fn begin_rejects_bad_targets_keys_and_bodies_before_owner_io() {
    sqlx::test_block_on(async {
        let probe = Arc::new(make_probe());
        let state = PosStripeOAuthHttpState::new(vec![target(probe.clone())]).unwrap();

        let mut unknown_host = post_headers();
        unknown_host.insert("host", HeaderValue::from_static("evil.example.test"));
        let mut missing_host = post_headers();
        missing_host.remove("host");
        let mut wrong_company = post_headers();
        wrong_company.insert(
            "x-erpx-context-company",
            HeaderValue::from_static("unknown-co"),
        );
        let mut missing_company = post_headers();
        missing_company.remove("x-erpx-context-company");
        let mut bad_origin = post_headers();
        bad_origin.insert(
            "origin",
            HeaderValue::from_static("https://evil.example.test"),
        );
        let mut duplicate_host = post_headers();
        duplicate_host.append("host", HeaderValue::from_static("second.example.test"));
        let mut duplicate_origin = post_headers();
        duplicate_origin.append("origin", HeaderValue::from_static(ORIGIN));
        for (headers, slug, expected_status, expected_code) in [
            (unknown_host, "acme", StatusCode::NOT_FOUND, "NOT_FOUND"),
            (missing_host, "acme", StatusCode::NOT_FOUND, "NOT_FOUND"),
            (wrong_company, "acme", StatusCode::NOT_FOUND, "NOT_FOUND"),
            (post_headers(), "other", StatusCode::NOT_FOUND, "NOT_FOUND"),
            (
                missing_company,
                "acme",
                StatusCode::UNPROCESSABLE_ENTITY,
                "POS_COMMAND_INVALID",
            ),
            (
                bad_origin,
                "acme",
                StatusCode::FORBIDDEN,
                "ORIGIN_FORBIDDEN",
            ),
            (
                duplicate_host,
                "acme",
                StatusCode::UNPROCESSABLE_ENTITY,
                "POS_COMMAND_INVALID",
            ),
            (
                duplicate_origin,
                "acme",
                StatusCode::UNPROCESSABLE_ENTITY,
                "POS_COMMAND_INVALID",
            ),
        ] {
            let (status, value) = reply(state.execute_begin(&headers, slug, b"{}").await).await;
            assert_eq!(status, expected_status);
            assert_eq!(value["error"]["code"], expected_code);
        }

        let mut missing_key = post_headers();
        missing_key.remove("idempotency-key");
        let mut short_key = post_headers();
        short_key.insert("idempotency-key", HeaderValue::from_static("short"));
        let mut spaced_key = post_headers();
        spaced_key.insert(
            "idempotency-key",
            HeaderValue::from_static("bad key with spaces"),
        );
        let mut duplicate_key = post_headers();
        duplicate_key.append("idempotency-key", HeaderValue::from_static(KEY));
        for (headers, expected_code) in [
            (missing_key, "COMMAND_KEY_REQUIRED"),
            (short_key, "COMMAND_KEY_REQUIRED"),
            (spaced_key, "COMMAND_KEY_REQUIRED"),
            (duplicate_key, "POS_COMMAND_INVALID"),
        ] {
            let (status, value) = reply(state.execute_begin(&headers, "acme", b"{}").await).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(value["error"]["code"], expected_code);
        }

        let oversized = format!(r#"{{"livemode":false,"pad":"{}"}}"#, "x".repeat(70 * 1024));
        for (body, expected_code) in [
            (br#"{"livemode":"yes"}"#.as_slice(), "POS_COMMAND_INVALID"),
            (
                br#"{"livemode":false,"accountId":"acct_foreign"}"#.as_slice(),
                "POS_COMMAND_INVALID",
            ),
            (br#"[]"#.as_slice(), "POS_COMMAND_INVALID"),
            (br#"{"livemode":false"#.as_slice(), "INVALID_JSON"),
            (oversized.as_bytes(), "POS_COMMAND_INVALID"),
        ] {
            let (status, value) =
                reply(state.execute_begin(&post_headers(), "acme", body).await).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(value["error"]["code"], expected_code);
        }
        assert!(probe.begin_seen.lock().unwrap().is_empty());
        assert!(probe.url_seen.lock().unwrap().is_empty());
    });
}

#[test]
fn begin_sandbox_fence_and_owner_failures_fail_closed() {
    sqlx::test_block_on(async {
        let sandboxed = Arc::new(Probe {
            sandbox: true,
            ..make_probe()
        });
        let state = PosStripeOAuthHttpState::new(vec![target(sandboxed.clone())]).unwrap();
        let (status, value) =
            reply(state.execute_begin(&post_headers(), "acme", b"{}").await).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "POS_NATIVE_PROVIDER_REQUIRED");
        assert!(sandboxed.begin_seen.lock().unwrap().is_empty());

        let denied = Arc::new(Probe {
            begin_error: Some(BusinessError::new(
                FailureKind::Unauthenticated,
                "UNAUTHENTICATED",
                "Sign in.",
            )),
            ..make_probe()
        });
        let state = PosStripeOAuthHttpState::new(vec![target(denied)]).unwrap();
        let (status, value) =
            reply(state.execute_begin(&post_headers(), "acme", b"{}").await).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(value["error"]["code"], "UNAUTHENTICATED");
        assert_eq!(value["error"]["message"], "Sign in.");

        let unconfigured = Arc::new(Probe {
            client_id: String::new(),
            ..make_probe()
        });
        let state = PosStripeOAuthHttpState::new(vec![target(unconfigured.clone())]).unwrap();
        let (status, value) =
            reply(state.execute_begin(&post_headers(), "acme", b"{}").await).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(value["error"]["code"], "POS_STRIPE_OAUTH_NOT_CONFIGURED");
        assert_eq!(unconfigured.begin_seen.lock().unwrap().len(), 1);
        assert_eq!(unconfigured.url_seen.lock().unwrap().len(), 1);
    });
}

#[test]
fn begin_rejects_mismatched_receipts_and_foreign_urls() {
    sqlx::test_block_on(async {
        let bad_state = Arc::new(Probe {
            state_id: "not-a-uuid".into(),
            ..make_probe()
        });
        let state = PosStripeOAuthHttpState::new(vec![target(bad_state.clone())]).unwrap();
        let (status, value) =
            reply(state.execute_begin(&post_headers(), "acme", b"{}").await).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "POS_OAUTH_RESPONSE_INVALID");
        assert_eq!(bad_state.begin_seen.lock().unwrap().len(), 1);
        assert!(bad_state.url_seen.lock().unwrap().is_empty());

        let flipped = Arc::new(Probe {
            receipt_livemode: Some(true),
            ..make_probe()
        });
        let state = PosStripeOAuthHttpState::new(vec![target(flipped.clone())]).unwrap();
        let (status, value) =
            reply(state.execute_begin(&post_headers(), "acme", b"{}").await).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "POS_OAUTH_RESPONSE_INVALID");
        assert!(flipped.url_seen.lock().unwrap().is_empty());

        let wrong_state_url = oauth_authorize_url(CLIENT, CALLBACK, OTHER).unwrap();
        let thin_url = format!("{OAUTH_AUTHORIZE_BASE}?response_type=code&client_id={CLIENT}");
        for url in [
            "https://evil.example/steal".to_owned(),
            wrong_state_url,
            thin_url,
        ] {
            let foreign = Arc::new(Probe {
                url_override: Some(url),
                ..make_probe()
            });
            let state = PosStripeOAuthHttpState::new(vec![target(foreign)]).unwrap();
            let (status, value) =
                reply(state.execute_begin(&post_headers(), "acme", b"{}").await).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(value["error"]["code"], "POS_OAUTH_RESPONSE_INVALID");
        }
    });
}

#[test]
fn callback_redirects_to_settings_and_forwards_exact_state_and_code() {
    sqlx::test_block_on(async {
        let probe = Arc::new(make_probe());
        let state = PosStripeOAuthHttpState::new(vec![target(probe.clone())]).unwrap();
        let query = format!("state={STATE}&code=ac_test_123");
        let response = state
            .read_callback(&get_headers(), "acme", Some(&query))
            .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response.headers().get(header::LOCATION).unwrap(),
            "/holdings/acme/settings/stripe"
        );
        assert_eq!(
            probe.finish_seen.lock().unwrap().as_slice(),
            [format!("{HOST}|acme|{STATE}|ac_test_123")]
        );

        let mut browser = get_headers();
        browser.insert(
            "origin",
            HeaderValue::from_static("https://evil.example.test"),
        );
        browser.insert(
            "x-erpx-context-company",
            HeaderValue::from_static("company"),
        );
        let encoded = format!("code=ac%2Btest%3D&state={STATE}");
        let response = state.read_callback(&browser, "acme", Some(&encoded)).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            probe.finish_seen.lock().unwrap()[1],
            format!("{HOST}|acme|{STATE}|ac+test=")
        );

        let absolute = Arc::new(Probe {
            finish_location: "https://acme.example.test/holdings/acme/settings/stripe".into(),
            ..make_probe()
        });
        let state = PosStripeOAuthHttpState::new(vec![target(absolute)]).unwrap();
        let response = state
            .read_callback(&get_headers(), "acme", Some(&query))
            .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response.headers().get(header::LOCATION).unwrap(),
            "https://acme.example.test/holdings/acme/settings/stripe"
        );
    });
}

#[test]
fn callback_rejects_bad_queries_before_owner_io() {
    sqlx::test_block_on(async {
        let probe = Arc::new(make_probe());
        let state = PosStripeOAuthHttpState::new(vec![target(probe.clone())]).unwrap();
        let oversized_code = format!("state={STATE}&code={}", "x".repeat(4097));
        for (query, expected_code) in [
            (None, "VALIDATION_FAILED"),
            (Some(""), "VALIDATION_FAILED"),
            (
                Some("error=access_denied&state=0f8fad5b-d9cb-469f-a165-70867728950e&code=ac_x"),
                "STRIPE_CONNECT_CANCELLED",
            ),
            (
                Some("state=0f8fad5b-d9cb-469f-a165-70867728950e"),
                "VALIDATION_FAILED",
            ),
            (Some("code=ac_test_123"), "VALIDATION_FAILED"),
            (
                Some(
                    "state=0f8fad5b-d9cb-469f-a165-70867728950e&state=0f8fad5b-d9cb-469f-a165-70867728950e&code=ac_x",
                ),
                "VALIDATION_FAILED",
            ),
            (
                Some("state=0f8fad5b-d9cb-469f-a165-70867728950e&code=ac_x&code=ac_y"),
                "VALIDATION_FAILED",
            ),
            (
                Some("state=0f8fad5b-d9cb-469f-a165-70867728950e&code=ac_x&extra=1"),
                "VALIDATION_FAILED",
            ),
            (
                Some("state=not-a-uuid&code=ac_test_123"),
                "VALIDATION_FAILED",
            ),
            (
                Some("state=0f8fad5b-d9cb-469f-a165-70867728950e&code="),
                "VALIDATION_FAILED",
            ),
            (
                Some("state=0f8fad5b-d9cb-469f-a165-70867728950e&code=a%20b"),
                "VALIDATION_FAILED",
            ),
            (Some(oversized_code.as_str()), "VALIDATION_FAILED"),
        ] {
            let (status, value) =
                reply(state.read_callback(&get_headers(), "acme", query).await).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{query:?}");
            assert_eq!(value["error"]["code"], expected_code, "{query:?}");
        }
        assert!(probe.finish_seen.lock().unwrap().is_empty());

        let sandboxed = Arc::new(Probe {
            sandbox: true,
            ..make_probe()
        });
        let state = PosStripeOAuthHttpState::new(vec![target(sandboxed.clone())]).unwrap();
        let valid = format!("state={STATE}&code=ac_test_123");
        for query in [valid.as_str(), "error=access_denied"] {
            let (status, value) = reply(
                state
                    .read_callback(&get_headers(), "acme", Some(query))
                    .await,
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(value["error"]["code"], "POS_NATIVE_PROVIDER_REQUIRED");
        }
        assert!(sandboxed.finish_seen.lock().unwrap().is_empty());
    });
}

#[test]
fn callback_company_selector_must_resolve_to_exactly_one_target() {
    sqlx::test_block_on(async {
        let first = Arc::new(Probe {
            company: "acme-co".into(),
            ..make_probe()
        });
        let second = Arc::new(Probe {
            company: "acme-pos-thb".into(),
            ..make_probe()
        });
        let state =
            PosStripeOAuthHttpState::new(vec![target(first.clone()), target(second.clone())])
                .unwrap();
        let query = format!("state={STATE}&code=ac_test_123");

        let (status, value) = reply(
            state
                .read_callback(&get_headers(), "acme", Some(&query))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "POS_COMMAND_INVALID");
        assert!(first.finish_seen.lock().unwrap().is_empty());
        assert!(second.finish_seen.lock().unwrap().is_empty());

        let mut routed = get_headers();
        routed.insert(
            "x-erpx-context-company",
            HeaderValue::from_static("acme-pos-thb"),
        );
        let response = state.read_callback(&routed, "acme", Some(&query)).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert!(first.finish_seen.lock().unwrap().is_empty());
        assert_eq!(second.finish_seen.lock().unwrap().len(), 1);

        let mut unknown = get_headers();
        unknown.insert(
            "x-erpx-context-company",
            HeaderValue::from_static("unknown-co"),
        );
        let (status, value) =
            reply(state.read_callback(&unknown, "acme", Some(&query)).await).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");

        let mut empty = get_headers();
        empty.insert("x-erpx-context-company", HeaderValue::from_static(""));
        let mut duplicate = get_headers();
        duplicate.append(
            "x-erpx-context-company",
            HeaderValue::from_static("acme-co"),
        );
        duplicate.append(
            "x-erpx-context-company",
            HeaderValue::from_static("acme-co"),
        );
        let mut duplicate_host = get_headers();
        duplicate_host.append("host", HeaderValue::from_static("second.example.test"));
        for headers in [empty, duplicate, duplicate_host] {
            let (status, value) =
                reply(state.read_callback(&headers, "acme", Some(&query)).await).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(value["error"]["code"], "POS_COMMAND_INVALID");
        }

        let mut begin = post_headers();
        begin.insert(
            "x-erpx-context-company",
            HeaderValue::from_static("acme-co"),
        );
        let (status, _) = reply(state.execute_begin(&begin, "acme", b"{}").await).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(first.begin_seen.lock().unwrap().len(), 1);
        assert!(second.begin_seen.lock().unwrap().is_empty());
    });
}

#[test]
fn callback_rejects_foreign_locations_and_propagates_owner_errors() {
    sqlx::test_block_on(async {
        let query = format!("state={STATE}&code=ac_test_123");
        for location in [
            "//evil.example.test/settings",
            "http://acme.example.test/holdings/acme/settings/stripe",
            "https://acme.example.test/has space",
            "",
        ] {
            let probe = Arc::new(Probe {
                finish_location: location.into(),
                ..make_probe()
            });
            let state = PosStripeOAuthHttpState::new(vec![target(probe.clone())]).unwrap();
            let (status, value) = reply(
                state
                    .read_callback(&get_headers(), "acme", Some(&query))
                    .await,
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{location}");
            assert_eq!(value["error"]["code"], "POS_OAUTH_RESPONSE_INVALID");
            assert_eq!(probe.finish_seen.lock().unwrap().len(), 1);
        }

        let bound = Arc::new(Probe {
            finish_error: Some(BusinessError::new(
                FailureKind::Conflict,
                "POS_STRIPE_ACCOUNT_BOUND",
                "This Stripe account is already connected to another company",
            )),
            ..make_probe()
        });
        let state = PosStripeOAuthHttpState::new(vec![target(bound)]).unwrap();
        let (status, value) = reply(
            state
                .read_callback(&get_headers(), "acme", Some(&query))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(value["error"]["code"], "POS_STRIPE_ACCOUNT_BOUND");
    });
}

#[test]
fn domain_oauth_helpers_bind_state_callback_and_url_exactly() {
    assert_eq!(
        parse_oauth_begin_input(&serde_json::json!({})).unwrap(),
        false
    );
    assert_eq!(
        parse_oauth_begin_input(&serde_json::json!({"livemode": true})).unwrap(),
        true
    );
    assert_eq!(
        parse_oauth_begin_input(&serde_json::json!({"livemode": false})).unwrap(),
        false
    );
    for value in [
        serde_json::json!({"livemode": 1}),
        serde_json::json!({"livemode": null}),
        serde_json::json!({"country": "TH"}),
        serde_json::json!([]),
        serde_json::json!("x"),
    ] {
        let error = parse_oauth_begin_input(&value).unwrap_err();
        assert_eq!(error.code, "POS_COMMAND_INVALID");
    }

    assert!(valid_oauth_state(STATE));
    assert!(valid_oauth_state("0F8FAD5B-D9CB-469F-A165-70867728950E"));
    assert!(!valid_oauth_state("not-a-uuid"));
    assert!(!valid_oauth_state(""));
    assert!(!valid_oauth_state("0f8fad5b-d9cb-469f-a165-70867728950"));

    let url = oauth_authorize_url(CLIENT, CALLBACK, STATE).unwrap();
    assert!(valid_oauth_authorize_url(&url, STATE));
    assert!(!valid_oauth_authorize_url(&url, OTHER));
    assert!(!valid_oauth_authorize_url(
        &url.replace("scope=read_write", "scope=admin"),
        STATE
    ));
    assert!(!valid_oauth_authorize_url(
        &url.replace("connect.stripe.com", "connect.stripe.com.evil.example"),
        STATE
    ));
    assert!(!valid_oauth_authorize_url(
        &format!("{url}&state={STATE}"),
        STATE
    ));
    assert_eq!(
        oauth_authorize_url("", CALLBACK, STATE).unwrap_err().code,
        "POS_STRIPE_OAUTH_NOT_CONFIGURED"
    );
    assert_eq!(
        oauth_authorize_url("ca_x\nABC", CALLBACK, STATE)
            .unwrap_err()
            .code,
        "POS_STRIPE_OAUTH_NOT_CONFIGURED"
    );
    for (client, callback, state) in [
        (CLIENT, CALLBACK, "not-a-uuid"),
        (
            CLIENT,
            "http://acme.example.test/pos/connect/callback",
            STATE,
        ),
        (CLIENT, "https://acme.example.test/pos/connect/other", STATE),
        (
            CLIENT,
            "https://acme.example.test/pos/connect/callback ",
            STATE,
        ),
    ] {
        assert_eq!(
            oauth_authorize_url(client, callback, state)
                .unwrap_err()
                .code,
            "POS_COMMAND_INVALID"
        );
    }

    let callback =
        parse_connect_callback(Some(&format!("state={STATE}&code=ac_test_123"))).unwrap();
    assert_eq!(callback.state, STATE);
    assert_eq!(callback.code, "ac_test_123");
    assert_eq!(
        parse_connect_callback(Some("error=access_denied"))
            .unwrap_err()
            .code,
        "STRIPE_CONNECT_CANCELLED"
    );
    assert_eq!(
        parse_connect_callback(None).unwrap_err().code,
        "VALIDATION_FAILED"
    );

    assert_eq!(
        oauth_connection_state(true, true, true, Some("daily")),
        "ready"
    );
    assert_eq!(
        oauth_connection_state(false, true, true, Some("daily")),
        "onboarding"
    );
    assert_eq!(
        oauth_connection_state(true, false, true, Some("daily")),
        "onboarding"
    );
    assert_eq!(
        oauth_connection_state(true, true, false, Some("daily")),
        "onboarding"
    );
    assert_eq!(
        oauth_connection_state(true, true, true, Some("weekly")),
        "onboarding"
    );
}

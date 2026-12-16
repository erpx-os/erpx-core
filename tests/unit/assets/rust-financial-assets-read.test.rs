//! Pin/parity checks for the native financial-assets read family against the
//! retained Next GET shapes:
//!   GET /api/v1/holdings/{slug}/assets/financial-assets
//!   GET /api/v1/holdings/{slug}/assets/financial-assets/prerequisites
//!   GET /api/v1/holdings/{slug}/assets/financial-assets/{assetId}
//! No database and no server socket: a fake backend records the exact
//! Company it was bound to, and the router runs through tower oneshot.
use erpx_assets_server::public::financial_assets_http::{
    ACCOUNT_OPTIONS_SQL, ASSET_DETAIL_SQL, ASSET_LIST_SQL, DEPRECIATIONS_SQL, DISPOSALS_SQL,
    EVENTS_SQL, FinancialAssetsBackend, FinancialAssetsFuture, FinancialAssetsReadRequest,
    FinancialAssetsTarget, PERIOD_OPTIONS_SQL, PREREQ_ACCOUNTS_SQL, PREREQ_CHARTS_SQL,
    PREREQ_PERIODS_SQL, PREREQ_RATES_SQL, PgFinancialAssetsCapabilities, SOURCE_INVALID_SQL,
    Subpath, financial_assets_router, parse_subpath, strip_rate_trailing_zeros,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

struct FakeBackend {
    calls: Arc<Mutex<Vec<(String, Option<String>)>>>,
}

impl FinancialAssetsBackend for FakeBackend {
    fn workspace<'a>(
        &'a self,
        request: FinancialAssetsReadRequest<'a>,
        asset_id: Option<&'a str>,
    ) -> FinancialAssetsFuture<'a, Value> {
        self.calls
            .lock()
            .unwrap()
            .push((request.company.to_owned(), asset_id.map(str::to_owned)));
        Box::pin(async move {
            Ok(json!({
                "companyId": request.company,
                "available": true,
                "assetId": asset_id,
                "assets": [],
            }))
        })
    }

    fn prerequisites<'a>(
        &'a self,
        request: FinancialAssetsReadRequest<'a>,
    ) -> FinancialAssetsFuture<'a, Value> {
        Box::pin(async move {
            Ok(json!({"companyId": request.company, "available": true, "charts": []}))
        })
    }
}

struct ErrBackend {
    workspace_error: Option<BusinessError>,
    prerequisites_error: Option<BusinessError>,
}

impl FinancialAssetsBackend for ErrBackend {
    fn workspace<'a>(
        &'a self,
        _request: FinancialAssetsReadRequest<'a>,
        _asset_id: Option<&'a str>,
    ) -> FinancialAssetsFuture<'a, Value> {
        let error = self.workspace_error.clone();
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(json!({"available": true})),
            }
        })
    }

    fn prerequisites<'a>(
        &'a self,
        _request: FinancialAssetsReadRequest<'a>,
    ) -> FinancialAssetsFuture<'a, Value> {
        let error = self.prerequisites_error.clone();
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(json!({"available": true})),
            }
        })
    }
}

fn target(host: &str, slug: &str, backend: Arc<FakeBackend>) -> FinancialAssetsTarget {
    FinancialAssetsTarget {
        host: host.to_owned(),
        holding_slug: slug.to_owned(),
        company_id: "acme:co".to_owned(),
        backend,
    }
}

fn router() -> axum::Router {
    let backend = Arc::new(FakeBackend {
        calls: Arc::new(Mutex::new(Vec::new())),
    });
    financial_assets_router(vec![target("acme.example.test", "acme", backend)]).unwrap()
}

fn err_router(backend: Arc<dyn FinancialAssetsBackend>) -> axum::Router {
    financial_assets_router(vec![FinancialAssetsTarget {
        host: "acme.example.test".to_owned(),
        holding_slug: "acme".to_owned(),
        company_id: "acme:co".to_owned(),
        backend,
    }])
    .unwrap()
}

async fn get_full(
    app: &axum::Router,
    uri: &str,
    host: &str,
) -> (axum::http::StatusCode, axum::http::HeaderMap, Value) {
    let request = axum::http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", host)
        .body(axum::body::Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&bytes)}))
    };
    (status, headers, value)
}

async fn get(app: &axum::Router, uri: &str, host: &str) -> (axum::http::StatusCode, Value) {
    let request = axum::http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", host)
        .body(axum::body::Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&bytes)}))
    };
    (status, value)
}

#[test]
fn retained_get_subpaths_are_the_only_accepted_shapes() {
    assert!(matches!(parse_subpath(""), Some(Subpath::Root)));
    assert!(matches!(
        parse_subpath("prerequisites"),
        Some(Subpath::Prerequisites)
    ));
    assert!(matches!(
        parse_subpath("asset-42"),
        Some(Subpath::Asset(ref id)) if id == "asset-42"
    ));
    // The retained catch-all treats any other single segment as an asset
    // id lookup, however long or punctuated; the lookup then 404s.
    assert!(matches!(
        parse_subpath(&"a".repeat(201)),
        Some(Subpath::Asset(_))
    ));
    assert!(matches!(
        parse_subpath("asset_1.2"),
        Some(Subpath::Asset(ref id)) if id == "asset_1.2"
    ));
    for rejected in ["charts", "accounts", "periods", "rates", "disposals", "asset-1/edit", "a/b"] {
        assert!(parse_subpath(rejected).is_none(), "path: {rejected}");
    }
}

#[test]
fn owner_sql_is_company_scoped() {
    assert!(ASSET_LIST_SQL.contains("FROM finance_assets WHERE company_id=$1"));
    assert!(DISPOSALS_SQL.contains("finance_asset_disposals"));
    assert!(SOURCE_INVALID_SQL.contains("finance_asset_policy_runs"));
    assert!(SOURCE_INVALID_SQL.contains("d.company_id<>a.company_id"));
    // TS parity: detail carries created_by for the same-person recognition
    // gate, and the invalid guard covers the physical link/work sources.
    assert!(ASSET_DETAIL_SQL.contains("a.created_by"));
    assert!(SOURCE_INVALID_SQL.contains("operational_asset_finance_links"));
    assert!(SOURCE_INVALID_SQL.contains("maintenance_work_orders"));
    // TS JS-side filters live in the native SQL; epoch columns are BIGINT
    // milliseconds in the schema, so no EXTRACT may reappear; entry and
    // period dates are day-sliced like the retained `.slice(0, 10)`.
    assert!(ASSET_DETAIL_SQL.contains("LEFT JOIN finance_accounts"));
    assert!(ASSET_DETAIL_SQL.contains("has_account"));
    assert!(ACCOUNT_OPTIONS_SQL.contains("a.status='active'"));
    assert!(PERIOD_OPTIONS_SQL.contains("state='open'"));
    assert!(PERIOD_OPTIONS_SQL.contains("left(start_date,10)"));
    assert!(PREREQ_CHARTS_SQL.contains("c.status='active'"));
    assert!(PREREQ_ACCOUNTS_SQL.contains("a.status='active'"));
    assert!(PREREQ_PERIODS_SQL.contains("left(p.start_date,10)"));
    assert!(PREREQ_RATES_SQL.contains("left(r.effective_date::text,10)"));
    assert!(!PREREQ_RATES_SQL.contains("EXTRACT"));
    assert!(EVENTS_SQL.contains("created_at"));
    assert!(!EVENTS_SQL.contains("EXTRACT"));
    assert!(DISPOSALS_SQL.contains("left(entry_date,10)"));
    assert!(DEPRECIATIONS_SQL.contains("left(entry_date,10)"));
}

#[test]
fn rate_text_strips_decimal_trailing_zeros_like_ts() {
    assert_eq!(strip_rate_trailing_zeros("36.500000000000000000"), "36.5");
    assert_eq!(strip_rate_trailing_zeros("36.000000000000000000"), "36");
    assert_eq!(strip_rate_trailing_zeros("0.5000"), "0.5");
    assert_eq!(strip_rate_trailing_zeros("10.10"), "10.1");
    assert_eq!(strip_rate_trailing_zeros("1.2345"), "1.2345");
    assert_eq!(strip_rate_trailing_zeros("100"), "100");
}

#[test]
fn composition_constructors_keep_the_registered_triple_and_deny_by_default() {
    let backend = Arc::new(FakeBackend {
        calls: Arc::new(Mutex::new(Vec::new())),
    });
    let target = FinancialAssetsTarget::new(
        "acme.example.test",
        "acme",
        "acme:co",
        backend as Arc<dyn FinancialAssetsBackend>,
    );
    assert_eq!(target.host, "acme.example.test");
    assert_eq!(target.holding_slug, "acme");
    assert_eq!(target.company_id, "acme:co");
    assert!(financial_assets_router(vec![target]).is_ok());

    let defaults = PgFinancialAssetsCapabilities::default();
    assert_eq!(defaults, PgFinancialAssetsCapabilities {
        can_create: false,
        can_read_physical_register: false,
        can_register_physical: false,
        can_write: false,
        can_approve: false,
        independent: false,
        recognition_settled: false,
        disposal_settled: false,
        can_create_chart: false,
        can_create_account: false,
        can_create_period: false,
        can_confirm_rate: false,
    });
}

#[test]
fn router_requires_distinct_registered_targets() {
    let backend = Arc::new(FakeBackend {
        calls: Arc::new(Mutex::new(Vec::new())),
    });
    assert!(financial_assets_router(vec![target("acme.example.test", "acme", backend.clone())]).is_ok());
    assert!(financial_assets_router(Vec::new()).is_err());
    assert!(financial_assets_router(vec![
        target("acme.example.test", "acme", backend.clone()),
        target("acme.example.test", "acme", backend),
    ])
    .is_err());
}

#[tokio::test]
async fn get_shapes_match_the_retained_next_contract() {
    let app = router();
    let base = "/api/v1/holdings/acme/assets/financial-assets";

    let (status, body) = get(&app, base, "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body["data"]["workspace"]["companyId"], "acme:co");
    assert_eq!(body["data"]["workspace"]["assetId"], Value::Null);
    assert_eq!(body["data"]["prerequisites"]["companyId"], "acme:co");

    let (status, body) = get(&app, &format!("{base}/asset-42"), "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body["data"]["workspace"]["assetId"], "asset-42");

    let (status, body) = get(&app, &format!("{base}/prerequisites"), "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body["data"]["companyId"], "acme:co");
    assert!(body.get("workspace").is_none());

    for uri in [
        format!("{base}/charts"),
        format!("{base}/asset-1/edit"),
    ] {
        let (status, _) = get(&app, &uri, "acme.example.test").await;
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND, "uri: {uri}");
    }

    let (status, _) = get(&app, base, "other.example.test").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn success_bodies_and_cache_header_are_exact() {
    let app = router();
    let base = "/api/v1/holdings/acme/assets/financial-assets";

    let (status, headers, body) = get_full(&app, base, "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(headers.get("cache-control").unwrap(), "private, no-store");
    assert_eq!(
        body,
        json!({"data": {
            "workspace": {"companyId": "acme:co", "available": true, "assetId": null, "assets": []},
            "prerequisites": {"companyId": "acme:co", "available": true, "charts": []},
        }})
    );

    let (status, _, body) = get_full(&app, &format!("{base}/asset-42"), "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(
        body,
        json!({"data": {
            "workspace": {"companyId": "acme:co", "available": true, "assetId": "asset-42", "assets": []},
            "prerequisites": {"companyId": "acme:co", "available": true, "charts": []},
        }})
    );

    let (status, headers, body) =
        get_full(&app, &format!("{base}/prerequisites"), "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(headers.get("cache-control").unwrap(), "private, no-store");
    assert_eq!(
        body,
        json!({"data": {"companyId": "acme:co", "available": true, "charts": []}})
    );
}

#[tokio::test]
async fn router_error_bodies_are_exact() {
    let app = router();
    let base = "/api/v1/holdings/acme/assets/financial-assets";
    let workspace_gone =
        json!({"error": {"code": "NOT_FOUND", "message": "Workspace not found."}});
    let choose = json!({"error": {
        "code": "NOT_FOUND",
        "message": "Choose an Assets financial record or its prerequisites.",
    }});

    // Unknown slug and unknown host resolve to the same workspace 404 the
    // retained HOLDING_NOT_FOUND mapping produces.
    let (status, body) = get(
        &app,
        "/api/v1/holdings/nope/assets/financial-assets",
        "acme.example.test",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    assert_eq!(body, workspace_gone);

    let (status, body) = get(&app, base, "other.example.test").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    assert_eq!(body, workspace_gone);

    // Reserved segments and multi-segment tails keep the retained shape 404.
    for uri in [
        format!("{base}/charts"),
        format!("{base}/accounts"),
        format!("{base}/periods"),
        format!("{base}/rates"),
        format!("{base}/disposals"),
        format!("{base}/asset-1/edit"),
    ] {
        let (status, body) = get(&app, &uri, "acme.example.test").await;
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND, "uri: {uri}");
        assert_eq!(body, choose, "uri: {uri}");
    }

    // A duplicated Host header is the one unambiguous-request 422.
    let request = axum::http::Request::builder()
        .method("GET")
        .uri(base)
        .header("host", "acme.example.test")
        .header("host", "acme.example.test")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({"error": {
            "code": "ASSETS_FINANCIAL_REQUEST_INVALID",
            "message": "Use one unambiguous Assets financial read request.",
        }})
    );
}

#[tokio::test]
async fn backend_error_bodies_are_exact() {
    let base = "/api/v1/holdings/acme/assets/financial-assets";

    let app = err_router(Arc::new(ErrBackend {
        workspace_error: Some(BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        )),
        prerequisites_error: None,
    }));
    let (status, body) = get(&app, base, "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED);
    assert_eq!(
        body,
        json!({"error": {"code": "UNAUTHENTICATED", "message": "Sign in to continue."}})
    );

    let app = err_router(Arc::new(ErrBackend {
        workspace_error: None,
        prerequisites_error: Some(BusinessError::new(
            FailureKind::Forbidden,
            "FORBIDDEN",
            "This action is unavailable in your current role.",
        )),
    }));
    let (status, body) = get(&app, &format!("{base}/prerequisites"), "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    assert_eq!(
        body,
        json!({"error": {
            "code": "FORBIDDEN",
            "message": "This action is unavailable in your current role.",
        }})
    );

    let app = err_router(Arc::new(ErrBackend {
        workspace_error: Some(BusinessError::new(
            FailureKind::NotFound,
            "ASSET_NOT_FOUND",
            "Asset not found.",
        )),
        prerequisites_error: None,
    }));
    let (status, body) = get(&app, &format!("{base}/asset-42"), "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    assert_eq!(
        body,
        json!({"error": {"code": "ASSET_NOT_FOUND", "message": "Asset not found."}})
    );

    let app = err_router(Arc::new(ErrBackend {
        workspace_error: Some(BusinessError::new(
            FailureKind::Conflict,
            "ASSETS_FINANCIAL_SOURCE_CHANGED",
            "The original Asset financial/physical owner relationship requires review.",
        )),
        prerequisites_error: None,
    }));
    let (status, body) = get(&app, &format!("{base}/asset-42"), "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::CONFLICT);
    assert_eq!(
        body,
        json!({"error": {
            "code": "ASSETS_FINANCIAL_SOURCE_CHANGED",
            "message": "The original Asset financial/physical owner relationship requires review.",
        }})
    );

    let app = err_router(Arc::new(ErrBackend {
        workspace_error: None,
        prerequisites_error: Some(BusinessError::new(
            FailureKind::Unavailable,
            "ASSETS_FINANCIAL_READ_UNAVAILABLE",
            "The native Assets financial read is unavailable.",
        )),
    }));
    let (status, body) = get(&app, base, "acme.example.test").await;
    assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        body,
        json!({"error": {
            "code": "ASSETS_FINANCIAL_READ_UNAVAILABLE",
            "message": "The native Assets financial read is unavailable.",
        }})
    );
}

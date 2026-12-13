//! Exact `GET .../pos` dispatch parity: the retained Next route serves
//! `tab=settings|reports` from the backoffice read and every other query
//! (including history `cursor` and `finance=1`) from the workspace read.
//! The native router must reproduce that split on the exact path so the
//! gateway can pin it and the Next route can be deleted. Exercised without
//! a socket; composition mounting is unchanged.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, StatusCode, body::to_bytes, header, serde_json,
};
use erpx_platform_shared_server::public::CompanyId;
use erpx_pos_server::public::read::{
    POS_PERMISSION_NAMES, PosBackofficeExternalSources, PosBackofficeHttpRequest,
    PosBackofficeWorkspaceHttpResponse, PosReadActor, assemble_backoffice,
};
use erpx_pos_server::public::read_http::{
    PosWorkspaceHttpBackend, PosWorkspaceHttpFuture, PosWorkspaceHttpRequest, PosWorkspaceHttpResponse,
    PosWorkspaceHttpState, PosWorkspaceHttpTarget, pos_workspace_router,
};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

#[derive(Default)]
struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
}

fn permissions() -> serde_json::Value {
    serde_json::json!(
        POS_PERMISSION_NAMES
            .iter()
            .map(|name| ((*name).to_owned(), serde_json::json!(name == &"pos.read")))
            .collect::<serde_json::Map<String, serde_json::Value>>()
    )
}

fn data() -> serde_json::Value {
    serde_json::json!({
        "businessDate": "2027-01-15",
        "registers": [], "settings": null, "shifts": [], "cashMovements": [],
        "cashSummary": {"pendingCount": 0, "pendingMinor": 0, "approvedCount": 0, "approvedMinor": 0},
        "day": {"businessDate": "2027-01-15", "state": "open", "close": null},
        "sales": [], "sale": null, "lines": [], "payments": [],
        "permissions": permissions(),
        "entitlements": {"packageEnforced": false, "roomChargeEnabled": true},
        "purchases": null, "userId": "cashier", "companyId": "company", "branchId": "branch"
    })
}

fn backoffice_actor() -> PosReadActor {
    PosReadActor {
        user_id: "configurator".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: None,
        department_id: None,
        permissions: vec!["pos.configure".into(), "finance.read".into()],
        modules: vec!["pos".into()],
        expires_at: i64::MAX,
    }
}

impl PosWorkspaceHttpBackend for Probe {
    fn company_id(&self) -> &str {
        "company"
    }
    fn read<'a>(
        &'a self,
        request: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "read|{}|{}|{}",
                request.query.tab.map_or("-", |tab| tab.as_str()),
                request.query.finance_mode,
                request.query.cursor.as_deref().unwrap_or("-")
            ));
            Ok(PosWorkspaceHttpResponse {
                data: data(),
                context: serde_json::json!({"userId": "cashier", "companyId": "company"}),
            })
        })
    }
    fn read_backoffice<'a>(
        &'a self,
        request: PosBackofficeHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosBackofficeWorkspaceHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "backoffice|{}|{}",
                request.query.tab.unwrap().as_str(),
                request.finance_mode
            ));
            let data = assemble_backoffice(
                &backoffice_actor(),
                request.query.tab.unwrap(),
                Default::default(),
                PosBackofficeExternalSources {
                    company_name: "Company".into(),
                    ..Default::default()
                },
                serde_json::Value::Null,
                request.finance_mode,
            )?;
            Ok(PosBackofficeWorkspaceHttpResponse {
                data,
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }
}

fn target(backend: Arc<dyn PosWorkspaceHttpBackend>) -> PosWorkspaceHttpTarget {
    PosWorkspaceHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }
}

fn headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("host", "acme.example.test"),
        ("origin", "https://acme.example.test"),
        ("x-erpx-context-company", "company"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
}

fn state(probe: Arc<Probe>) -> PosWorkspaceHttpState {
    PosWorkspaceHttpState::new(vec![target(probe)]).unwrap()
}

#[tokio::test]
async fn exact_dispatches_settings_and_reports_to_backoffice() {
    let probe = Arc::new(Probe::default());
    let state = state(probe.clone());
    for (query, finance) in [
        (Some("tab=settings"), "backoffice|settings|false"),
        (Some("tab=reports&finance=1"), "backoffice|reports|true"),
        (Some("tab=%73ettings"), "backoffice|settings|false"),
    ] {
        let response = state.read_exact(&headers(), "acme", query).await;
        assert_eq!(response.status(), StatusCode::OK, "{query:?}");
        assert_eq!(probe.seen.lock().unwrap().last().unwrap(), finance);
    }
}

#[tokio::test]
async fn exact_dispatches_other_queries_to_workspace_with_cursor_and_finance() {
    let probe = Arc::new(Probe::default());
    let state = state(probe.clone());
    for (query, seen) in [
        (None, "read|-|false|-"),
        (Some("tab=history&cursor=abc&finance=1"), "read|history|true|abc"),
        (Some("tab=shifts&limit=2"), "read|shifts|false|-"),
    ] {
        let response = state.read_exact(&headers(), "acme", query).await;
        assert_eq!(response.status(), StatusCode::OK, "{query:?}");
        assert_eq!(probe.seen.lock().unwrap().last().unwrap(), seen);
    }
}

#[tokio::test]
async fn exact_rejects_unknown_tab() {
    let state = state(Arc::new(Probe::default()));
    let response = state
        .read_exact(&headers(), "acme", Some("tab=unknown"))
        .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["error"]["code"], "POS_REQUEST_INVALID");
}

#[tokio::test]
async fn router_serves_the_exact_pos_path_alongside_workspace() {
    let probe = Arc::new(Probe::default());
    let router = pos_workspace_router(vec![target(probe.clone())]).unwrap();
    let get = |uri: &'static str| {
        erpx_platform_runtime_server::public::http_support::Request::builder()
            .uri(uri)
            .header(header::HOST, "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("x-erpx-context-company", "company")
            .body(erpx_platform_runtime_server::public::http_support::body::Body::empty())
            .unwrap()
    };
    let response = router
        .clone()
        .oneshot(get("/api/v1/holdings/acme/pos?tab=settings"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(probe.seen.lock().unwrap().last().unwrap(), "backoffice|settings|false");
    let response = router
        .oneshot(get("/api/v1/holdings/acme/pos/workspace?tab=shifts"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(probe.seen.lock().unwrap().last().unwrap(), "read|shifts|false|-");
}

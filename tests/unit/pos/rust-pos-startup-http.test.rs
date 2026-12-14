//! Owner-local HTTP adapter tests for the native POS startup discovery read.
//! The exact owner dispatch is exercised without opening a socket; mounting
//! the router into the shared composition backend remains an integration step.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, StatusCode, body::to_bytes, header, serde_json,
};
use erpx_pos_server::public::startup_http::{
    MappingUnavailable, PosStartupHttpBackend, StartupHttpFuture, PosStartupHttpState,
    PosStartupHttpTarget, PostingSetupView, PrerequisitesUnavailable, PrerequisitesView,
    STARTUP_PATH, StartupHttpRequest, StartupWorkspaceView, WorkspaceUnavailable,
    pos_startup_router,
};
use std::sync::Arc;

struct Unavailable;

impl PosStartupHttpBackend for Unavailable {
    fn company_id(&self) -> &str {
        "company"
    }

    fn prerequisites<'a>(
        &'a self,
        _: StartupHttpRequest<'a>,
    ) -> StartupHttpFuture<'a, PrerequisitesView> {
        Box::pin(async {
            Ok(PrerequisitesView::unavailable(
                "company".to_owned(),
                PrerequisitesUnavailable::AuthorityRequired,
            ))
        })
    }

    fn mapping<'a>(
        &'a self,
        _: StartupHttpRequest<'a>,
    ) -> StartupHttpFuture<'a, PostingSetupView> {
        Box::pin(async {
            Ok(PostingSetupView::unavailable(
                "company".to_owned(),
                MappingUnavailable::AuthorityRequired,
            ))
        })
    }

    fn workspace<'a>(
        &'a self,
        _: StartupHttpRequest<'a>,
    ) -> StartupHttpFuture<'a, StartupWorkspaceView> {
        Box::pin(async {
            Ok(StartupWorkspaceView::unavailable(
                "company".to_owned(),
                WorkspaceUnavailable::AuthorityRequired,
            ))
        })
    }
}

fn target(backend: Arc<dyn PosStartupHttpBackend>) -> PosStartupHttpTarget {
    PosStartupHttpTarget {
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

#[test]
fn startup_path_and_target_configuration_are_exact() {
    assert_eq!(STARTUP_PATH, "/api/v1/holdings/{holding_slug}/pos/startup");
    let backend = Arc::new(Unavailable);
    assert!(pos_startup_router(vec![target(backend.clone())]).is_ok());
    assert!(pos_startup_router(vec![target(backend.clone()), target(backend.clone())]).is_err());
    for origin in ["http://acme.example.test", "https://acme.example.test:0"] {
        assert!(
            pos_startup_router(vec![PosStartupHttpTarget {
                origin: origin.into(),
                ..target(backend.clone())
            }])
            .is_err()
        );
    }
    for slug in ["", "Bad Slug", "ACME"] {
        assert!(
            pos_startup_router(vec![PosStartupHttpTarget {
                holding_slug: slug.into(),
                ..target(backend.clone())
            }])
            .is_err()
        );
    }
}

#[test]
fn exact_get_returns_unavailable_triple_under_data() {
    sqlx::test_block_on(async {
        let state = PosStartupHttpState::new(vec![target(Arc::new(Unavailable))]).unwrap();
        let response = state.read(&headers(), "acme").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 1);
        assert_eq!(value["data"].as_object().unwrap().len(), 3);
        for key in ["prerequisites", "mapping", "workspace"] {
            assert_eq!(value["data"][key]["companyId"], "company");
            assert_eq!(value["data"][key]["available"], false);
            assert_eq!(
                value["data"][key]["unavailableReason"],
                "authority-required"
            );
            assert_eq!(value["data"][key]["contextKey"], serde_json::Value::Null);
        }
        assert_eq!(
            value["data"]["workspace"]["unavailableReason"],
            "authority-required"
        );
    });
}

#[test]
fn unknown_holding_and_missing_company_fail_closed() {
    sqlx::test_block_on(async {
        let state = PosStartupHttpState::new(vec![target(Arc::new(Unavailable))]).unwrap();
        let unknown = state.read(&headers(), "other").await;
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        let mut no_company = headers();
        no_company.remove("x-erpx-context-company");
        let missing = state.read(&no_company, "acme").await;
        assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = to_bytes(missing.into_body(), 1 << 20).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["error"]["code"], "POS_STARTUP_REQUEST_INVALID");
    });
}

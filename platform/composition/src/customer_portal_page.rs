use crate::private_development_api::{
    LocalWebBundleFormsState, local_web_bundle_registered_host_entry, local_web_bundle_serve,
};
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::get;
use erpx_customer_360_server::public::customer_portal_http::{
    CustomerPortalHttpBackend, CustomerPortalHttpReadRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::{path::PathBuf, sync::Arc};

pub type CustomerPortalPageFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>>;

pub trait CustomerPortalPageAuthority: Send + Sync {
    fn authorize<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> CustomerPortalPageFuture<'a>;
}

pub struct PortalPageAuthority(pub Arc<dyn CustomerPortalHttpBackend>);

impl CustomerPortalPageAuthority for PortalPageAuthority {
    fn authorize<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> CustomerPortalPageFuture<'a> {
        Box::pin(async move {
            self.0
                .projection(CustomerPortalHttpReadRequest {
                    host,
                    holding_slug,
                    headers,
                })
                .await?;
            Ok(())
        })
    }
}

pub struct CustomerPortalPageTarget {
    pub host: String,
    pub holding_slug: String,
    pub authority: Arc<dyn CustomerPortalPageAuthority>,
}

struct CustomerPortalPageState {
    targets: BTreeMap<(String, String), Arc<dyn CustomerPortalPageAuthority>>,
    bundle: LocalWebBundleFormsState,
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug != "tickets"
        && slug != "enroll"
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn page_headers(response: &mut Response) {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
}

fn page_not_found() -> Response {
    (StatusCode::NOT_FOUND, "Not Found").into_response()
}

fn page_status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn page_error(error: BusinessError) -> Response {
    let mut response = (
        page_status(error.kind),
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response();
    page_headers(&mut response);
    response
}

fn page_authority(
    state: &CustomerPortalPageState,
    headers: &HeaderMap,
    slug: &str,
) -> Option<(String, Arc<dyn CustomerPortalPageAuthority>)> {
    if !valid_slug(slug) {
        return None;
    }
    if !local_web_bundle_registered_host_entry(&state.bundle.hosts, headers, slug) {
        return None;
    }
    let mut hosts = headers.get_all(header::HOST).iter();
    let host = hosts.next()?;
    if hosts.next().is_some() {
        return None;
    }
    let presented = host.to_str().ok()?;
    let authority = state.targets.get(&(presented.to_owned(), slug.to_owned()))?;
    Some((presented.to_owned(), authority.clone()))
}

async fn customer_portal_page(
    State(state): State<Arc<CustomerPortalPageState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some((host, authority)) = page_authority(&state, &headers, &slug) else {
        return page_not_found();
    };
    match authority.authorize(&host, &slug, &headers).await {
        Ok(()) => local_web_bundle_serve(&state.bundle.dir, "").await,
        Err(error) => page_error(error),
    }
}

pub fn customer_portal_page_router(
    targets: Vec<CustomerPortalPageTarget>,
    dir: PathBuf,
) -> Result<Router, &'static str> {
    let hosts: Vec<(String, String)> = targets
        .iter()
        .map(|target| (target.host.clone(), target.holding_slug.clone()))
        .collect();
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host, target.holding_slug), target.authority)
                .is_some()
        {
            return Err("PRIVATE_API_CUSTOMER_PORTAL_PAGES_INVALID");
        }
    }
    if configured.is_empty() {
        return Err("PRIVATE_API_CUSTOMER_PORTAL_PAGES_INVALID");
    }
    Ok(Router::new()
        .route(
            "/customer-portal/{holding_slug}",
            get(customer_portal_page),
        )
        .with_state(Arc::new(CustomerPortalPageState {
            targets: configured,
            bundle: LocalWebBundleFormsState { dir, hosts },
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    #[derive(Clone, Copy)]
    enum PageResult {
        Authorized,
        Unauthenticated,
        Forbidden,
    }

    struct StubAuthority {
        result: PageResult,
    }

    impl CustomerPortalPageAuthority for StubAuthority {
        fn authorize<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> CustomerPortalPageFuture<'a> {
            let result = self.result;
            Box::pin(async move {
                match result {
                    PageResult::Authorized => Ok(()),
                    PageResult::Unauthenticated => Err(BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in required.",
                    )),
                    PageResult::Forbidden => Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "CUSTOMER_PORTAL_SCOPE_REQUIRED",
                        "Choose the authorized customer portal.",
                    )),
                }
            })
        }
    }

    fn target_with(result: PageResult) -> CustomerPortalPageTarget {
        CustomerPortalPageTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            authority: Arc::new(StubAuthority { result }),
        }
    }

    fn page_target(host: &str, slug: &str) -> CustomerPortalPageTarget {
        CustomerPortalPageTarget {
            host: host.into(),
            holding_slug: slug.into(),
            authority: Arc::new(StubAuthority {
                result: PageResult::Authorized,
            }),
        }
    }

    fn test_dir() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "erpx-customer-portal-page-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dom")).unwrap();
        std::fs::write(root.join("dom").join("index.html"), "dom index").unwrap();
        root.join("dom")
    }

    async fn get_page(router: &Router, uri: &str, hosts: &[&str]) -> (StatusCode, String, String) {
        let mut builder = Request::builder().method("GET").uri(uri);
        for host in hosts {
            builder = builder.header("host", *host);
        }
        let response = router
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            content_type,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    fn json_body(body: &str) -> serde_json::Value {
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null)
    }

    #[test]
    fn customer_portal_pages_reject_empty_duplicate_and_invalid_targets() {
        let dir = test_dir();
        assert_eq!(
            customer_portal_page_router(vec![], dir.clone()).map(|_| ()).unwrap_err(),
            "PRIVATE_API_CUSTOMER_PORTAL_PAGES_INVALID"
        );
        assert_eq!(
            customer_portal_page_router(
                vec![
                    target_with(PageResult::Authorized),
                    target_with(PageResult::Authorized),
                ],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_CUSTOMER_PORTAL_PAGES_INVALID"
        );
        assert_eq!(
            customer_portal_page_router(
                vec![CustomerPortalPageTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "ACME".into(),
                    authority: Arc::new(StubAuthority {
                        result: PageResult::Authorized,
                    }),
                }],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_CUSTOMER_PORTAL_PAGES_INVALID"
        );
        for slug in ["tickets", "enroll"] {
            assert_eq!(
                customer_portal_page_router(
                    vec![page_target("acme.example.test", slug)],
                    dir.clone()
                )
                .map(|_| ())
                .unwrap_err(),
                "PRIVATE_API_CUSTOMER_PORTAL_PAGES_INVALID"
            );
        }
        assert_eq!(
            customer_portal_page_router(
                vec![CustomerPortalPageTarget {
                    host: String::new(),
                    holding_slug: "acme".into(),
                    authority: Arc::new(StubAuthority {
                        result: PageResult::Authorized,
                    }),
                }],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_CUSTOMER_PORTAL_PAGES_INVALID"
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn customer_portal_pages_serve_shell_only_on_exact_registered_host() {
        let dir = test_dir();
        let router = customer_portal_page_router(
            vec![target_with(PageResult::Authorized)],
            dir.clone(),
        )
        .expect("router");
        for uri in ["/customer-portal/acme", "/customer-portal/acme?order=binding-1"] {
            let (status, content_type, body) = get_page(&router, uri, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let page = "/customer-portal/acme";
        for (uri, present) in [
            ("/customer-portal/northstar".to_owned(), vec!["acme.example.test"]),
            (page.to_owned(), vec!["northstar.example.test"]),
            (page.to_owned(), vec!["unknown.example.test"]),
            (page.to_owned(), vec!["ACME.EXAMPLE.TEST"]),
            (page.to_owned(), vec!["acme.example.test:443"]),
            (page.to_owned(), vec!["ACME.EXAMPLE.TEST:443"]),
            (page.to_owned(), vec!["acme.example.test:8443"]),
            (page.to_owned(), vec!["acme.example.test:443:443"]),
            (page.to_owned(), vec![]),
            (
                page.to_owned(),
                vec!["acme.example.test", "northstar.example.test"],
            ),
            ("/customer-portal/ACME".to_owned(), vec!["acme.example.test"]),
            ("/customer-portal/tickets".to_owned(), vec!["acme.example.test"]),
            ("/customer-portal/enroll".to_owned(), vec!["acme.example.test"]),
            ("/customer-portal/tickets/".to_owned(), vec!["acme.example.test"]),
            (
                "/customer-portal/acme/tickets".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/customer-portal/acme/".to_owned(),
                vec!["acme.example.test"],
            ),
        ] {
            let (status, _, _) = get_page(&router, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let ambiguous = customer_portal_page_router(
            vec![
                target_with(PageResult::Authorized),
                page_target("amb.example.test", "acme"),
                page_target("amb.example.test", "northstar"),
            ],
            dir.clone(),
        )
        .expect("router");
        for (uri, present) in [
            (page.to_owned(), vec!["amb.example.test"]),
            (
                "/customer-portal/northstar".to_owned(),
                vec!["amb.example.test"],
            ),
        ] {
            let (status, _, _) = get_page(&ambiguous, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(page)
                    .header("host", "acme.example.test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn customer_portal_pages_reject_unauthenticated_request() {
        let dir = test_dir();
        let router = customer_portal_page_router(
            vec![target_with(PageResult::Unauthenticated)],
            dir.clone(),
        )
        .expect("router");
        let (status, _, body) = get_page(&router, "/customer-portal/acme", &["acme.example.test"]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json_body(&body)["error"]["code"], "UNAUTHENTICATED");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn customer_portal_pages_reject_cross_scope_actor() {
        let dir = test_dir();
        let router = customer_portal_page_router(
            vec![target_with(PageResult::Forbidden)],
            dir.clone(),
        )
        .expect("router");
        let (status, _, body) = get_page(&router, "/customer-portal/acme", &["acme.example.test"]).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            json_body(&body)["error"]["code"],
            "CUSTOMER_PORTAL_SCOPE_REQUIRED"
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

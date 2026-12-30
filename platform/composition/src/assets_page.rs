use crate::private_development_api::{LocalWebBundleFormsState, local_web_bundle_page_serve};
use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use std::path::PathBuf;
use std::sync::Arc;

fn assets_register_id(id: &str) -> bool {
    id.trim() == id
        && !id.is_empty()
        && id != "."
        && id != ".."
        && id.chars().count() <= 180
        && id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

async fn assets_register_page(
    state: &Arc<LocalWebBundleFormsState>,
    headers: HeaderMap,
    slug: &str,
    id: &str,
) -> Response {
    local_web_bundle_page_serve(state, &headers, slug, None, None, assets_register_id(id)).await
}

async fn assets_register_file(
    State(state): State<Arc<LocalWebBundleFormsState>>,
    headers: HeaderMap,
    Path((slug, id)): Path<(String, String)>,
) -> Response {
    assets_register_page(&state, headers, &slug, &id).await
}

async fn assets_register_list_file(
    State(state): State<Arc<LocalWebBundleFormsState>>,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> Response {
    local_web_bundle_page_serve(&state, &headers, &slug, None, None, true).await
}

async fn assets_accounting_list_file(
    State(state): State<Arc<LocalWebBundleFormsState>>,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> Response {
    assets_register_list_file(State(state), headers, Path(slug)).await
}

async fn assets_accounting_file(
    State(state): State<Arc<LocalWebBundleFormsState>>,
    headers: HeaderMap,
    Path((slug, id)): Path<(String, String)>,
) -> Response {
    assets_register_page(&state, headers, &slug, &id).await
}

pub(crate) fn assets_register_page_router(dir: PathBuf, hosts: Vec<(String, String)>) -> Router {
    Router::new()
        .route(
            "/holdings/{holding_slug}/services/assets/register",
            axum::routing::get(assets_register_list_file),
        )
        .route(
            "/holdings/{holding_slug}/services/assets/register/{asset_id}",
            axum::routing::get(assets_register_file),
        )
        .route(
            "/holdings/{holding_slug}/services/assets/register/{asset_id}/overview",
            axum::routing::get(assets_register_file),
        )
        .route(
            "/holdings/{holding_slug}/services/assets/accounting",
            axum::routing::get(assets_accounting_list_file),
        )
        .route(
            "/holdings/{holding_slug}/services/assets/accounting/{asset_id}",
            axum::routing::get(assets_accounting_file),
        )
        .route(
            "/holdings/{holding_slug}/services/assets/maintenance",
            axum::routing::get(assets_register_list_file),
        )
        .route(
            "/holdings/{holding_slug}/services/assets/maintenance/{work_id}",
            axum::routing::get(assets_register_file),
        )
        .route(
            "/holdings/{holding_slug}/@record/services/assets/register/{asset_id}",
            axum::routing::get(assets_register_file),
        )
        .route(
            "/holdings/{holding_slug}/@record/services/assets/register/{asset_id}/overview",
            axum::routing::get(assets_register_file),
        )
        .with_state(Arc::new(LocalWebBundleFormsState { dir, hosts }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use tower::ServiceExt;

    fn test_hosts() -> Vec<(String, String)> {
        [
            ("acme.jesadakorn.com", "acme"),
            ("northstar.jesadakorn.com", "northstar"),
            ("amb.example.test", "acme"),
            ("amb.example.test", "northstar"),
        ]
        .iter()
        .map(|(host, slug)| (host.to_string(), slug.to_string()))
        .collect()
    }

    fn test_dir() -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "erpx-assets-register-page-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dom")).unwrap();
        std::fs::write(root.join("dom").join("index.html"), "dom index").unwrap();
        root.join("dom")
    }

    async fn get_with_hosts(
        router: &Router,
        uri: &str,
        hosts: &[&str],
    ) -> (StatusCode, String, String) {
        let mut builder = axum::http::Request::builder().uri(uri);
        for host in hosts {
            builder = builder.header("host", *host);
        }
        let response = router
            .clone()
            .oneshot(builder.body(axum::body::Body::empty()).unwrap())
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
        (status, content_type, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[test]
    fn assets_register_id_validators_match_launcher_grammar() {
        assert!(assets_register_id("ast-1"));
        assert!(assets_register_id("ast.1:2_3"));
        assert!(!assets_register_id(""));
        assert!(!assets_register_id("."));
        assert!(!assets_register_id(".."));
        assert!(!assets_register_id(" ast-1"));
        assert!(!assets_register_id("ast-1 "));
        assert!(!assets_register_id("ast 1"));
        assert!(!assets_register_id("ast/1"));
        assert!(!assets_register_id("ast\\1"));
        assert!(!assets_register_id("ast%201"));
        assert!(!assets_register_id(&"a".repeat(181)));
    }

    #[tokio::test]
    async fn assets_register_pages_serve_shell_only_on_exact_registered_host() {
        let dir = test_dir();
        let router = assets_register_page_router(dir.clone(), test_hosts());
        for uri in [
            "/holdings/acme/services/assets/register",
            "/holdings/acme/services/assets/register?q=pump&unit=dept-1",
            "/holdings/acme/services/assets/register/ast-1",
            "/holdings/acme/services/assets/register/ast-1/overview",
            "/holdings/acme/services/assets/register/ast-1?x=1",
            "/holdings/acme/services/assets/accounting",
            "/holdings/acme/services/assets/accounting?x=1",
            "/holdings/acme/services/assets/accounting/f1",
            "/holdings/acme/services/assets/accounting/f1?x=1",
            "/holdings/acme/services/assets/maintenance",
            "/holdings/acme/services/assets/maintenance?x=1",
            "/holdings/acme/services/assets/maintenance/w1",
            "/holdings/acme/services/assets/maintenance/w1?x=1",
            "/holdings/acme/@record/services/assets/register/ast-1",
            "/holdings/acme/@record/services/assets/register/ast-1/overview",
        ] {
            let (status, content_type, body) =
                get_with_hosts(&router, uri, &["acme.jesadakorn.com"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let record = "/holdings/acme/services/assets/register/ast-1";
        let overlong = format!(
            "/holdings/acme/services/assets/register/{}",
            "a".repeat(181)
        );
        for (uri, present) in [
            (record.to_owned(), vec![]),
            (record.to_owned(), vec!["northstar.jesadakorn.com"]),
            (record.to_owned(), vec!["unknown.example.test"]),
            (record.to_owned(), vec!["ACME.jesadakorn.com"]),
            (record.to_owned(), vec!["acme.jesadakorn.com:443"]),
            (
                record.to_owned(),
                vec!["acme.jesadakorn.com", "northstar.jesadakorn.com"],
            ),
            (record.to_owned(), vec!["amb.example.test"]),
            (
                "/holdings/northstar/services/assets/register/ast-1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/other/services/assets/register/ast-1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/bkk/services/assets/register/ast-1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/departments/ops/services/assets/register/ast-1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/bkk/@record/services/assets/register/ast-1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/maintenance/w1/overview".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/maintenance/w1/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/maintenance/w1/history".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/maintenance/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/@record/services/assets/maintenance/w1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/@record/services/assets/maintenance".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/bkk/services/assets/maintenance/w1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/departments/ops/services/assets/maintenance/w1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/maintenance/%2e%2e".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/maintenance/a%2f1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/maintenance/a%20b".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/plans".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/plans/p1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/plans/p1/overview".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/@record/services/assets/accounting/f1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/accounting/f1/overview".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/accounting/f1/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/@record/services/assets/register".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/register/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/bkk/services/assets/register".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/register/ast-1/history".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/register/%2e%2e".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/register/a%2f1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/register/a%20b".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (overlong, vec!["acme.jesadakorn.com"]),
            (
                format!(
                    "/holdings/acme/services/assets/maintenance/{}",
                    "a".repeat(181)
                ),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/register/ast-1/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/services/assets/register/ast-1/overview/extra".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/Acme/services/assets/register/ast-1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
        ] {
            let (status, _, _) = get_with_hosts(&router, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let unscoped = assets_register_page_router(dir.clone(), Vec::new());
        let (status, _, _) =
            get_with_hosts(&unscoped, record, &["acme.jesadakorn.com"]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri(record)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let list_response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/holdings/acme/services/assets/register")
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let accounting_response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/holdings/acme/services/assets/accounting/f1")
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(accounting_response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let accounting_list_response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/holdings/acme/services/assets/accounting")
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            accounting_list_response.status(),
            StatusCode::METHOD_NOT_ALLOWED
        );
        let maintenance_response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/holdings/acme/services/assets/maintenance/w1")
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(maintenance_response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let maintenance_list_response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/holdings/acme/services/assets/maintenance")
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            maintenance_list_response.status(),
            StatusCode::METHOD_NOT_ALLOWED
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

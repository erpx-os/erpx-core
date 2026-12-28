use crate::private_development_api::{
    LocalWebBundleFormsState, local_web_bundle_page_serve,
};
use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use std::path::PathBuf;
use std::sync::Arc;

fn sales_order_id(id: &str) -> bool {
    id.trim() == id
        && !id.is_empty()
        && id != "."
        && id != ".."
        && id.chars().count() <= 200
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains('%')
        && !id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

async fn sales_order_page(
    state: &Arc<LocalWebBundleFormsState>,
    headers: HeaderMap,
    slug: &str,
    branch: Option<&str>,
    department: Option<&str>,
    id: &str,
) -> Response {
    local_web_bundle_page_serve(
        state,
        &headers,
        slug,
        branch,
        department,
        sales_order_id(id),
    )
    .await
}

async fn sales_order_file(
    State(state): State<Arc<LocalWebBundleFormsState>>,
    headers: HeaderMap,
    Path((slug, id)): Path<(String, String)>,
) -> Response {
    sales_order_page(&state, headers, &slug, None, None, &id).await
}

async fn sales_order_branch_file(
    State(state): State<Arc<LocalWebBundleFormsState>>,
    headers: HeaderMap,
    Path((slug, branch, id)): Path<(String, String, String)>,
) -> Response {
    sales_order_page(&state, headers, &slug, Some(&branch), None, &id).await
}

async fn sales_order_department_file(
    State(state): State<Arc<LocalWebBundleFormsState>>,
    headers: HeaderMap,
    Path((slug, department, id)): Path<(String, String, String)>,
) -> Response {
    sales_order_page(&state, headers, &slug, None, Some(&department), &id).await
}

async fn sales_order_scope_file(
    State(state): State<Arc<LocalWebBundleFormsState>>,
    headers: HeaderMap,
    Path((slug, branch, department, id)): Path<(String, String, String, String)>,
) -> Response {
    sales_order_page(&state, headers, &slug, Some(&branch), Some(&department), &id).await
}

pub(crate) fn sales_order_page_router(dir: PathBuf, hosts: Vec<(String, String)>) -> Router {
    Router::new()
        .route(
            "/holdings/{holding_slug}/customers-sales/sales/documents/sales/{id}",
            axum::routing::get(sales_order_file),
        )
        .route(
            "/holdings/{holding_slug}/customers-sales/sales/documents/sales/{id}/overview",
            axum::routing::get(sales_order_file),
        )
        .route(
            "/holdings/{holding_slug}/@record/customers-sales/sales/documents/sales/{id}",
            axum::routing::get(sales_order_file),
        )
        .route(
            "/holdings/{holding_slug}/@record/customers-sales/sales/documents/sales/{id}/overview",
            axum::routing::get(sales_order_file),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch}/customers-sales/sales/documents/sales/{id}",
            axum::routing::get(sales_order_branch_file),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch}/customers-sales/sales/documents/sales/{id}/overview",
            axum::routing::get(sales_order_branch_file),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch}/@record/customers-sales/sales/documents/sales/{id}",
            axum::routing::get(sales_order_branch_file),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch}/@record/customers-sales/sales/documents/sales/{id}/overview",
            axum::routing::get(sales_order_branch_file),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department}/customers-sales/sales/documents/sales/{id}",
            axum::routing::get(sales_order_department_file),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department}/customers-sales/sales/documents/sales/{id}/overview",
            axum::routing::get(sales_order_department_file),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department}/@record/customers-sales/sales/documents/sales/{id}",
            axum::routing::get(sales_order_department_file),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department}/@record/customers-sales/sales/documents/sales/{id}/overview",
            axum::routing::get(sales_order_department_file),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch}/departments/{department}/customers-sales/sales/documents/sales/{id}",
            axum::routing::get(sales_order_scope_file),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch}/departments/{department}/customers-sales/sales/documents/sales/{id}/overview",
            axum::routing::get(sales_order_scope_file),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch}/departments/{department}/@record/customers-sales/sales/documents/sales/{id}",
            axum::routing::get(sales_order_scope_file),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch}/departments/{department}/@record/customers-sales/sales/documents/sales/{id}/overview",
            axum::routing::get(sales_order_scope_file),
        )
        .with_state(Arc::new(LocalWebBundleFormsState { dir, hosts }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::private_development_api::local_web_bundle_page_slug;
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
            "erpx-sales-order-page-test-{}",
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
    fn sales_order_page_validators_match_launcher_grammar() {
        assert!(local_web_bundle_page_slug("acme"));
        assert!(local_web_bundle_page_slug("a-b_c9"));
        assert!(!local_web_bundle_page_slug(""));
        assert!(!local_web_bundle_page_slug("Acme"));
        assert!(!local_web_bundle_page_slug("a/b"));
        assert!(!local_web_bundle_page_slug(&"a".repeat(129)));
        assert!(sales_order_id("o1"));
        assert!(sales_order_id("ord-2026.01_1"));
        assert!(!sales_order_id(""));
        assert!(!sales_order_id("."));
        assert!(!sales_order_id(".."));
        assert!(!sales_order_id(" o1"));
        assert!(!sales_order_id("o1 "));
        assert!(!sales_order_id("o 1"));
        assert!(!sales_order_id("o/1"));
        assert!(!sales_order_id("o\\1"));
        assert!(!sales_order_id("o%31"));
        assert!(!sales_order_id(&"a".repeat(201)));
    }

    #[tokio::test]
    async fn sales_order_pages_serve_shell_only_on_exact_registered_host() {
        let dir = test_dir();
        let router = sales_order_page_router(dir.clone(), test_hosts());
        for uri in [
            "/holdings/acme/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1?x=1",
            "/holdings/acme/@record/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/@record/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/branches/bkk/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/branches/bkk/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/branches/bkk/@record/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/departments/sales/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/departments/sales/@record/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/branches/bkk/departments/sales/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/branches/bkk/departments/sales/@record/customers-sales/sales/documents/sales/o1/overview",
        ] {
            let (status, content_type, body) =
                get_with_hosts(&router, uri, &["acme.jesadakorn.com"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let record = "/holdings/acme/customers-sales/sales/documents/sales/o1";
        let overlong = format!(
            "/holdings/acme/customers-sales/sales/documents/sales/{}",
            "a".repeat(201)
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
                "/holdings/northstar/customers-sales/sales/documents/sales/o1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/other/customers-sales/sales/documents/sales/o1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/customers-sales/sales/documents/sales/o1/notes".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/customers-sales/sales/documents/sales/o1/details".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/customers-sales/sales/documents/quote/o1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/customers-sales/sales/documents/sales/%2e%2e".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/customers-sales/sales/documents/sales/a%2f1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/customers-sales/sales/documents/sales/a%20b".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (overlong, vec!["acme.jesadakorn.com"]),
            (
                "/holdings/acme/customers-sales/sales/documents/sales/o1/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/customers-sales/sales/documents/sales/o1/overview/extra"
                    .to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/Acme/customers-sales/sales/documents/sales/o1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/branches/BKK/customers-sales/sales/documents/sales/o1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
        ] {
            let (status, _, _) = get_with_hosts(&router, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let unscoped = sales_order_page_router(dir.clone(), Vec::new());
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
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

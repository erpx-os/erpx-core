//! Composition for the native Legal read-plan route.
//! Standalone module; the lead mounts the router and injects this backend.
use erpx_legal_server::public::native_read_http::{
    LegalPlanBranch, NativeLegalPlanBackend, NativeLegalPlanFuture, NativeLegalPlanRequest,
    NativeLegalPlanTarget, native_legal_read_router, plan,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_shared_server::public::BusinessError;
use std::collections::BTreeSet;
use std::sync::Arc;

/// Pure owner backend: a closed Legal plan kind on its branch and bounded
/// caller bind values resolve to one exact static statement from the frozen
/// plan registries. No database access, no caller SQL and no TypeScript
/// fallback. The caller executes the returned statement on its own unit
/// with its own snapshot.
pub struct LegalReadPlanBackend;

impl NativeLegalPlanBackend for LegalReadPlanBackend {
    fn plan<'a>(&'a self, request: NativeLegalPlanRequest<'a>) -> NativeLegalPlanFuture<'a> {
        let branch: LegalPlanBranch = request.branch;
        let kind = request.kind;
        let values = request.values;
        let result = plan(branch, kind, values);
        Box::pin(async move { result })
    }
}

pub fn legal_read_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
) -> Result<Router, BusinessError> {
    native_legal_read_router(vec![NativeLegalPlanTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: Arc::new(LegalReadPlanBackend),
    }])
}

/// Mount every registered Holding target on one router. The caller supplies
/// only exact registered host/slug/origin triples; the owner backend is fixed.
pub fn legal_read_all_composed_router(
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    let mut seen = BTreeSet::new();
    native_legal_read_router(
        targets
            .into_iter()
            .filter(|target| seen.insert(target.clone()))
            .map(|(host, holding_slug, origin)| NativeLegalPlanTarget {
                host,
                holding_slug,
                origin,
                backend: Arc::new(LegalReadPlanBackend),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{
        Body, Request, StatusCode, body::to_bytes,
    };
    use serde_json::Value;
    use tower::ServiceExt;

    const DETAIL_BODY: &str = r#"{"kind":"legal_rd_portal_document_summary","values":["doc-1"]}"#;
    const HOST: &str = "acme.example.test";
    const ORIGIN: &str = "https://acme.example.test";

    async fn post(
        router: &Router,
        path: &str,
        host: &str,
        origin: &str,
        body: &str,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method("POST")
            .uri(path)
            .header("host", host)
            .header("origin", origin)
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    fn target() -> (String, String, String) {
        (HOST.to_owned(), "acme".to_owned(), ORIGIN.to_owned())
    }

    #[tokio::test]
    async fn plan_only_router_serves_ts_caller_without_context_headers() {
        let router = legal_read_composed_router(HOST, "acme", ORIGIN).unwrap();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/legal/read-plan",
            HOST,
            ORIGIN,
            DETAIL_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["kind"], "legal_rd_portal_document_summary");
        assert!(payload["data"].get("rows").is_none());
        assert!(
            payload["data"]["statement"]["sql"]
                .as_str()
                .unwrap()
                .starts_with("SELECT")
        );
    }

    #[tokio::test]
    async fn all_targets_router_dedupes_identical_triples() {
        let router = legal_read_all_composed_router(vec![target(), target()]).unwrap();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/legal/read-plan",
            HOST,
            ORIGIN,
            DETAIL_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["kind"], "legal_rd_portal_document_summary");
        assert!(payload["data"].get("rows").is_none());
    }

    #[test]
    fn all_targets_router_rejects_empty_and_conflicting_targets() {
        assert_eq!(
            legal_read_all_composed_router(vec![])
                .unwrap_err()
                .code,
            "LEGAL_READ_ROUTE_CONFIG_INVALID"
        );
        assert_eq!(
            legal_read_all_composed_router(vec![
                target(),
                (
                    HOST.to_owned(),
                    "acme".to_owned(),
                    "https://other.example.test".to_owned(),
                ),
            ])
            .unwrap_err()
            .code,
            "LEGAL_READ_ROUTE_CONFIG_INVALID"
        );
    }

    #[tokio::test]
    async fn plan_only_router_rejects_cross_branch_kind() {
        let router = legal_read_composed_router(HOST, "acme", ORIGIN).unwrap();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/legal/guard-plan",
            HOST,
            ORIGIN,
            DETAIL_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{payload}");
        assert_eq!(payload["error"]["code"], "LEGAL_READ_PLAN_INVALID");
        assert!(payload.get("data").is_none());
    }

    #[tokio::test]
    async fn plan_only_router_plans_write_without_executing() {
        let router = legal_read_composed_router(HOST, "acme", ORIGIN).unwrap();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/legal/write-plan",
            HOST,
            ORIGIN,
            r#"{"kind":"legal_write_doc_review_update","values":["approved","user-1",1,"done reviewing","rev-1"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["kind"], "legal_write_doc_review_update");
        assert!(payload["data"].get("rows").is_none());
        assert!(payload["data"].get("affected").is_none());
        assert!(
            payload["data"]["statement"]["sql"]
                .as_str()
                .unwrap()
                .starts_with("UPDATE")
        );
    }
}

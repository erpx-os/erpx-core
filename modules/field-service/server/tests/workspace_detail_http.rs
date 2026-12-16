//! Pin/parity tests for the native Field workspace/detail reads against the
//! retained TS reader shape (`native-workspace.ts`: `{context,data}` envelope,
//! detail `data.order.id` equals the path id, no `/`/`\` in the id). Dispatch
//! is socket-free via the state methods; composition mounting is the lead's
//! step. No Next route was deleted.
use erpx_field_service_server::public::workspace_detail_http::{
    FieldDetailRequest, FieldWorkspaceDetailBackend, FieldWorkspaceDetailFuture,
    FieldWorkspaceDetailState, FieldWorkspaceDetailTarget, FieldWorkspaceRequest,
    field_workspace_detail_router, project_workspace_detail,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, StatusCode, body::to_bytes, header, serde_json,
};
use serde_json::json;
use std::sync::{Arc, Mutex};

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    detail_order: String,
}

impl FieldWorkspaceDetailBackend for Probe {
    fn workspace<'a>(
        &'a self,
        request: FieldWorkspaceRequest<'a>,
    ) -> FieldWorkspaceDetailFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "workspace:{}:{}:{}",
                request.host, request.holding_slug, request.holding_id
            ));
            Ok(json!({
                "context": {"userId": "u1", "holdingId": "h1"},
                "data": {"agreements": [], "orders": [], "workspaceKey": "k", "canWrite": false}
            }))
        })
    }
    fn detail<'a>(
        &'a self,
        request: FieldDetailRequest<'a>,
    ) -> FieldWorkspaceDetailFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "detail:{}:{}:{}:{}",
                request.host, request.holding_slug, request.holding_id, request.order_id
            ));
            Ok(json!({
                "context": {"userId": "u1", "holdingId": "h1"},
                "data": {"order": {"id": self.detail_order}, "parts": [], "history": [], "billing": null}
            }))
        })
    }
}

fn probe_state(detail_order: &str) -> (FieldWorkspaceDetailState, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let backend: Arc<dyn FieldWorkspaceDetailBackend> = Arc::new(Probe {
        seen: seen.clone(),
        detail_order: detail_order.into(),
    });
    let state = FieldWorkspaceDetailState::new(vec![FieldWorkspaceDetailTarget {
        host: "acme.jesadakorn.com".into(),
        holding_slug: "acme".into(),
        holding_id: "h1".into(),
        origin: "https://acme.jesadakorn.com".into(),
        backend,
    }])
    .unwrap();
    (state, seen)
}

fn headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("host", "acme.jesadakorn.com".parse().unwrap());
    headers.insert("origin", "https://acme.jesadakorn.com".parse().unwrap());
    headers
}

#[test]
fn projection_pins_retained_envelope() {
    let value = json!({"context": {"userId": "u1"}, "data": {"order": {"id": "o1"}}});
    assert_eq!(
        project_workspace_detail(value.clone(), Some("o1")).unwrap(),
        value
    );
    assert!(project_workspace_detail(value, Some("o2")).is_err());
    assert!(project_workspace_detail(json!({"data": {}}), None).is_err());
}

#[tokio::test]
async fn workspace_handler_forwards_target_and_pins_cache() {
    let (state, seen) = probe_state("o1");
    let response = state.workspace(&headers(), "acme").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL).unwrap(),
        "private, no-store"
    );
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        ["workspace:acme.jesadakorn.com:acme:h1"]
    );
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["context"]["userId"], json!("u1"));
    assert_eq!(body["data"]["workspaceKey"], json!("k"));
}

#[tokio::test]
async fn detail_handler_rejects_bad_id_wrong_slug_and_mismatched_order() {
    let (state, seen) = probe_state("o1");
    // Closed id admission (retained reader: non-empty, no slash/backslash).
    let bad = state.detail(&headers(), "acme", "a/b").await;
    assert_eq!(bad.status(), StatusCode::NOT_FOUND);
    assert!(seen.lock().unwrap().is_empty());

    // Unknown Holding target.
    let missing = state.detail(&headers(), "other", "o1").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert!(seen.lock().unwrap().is_empty());

    // Backend serves a different order than the path id: unavailable, not leaked.
    let (state2, _) = probe_state("other-order");
    let mismatched = state2.detail(&headers(), "acme", "o1").await;
    assert_eq!(mismatched.status(), StatusCode::SERVICE_UNAVAILABLE);

    // Happy path forwards the exact id.
    let ok = state.detail(&headers(), "acme", "o1").await;
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        ["detail:acme.jesadakorn.com:acme:h1:o1"]
    );
}

#[test]
fn router_rejects_duplicate_targets() {
    let backend: Arc<dyn FieldWorkspaceDetailBackend> = Arc::new(Probe {
        seen: Arc::new(Mutex::new(Vec::new())),
        detail_order: "o1".into(),
    });
    let target = || FieldWorkspaceDetailTarget {
        host: "acme.jesadakorn.com".into(),
        holding_slug: "acme".into(),
        holding_id: "h1".into(),
        origin: "https://acme.jesadakorn.com".into(),
        backend: backend.clone(),
    };
    assert!(field_workspace_detail_router(vec![target()]).is_ok());
    assert!(field_workspace_detail_router(vec![target(), target()]).is_err());
}

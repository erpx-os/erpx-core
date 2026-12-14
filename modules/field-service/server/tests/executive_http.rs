//! Pin/parity tests for the native Field executive read against the retained
//! route shape (`{context,data}` envelope; access probe `available`, evidence
//! page `evidence`, aggregate `raw`/`sources`; closed registered query keys
//! with domain bounds). Dispatch is socket-free via the state methods;
//! composition mounting is the lead's step. No route was deleted.
use erpx_field_service_server::public::executive_http::{
    FieldExecutiveBackend, FieldExecutiveFuture, FieldExecutiveQuery, FieldExecutiveRequest,
    FieldExecutiveState, FieldExecutiveTarget, field_executive_router,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, StatusCode, body::to_bytes, header, serde_json,
};
use serde_json::json;
use std::sync::{Arc, Mutex};

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    kind: &'static str,
}

impl FieldExecutiveBackend for Probe {
    fn executive<'a>(
        &'a self,
        request: FieldExecutiveRequest<'a>,
    ) -> FieldExecutiveFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "executive:{}:{}:{}:{}:{}",
                request.host,
                request.holding_slug,
                request.holding_id,
                request.query.metric.as_str(),
                request.query.access_only
            ));
            let data = match self.kind {
                "available" => json!({"available": true}),
                "evidence" => json!({"evidence": []}),
                _ => json!({"raw": [{"label": "Open", "value": "1"}], "sources": []}),
            };
            Ok(json!({"data": data, "context": {"userId": "u1", "holdingId": "h1"}}))
        })
    }
}

fn probe_state(kind: &'static str) -> (FieldExecutiveState, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let backend: Arc<dyn FieldExecutiveBackend> = Arc::new(Probe {
        seen: seen.clone(),
        kind,
    });
    let state = FieldExecutiveState::new(vec![FieldExecutiveTarget {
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

const AGGREGATE: &str = "metric=open-service-orders&fromAt=0&toAt=86400000";

#[tokio::test]
async fn executive_handler_forwards_validated_query_and_pins_cache() {
    let (state, seen) = probe_state("aggregate");
    let response = state.executive(&headers(), "acme", Some(AGGREGATE)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL).unwrap(),
        "private, no-store"
    );
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        ["executive:acme.jesadakorn.com:acme:h1:open-service-orders:false"]
    );
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["context"]["userId"], json!("u1"));
    assert_eq!(body["data"]["raw"][0]["label"], json!("Open"));
}

#[tokio::test]
async fn executive_handler_rejects_unregistered_keys_and_bad_bounds() {
    let (state, seen) = probe_state("aggregate");
    // Unregistered key: closed query admission, backend never runs.
    let extra = state
        .executive(
            &headers(),
            "acme",
            Some("metric=open-service-orders&fromAt=0&toAt=86400000&sql=select"),
        )
        .await;
    assert_eq!(extra.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(seen.lock().unwrap().is_empty());

    // Domain bound: evidenceLimit is Completion-only and 1..=100.
    let bad_limit = state
        .executive(
            &headers(),
            "acme",
            Some("metric=open-service-orders&fromAt=0&toAt=86400000&evidenceLimit=5"),
        )
        .await;
    assert_eq!(bad_limit.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(seen.lock().unwrap().is_empty());

    // Missing required key.
    let missing_key = state
        .executive(
            &headers(),
            "acme",
            Some("metric=open-service-orders&fromAt=0"),
        )
        .await;
    assert_eq!(missing_key.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn executive_handler_rejects_wrong_slug_and_mismatched_kind() {
    let (state, seen) = probe_state("available");
    // Unknown Holding target.
    let missing = state.executive(&headers(), "other", Some(AGGREGATE)).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert!(seen.lock().unwrap().is_empty());

    // Backend answers an access probe for an aggregate query: unavailable.
    let mismatched = state.executive(&headers(), "acme", Some(AGGREGATE)).await;
    assert_eq!(mismatched.status(), StatusCode::SERVICE_UNAVAILABLE);

    // The matching access probe succeeds.
    let (state2, _) = probe_state("available");
    let probe = state2
        .executive(
            &headers(),
            "acme",
            Some("accessOnly=true&metric=open-service-orders&fromAt=0&toAt=86400000"),
        )
        .await;
    assert_eq!(probe.status(), StatusCode::OK);
}

#[test]
fn router_rejects_duplicate_targets() {
    let backend: Arc<dyn FieldExecutiveBackend> = Arc::new(Probe {
        seen: Arc::new(Mutex::new(Vec::new())),
        kind: "aggregate",
    });
    let target = || FieldExecutiveTarget {
        host: "acme.jesadakorn.com".into(),
        holding_slug: "acme".into(),
        holding_id: "h1".into(),
        origin: "https://acme.jesadakorn.com".into(),
        backend: backend.clone(),
    };
    assert!(field_executive_router(vec![target()]).is_ok());
    assert!(field_executive_router(vec![target(), target()]).is_err());
    // The query type stays the domain contract composition already consumes.
    let _ = std::mem::size_of::<FieldExecutiveQuery>();
}

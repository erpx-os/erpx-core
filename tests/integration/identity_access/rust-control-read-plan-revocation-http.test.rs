use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_identity_access_server::public::control_read_plan::{
    ControlReadTarget, router_for_holdings,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const HOST: &str = "acme.example.test";
const PATH: &str = "/api/v1/holdings/acme/identity-access/control-read-plan";
const REVOKED_SESSION_PROBE: &str =
    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?";
const REVOKED_SESSION_PROBE_SHA256: &str =
    "e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13";

fn router() -> Router {
    router_for_holdings(vec![ControlReadTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: format!("https://{HOST}"),
    }])
    .unwrap()
}

async fn post(router: &Router, origin: Option<&str>, body: Value) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(PATH)
        .header("host", HOST)
        .header("content-type", "application/json");
    if let Some(origin) = origin {
        request = request.header("origin", origin);
    }
    let response = router
        .clone()
        .oneshot(
            request
                .body(Body::from(serde_json::to_vec(&body).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 32 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn revoked_session_probe_returns_the_byte_pinned_fragment_with_zero_binds() {
    let (status, reply) = post(
        &router(),
        Some("https://acme.example.test"),
        json!({"kind": "pc_guard_revoked_session_probe", "values": []}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reply["data"]["sql"], REVOKED_SESSION_PROBE);
    assert_eq!(reply["data"]["values"], json!([]));
    let sql = reply["data"]["sql"].as_str().unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(sql.as_bytes())),
        REVOKED_SESSION_PROBE_SHA256
    );
}

#[tokio::test]
async fn control_read_plan_route_fails_closed_on_unknown_kind_missing_binds_and_wrong_origin() {
    let router = router();
    let (status, reply) = post(
        &router,
        Some("https://acme.example.test"),
        json!({"kind": "arbitrary_sql", "values": ["DROP TABLE x"]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply["error"]["code"], "IDENTITY_CONTROL_READ_PLAN_INVALID");
    assert!(reply.get("data").is_none());

    let (status, reply) = post(
        &router,
        Some("https://acme.example.test"),
        json!({"kind": "pc_context_receipt", "values": []}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply["error"]["code"], "IDENTITY_CONTROL_READ_PLAN_INVALID");
    assert!(reply.get("data").is_none());

    let (status, reply) = post(
        &router,
        Some("https://acme.example.test"),
        json!({"kind": "pc_guard_revoked_session_probe", "values": ["session-1"]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply["error"]["code"], "IDENTITY_CONTROL_READ_PLAN_INVALID");
    assert!(reply.get("data").is_none());

    let (status, reply) = post(
        &router,
        Some("https://other.example.test"),
        json!({"kind": "pc_guard_revoked_session_probe", "values": []}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply["error"]["code"], "ORIGIN_FORBIDDEN");
    assert!(reply.get("data").is_none());
}

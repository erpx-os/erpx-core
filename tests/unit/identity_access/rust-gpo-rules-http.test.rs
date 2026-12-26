//! Owner-local HTTP tests for the native `technology/gpo-rules` wire
//! contract: the TS projection (preview mapping, rule resolution, token
//! gates) is owned by the Rust router, and unknown catch-all subpaths
//! stay 404 on the native router.
use erpx_identity_access_server::public::position_gpo_http::{
    PositionGpoHttpBackend, PositionGpoHttpCommand, PositionGpoHttpFuture, PositionGpoHttpRequest,
    PositionGpoHttpResponse, PositionGpoHttpTarget, position_gpo_http_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use std::sync::{Arc, Mutex};

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
}

impl PositionGpoHttpBackend for Probe {
    fn execute<'a>(
        &'a self,
        request: PositionGpoHttpRequest<'a>,
    ) -> PositionGpoHttpFuture<'a, PositionGpoHttpResponse> {
        Box::pin(async move {
            let label = match &request.command {
                PositionGpoHttpCommand::Overview => "overview".to_owned(),
                PositionGpoHttpCommand::Preview { input } => {
                    format!("preview|{}", input.position_id)
                }
                PositionGpoHttpCommand::Publish { input, .. } => {
                    format!("publish|{}", input.input.position_id)
                }
                PositionGpoHttpCommand::UnmapPreview { input } => {
                    format!("unmap-preview|{}", input.position_id)
                }
                PositionGpoHttpCommand::Unmap { input, .. } => {
                    format!("unmap|{}", input.input.position_id)
                }
                PositionGpoHttpCommand::NotRequired { input, .. } => {
                    format!("not-required|{}", input.position_id)
                }
                PositionGpoHttpCommand::RetryConfig { input, .. } => {
                    format!("retry-config|{}", input.position_id)
                }
                other => format!("{other:?}"),
            };
            self.seen.lock().unwrap().push(label.clone());
            let token = "a".repeat(64);
            let data = match &request.command {
                PositionGpoHttpCommand::Overview
                | PositionGpoHttpCommand::SystemOverview { .. } => serde_json::json!({
                    "rules": [
                        {"id": "rule-1", "target": {"kind": "position", "id": "position-1"}},
                        {"id": "rule-branch", "target": {"kind": "branch", "id": "branch-1"}}
                    ]
                }),
                PositionGpoHttpCommand::Preview { .. }
                | PositionGpoHttpCommand::UnmapPreview { .. } => serde_json::json!({
                    "token": token,
                    "position": {"id": "position-1", "title": "Technician"},
                    "holders": [
                        {"person_id": "person-1", "engagement_id": "engagement-1",
                         "name": "Ada", "account_id": "account-1"},
                        {"person_id": "person-2", "engagement_id": "engagement-2",
                         "name": "Bo", "account_id": null}
                    ],
                    "changes": {
                        "membersToAdd": ["account-1"],
                        "membersToRemoveFromPreviousGroup": ["account-9"]
                    },
                    "sharedMappings": ["position-7"]
                }),
                PositionGpoHttpCommand::Publish { input, .. } => {
                    serde_json::json!({"positionId": input.input.position_id, "status": "pending"})
                }
                PositionGpoHttpCommand::Unmap { input, .. } => {
                    serde_json::json!({"positionId": input.input.position_id, "mapped": false})
                }
                PositionGpoHttpCommand::NotRequired { input, .. } => {
                    serde_json::json!({"positionId": input.position_id, "status": "not_required"})
                }
                PositionGpoHttpCommand::RetryConfig { input, .. } => {
                    serde_json::json!({"positionId": input.position_id, "status": "pending"})
                }
                PositionGpoHttpCommand::Retry { input, .. } => {
                    serde_json::json!({"id": input.id, "status": "queued"})
                }
            };
            Ok(PositionGpoHttpResponse { data })
        })
    }
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (
        status,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
    )
}

fn post(path: &str, key: Option<&str>, body: &str) -> String {
    let key = key
        .map(|value| format!("Idempotency-Key: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\n{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const RULE: &str = r#"{"target":{"kind":"position","id":"position-1"},"expectedVersion":1,"connectionId":"connection-1","gpoId":"gpo-1","userFilterGroupId":"group-1","computerTargetOuId":"ou-1","reason":"Publish the reviewed mapping"}"#;

#[tokio::test]
async fn gpo_rules_wire_contract_is_native_owned() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = position_gpo_http_router(vec![PositionGpoHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(Probe { seen: seen.clone() }),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let base = "/api/v1/holdings/acme/technology/gpo-rules";

    // Overview passthrough.
    let (status, body) = http(
        addr,
        format!("GET {base} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["rules"][0]["id"], "rule-1");

    // Preview projection (no Idempotency-Key required).
    let (status, body) = http(addr, post(&format!("{base}/preview"), None, RULE)).await;
    assert_eq!(status, 200, "{body}");
    let data = &body["data"];
    assert_eq!(data["token"], TOKEN);
    assert!(data["expiresAt"].as_u64().is_some_and(|value| value > 0));
    assert_eq!(data["target"], serde_json::json!({"kind": "position", "id": "position-1"}));
    assert_eq!(data["targetName"], "Technician");
    assert_eq!(data["positions"], serde_json::json!([{"id": "position-1", "title": "Technician"}]));
    assert_eq!(data["holders"][0]["personId"], "person-1");
    assert_eq!(data["holders"][0]["accountIds"], serde_json::json!(["account-1"]));
    assert_eq!(data["holders"][1]["accountIds"], serde_json::json!([]));
    assert_eq!(data["changes"]["add"], serde_json::json!(["account-1"]));
    assert_eq!(data["changes"]["remove"], serde_json::json!(["account-9"]));
    assert_eq!(data["changes"]["retained"], serde_json::json!(["position-7"]));
    assert_eq!(data["inheritedByFuturePositions"], false);
    assert_eq!(data["endpointStatus"], "unconfirmed");

    // Bad target kind stays a bounded 422.
    let branch = RULE.replace("\"position\"", "\"branch\"");
    let (status, body) = http(addr, post(&format!("{base}/preview"), None, &branch)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "GPO_TARGET_INVALID");

    // Publish requires the reviewed preview token.
    let (status, body) = http(addr, post(&format!("{base}/publish"), Some("key-gpo-1"), RULE)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "GPO_PREVIEW_REQUIRED");
    let publish = format!("{},\"previewToken\":\"{TOKEN}\"}}", RULE.strip_suffix('}').unwrap());
    let (status, body) = http(addr, post(&format!("{base}/publish"), Some("key-gpo-1"), &publish)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["positionId"], "position-1");

    // Remove-preview resolves the rule through the overview first.
    let removal = r#"{"id":"rule-1","expectedVersion":2,"reason":"Remove the mapping"}"#;
    let (status, body) = http(addr, post(&format!("{base}/remove-preview"), None, removal)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["target"]["id"], "position-1");
    let unknown = r#"{"id":"rule-missing","expectedVersion":2,"reason":"Remove the mapping"}"#;
    let (status, body) = http(addr, post(&format!("{base}/remove-preview"), None, unknown)).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"]["code"], "GPO_RULE_CHANGED");
    let branch_rule = r#"{"id":"rule-branch","expectedVersion":2,"reason":"Remove the mapping"}"#;
    let (status, body) = http(addr, post(&format!("{base}/remove-preview"), None, branch_rule)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "GPO_TARGET_INVALID");

    // Remove requires the token, then resolves and unmaps.
    let (status, body) = http(addr, post(&format!("{base}/remove"), Some("key-gpo-2"), removal)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "GPO_PREVIEW_REQUIRED");
    let remove = format!("{},\"previewToken\":\"{TOKEN}\"}}", removal.strip_suffix('}').unwrap());
    let (status, body) = http(addr, post(&format!("{base}/remove"), Some("key-gpo-2"), &remove)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["mapped"], false);

    // Retry-config resolves; not-required passes through.
    let (status, body) = http(addr, post(&format!("{base}/retry-config"), Some("key-gpo-3"), removal)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["positionId"], "position-1");
    let not_required = r#"{"positionId":"position-1","expectedVersion":1,"reason":"No mapping needed"}"#;
    let (status, body) = http(addr, post(&format!("{base}/not-required"), Some("key-gpo-4"), not_required)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["status"], "not_required");

    // Route-gone parity: former catch-all subpaths stay 404 natively.
    let (status, _) = http(
        addr,
        "GET /api/v1/holdings/acme/technology/no-such-subpath HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".to_owned(),
    )
    .await;
    assert_eq!(status, 404);
    let (status, _) = http(addr, post(&format!("{base}/no-such-op"), Some("key-gpo-5"), removal)).await;
    assert_eq!(status, 404);

    let seen = seen.lock().unwrap();
    assert!(seen.iter().any(|entry| entry == "preview|position-1"), "{seen:?}");
    assert!(seen.iter().any(|entry| entry == "publish|position-1"), "{seen:?}");
    assert!(seen.iter().any(|entry| entry == "unmap-preview|position-1"), "{seen:?}");
    assert!(seen.iter().any(|entry| entry == "unmap|position-1"), "{seen:?}");
    assert!(seen.iter().any(|entry| entry == "retry-config|position-1"), "{seen:?}");
    assert!(seen.iter().any(|entry| entry == "not-required|position-1"), "{seen:?}");
}

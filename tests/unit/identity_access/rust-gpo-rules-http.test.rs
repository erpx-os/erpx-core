//! Owner-local HTTP tests for the native `technology/gpo-rules` wire
//! contract (r55w03 final, basis 079b75118f39696ebfc113f6deed7b6d0e7484a9 (r58y05 re-verified; body byte-identical to r55w03)).
//! Apply to `tests/unit/identity_access/rust-gpo-rules-http.test.rs`: the
//! `gpo_rules_http` [[test]] target is already registered in
//! `modules/identity-access/server/Cargo.toml` at HEAD (:315-316) but the
//! file is absent there at HEAD. TS oracle:
//! `modules/identity-access/server/src/adapters/native-position-gpo.ts`.
//! Backend values below mirror the application layer
//! (`preview_position_gpo`, `publish_position_gpo`, `preview_unmap_*`,
//! `unmap_position_gpo`, `retry_position_gpo_config`,
//! `mark_position_gpo_not_required`) so projection/passthrough is locked,
//! including the lossy remove-preview projection TS produces today.
use erpx_identity_access_server::public::position_gpo_http::{
    PositionGpoHttpBackend, PositionGpoHttpCommand, PositionGpoHttpFuture, PositionGpoHttpRequest,
    PositionGpoHttpResponse, PositionGpoHttpTarget, position_gpo_http_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use std::sync::{Arc, Mutex};

const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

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
                PositionGpoHttpCommand::SystemOverview { company_id } => {
                    format!("system-overview|{company_id}")
                }
                PositionGpoHttpCommand::Preview { input } => {
                    format!("preview|{}|{}", input.position_id, input.reason)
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
                PositionGpoHttpCommand::Retry { input, .. } => {
                    format!("retry|{}", input.id)
                }
                PositionGpoHttpCommand::RetryConfig { input, .. } => {
                    format!("retry-config|{}", input.position_id)
                }
            };
            self.seen.lock().unwrap().push(label);
            let data = match &request.command {
                PositionGpoHttpCommand::Overview
                | PositionGpoHttpCommand::SystemOverview { .. } => serde_json::json!({
                    "rules": [
                        {"id": "rule-1", "target": {"kind": "position", "id": "position-1"}},
                        {"id": "rule-branch", "target": {"kind": "branch", "id": "branch-1"}}
                    ],
                    "effectiveByPosition": {}, "tasks": [], "jobs": [], "canManage": true
                }),
                PositionGpoHttpCommand::Preview { .. } => serde_json::json!({
                    "token": TOKEN,
                    "position": {"id": "position-1", "title": "Technician"},
                    "version": 2, "revision": 3,
                    "holders": [{"person_id": "person-1", "engagement_id": "engagement-1",
                                  "name": "Ada", "account_id": "account-1"}],
                    "changes": {"directoryConfiguration": true,
                                "membersToAdd": ["account-1"],
                                "membersToRemoveFromPreviousGroup": ["account-9"]},
                    "sharedMappings": ["mapping-1"], "endpointStatus": "unconfirmed"
                }),
                PositionGpoHttpCommand::Publish { input, .. } => serde_json::json!({
                    "positionId": input.input.position_id, "version": 2, "revision": 3,
                    "queued": 1, "awaitingAccountLinkage": 0,
                    "directoryStatus": "pending", "endpointStatus": "unconfirmed"
                }),
                PositionGpoHttpCommand::UnmapPreview { input } => serde_json::json!({
                    "positionId": input.position_id, "title": "Technician",
                    "version": 3, "revision": 4,
                    "current": {"connectionId": "connection-1"},
                    "holders": [{"person_id": "person-1", "legal_name": "Ada Lovelace",
                                 "account_ids": ["account-1"]}],
                    "sharedMappings": [], "accountMemberships": "queued_for_reconciliation",
                    "token": TOKEN
                }),
                PositionGpoHttpCommand::Unmap { input, .. } => serde_json::json!({
                    "positionId": input.input.position_id, "version": 3, "revision": 4,
                    "mapped": false, "queuedForReconciliation": true
                }),
                PositionGpoHttpCommand::RetryConfig { input, .. } => serde_json::json!({
                    "positionId": input.position_id, "version": 2, "status": "pending"
                }),
                PositionGpoHttpCommand::NotRequired { input, .. } => serde_json::json!({
                    "positionId": input.position_id,
                    "version": input.expected_version + 1, "status": "not_required"
                }),
                PositionGpoHttpCommand::Retry { input, .. } => serde_json::json!({
                    "id": input.id, "status": "queued", "version": 9
                }),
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

fn post(path: &str, key: Option<&str>, origin: Option<&str>, body: &str) -> String {
    let key = key
        .map(|value| format!("Idempotency-Key: {value}\r\n"))
        .unwrap_or_default();
    let origin = origin
        .map(|value| format!("Origin: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\n{origin}Content-Type: application/json\r\n{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

const RULE: &str = r#"{"target":{"kind":"position","id":"position-1"},"expectedVersion":1,"connectionId":"connection-1","gpoId":"gpo-1","userFilterGroupId":"group-1","computerTargetOuId":"ou-1","reason":"Publish the reviewed mapping"}"#;
const REMOVAL: &str = r#"{"id":"rule-1","expectedVersion":2,"reason":"Remove the mapping"}"#;

#[tokio::test]
async fn gpo_rules_wire_contract_is_native_owned() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let backend: Arc<dyn PositionGpoHttpBackend> = Arc::new(Probe { seen: seen.clone() });
    let router = position_gpo_http_router(vec![PositionGpoHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let base = "/api/v1/holdings/acme/technology/gpo-rules";

    // Overview: identity cast of the position-gpo overview.
    let (status, body) = http(
        addr,
        format!("GET {base} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["rules"][0]["id"], "rule-1");

    // Preview: reshape + projection, no Idempotency-Key required.
    let (status, body) = http(addr, post(&format!("{base}/preview"), None, None, RULE)).await;
    assert_eq!(status, 200, "{body}");
    let preview = &body["data"];
    assert_eq!(preview["token"], TOKEN);
    assert!(preview["expiresAt"].as_i64().is_some_and(|v| v > 0), "{body}");
    assert_eq!(preview["target"], serde_json::json!({"kind": "position", "id": "position-1"}));
    assert_eq!(preview["targetName"], "Technician");
    assert_eq!(preview["positions"], serde_json::json!([{"id": "position-1", "title": "Technician"}]));
    assert_eq!(preview["holders"][0]["personId"], "person-1");
    assert_eq!(preview["holders"][0]["accountIds"], serde_json::json!(["account-1"]));
    assert_eq!(preview["changes"]["add"], serde_json::json!(["account-1"]));
    assert_eq!(preview["changes"]["remove"], serde_json::json!(["account-9"]));
    assert_eq!(preview["changes"]["retained"], serde_json::json!(["mapping-1"]));
    assert_eq!(preview["inheritedByFuturePositions"], false);
    assert_eq!(preview["endpointStatus"], "unconfirmed");

    // Preview rejects non-Position targets before the backend runs.
    let branch = RULE.replace("\"position\"", "\"branch\"");
    let (status, body) = http(addr, post(&format!("{base}/preview"), None, None, &branch)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "GPO_TARGET_INVALID");

    // Publish: token type check first, then passthrough of the native result.
    let (status, body) = http(addr, post(&format!("{base}/publish"), Some("key-1001"), None, RULE)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "GPO_PREVIEW_REQUIRED");
    let publish = format!("{},\"previewToken\":\"{TOKEN}\"}}", RULE.strip_suffix('}').unwrap());
    let (status, body) = http(addr, post(&format!("{base}/publish"), Some("key-1001"), None, &publish)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["positionId"], "position-1");

    // Remove-preview: overview lookup, then lossy projection (TS quirks locked):
    // positions empty, changes empty, holder name/accountIds empty.
    let (status, body) = http(addr, post(&format!("{base}/remove-preview"), None, None, REMOVAL)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["target"]["id"], "position-1");
    assert_eq!(body["data"]["positions"], serde_json::json!([]));
    assert_eq!(body["data"]["changes"]["add"], serde_json::json!([]));
    assert_eq!(body["data"]["holders"][0]["name"], "");
    assert_eq!(body["data"]["holders"][0]["accountIds"], serde_json::json!([]));
    assert_eq!(body["data"]["token"], TOKEN);

    let unknown = REMOVAL.replace("rule-1", "rule-missing");
    let (status, body) = http(addr, post(&format!("{base}/remove-preview"), None, None, &unknown)).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"]["code"], "GPO_RULE_CHANGED");

    let branch_rule = REMOVAL.replace("rule-1", "rule-branch");
    let (status, body) = http(addr, post(&format!("{base}/remove-preview"), None, None, &branch_rule)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "GPO_TARGET_INVALID");

    // Remove: tokenless beats stale-rule (TS check order lock).
    let (status, body) = http(addr, post(&format!("{base}/remove"), Some("key-1002"), None, &unknown)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "GPO_PREVIEW_REQUIRED");

    let remove = format!("{},\"previewToken\":\"{TOKEN}\"}}", REMOVAL.strip_suffix('}').unwrap());
    let (status, body) = http(addr, post(&format!("{base}/remove"), Some("key-1002"), None, &remove)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["mapped"], false);
    assert_eq!(body["data"]["queuedForReconciliation"], true);

    // Retry-config + not-required: lookup/reshape, then passthrough.
    let (status, body) = http(addr, post(&format!("{base}/retry-config"), Some("key-1003"), None, REMOVAL)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["positionId"], "position-1");
    let (status, body) = http(addr, post(&format!("{base}/retry-config"), Some("key-1003"), None, &unknown)).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"]["code"], "GPO_RULE_CHANGED");

    let not_required = r#"{"positionId":"position-1","expectedVersion":1,"reason":"No mapping needed"}"#;
    let (status, body) = http(addr, post(&format!("{base}/not-required"), Some("key-1004"), None, not_required)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["status"], "not_required");

    // Unknown subpath, foreign origin, missing write key.
    let (status, _) = http(addr, post(&format!("{base}/no-such-op"), Some("key-1005"), None, REMOVAL)).await;
    assert_eq!(status, 404);
    let (status, body) = http(
        addr,
        post(&format!("{base}/publish"), Some("key-1006"), Some("https://evil.example.test"), &publish),
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, body) = http(addr, post(&format!("{base}/publish"), None, None, &publish)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    let seen = seen.lock().unwrap();
    for want in ["overview", "preview|position-1|", "publish|position-1", "unmap-preview|position-1", "unmap|position-1", "retry-config|position-1", "not-required|position-1"] {
        assert!(seen.iter().any(|e| e.starts_with(want)), "missing {want} in {seen:?}");
    }
}

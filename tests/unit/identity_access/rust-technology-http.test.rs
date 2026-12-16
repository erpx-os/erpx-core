//! Actual owner-local HTTP router tests for native Technology provisioning.
use erpx_identity_access_server::public::technology_http::{
    TechnologyHttpBackend, TechnologyHttpCommand, TechnologyHttpFuture, TechnologyHttpRequest,
    TechnologyHttpResponse, TechnologyHttpTarget, technology_http_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
}

impl TechnologyHttpBackend for Probe {
    fn execute<'a>(
        &'a self,
        request: TechnologyHttpRequest<'a>,
    ) -> TechnologyHttpFuture<'a, TechnologyHttpResponse> {
        Box::pin(async move {
            let cookie = request.headers.get("cookie").and_then(|v| v.to_str().ok());
            let seen = match &request.command {
                TechnologyHttpCommand::Overview => {
                    format!(
                        "overview|{}|{}|{cookie:?}",
                        request.host, request.holding_slug
                    )
                }
                TechnologyHttpCommand::Preview {
                    input,
                    idempotency_key,
                } => format!(
                    "preview|{}|{}|{}|{}|{}|{cookie:?}",
                    request.host,
                    request.holding_slug,
                    input.engagement_ids.len(),
                    input.reason,
                    idempotency_key
                ),
                TechnologyHttpCommand::Apply {
                    input,
                    idempotency_key,
                } => format!(
                    "apply|{}|{}|{}|{}|{}|{cookie:?}",
                    request.host,
                    request.holding_slug,
                    input.input.engagement_ids[0],
                    input.preview_token,
                    idempotency_key
                ),
                TechnologyHttpCommand::Retry {
                    input,
                    idempotency_key,
                } => format!(
                    "retry|{}|{}|{}|{}|{}|{cookie:?}",
                    request.host,
                    request.holding_slug,
                    input.id,
                    input.expected_version,
                    idempotency_key
                ),
                TechnologyHttpCommand::FieldsPreview {
                    input,
                    idempotency_key,
                } => format!(
                    "fields-preview|{}|{}|{}|{}|{}|{cookie:?}",
                    request.host,
                    input.direction.as_str(),
                    input.reason,
                    input.preview_token.as_deref().unwrap_or("-"),
                    idempotency_key
                ),
                TechnologyHttpCommand::FieldsSync {
                    input,
                    idempotency_key,
                } => format!(
                    "fields-sync|{}|{}|{}|{}|{cookie:?}",
                    request.host, input.connection_id, input.person_id, idempotency_key
                ),
                TechnologyHttpCommand::DirectoryRefresh {
                    input,
                    idempotency_key,
                } => format!(
                    "directory-refresh|{}|{}|{}|{}|{cookie:?}",
                    request.host, input.connection_id, input.expected_version, idempotency_key
                ),
                TechnologyHttpCommand::DirectoryConfigure {
                    input,
                    idempotency_key,
                } => format!(
                    "directory-configure|{}|{}|{}|{}|{}|{}|{cookie:?}",
                    request.host,
                    input.connection_id,
                    input.expected_version,
                    input.write_enabled,
                    input
                        .mappings
                        .as_ref()
                        .map_or("-".into(), |m| m.len().to_string()),
                    idempotency_key
                ),
                TechnologyHttpCommand::DirectoryPreview {
                    change,
                    idempotency_key,
                } => format!(
                    "directory-preview|{}|{}|{}|{}|{cookie:?}",
                    request.host, change.connection_id, change.expected_version, idempotency_key
                ),
                TechnologyHttpCommand::DirectorySubmit {
                    change,
                    token,
                    direct,
                    idempotency_key,
                } => format!(
                    "directory-submit|{}|{}|{}|{}|{}|{cookie:?}",
                    request.host, direct, change.connection_id, token, idempotency_key
                ),
                TechnologyHttpCommand::DirectoryRetry {
                    input,
                    idempotency_key,
                } => format!(
                    "directory-retry|{}|{}|{}|{}|{cookie:?}",
                    request.host, input.id, input.expected_version, idempotency_key
                ),
                TechnologyHttpCommand::DirectoryCancel {
                    input,
                    idempotency_key,
                } => format!(
                    "directory-cancel|{}|{}|{}|{}|{cookie:?}",
                    request.host, input.id, input.expected_version, idempotency_key
                ),
            };
            self.seen.lock().unwrap().push(seen);
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "PROVISIONING_CHANGED",
                    "Synthetic changed provisioning.",
                ));
            }
            let data = match &request.command {
                TechnologyHttpCommand::Overview => {
                    serde_json::json!({"applications": [], "operations": []})
                }
                TechnologyHttpCommand::Preview { .. } => serde_json::json!({
                    "token": "a".repeat(64), "employees": [], "warnings": []
                }),
                TechnologyHttpCommand::Apply { .. } => {
                    serde_json::json!({"id": "op-1", "status": "queued", "reviews": []})
                }
                TechnologyHttpCommand::Retry { input, .. } => {
                    serde_json::json!({"id": input.id, "status": "queued"})
                }
                TechnologyHttpCommand::FieldsPreview { .. } => serde_json::json!({
                    "previewToken": "b".repeat(64), "personName": "Ada Lovelace", "changes": []
                }),
                TechnologyHttpCommand::FieldsSync { .. } => {
                    serde_json::json!({"ok": true})
                }
                TechnologyHttpCommand::DirectoryRefresh { .. } => {
                    serde_json::json!({"status": "testing"})
                }
                TechnologyHttpCommand::DirectoryConfigure { .. } => {
                    serde_json::json!({"status": "configured"})
                }
                TechnologyHttpCommand::DirectoryPreview { .. } => serde_json::json!({
                    "previewToken": "c".repeat(64), "changes": [], "companies": []
                }),
                TechnologyHttpCommand::DirectorySubmit { .. } => {
                    serde_json::json!({"id": "dop-1", "status": "queued"})
                }
                TechnologyHttpCommand::DirectoryRetry { .. } => {
                    serde_json::json!({"status": "queued"})
                }
                TechnologyHttpCommand::DirectoryCancel { .. } => {
                    serde_json::json!({"status": "cancelled"})
                }
            };
            Ok(TechnologyHttpResponse { data })
        })
    }
}

struct Noop;

impl TechnologyHttpBackend for Noop {
    fn execute<'a>(
        &'a self,
        _: TechnologyHttpRequest<'a>,
    ) -> TechnologyHttpFuture<'a, TechnologyHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }
}

#[test]
fn target_configuration_requires_distinct_exact_holdings() {
    let backend = Arc::new(Noop);
    let target = || TechnologyHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    };
    assert!(technology_http_router(vec![target()]).is_ok());
    assert!(technology_http_router(vec![target(), target()]).is_err());
    assert!(
        technology_http_router(vec![TechnologyHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target()
        }])
        .is_err()
    );
    assert!(
        technology_http_router(vec![TechnologyHttpTarget {
            holding_slug: "Acme".into(),
            ..target()
        }])
        .is_err()
    );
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

fn post(path: &str, host: &str, key: Option<&str>, origin: Option<&str>, body: &str) -> String {
    let key = key
        .map(|value| format!("Idempotency-Key: {value}\r\n"))
        .unwrap_or_default();
    let origin = origin
        .map(|value| format!("Origin: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\n{origin}Content-Type: application/json\r\n{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn target(
    host: &str,
    slug: &str,
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
) -> TechnologyHttpTarget {
    TechnologyHttpTarget {
        host: host.into(),
        holding_slug: slug.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(Probe { seen, fail }),
    }
}

const INPUT: &str = r#"{"engagementIds":["engagement-1"],"validUntil":1893456000000,"reason":"Provision reviewed access"}"#;
const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[tokio::test]
async fn actual_router_forwards_overview_and_provisioning_commands() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = technology_http_router(vec![
        target("acme.example.test", "acme", seen.clone(), false),
        target("fail.example.test", "fail", seen.clone(), true),
    ])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body) = http(
        addr,
        "GET /api/v1/holdings/acme/technology HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n".to_owned(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["applications"], serde_json::json!([]));

    let (status, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/technology/provisioning/preview",
            "acme.example.test",
            Some("preview-key-1"),
            Some("https://acme.example.test"),
            INPUT,
        ),
    )
    .await;
    assert_eq!(status, 200);

    let apply = format!(
        "{},\"previewToken\":\"{TOKEN}\"}}",
        INPUT.strip_suffix('}').unwrap()
    );
    let (status, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/technology/provisioning/apply",
            "acme.example.test",
            Some("apply-key-1"),
            None,
            &apply,
        ),
    )
    .await;
    assert_eq!(status, 200);

    let (status, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/technology/provisioning/retry",
            "acme.example.test",
            Some("retry-key-1"),
            Some("https://acme.example.test"),
            r#"{"id":"op-1","expectedVersion":2}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);

    // Backend conflict passes through unchanged.
    let (status, body) = http(
        addr,
        "GET /api/v1/holdings/fail/technology HTTP/1.1\r\nHost: fail.example.test\r\nConnection: close\r\n\r\n".to_owned(),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "PROVISIONING_CHANGED");

    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            r#"overview|acme.example.test|acme|Some("erpx=session")"#,
            r#"preview|acme.example.test|acme|1|Provision reviewed access|preview-key-1|Some("erpx=session")"#,
            "apply|acme.example.test|acme|engagement-1|aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa|apply-key-1|Some(\"erpx=session\")",
            r#"retry|acme.example.test|acme|op-1|2|retry-key-1|Some("erpx=session")"#,
            r#"overview|fail.example.test|fail|None"#,
        ]
    );
}

#[tokio::test]
async fn actual_router_rejects_bad_origin_missing_key_and_invalid_input() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = technology_http_router(vec![target(
        "acme.example.test",
        "acme",
        seen.clone(),
        false,
    )])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let preview = "/api/v1/holdings/acme/technology/provisioning/preview";

    // Foreign origin rejected before the backend.
    let (status, body) = http(
        addr,
        post(
            preview,
            "acme.example.test",
            Some("k1-preview"),
            Some("https://evil.example.test"),
            INPUT,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    // Missing Idempotency-Key rejected (retained route requires it for every POST).
    let (status, _) = http(addr, post(preview, "acme.example.test", None, None, INPUT)).await;
    assert_eq!(status, 422);

    // Duplicate engagement ids violate the schema refinement.
    let (status, body) = http(
        addr,
        post(
            preview,
            "acme.example.test",
            Some("k2-preview"),
            None,
            r#"{"engagementIds":["e1","e1"],"validUntil":1893456000000,"reason":"Provision reviewed access"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "PROVISIONING_REQUEST_INVALID");

    // Supplemental source without a published package revision is invalid.
    let (status, _) = http(
        addr,
        post(
            preview,
            "acme.example.test",
            Some("k3-preview"),
            None,
            r#"{"engagementIds":["e1"],"sourceKind":"supplemental","validUntil":1893456000000,"reason":"Provision reviewed access"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);

    // Revoke-only without withdrawn sources is invalid.
    let (status, _) = http(
        addr,
        post(
            preview,
            "acme.example.test",
            Some("k4-preview"),
            None,
            r#"{"engagementIds":["e1"],"validUntil":1893456000000,"revokeOnly":true,"reason":"Provision reviewed access"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);

    // Apply without the reviewed preview token is invalid.
    let (status, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/technology/provisioning/apply",
            "acme.example.test",
            Some("k5-apply"),
            None,
            INPUT,
        ),
    )
    .await;
    assert_eq!(status, 422);

    // Retry parses a bare integer version (no positivity bound in the route).
    let (status, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/technology/provisioning/retry",
            "acme.example.test",
            Some("k6-retry"),
            None,
            r#"{"id":"op-1","expectedVersion":0}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);

    // Unknown Holding slug and unknown subpath never reach the backend.
    let (status, _) = http(
        addr,
        post(
            "/api/v1/holdings/other/technology/provisioning/preview",
            "acme.example.test",
            Some("k7-preview"),
            None,
            INPUT,
        ),
    )
    .await;
    assert_eq!(status, 404);
    let (status, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/technology/provisioning/unknown",
            "acme.example.test",
            Some("k8-preview"),
            None,
            INPUT,
        ),
    )
    .await;
    assert_eq!(status, 404);

    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [r#"retry|acme.example.test|acme|op-1|0|k6-retry|Some("erpx=session")"#]
    );
}

const FIELDS: &str = r#"{"connectionId":"conn-1","personId":"person-1","direction":"read","reason":"  Sync reviewed fields  "}"#;

#[tokio::test]
async fn actual_router_forwards_fields_preview_and_sync() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = technology_http_router(vec![target(
        "acme.example.test",
        "acme",
        seen.clone(),
        false,
    )])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let preview = "/api/v1/holdings/acme/technology/directory/fields/preview";
    let sync = "/api/v1/holdings/acme/technology/directory/fields/sync";

    // Preview forwards the trimmed reason; no previewToken is required.
    let (status, body) = http(
        addr,
        post(
            preview,
            "acme.example.test",
            Some("f1-preview"),
            Some("https://acme.example.test"),
            FIELDS,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["personName"], "Ada Lovelace");

    // Sync forwards the reviewed token; token equality is the backend gate.
    let with_token = format!(
        "{},\"previewToken\":\"{}\"}}",
        FIELDS.strip_suffix('}').unwrap(),
        "a".repeat(64)
    );
    let (status, _) = http(
        addr,
        post(
            sync,
            "acme.example.test",
            Some("f2-sync-ok"),
            None,
            &with_token,
        ),
    )
    .await;
    assert_eq!(status, 200);

    // Foreign origin and missing key are rejected before the backend.
    let (status, body) = http(
        addr,
        post(
            preview,
            "acme.example.test",
            Some("f3-origin"),
            Some("https://evil.example.test"),
            FIELDS,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, _) = http(addr, post(preview, "acme.example.test", None, None, FIELDS)).await;
    assert_eq!(status, 422);

    // Invalid direction, blank connection and short reason fail zod parity.
    for (key, body) in [
        (
            "f4-invalid",
            r#"{"connectionId":"c","personId":"p","direction":"sideways","reason":"Sync reviewed fields"}"#,
        ),
        (
            "f5-invalid",
            r#"{"connectionId":"","personId":"p","direction":"read","reason":"Sync reviewed fields"}"#,
        ),
        (
            "f6-invalid",
            r#"{"connectionId":"c","personId":"p","direction":"read","reason":" no "}"#,
        ),
        (
            "f7-invalid",
            r#"{"connectionId":"c","personId":"p","direction":"read","reason":"Sync reviewed fields","previewToken":null}"#,
        ),
    ] {
        let (status, body) = http(
            addr,
            post(preview, "acme.example.test", Some(key), None, body),
        )
        .await;
        assert_eq!(status, 422, "{body}");
        assert_eq!(body["error"]["code"], "FIELD_SYNC_REQUEST_INVALID");
    }

    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            r#"fields-preview|acme.example.test|read|Sync reviewed fields|-|f1-preview|Some("erpx=session")"#,
            r#"fields-sync|acme.example.test|conn-1|person-1|f2-sync-ok|Some("erpx=session")"#,
        ]
    );
}

#[test]
fn overview_scope_strings_parse_and_platform_is_forbidden() {
    use erpx_identity_access_server::public::technology_overview::{
        assemble_overview, platform_scope_required,
    };
    let out = assemble_overview(
        vec![
            serde_json::json!({"id": "a1", "scope": "{\"exclude\":[\"role:x\"]}"}),
            serde_json::json!({"id": "a2", "scope": {"exclude": []}}),
            serde_json::json!({"id": "a3"}),
        ],
        vec![serde_json::json!({"id": "op1", "status": "queued"})],
    )
    .unwrap();
    assert_eq!(
        out["applications"][0]["scope"]["exclude"],
        serde_json::json!(["role:x"])
    );
    assert_eq!(
        out["applications"][1]["scope"],
        serde_json::json!({"exclude": []})
    );
    assert!(out["applications"][2].get("scope").is_none());
    assert_eq!(out["operations"][0]["status"], "queued");

    let bad = assemble_overview(
        vec![serde_json::json!({"id": "a", "scope": "{oops"})],
        vec![],
    )
    .unwrap_err();
    assert_eq!(bad.code, "OVERVIEW_FACT_INVALID");

    let gate = platform_scope_required();
    assert_eq!(gate.kind, FailureKind::Forbidden);
    assert_eq!(gate.code, "COMPANY_SCOPE_REQUIRED");
}

#[test]
fn field_access_and_value_validation_mirror_ts() {
    use erpx_identity_access_server::public::directory_field_mapping::{
        AttributeDef, AttributeType, attribute_access, validate_attribute_value,
    };
    let def = |raw: serde_json::Value| AttributeDef::parse(&raw).unwrap();
    let open = def(serde_json::json!({"label": "Title", "type": "text"}));
    assert_eq!(
        attribute_access(&open, "anyone", "branch"),
        erpx_identity_access_server::public::directory_field_mapping::AttributeAccess {
            can_view: true,
            can_edit: true
        }
    );

    let guarded = def(
        serde_json::json!({"label": "Title", "type": "text", "readRoles": ["hr"], "writeRoles": ["hr"], "branchOverride": false}),
    );
    assert!(!attribute_access(&guarded, "staff", "holding").can_view);
    assert!(attribute_access(&guarded, "hr", "holding").can_edit);
    assert!(!attribute_access(&guarded, "hr", "branch").can_edit);

    // Empty handling and per-type checks.
    assert_eq!(
        validate_attribute_value(&open, &serde_json::Value::Null).unwrap(),
        serde_json::Value::Null
    );
    let required = def(serde_json::json!({"label": "Title", "type": "text", "required": true}));
    assert_eq!(
        validate_attribute_value(&required, &serde_json::json!(""))
            .unwrap_err()
            .code,
        "FIELD_VALUE_INVALID"
    );
    assert!(validate_attribute_value(&open, &serde_json::json!(42)).is_err());
    assert!(validate_attribute_value(&open, &serde_json::json!("x".repeat(2001))).is_err());

    let number = def(serde_json::json!({"label": "Level", "type": "number"}));
    assert_eq!(
        validate_attribute_value(&number, &serde_json::json!(3)).unwrap(),
        serde_json::json!(3)
    );
    assert!(validate_attribute_value(&number, &serde_json::json!(true)).is_err());

    let check = def(serde_json::json!({"label": "Active", "type": "checkbox"}));
    assert!(validate_attribute_value(&check, &serde_json::json!("yes")).is_err());

    let date = def(serde_json::json!({"label": "Start", "type": "date"}));
    assert!(validate_attribute_value(&date, &serde_json::json!("2024-02-29")).is_ok());
    assert!(validate_attribute_value(&date, &serde_json::json!("2023-02-29")).is_err());
    assert!(validate_attribute_value(&date, &serde_json::json!("2024-13-01")).is_err());
    assert!(validate_attribute_value(&date, &serde_json::json!("29-02-2024")).is_err());

    let single =
        def(serde_json::json!({"label": "Kind", "type": "single-select", "options": ["a", "b"]}));
    assert!(validate_attribute_value(&single, &serde_json::json!("c")).is_err());
    let multi =
        def(serde_json::json!({"label": "Tags", "type": "multi-select", "options": ["a", "b"]}));
    assert!(validate_attribute_value(&multi, &serde_json::json!(["a", "a"])).is_err());
    assert!(validate_attribute_value(&multi, &serde_json::json!(["a", "c"])).is_err());
    assert_eq!(
        validate_attribute_value(&multi, &serde_json::json!(["a", "b"])).unwrap(),
        serde_json::json!(["a", "b"])
    );
    assert_eq!(single.attr_type, AttributeType::SingleSelect);
}

#[test]
fn field_plan_guards_preview_and_change_builders() {
    use erpx_identity_access_server::public::directory_field_mapping::{
        AttributeRow, FieldIdentity, FieldState, FieldSyncActor, FieldSyncInput, StoredValues,
        plan_field_sync, preview_field_sync, read_values_change, require_preview_token,
        write_directory_change,
    };
    use std::collections::BTreeMap;

    let inventory = serde_json::json!({
        "objects": [{"id": "ext-1", "properties": {"title": "Director", "phone": "+100"}}],
        "fields": [
            {"name": "title", "type": "text", "read": true, "write": true},
            {"name": "phone", "type": "text", "read": true, "write": true},
        ],
        "providerVersion": "v1", "observedAt": 1, "complete": true,
    });
    let state = FieldState::parse(&serde_json::json!({
        "version": 7, "connection_version": 3, "tested_version": 3,
        "inventory": inventory.to_string(),
        "definition": {
            "mappings": [
                {"direction": "read", "field": "title", "attributeId": "attr-title"},
                {"direction": "write", "field": "title", "attributeId": "attr-title"},
                {"direction": "write", "field": "phone", "attributeId": "attr-phone"},
            ]
        },
    }))
    .unwrap();
    let mut attributes = BTreeMap::new();
    for row in [
        serde_json::json!({"id": "attr-title", "version": 1, "label": "Title", "type": "text"}),
        serde_json::json!({"id": "attr-phone", "version": 1, "label": "Phone", "type": "text"}),
    ] {
        let parsed = AttributeRow::parse(&row).unwrap();
        attributes.insert(parsed.id.clone(), parsed);
    }
    let actor = FieldSyncActor {
        platform: false,
        role: "hr".into(),
        scope_kind: "holding".into(),
    };
    let identity = FieldIdentity {
        id: "iam-1".into(),
        external_id: "ext-1".into(),
    };
    let stored = StoredValues {
        version: 2,
        definition: serde_json::json!({"attr-title": "Manager"}),
    };
    let input = |direction: &str| {
        FieldSyncInput::parse(&serde_json::json!({
            "connectionId": "conn-1", "personId": "person-1", "direction": direction,
            "reason": "Sync reviewed fields",
        }))
        .unwrap()
    };

    // Guards fire in TS order with TS codes.
    let platform = FieldSyncActor {
        platform: true,
        ..actor.clone()
    };
    assert_eq!(
        plan_field_sync(
            &platform,
            &input("read"),
            Some(&state),
            std::slice::from_ref(&identity),
            Some("Ada"),
            Some(&stored),
            &attributes
        )
        .unwrap_err()
        .code,
        "COMPANY_REQUIRED"
    );
    let untested = FieldState {
        tested_version: 2,
        ..state.clone()
    };
    assert_eq!(
        plan_field_sync(
            &actor,
            &input("read"),
            Some(&untested),
            std::slice::from_ref(&identity),
            Some("Ada"),
            Some(&stored),
            &attributes
        )
        .unwrap_err()
        .code,
        "DIRECTORY_TEST_REQUIRED"
    );
    assert_eq!(
        plan_field_sync(
            &actor,
            &input("read"),
            Some(&state),
            &[],
            Some("Ada"),
            Some(&stored),
            &attributes
        )
        .unwrap_err()
        .code,
        "VERIFIED_IDENTITY_REQUIRED"
    );
    let stranger = FieldIdentity {
        id: "iam-9".into(),
        external_id: "ext-9".into(),
    };
    assert_eq!(
        plan_field_sync(
            &actor,
            &input("read"),
            Some(&state),
            std::slice::from_ref(&stranger),
            Some("Ada"),
            Some(&stored),
            &attributes
        )
        .unwrap_err()
        .code,
        "DIRECTORY_OBJECT_MISSING"
    );
    assert_eq!(
        plan_field_sync(
            &actor,
            &input("read"),
            Some(&state),
            std::slice::from_ref(&identity),
            None,
            Some(&stored),
            &attributes
        )
        .unwrap_err()
        .code,
        "PERSON_NOT_FOUND"
    );

    // Read plan: external value checked, previous is the stored value.
    let prepared = plan_field_sync(
        &actor,
        &input("read"),
        Some(&state),
        std::slice::from_ref(&identity),
        Some("Ada Lovelace"),
        Some(&stored),
        &attributes,
    )
    .unwrap();
    assert_eq!(prepared.token.len(), 64);
    assert_eq!(prepared.values["attr-title"], serde_json::json!("Director"));
    assert_eq!(prepared.changes[0].from, serde_json::json!("Manager"));
    assert_eq!(prepared.changes[0].to, serde_json::json!("Director"));
    let preview = preview_field_sync(&prepared);
    assert_eq!(preview["previewToken"], prepared.token);
    assert_eq!(preview["personName"], "Ada Lovelace");
    let change = read_values_change(&input("read"), &prepared);
    assert_eq!(change["operation"], "values");
    assert_eq!(change["input"]["expectedVersion"], 2);
    assert_eq!(change["input"]["values"]["attr-title"], "Director");

    // Token gate: reviewed token must match the fresh plan exactly.
    let mut reviewed = input("read");
    reviewed.preview_token = Some(prepared.token.clone());
    assert!(require_preview_token(&reviewed, &prepared.token).is_ok());
    assert_eq!(
        require_preview_token(&input("read"), &prepared.token)
            .unwrap_err()
            .code,
        "MAPPING_PREVIEW_CHANGED"
    );

    // Write plan: stored values drive fields; missing stored value clears.
    let written = plan_field_sync(
        &actor,
        &input("write"),
        Some(&state),
        std::slice::from_ref(&identity),
        Some("Ada Lovelace"),
        Some(&stored),
        &attributes,
    )
    .unwrap();
    assert_eq!(written.fields["title"], serde_json::json!("Manager"));
    assert_eq!(written.fields["phone"], serde_json::json!(""));
    assert_eq!(written.changes[0].from, serde_json::json!("Director"));
    let directory_change = write_directory_change(&input("write"), &written);
    assert_eq!(directory_change["action"]["kind"], "account.update");
    assert_eq!(directory_change["action"]["objectId"], "ext-1");
    assert_eq!(directory_change["expectedVersion"], 3);
}

const CHANGE: &str = r#"{"connectionId":"conn-1","expectedVersion":3,"action":{"kind":"group.members","objectId":"group-1","memberIds":["ext-1"],"action":"add"},"reason":"  Add reviewed member  "}"#;

#[tokio::test]
async fn actual_router_forwards_directory_operations_family() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = technology_http_router(vec![target(
        "acme.example.test",
        "acme",
        seen.clone(),
        false,
    )])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let base = "/api/v1/holdings/acme/technology/directory";

    let (status, _) = http(
        addr,
        post(
            &format!("{base}/refresh"),
            "acme.example.test",
            Some("d1-refresh"),
            Some("https://acme.example.test"),
            r#"{"connectionId":"conn-1","expectedVersion":3}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);

    let (status, _) = http(addr, post(&format!("{base}/configure"), "acme.example.test", Some("d2-configure"), None, r#"{"connectionId":"conn-1","expectedVersion":3,"writeEnabled":true,"mappings":[{"attributeId":"attr-1","field":"title","direction":"read"}]}"#)).await;
    assert_eq!(status, 200);

    // Preview carries the route-level key (retained POST parity) and the
    // reason is trimmed by the owner change validation.
    let (status, body) = http(
        addr,
        post(
            &format!("{base}/preview"),
            "acme.example.test",
            Some("d3-preview"),
            None,
            CHANGE,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["previewToken"], "c".repeat(64));

    let with_token = format!(
        "{},\"previewToken\":\"{}\"}}",
        CHANGE.strip_suffix('}').unwrap(),
        "c".repeat(64)
    );
    let (status, _) = http(
        addr,
        post(
            &format!("{base}/submit"),
            "acme.example.test",
            Some("d4-submit"),
            None,
            &with_token,
        ),
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = http(
        addr,
        post(
            &format!("{base}/apply"),
            "acme.example.test",
            Some("d5-apply"),
            None,
            &with_token,
        ),
    )
    .await;
    assert_eq!(status, 200);

    let (status, _) = http(
        addr,
        post(
            &format!("{base}/retry"),
            "acme.example.test",
            Some("d6-retry"),
            None,
            r#"{"id":"dop-1","expectedVersion":2}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = http(
        addr,
        post(
            &format!("{base}/cancel"),
            "acme.example.test",
            Some("d7-cancel"),
            None,
            r#"{"id":"dop-1","expectedVersion":2}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);

    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            r#"directory-refresh|acme.example.test|conn-1|3|d1-refresh|Some("erpx=session")"#,
            r#"directory-configure|acme.example.test|conn-1|3|true|1|d2-configure|Some("erpx=session")"#,
            r#"directory-preview|acme.example.test|conn-1|3|d3-preview|Some("erpx=session")"#,
            r#"directory-submit|acme.example.test|false|conn-1|cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc|d4-submit|Some("erpx=session")"#,
            r#"directory-submit|acme.example.test|true|conn-1|cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc|d5-apply|Some("erpx=session")"#,
            r#"directory-retry|acme.example.test|dop-1|2|d6-retry|Some("erpx=session")"#,
            r#"directory-cancel|acme.example.test|dop-1|2|d7-cancel|Some("erpx=session")"#,
        ]
    );
}

#[tokio::test]
async fn actual_router_rejects_directory_operations_dispatch_gaps() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = technology_http_router(vec![target(
        "acme.example.test",
        "acme",
        seen.clone(),
        false,
    )])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let base = "/api/v1/holdings/acme/technology/directory";

    // Foreign origin rejected before the backend.
    let (status, body) = http(
        addr,
        post(
            &format!("{base}/refresh"),
            "acme.example.test",
            Some("x1-origin"),
            Some("https://evil.example.test"),
            r#"{"connectionId":"conn-1","expectedVersion":3}"#,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    // Missing key rejected for every POST, preview included (route parity).
    for (sub, body) in [
        (
            "refresh",
            r#"{"connectionId":"conn-1","expectedVersion":3}"#,
        ),
        ("preview", CHANGE),
    ] {
        let (status, _) = http(
            addr,
            post(
                &format!("{base}/{sub}"),
                "acme.example.test",
                None,
                None,
                body,
            ),
        )
        .await;
        assert_eq!(status, 422, "{sub}");
    }

    // TS dispatch zod parity: positive versions, bool writeEnabled,
    // mapping bounds, change validation and the reviewed token.
    let many_mappings = format!(
        r#"{{"connectionId":"conn-1","expectedVersion":3,"writeEnabled":true,"mappings":[{}]}}"#,
        (0..51)
            .map(|i| format!(r#"{{"attributeId":"a{i}","field":"f{i}","direction":"read"}}"#))
            .collect::<Vec<_>>()
            .join(",")
    );
    for (key, sub, body) in [
        (
            "x2-version",
            "refresh",
            r#"{"connectionId":"conn-1","expectedVersion":0}"#,
        ),
        (
            "x3-version",
            "retry",
            r#"{"id":"dop-1","expectedVersion":0}"#,
        ),
        (
            "x4-configure",
            "configure",
            r#"{"connectionId":"conn-1","expectedVersion":3,"writeEnabled":"yes"}"#,
        ),
        (
            "x5-direction",
            "configure",
            r#"{"connectionId":"conn-1","expectedVersion":3,"writeEnabled":true,"mappings":[{"attributeId":"a","field":"f","direction":"sideways"}]}"#,
        ),
        (
            "x6-mapping",
            "configure",
            r#"{"connectionId":"conn-1","expectedVersion":3,"writeEnabled":true,"mappings":[{"attributeId":"","field":"f","direction":"read"}]}"#,
        ),
        ("x7-token", "submit", CHANGE),
        (
            "x8-reason",
            "preview",
            r#"{"connectionId":"conn-1","expectedVersion":3,"action":{"kind":"group.members","objectId":"group-1","memberIds":["ext-1"],"action":"add"},"reason":" no "}"#,
        ),
    ] {
        let (status, body) = http(
            addr,
            post(
                &format!("{base}/{sub}"),
                "acme.example.test",
                Some(key),
                None,
                body,
            ),
        )
        .await;
        assert_eq!(status, 422, "{sub} {body}");
        assert_eq!(body["error"]["code"], "DIRECTORY_REQUEST_INVALID", "{sub}");
    }
    let (status, _) = http(
        addr,
        post(
            &format!("{base}/configure"),
            "acme.example.test",
            Some("x9-many"),
            None,
            &many_mappings,
        ),
    )
    .await;
    assert_eq!(status, 422);

    // Unknown directory subpath never reaches the backend (reviews stay
    // with the iam router; the retained dispatcher 404s them here).
    let (status, _) = http(
        addr,
        post(
            &format!("{base}/reviews/apply"),
            "acme.example.test",
            Some("x10"),
            None,
            r#"{"decision":"approve"}"#,
        ),
    )
    .await;
    assert_eq!(status, 404);

    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn directory_operation_inputs_mirror_ts_dispatch_schemas() {
    use erpx_identity_access_server::public::directory_operation_input::{
        ConfigureInput, OperationInput, RefreshInput, parse_submit,
    };
    let refresh =
        RefreshInput::parse(&serde_json::json!({"connectionId":"c","expectedVersion":3,"extra":1}))
            .unwrap();
    assert_eq!(refresh.connection_id, "c");
    assert!(
        RefreshInput::parse(&serde_json::json!({"connectionId":"c","expectedVersion":1.5}))
            .is_err()
    );
    assert!(RefreshInput::parse(&serde_json::json!({"expectedVersion":3})).is_err());

    let configure = ConfigureInput::parse(
        &serde_json::json!({"connectionId":"c","expectedVersion":3,"writeEnabled":false}),
    )
    .unwrap();
    assert!(configure.mappings.is_none());
    let configure = ConfigureInput::parse(&serde_json::json!({"connectionId":"c","expectedVersion":3,"writeEnabled":false,"mappings":[]})).unwrap();
    assert_eq!(configure.mappings, Some(vec![]));
    assert!(ConfigureInput::parse(&serde_json::json!({"connectionId":"c","expectedVersion":3,"writeEnabled":false,"mappings":null})).is_err());

    let operation =
        OperationInput::parse(&serde_json::json!({"id":"dop-1","expectedVersion":2})).unwrap();
    assert_eq!(operation.id, "dop-1");
    assert!(
        OperationInput::parse(&serde_json::json!({"id":"dop-1","expectedVersion":-1})).is_err()
    );

    let (change, token) = parse_submit(&serde_json::json!({
        "connectionId":"conn-1","expectedVersion":3,
        "action":{"kind":"group.members","objectId":"group-1","memberIds":["ext-1"],"action":"add"},
        "reason":"Add reviewed member","previewToken":"tok"
    }))
    .unwrap();
    assert_eq!(change.connection_id, "conn-1");
    assert_eq!(token, "tok");
}

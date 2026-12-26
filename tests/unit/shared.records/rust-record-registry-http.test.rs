//! Actual owner-local HTTP router tests for the native Records registry read.
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_records_server::public::record_registry_http::{
    RecordsRegistryHttpBackend, RecordsRegistryHttpCommand, RecordsRegistryHttpFuture,
    RecordsRegistryHttpRequest, RecordsRegistryHttpResponse, RecordsRegistryHttpTarget,
    records_registry_http_router,
};
use std::sync::{Arc, Mutex};

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
}

impl RecordsRegistryHttpBackend for Probe {
    fn execute<'a>(
        &'a self,
        request: RecordsRegistryHttpRequest<'a>,
    ) -> RecordsRegistryHttpFuture<'a, RecordsRegistryHttpResponse> {
        Box::pin(async move {
            let cookie = request
                .headers
                .get("cookie")
                .and_then(|value| value.to_str().ok());
            let (detail, data) = match &request.command {
                RecordsRegistryHttpCommand::List {
                    module_id,
                    section_id,
                } => (
                    format!("list|{module_id}|{section_id}"),
                    serde_json::json!([]),
                ),
                RecordsRegistryHttpCommand::Page {
                    module_id,
                    section_id,
                    q,
                    cursor,
                } => (
                    format!(
                        "page|{module_id}|{section_id}|{}|{}",
                        q.as_deref().unwrap_or_default(),
                        cursor.as_deref().unwrap_or_default()
                    ),
                    serde_json::json!({
                        "items": [],
                        "nextCursor": null,
                        "previousCursor": null,
                        "hasMore": false
                    }),
                ),
                RecordsRegistryHttpCommand::Create {
                    module_id,
                    input,
                    key,
                } => (
                    format!("create|{module_id}|{key}|{}", input.section_id),
                    serde_json::json!({"id": format!("rec-{module_id}-{key}")}),
                ),
                RecordsRegistryHttpCommand::Update {
                    module_id,
                    record_id,
                    input,
                    key,
                } => (
                    format!(
                        "update|{module_id}|{record_id}|{key}|{}",
                        input.expected_version
                    ),
                    serde_json::json!({"id": record_id}),
                ),
                RecordsRegistryHttpCommand::Archive {
                    module_id,
                    record_id,
                    input,
                    key,
                } => (
                    format!(
                        "archive|{module_id}|{record_id}|{key}|{}",
                        input.expected_version
                    ),
                    serde_json::json!({
                        "id": record_id,
                        "moduleId": module_id,
                        "archived": true
                    }),
                ),
                RecordsRegistryHttpCommand::Reference {
                    module_id,
                    record_id,
                    input,
                    key,
                } => (
                    format!(
                        "reference|{module_id}|{record_id}|{key}|{}|{}",
                        input.target_module, input.target_id
                    ),
                    serde_json::json!({"id": record_id, "moduleId": module_id}),
                ),
                RecordsRegistryHttpCommand::Mention {
                    module_id,
                    record_id,
                    input,
                    key,
                } => (
                    format!(
                        "mention|{module_id}|{record_id}|{}|{}",
                        key.as_str(),
                        input.target_id
                    ),
                    serde_json::json!({"mentions": [{"targetId": input.target_id}]}),
                ),
                RecordsRegistryHttpCommand::RequestSuggestion {
                    module_id,
                    record_id,
                    input,
                    key,
                } => (
                    format!(
                        "suggest|{module_id}|{record_id}|{}|{}",
                        key.as_str(),
                        input.field_key
                    ),
                    serde_json::json!({"suggestions": []}),
                ),
                RecordsRegistryHttpCommand::DecideSuggestion {
                    module_id,
                    record_id,
                    suggestion_id,
                    input,
                    key,
                } => (
                    format!(
                        "decide|{module_id}|{record_id}|{suggestion_id}|{}|{}|{}",
                        key.as_str(),
                        input.expected_version,
                        input.action.as_str()
                    ),
                    serde_json::json!({"suggestions": []}),
                ),
                RecordsRegistryHttpCommand::Transition {
                    module_id,
                    record_id,
                    input,
                    key,
                } => (
                    format!("transition|{module_id}|{record_id}|{key}|{}", input.action),
                    serde_json::json!({
                        "id": record_id,
                        "status": "in_review",
                        "version": 2
                    }),
                ),
            };
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{cookie:?}",
                request.host, request.holding_slug, detail
            ));
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "RECORDS_REGISTRY_SOURCE_INVALID",
                    "Synthetic registry failure.",
                ));
            }
            Ok(RecordsRegistryHttpResponse {
                data,
                context: serde_json::json!({"userId": "actor"}),
            })
        })
    }
}

struct Noop;

impl RecordsRegistryHttpBackend for Noop {
    fn execute<'a>(
        &'a self,
        _: RecordsRegistryHttpRequest<'a>,
    ) -> RecordsRegistryHttpFuture<'a, RecordsRegistryHttpResponse> {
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
    let target = || RecordsRegistryHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    };
    assert!(records_registry_http_router(vec![target()]).is_ok());
    assert!(records_registry_http_router(vec![target(), target()]).is_err());
    assert!(
        records_registry_http_router(vec![RecordsRegistryHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target()
        }])
        .is_err()
    );
    assert!(
        records_registry_http_router(vec![RecordsRegistryHttpTarget {
            origin: "https://acme.example.test/path".into(),
            ..target()
        }])
        .is_err()
    );
    assert!(
        records_registry_http_router(vec![RecordsRegistryHttpTarget {
            holding_slug: "Acme".into(),
            ..target()
        }])
        .is_err()
    );
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value, String) {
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
        text,
    )
}

fn post(path: &str, host: &str, origin: &str, key: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nCookie: erpx=session\r\nIdempotency-Key: {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn get(path: &str, host: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"
    )
}

fn patch(path: &str, host: &str, origin: &str, key: &str, body: &str) -> String {
    format!(
        "PATCH {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nCookie: erpx=session\r\nIdempotency-Key: {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn delete(path: &str, host: &str, origin: &str, key: &str) -> String {
    format!(
        "DELETE {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nCookie: erpx=session\r\nIdempotency-Key: {key}\r\nConnection: close\r\n\r\n"
    )
}

fn target(
    host: &str,
    slug: &str,
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
) -> RecordsRegistryHttpTarget {
    RecordsRegistryHttpTarget {
        host: host.into(),
        holding_slug: slug.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(Probe { seen, fail }),
    }
}

#[tokio::test]
async fn actual_router_forwards_list_and_page_queries_with_private_headers() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = records_registry_http_router(vec![
        target("acme.example.test", "acme", seen.clone(), false),
        target("fail.example.test", "fail", seen.clone(), true),
    ])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body, headers) = http(
        addr,
        get(
            "/api/v1/holdings/acme/records/operations?section=overview&paged=1&q=needle+review&cursor=abc",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["items"], serde_json::json!([]));
    assert_eq!(body["context"]["userId"], "actor");
    assert!(headers.contains("cache-control: private, no-store"));
    assert!(headers.contains("referrer-policy: no-referrer"));
    assert!(headers.contains("x-content-type-options: nosniff"));

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/records/operations?section=overview",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"], serde_json::json!([]));

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/fail/records/operations?section=overview&paged=1",
            "fail.example.test",
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "RECORDS_REGISTRY_SOURCE_INVALID");

    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            "acme.example.test|acme|page|operations|overview|needle review|abc|Some(\"erpx=session\")",
            "acme.example.test|acme|list|operations|overview|Some(\"erpx=session\")",
            "fail.example.test|fail|page|operations|overview|||Some(\"erpx=session\")",
        ]
    );
}

#[tokio::test]
async fn invalid_queries_bodies_hosts_and_paths_never_reach_the_backend() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = records_registry_http_router(vec![target(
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

    for (path, host, expected_status, expected_code) in [
        (
            "/api/v1/holdings/acme/records/operations",
            "acme.example.test",
            422,
            "RECORDS_REGISTRY_REQUEST_INVALID",
        ),
        (
            "/api/v1/holdings/acme/records/operations?section=overview&paged=2",
            "acme.example.test",
            422,
            "RECORDS_REGISTRY_REQUEST_INVALID",
        ),
        (
            "/api/v1/holdings/acme/records/operations?section=overview&q=needle",
            "acme.example.test",
            422,
            "RECORDS_REGISTRY_REQUEST_INVALID",
        ),
        (
            "/api/v1/holdings/acme/records/operations?section=overview&section=drafts",
            "acme.example.test",
            422,
            "RECORDS_REGISTRY_REQUEST_INVALID",
        ),
        (
            "/api/v1/holdings/acme/records/operations?section=overview&paged=1&extra=1",
            "acme.example.test",
            422,
            "RECORDS_REGISTRY_REQUEST_INVALID",
        ),
        (
            "/api/v1/holdings/acme/records/operations?section=overview&paged=1&q=%00",
            "acme.example.test",
            422,
            "RECORDS_REGISTRY_REQUEST_INVALID",
        ),
        (
            "/api/v1/holdings/acme/records/operations?section=overview&paged=1&cursor=",
            "acme.example.test",
            422,
            "INVALID_CURSOR",
        ),
        (
            "/api/v1/holdings/acme/records/Operations?section=overview",
            "acme.example.test",
            404,
            "NOT_FOUND",
        ),
        (
            "/api/v1/holdings/acme/records/operations?section=overview",
            "unknown.example.test",
            404,
            "NOT_FOUND",
        ),
        (
            "/api/v1/holdings/other/records/operations?section=overview",
            "acme.example.test",
            404,
            "NOT_FOUND",
        ),
    ] {
        let (status, body, _) = http(addr, get(path, host)).await;
        assert_eq!(status, expected_status, "{path} on {host}");
        if !expected_code.is_empty() {
            assert_eq!(body["error"]["code"], expected_code, "{path} on {host}");
        }
    }

    for (path, expected_code) in [(
        format!(
            "/api/v1/holdings/acme/records/operations?section=overview&paged=1&q={}",
            "x".repeat(201)
        ),
        "RECORDS_REGISTRY_REQUEST_INVALID",
    )] {
        let (status, body, _) = http(addr, get(&path, "acme.example.test")).await;
        assert_eq!(status, 422, "{path}");
        assert_eq!(body["error"]["code"], expected_code, "{path}");
    }

    let raw = "GET /api/v1/holdings/acme/records/operations?section=overview HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
    let (status, body, _) = http(addr, raw.to_owned()).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "RECORDS_REGISTRY_REQUEST_INVALID");
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn actual_router_forwards_create_with_origin_idempotency_and_body() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = records_registry_http_router(vec![target(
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
    let body = r#"{"sectionId":"tickets","title":"Native record","description":"","fields":[{"key":"priority","label":"Priority","type":"text","value":"high"}]}"#;
    let (status, response, headers) = http(
        addr,
        post(
            "/api/v1/holdings/acme/records/support",
            "acme.example.test",
            "https://acme.example.test",
            "records:http-1",
            body,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(response["data"]["id"], "rec-support-records:http-1");
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["acme.example.test|acme|create|support|records:http-1|tickets|Some(\"erpx=session\")"]
    );
    let (status, response, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/records/support",
            "acme.example.test",
            "https://foreign.example.test",
            "records:http-2",
            body,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(response["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, response, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/records/support",
            "acme.example.test",
            "https://acme.example.test",
            "short",
            body,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(response["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    let (status, response, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/records/support",
            "acme.example.test",
            "https://acme.example.test",
            "records:http-3",
            "{",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        response["error"]["code"],
        "RECORDS_REGISTRY_REQUEST_INVALID"
    );
}

#[tokio::test]
async fn actual_router_forwards_update_with_version_and_idempotency() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = records_registry_http_router(vec![target(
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
    let path = "/api/v1/holdings/acme/records/support/rec-support-records:http-1";
    let body = r#"{"expectedVersion":1,"fields":{"priority":"low"}}"#;
    let (status, response, headers) = http(
        addr,
        patch(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "records:http-update-1",
            body,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(response["data"]["id"], "rec-support-records:http-1");
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        "acme.example.test|acme|update|support|rec-support-records:http-1|records:http-update-1|1|Some(\"erpx=session\")"
    );
    let (status, response, _) = http(
        addr,
        patch(
            path,
            "acme.example.test",
            "https://foreign.example.test",
            "records:http-update-2",
            body,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(response["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, response, _) = http(
        addr,
        patch(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "short",
            body,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(response["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    let (status, response, _) = http(
        addr,
        patch(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "records:http-update-3",
            r#"{"expectedVersion":1,"fields":{"priority":"low"},"extra":true}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        response["error"]["code"],
        "RECORDS_REGISTRY_REQUEST_INVALID"
    );
}

#[tokio::test]
async fn actual_router_forwards_archive_with_version_and_idempotency() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = records_registry_http_router(vec![target(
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
    let path = "/api/v1/holdings/acme/records/support/rec-support-records:http-1?expectedVersion=1";
    let (status, response, headers) = http(
        addr,
        delete(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "records:http-archive-1",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(response["data"]["id"], "rec-support-records:http-1");
    assert_eq!(response["data"]["archived"], true);
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        "acme.example.test|acme|archive|support|rec-support-records:http-1|records:http-archive-1|1|Some(\"erpx=session\")"
    );
    let (status, response, _) = http(
        addr,
        delete(
            path,
            "acme.example.test",
            "https://foreign.example.test",
            "records:http-archive-2",
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(response["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, response, _) = http(
        addr,
        delete(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "short",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(response["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    let missing = "/api/v1/holdings/acme/records/support/rec-support-records:http-1";
    let (status, response, _) = http(
        addr,
        delete(
            missing,
            "acme.example.test",
            "https://acme.example.test",
            "records:http-archive-3",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        response["error"]["code"],
        "RECORDS_REGISTRY_REQUEST_INVALID"
    );
    let extra = "/api/v1/holdings/acme/records/support/rec-support-records:http-1?expectedVersion=1&section=tickets";
    let (status, response, _) = http(
        addr,
        delete(
            extra,
            "acme.example.test",
            "https://acme.example.test",
            "records:http-archive-4",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        response["error"]["code"],
        "RECORDS_REGISTRY_REQUEST_INVALID"
    );
}

#[tokio::test]
async fn actual_router_forwards_reference_with_origin_and_idempotency() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = records_registry_http_router(vec![target(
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
    let path = "/api/v1/holdings/acme/records/support/rec-support-records:http-1/references";
    let body =
        r#"{"targetModule":"support","targetId":"rec-support-records:target","kind":"dependsOn"}"#;
    let (status, response, headers) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "records:http-reference-1",
            body,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(response["data"]["id"], "rec-support-records:http-1");
    assert_eq!(response["data"]["moduleId"], "support");
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        "acme.example.test|acme|reference|support|rec-support-records:http-1|records:http-reference-1|support|rec-support-records:target|Some(\"erpx=session\")"
    );
    let (status, response, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://foreign.example.test",
            "records:http-reference-2",
            body,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(response["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, response, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "short",
            body,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(response["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    let (status, response, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "records:http-reference-3",
            r#"{"targetModule":"support","targetId":"rec-support-records:target"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        response["error"]["code"],
        "RECORDS_REGISTRY_REQUEST_INVALID"
    );
}

#[tokio::test]
async fn mentions_use_created_data_envelope_and_strip_unknown_input_fields() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = records_registry_http_router(vec![target(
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
    let path = "/api/v1/holdings/acme/records/support/record-1/mentions";
    let valid = r#"{"targetKind":"person","targetId":"u-1","targetLabel":"Person","extra":true}"#;
    let invalid = r#"{"targetKind":"group","targetId":"u-1","targetLabel":"Person"}"#;
    let origin = "https://acme.example.test";
    let (status, response, headers) = http(
        addr,
        post(
            path,
            "acme.example.test",
            origin,
            "records:mention-key-1",
            valid,
        ),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(
        response,
        serde_json::json!({"data":{"mentions":[{"targetId":"u-1"}]}})
    );
    assert!(headers.contains("cache-control: private, no-store"));
    let (status, response, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            origin,
            "records:mention-key-2",
            invalid,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(response["error"]["code"], "VALIDATION_FAILED");
    let (status, _, headers) = http(
        addr,
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert_eq!(status, 405);
    assert!(!headers.contains("allow:"));
    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].contains("mention|support|record-1|records:mention-key-1|u-1"));
}

#[tokio::test]
async fn suggestions_keep_created_and_decision_contracts() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = records_registry_http_router(vec![target(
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
    let root = "/api/v1/holdings/acme/records/support/record-1/suggestions";
    let decision = format!("{root}/sug-1");
    for (path, body, want) in [
        (root, r#"{"fieldKey":"priority","ignored":true}"#, 201),
        (
            &decision,
            r#"{"expectedVersion":1.0,"action":"apply"}"#,
            200,
        ),
    ] {
        let (status, body, _) = http(
            addr,
            post(
                path,
                "acme.example.test",
                "https://acme.example.test",
                "records:suggestion-key",
                body,
            ),
        )
        .await;
        assert_eq!(status, want);
        assert_eq!(body, serde_json::json!({"data":{"suggestions":[]}}));
    }
    let (status, body, _) = http(
        addr,
        post(
            &decision,
            "acme.example.test",
            "https://acme.example.test",
            "records:suggestion-bad",
            r#"{"expectedVersion":1.5,"action":"apply"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["message"], "Choose apply or reject.");
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn actual_router_forwards_transition_with_origin_and_idempotency() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = records_registry_http_router(vec![target(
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
    let path = "/api/v1/holdings/acme/records/support/rec-support-records:http-1/transition";
    let body = r#"{"expectedVersion":1,"action":"submit","note":"Ready"}"#;
    let (status, response, headers) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "records:http-transition-1",
            body,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(response["data"]["id"], "rec-support-records:http-1");
    assert_eq!(response["data"]["status"], "in_review");
    assert_eq!(response["data"]["version"], 2);
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        "acme.example.test|acme|transition|support|rec-support-records:http-1|records:http-transition-1|submit|Some(\"erpx=session\")"
    );
    let (status, response, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://foreign.example.test",
            "records:http-transition-2",
            body,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(response["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, response, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "short",
            body,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(response["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    let (status, response, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "records:http-transition-3",
            r#"{"expectedVersion":1,"note":"Ready"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        response["error"]["code"],
        "RECORDS_REGISTRY_REQUEST_INVALID"
    );
}

#[tokio::test]
async fn actual_router_plans_an_allow_listed_read_without_calling_the_backend() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = records_registry_http_router(vec![target(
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
    let path = "/api/v1/holdings/acme/records/command-plan";
    let (status, body, headers) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "records:plan-1",
            r#"{"kind":"records_rd_employee_request_row","values":["request","company"],"actorContext":{"userId":"actor-1","assignmentId":"assign-1","role":"recruiter","companyId":"company","modules":["talent"],"permissions":["records.read"]}}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body["data"]["statements"][0]["values"],
        serde_json::json!(["request", "company"])
    );
    assert!(
        body["data"]["statements"][0]["sql"]
            .as_str()
            .unwrap()
            .starts_with("SELECT ")
    );
    assert!(headers.contains("cache-control: private, no-store"));
    assert!(seen.lock().unwrap().is_empty());

    let (status, body, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "records:plan-2",
            r#"{"kind":"records_rd_unknown","values":[]}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "RECORDS_REGISTRY_REQUEST_INVALID");

    let (status, _, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            "records:plan-3",
            r#"{"kind":"records_rd_legal_request_source_image","values":["request"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
}

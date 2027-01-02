//! Actual owner-local HTTP router tests for the native customer access grant.
use erpx_customer_authority_server::public::access_http::{
    CustomerAccessHttpBackend, CustomerAccessHttpCommand, CustomerAccessHttpFuture,
    CustomerAccessHttpRequest, CustomerAccessHttpResponse, CustomerAccessHttpTarget,
    customer_access_http_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

struct Noop;

impl CustomerAccessHttpBackend for Noop {
    fn execute<'a>(
        &'a self,
        _: CustomerAccessHttpRequest<'a>,
    ) -> CustomerAccessHttpFuture<'a, CustomerAccessHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }
}

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
}

impl CustomerAccessHttpBackend for Probe {
    fn execute<'a>(
        &'a self,
        request: CustomerAccessHttpRequest<'a>,
    ) -> CustomerAccessHttpFuture<'a, CustomerAccessHttpResponse> {
        Box::pin(async move {
            let seen = match &request.command {
                CustomerAccessHttpCommand::Workspace => "workspace".to_owned(),
                CustomerAccessHttpCommand::BrowserSources => "browser-sources".to_owned(),
                CustomerAccessHttpCommand::BrowserPost {
                    body,
                    idempotency_key,
                } => format!("browser-post|{idempotency_key}|{}", body["action"].as_str().unwrap_or("")),

                CustomerAccessHttpCommand::Detail { binding_id } => {
                    format!("detail|{binding_id}")
                }
                CustomerAccessHttpCommand::PublicDetail { binding_id } => {
                    format!(
                        "public-detail|{binding_id}|{}|{}|{}|{}",
                        request.headers["x-erpx-context-company"].to_str().unwrap(),
                        request.headers["x-erpx-context-assignment"].to_str().unwrap(),
                        request.headers["x-erpx-context-revision"].to_str().unwrap(),
                        request.headers["x-erpx-context-assignment-version"].to_str().unwrap(),
                    )
                }
                CustomerAccessHttpCommand::Request {
                    body,
                    idempotency_key,
                } => format!(
                    "request|{idempotency_key}|{}",
                    body["email"].as_str().unwrap_or("")
                ),
                CustomerAccessHttpCommand::Change {
                    binding_id,
                    body,
                    idempotency_key,
                } => format!(
                    "change|{binding_id}|{idempotency_key}|{}",
                    body["action"].as_str().unwrap_or("")
                ),
                CustomerAccessHttpCommand::Invitation {
                    binding_id,
                    body,
                    idempotency_key,
                } => format!(
                    "invitation|{binding_id}|{idempotency_key}|{}",
                    body["action"].as_str().unwrap_or("")
                ),
                CustomerAccessHttpCommand::InvitationHistory { binding_id } => {
                    format!("invitation-history|{binding_id}")
                }
            };
            self.seen.lock().unwrap().push(seen);
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "CUSTOMER_ACCESS_CHANGED",
                    "Synthetic changed customer access source.",
                ));
            }
            Ok(CustomerAccessHttpResponse {
                data: match request.command {
                    CustomerAccessHttpCommand::BrowserSources => {
                        serde_json::json!({"rows": [], "sources": [{"id": "synthetic"}]})
                    }
                    CustomerAccessHttpCommand::Workspace => {
                        serde_json::json!({"rows": [], "sources": []})
                    }
                    CustomerAccessHttpCommand::Detail { .. } => serde_json::json!({
                        "binding": {"id": "customer-access-review-1"},
                        "events": [],
                        "reads": []
                    }),
                    CustomerAccessHttpCommand::PublicDetail { .. } => serde_json::json!({
                        "binding": {"id": "customer-access-review-1"},
                        "events": [],
                        "reads": [],
                        "invitations": [],
                        "invitationEvents": []
                    }),
                    CustomerAccessHttpCommand::InvitationHistory { .. } => serde_json::json!({
                        "invitations": [],
                        "invitationEvents": []
                    }),
                    CustomerAccessHttpCommand::BrowserPost { .. }
                    | CustomerAccessHttpCommand::Request { .. }
                    | CustomerAccessHttpCommand::Change { .. }
                    | CustomerAccessHttpCommand::Invitation { .. } => serde_json::json!({
                        "id": "customer-access-review-1",
                        "status": "pending",
                        "version": 1
                    }),
                },
                context: serde_json::json!({"userId": "user"}),
            })
        })
    }
}

#[test]
fn target_configuration_requires_distinct_exact_holdings() {
    let backend = Arc::new(Noop);
    let target = || CustomerAccessHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: backend.clone(),
    };
    assert!(customer_access_http_router(vec![target()]).is_ok());
    assert!(
        customer_access_http_router(vec![CustomerAccessHttpTarget {
            origin: "https://acme.example.test:3443".into(),
            ..target()
        }])
        .is_ok()
    );
    assert!(customer_access_http_router(vec![target(), target()]).is_err());
    for origin in [
        "http://acme.example.test",
        "https://acme.example.test:0",
        "https://acme.example.test:65536",
        "https://acme.example.test:abc",
        "https://acme.example.test:3443:1",
    ] {
        assert!(
            customer_access_http_router(vec![CustomerAccessHttpTarget {
                origin: origin.into(),
                ..target()
            }])
            .is_err()
        );
    }
    assert!(
        customer_access_http_router(vec![CustomerAccessHttpTarget {
            origin: "https://acme.example.test/path".into(),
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

fn get(path: &str, host: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
}

fn post(path: &str, host: &str, key: Option<&str>, body: &str) -> String {
    let key = key
        .map(|value| format!("Idempotency-Key: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn command_plan_route_returns_owner_read_statement() {
    let router = customer_access_http_router(vec![CustomerAccessHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: Arc::new(Noop),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/customer-access/command-plan",
            "acme.example.test",
            Some("ca-read-plan-1"),
            r#"{"kind":"customer_authority_rd_sales_review_counts","values":["company","company","company",null,null,null,null]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    let sql = body["data"]["statements"][0]["sql"]
        .as_str()
        .expect("planned sql");
    assert!(sql.contains("customer_identity_changes"));
    assert!(sql.contains("customer_duplicate_reviews"));
    assert!(sql.contains("customer_access_bindings"));
    assert_eq!(body["data"]["statements"][0]["values"].as_array().unwrap().len(), 7);

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/customer-access/command-plan",
            "acme.example.test",
            Some("ca-read-plan-2"),
            r#"{"kind":"unknown_read_kind","values":[]}"#,
        ),
    )
    .await;
    assert_ne!(status, 200);

    server.abort();
}

#[tokio::test]
async fn command_plan_route_returns_history_read_statements() {
    let router = customer_access_http_router(vec![CustomerAccessHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: Arc::new(Noop),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    for (key, kind, table) in [
        (
            "ca-history-plan-1",
            "customer_authority_rd_identity_change_history",
            "customer_identity_change_events",
        ),
        (
            "ca-history-plan-2",
            "customer_authority_rd_duplicate_review_history",
            "customer_duplicate_events",
        ),
    ] {
        let body = format!(r#"{{"kind":"{kind}","values":["change-or-review-id"]}}"#);
        let (status, body, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/customer-access/command-plan",
                "acme.example.test",
                Some(key),
                &body,
            ),
        )
        .await;
        assert_eq!(status, 200);
        let statement = &body["data"]["statements"][0];
        let sql = statement["sql"].as_str().expect("planned sql");
        assert!(sql.starts_with("SELECT *"));
        assert!(sql.contains(table));
        assert!(sql.contains("ORDER BY version"));
        assert_eq!(statement["values"].as_array().unwrap().len(), 1);
    }

    server.abort();
}

#[tokio::test]
async fn command_plan_route_returns_access_history_read_statements() {
    let router = customer_access_http_router(vec![CustomerAccessHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: Arc::new(Noop),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    for (key, kind, table) in [
        (
            "ca-access-plan-1",
            "customer_authority_rd_access_events",
            "customer_access_events",
        ),
        (
            "ca-access-plan-2",
            "customer_authority_rd_access_reads",
            "customer_access_reads",
        ),
    ] {
        let body = format!(r#"{{"kind":"{kind}","values":["binding-id"]}}"#);
        let (status, body, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/customer-access/command-plan",
                "acme.example.test",
                Some(key),
                &body,
            ),
        )
        .await;
        assert_eq!(status, 200);
        let statement = &body["data"]["statements"][0];
        let sql = statement["sql"].as_str().expect("planned sql");
        assert!(sql.starts_with("SELECT"));
        assert!(sql.contains(table));
        assert!(sql.contains("binding_id=?"));
        assert_eq!(statement["values"].as_array().unwrap().len(), 1);
    }

    server.abort();
}

#[tokio::test]
async fn command_plan_route_returns_access_identity_read_statement() {
    let router = customer_access_http_router(vec![CustomerAccessHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: Arc::new(Noop),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/customer-access/command-plan",
            "acme.example.test",
            Some("ca-identity-plan-1"),
            r#"{"kind":"customer_authority_rd_access_identities","values":["binding-id"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    let statement = &body["data"]["statements"][0];
    let sql = statement["sql"].as_str().expect("planned sql");
    assert!(sql.starts_with("SELECT 1 FROM customer_access_identities"));
    assert!(sql.contains("binding_id=?"));
    assert_eq!(statement["values"].as_array().unwrap().len(), 1);

    server.abort();
}

#[tokio::test]
async fn command_plan_route_returns_pending_duplicate_reviews_metric_statement() {
    let router = customer_access_http_router(vec![CustomerAccessHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: Arc::new(Noop),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/customer-access/command-plan",
            "acme.example.test",
            Some("ca-duplicate-pending-plan-1"),
            r#"{"kind":"customer_authority_rd_duplicate_reviews_pending","values":["company-id"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    let statement = &body["data"]["statements"][0];
    let sql = statement["sql"].as_str().expect("planned sql");
    assert_eq!(
        sql,
        "SELECT 'Pending reviews' label,count(*)::text value FROM customer_duplicate_reviews WHERE company_id=? AND status='pending'"
    );
    assert_eq!(statement["values"].as_array().unwrap().len(), 1);

    server.abort();
}

#[tokio::test]
async fn command_plan_route_returns_identity_change_events_breakdown_statements() {
    let router = customer_access_http_router(vec![CustomerAccessHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: Arc::new(Noop),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    for (kind, label) in [
        (
            "customer_authority_rd_identity_change_events_month",
            "to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label",
        ),
        (
            "customer_authority_rd_identity_change_events_action",
            "e.action label",
        ),
    ] {
        let body = format!(
            "{{\"kind\":\"{kind}\",\"values\":[\"company-id\",1767225600000,1769904000000]}}"
        );
        let (status, body, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/customer-access/command-plan",
                "acme.example.test",
                Some("ca-identity-events-plan-1"),
                &body,
            ),
        )
        .await;
        assert_eq!(status, 200);
        let statement = &body["data"]["statements"][0];
        let sql = statement["sql"].as_str().expect("planned sql");
        assert!(sql.starts_with(&format!("SELECT {label},count(*)::text value")));
        assert!(sql.contains("FROM customer_identity_change_events e JOIN customer_identity_changes c ON c.id=e.change_id"));
        assert!(sql.ends_with("GROUP BY 1 ORDER BY 1"));
        assert_eq!(statement["values"].as_array().unwrap().len(), 3);
    }

    server.abort();
}

#[tokio::test]
async fn detail_history_is_a_distinct_private_selected_read() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = customer_access_http_router(vec![CustomerAccessHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: Arc::new(Probe { seen: seen.clone(), fail: false }),
    }]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { let _ = serve(listener, router).await; });
    let path = "/api/v1/holdings/acme/customer-access/customer-access-review-1/detail-history";
    let request = |path, marker| {
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: company\r\nx-erpx-context-assignment: assignment\r\nx-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: 3\r\n{marker}Connection: close\r\n\r\n")
    };
    let (status, body, _) = http(addr, request(path, "x-erpx-api-transport: public\r\n")).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
    let with_query = format!("{path}?ignored=1");
    let (status, _, _) = http(addr, request(with_query.as_str(), "")).await;
    assert_eq!(status, 422);
    assert!(seen.lock().unwrap().is_empty());
    let (status, body, headers) = http(addr, request(path, "")).await;
    assert_eq!(status, 200);
    assert_eq!(body, serde_json::json!({
        "data": {
            "binding": {"id": "customer-access-review-1"},
            "events": [], "reads": [], "invitations": [], "invitationEvents": []
        },
        "context": {"userId": "user"}
    }));
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(&*seen.lock().unwrap(), &["public-detail|customer-access-review-1|company|assignment|7|3"]);
    server.abort();
}

#[tokio::test]
async fn actual_router_forwards_access_reads_and_commands() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = customer_access_http_router(vec![
        CustomerAccessHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: "company".into(),
            backend: Arc::new(Probe {
                seen: seen.clone(),
                fail: false,
            }),
        },
        CustomerAccessHttpTarget {
            host: "fail.example.test".into(),
            holding_slug: "fail".into(),
            origin: "https://fail.example.test".into(),
            company_id: "company".into(),
            backend: Arc::new(Probe {
                seen: seen.clone(),
                fail: true,
            }),
        },
    ])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body, headers) = http(
        addr,
        get("/api/v1/holdings/acme/customer-access", "acme.example.test"),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["rows"], serde_json::json!([]));
    assert_eq!(body["context"]["userId"], "user");
    assert!(headers.contains("cache-control: private, no-store"));
    assert!(headers.contains("referrer-policy: no-referrer"));
    assert!(headers.contains("x-content-type-options: nosniff"));

    // The composed command is intentionally internal until the public
    // gateway owns this ingress. The private workspace keeps its query gate.
    let (status, _, _) = http(
        addr,
        "GET /api/v1/holdings/acme/customer-access?id=customer-access-review-1 HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-api-transport: public\r\nConnection: close\r\n\r\n".to_owned(),
    )
    .await;
    assert_eq!(status, 422);

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/customer-access/customer-access-review-1",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["binding"]["id"], "customer-access-review-1");

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/customer-access",
            "acme.example.test",
            Some("customer-access-command-1"),
            r#"{"orderId":"order-1","sourceVersion":3,"email":"customer@example.test","expiresAt":1800086400000,"reason":"Verified source"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["status"], "pending");

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/customer-access/customer-access-review-1",
            "acme.example.test",
            Some("customer-access-command-2"),
            r#"{"action":"approve","expectedVersion":1,"reason":"Independent review"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], "customer-access-review-1");

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/fail/customer-access",
            "fail.example.test",
            Some("customer-access-command-3"),
            r#"{"orderId":"order-1","sourceVersion":3,"email":"customer@example.test","expiresAt":1800086400000,"reason":"Verified source"}"#,
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "CUSTOMER_ACCESS_CHANGED");

    assert_eq!(
        seen.lock().unwrap().clone(),
        vec![
            "workspace",
            "detail|customer-access-review-1",
            "request|customer-access-command-1|customer@example.test",
            "change|customer-access-review-1|customer-access-command-2|approve",
            "request|customer-access-command-3|customer@example.test",
        ]
    );

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/customer-access?unknown=1",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "CUSTOMER_ACCESS_REQUEST_INVALID");

    let (status, _, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/customer-access?unknown=1&unknown=2",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 422);

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/customer-access",
            "unknown.example.test",
        ),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    let (status, _, _) = http(
        addr,
        get(
            "/api/v1/holdings/unknown/customer-access",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 404);

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/customer-access",
            "acme.example.test",
            None,
            r#"{"orderId":"order-1"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/customer-access",
            "acme.example.test",
            Some("short"),
            r#"{"orderId":"order-1"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/customer-access/customer-access-review-1",
            "acme.example.test",
            Some("customer-access-command-4"),
            r#"["not","an","object"]"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "CUSTOMER_ACCESS_REQUEST_INVALID");

    let (status, body, _) = http(
        addr,
        "POST /api/v1/holdings/acme/customer-access HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: text/plain\r\nIdempotency-Key: customer-access-command-5\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_string(),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "CUSTOMER_ACCESS_REQUEST_INVALID");

    let (status, _, _) = http(
        addr,
        "GET /api/v1/holdings/acme/customer-access HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_string(),
    )
    .await;
    assert_eq!(status, 422);

    server.abort();
}

#[tokio::test]
async fn browser_ingress_requires_public_transport_and_retains_only_browser_data() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = customer_access_http_router(vec![CustomerAccessHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: Arc::new(Probe {
            seen: Arc::clone(&seen),
            fail: false,
        }),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let path = "/api/v1/holdings/acme/customer-access/browser-ingress/root";
    let host = "acme.example.test";
    let public = |raw: String| raw.replacen("Connection: close", "x-erpx-api-transport: public\r\nConnection: close", 1);

    for request in [
        get(path, host),
        public(get(path, "northstar.example.test")),
        public(get(path, host)).replacen("Connection: close", "x-erpx-api-transport: public\r\nConnection: close", 1),
    ] {
        let (status, body, _) = http(addr, request).await;
        assert_eq!(status, 404, "{body}");
        assert_eq!(body["error"]["code"], "NOT_FOUND");
    }

    let (status, body, _) = http(addr, public(get(&format!("{path}?view=detail"), host))).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "CUSTOMER_ACCESS_SOURCES_REQUEST_INVALID");
    assert!(seen.lock().unwrap().is_empty());

    let (status, body, raw) = http(addr, public(get(path, host))).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, serde_json::json!({"data":{"rows":[],"sources":[{"id":"synthetic"}]}}));
    assert!(raw.to_ascii_lowercase().contains("cache-control: private, no-store"));

    let with_origin = |raw: String, origin: &str| {
        public(raw).replacen("Connection: close", &format!("Origin: {origin}\r\nConnection: close"), 1)
    };
    for request in [
        public(post(path, host, None, "not-json")),
        with_origin(post(path, host, None, "not-json"), "https://wrong.example.test"),
    ] {
        let (status, body, _) = http(addr, request).await;
        assert_eq!(status, 403, "{body}");
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    }

    let origin = "https://acme.example.test";
    let (status, body, _) = http(addr, with_origin(post(path, host, None, "not-json"), origin)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
    assert_eq!(body["error"]["message"], "Idempotency-Key is required.");

    let (status, body, _) = http(addr, with_origin(post(path, host, Some("browser-command-key"), r#"{"action":"respond-support"}"#), origin)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, serde_json::json!({"data":{"id":"customer-access-review-1","status":"pending","version":1}}));
    assert_eq!(
        *seen.lock().unwrap(),
        ["browser-sources", "browser-post|browser-command-key|respond-support"]
    );
    server.abort();
}

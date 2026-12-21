//! Actual owner-local HTTP router tests for the native Talent requisition slice.
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_talent_server::public::requisition_http::{
    TalentPlanOnlyBackend, TalentRequisitionHttpBackend, TalentRequisitionHttpCommand,
    TalentRequisitionHttpFuture, TalentRequisitionHttpRequest, TalentRequisitionHttpResponse,
    TalentRequisitionHttpTarget, talent_requisition_http_router,
};
use std::sync::{Arc, Mutex};

struct Noop;

impl TalentRequisitionHttpBackend for Noop {
    fn execute<'a>(
        &'a self,
        _: TalentRequisitionHttpRequest<'a>,
    ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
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

impl TalentRequisitionHttpBackend for Probe {
    fn execute<'a>(
        &'a self,
        request: TalentRequisitionHttpRequest<'a>,
    ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
        Box::pin(async move {
            let seen = match &request.command {
                TalentRequisitionHttpCommand::Workspace => "workspace".to_owned(),
                TalentRequisitionHttpCommand::Detail { requisition_id } => {
                    format!("detail|{requisition_id}")
                }
                TalentRequisitionHttpCommand::Create {
                    body,
                    idempotency_key,
                } => format!(
                    "create|{idempotency_key}|{}",
                    body["jobTitle"].as_str().unwrap_or("")
                ),
                TalentRequisitionHttpCommand::Change {
                    requisition_id,
                    body,
                    idempotency_key,
                } => format!(
                    "change|{requisition_id}|{idempotency_key}|{}",
                    body["action"].as_str().unwrap_or("")
                ),
            };
            self.seen.lock().unwrap().push(seen);
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "CONFLICT",
                    "Synthetic changed Talent requisition.",
                ));
            }
            Ok(TalentRequisitionHttpResponse {
                data: match request.command {
                    TalentRequisitionHttpCommand::Workspace => {
                        serde_json::json!({"requisitions": []})
                    }
                    TalentRequisitionHttpCommand::Detail { .. } => serde_json::json!({
                        "requisition": {"id": "talent-req-1"},
                        "events": []
                    }),
                    TalentRequisitionHttpCommand::Create { .. }
                    | TalentRequisitionHttpCommand::Change { .. } => serde_json::json!({
                        "id": "talent-req-1",
                        "status": "draft",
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
    let target = || TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    };
    assert!(talent_requisition_http_router(vec![target()]).is_ok());
    assert!(talent_requisition_http_router(vec![target(), target()]).is_err());
    assert!(
        talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target()
        }])
        .is_err()
    );
    assert!(
        talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
            origin: "https://acme.example.test/path".into(),
            ..target()
        }])
        .is_err()
    );
    assert!(
        talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
            holding_slug: "ACME".into(),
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
async fn actual_router_forwards_requisition_reads_and_commands() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = talent_requisition_http_router(vec![
        TalentRequisitionHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe {
                seen: seen.clone(),
                fail: false,
            }),
        },
        TalentRequisitionHttpTarget {
            host: "fail.example.test".into(),
            holding_slug: "fail".into(),
            origin: "https://fail.example.test".into(),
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
        get(
            "/api/v1/holdings/acme/talent/requisitions",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["requisitions"], serde_json::json!([]));
    assert_eq!(body["context"]["userId"], "user");
    assert!(headers.contains("cache-control: private, no-store"));
    assert!(headers.contains("referrer-policy: no-referrer"));
    assert!(headers.contains("x-content-type-options: nosniff"));

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/talent/requisitions/talent-req-1",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["requisition"]["id"], "talent-req-1");

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/requisitions",
            "acme.example.test",
            Some("talent-requisition-command-1"),
            r#"{"jobTitle":"Service specialist","openings":2,"targetStartDate":"2026-11-01","description":"Serve customer cases."}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["status"], "draft");

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/requisitions/talent-req-1",
            "acme.example.test",
            Some("talent-requisition-command-2"),
            r#"{"action":"approve","expectedVersion":1,"reason":"Independent review"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["version"], 1);
    assert_eq!(
        seen.lock().unwrap().clone(),
        vec![
            "workspace",
            "detail|talent-req-1",
            "create|talent-requisition-command-1|Service specialist",
            "change|talent-req-1|talent-requisition-command-2|approve",
        ]
    );

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/fail/talent/requisitions/talent-req-1",
            "fail.example.test",
            Some("talent-requisition-command-3"),
            r#"{"action":"open","expectedVersion":2,"reason":"Approved role is ready"}"#,
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "CONFLICT");

    server.abort();
}

#[tokio::test]
async fn router_rejects_unknown_targets_query_keys_bodies_and_routes() {
    let router = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            fail: false,
        }),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let path = "/api/v1/holdings/acme/talent/requisitions";

    let (status, _, _) = http(addr, get(&format!("{path}?extra=1"), "acme.example.test")).await;
    assert_eq!(status, 422);
    let (status, _, _) = http(addr, get(path, "evil.example.test")).await;
    assert_eq!(status, 404);
    let (status, _, _) = http(addr, get(path, "acme.example.test")).await;
    assert_eq!(status, 200);
    let (status, _, _) = http(
        addr,
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}", "{}"),
    )
    .await;
    assert_eq!(status, 422);

    let (status, _, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            None,
            r#"{"jobTitle":"Service specialist","openings":2,"targetStartDate":"2026-11-01","description":"Serve customer cases."}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    let (status, _, _) = http(addr, post(path, "acme.example.test", Some("short"), "{}")).await;
    assert_eq!(status, 422);
    let (status, _, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            Some("talent-requisition-command-4"),
            "{not-json",
        ),
    )
    .await;
    assert_eq!(status, 422);
    let (status, _, _) = http(
        addr,
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: text/plain\r\nIdempotency-Key: talent-requisition-command-5\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        ),
    )
    .await;
    assert_eq!(status, 422);
    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/unknown",
            "acme.example.test",
            Some("talent-requisition-command-6"),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 404);

    server.abort();
}

#[tokio::test]
async fn command_plan_returns_only_owner_authored_select_statements() {
    let router = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(TalentPlanOnlyBackend::new(Arc::new(Noop))),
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
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            r#"{"kind":"talent_rd_offers","values":["app-1"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body["data"]["statements"][0]["sql"],
        serde_json::json!("SELECT * FROM talent_offers WHERE application_id=?")
    );
    assert_eq!(body["data"]["statements"][0]["values"], serde_json::json!(["app-1"]));

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            r#"{"kind":"SELECT * FROM talent_offers","values":[]}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            r#"{"kind":"talent_rd_offers","values":[]}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "other.example.test",
            None,
            r#"{"kind":"talent_rd_offers","values":["app-1"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 404);

    server.abort();
}

#[tokio::test]
async fn command_plan_returns_owner_authored_privacy_history_read() {
    let router = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(TalentPlanOnlyBackend::new(Arc::new(Noop))),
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
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            r#"{"kind":"talent_rd_privacy_history","values":["cand-1","company"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body["data"]["statements"][0]["sql"],
        serde_json::json!(
            "SELECT id,action,candidate_version,created_at FROM talent_candidate_privacy_events WHERE candidate_id=? AND company_id=? ORDER BY candidate_version,id"
        )
    );
    assert_eq!(
        body["data"]["statements"][0]["values"],
        serde_json::json!(["cand-1", "company"])
    );

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            r#"{"kind":"talent_rd_privacy_history","values":["cand-1"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);

    server.abort();
}

#[tokio::test]
async fn command_plan_returns_owner_authored_hire_handoff_reads() {
    let router = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(TalentPlanOnlyBackend::new(Arc::new(Noop))),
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
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            r#"{"kind":"talent_rd_consume_hire_handoff_receipt","values":["handoff-1","company"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body["data"]["statements"][0]["sql"],
        serde_json::json!(
            "SELECT id FROM talent_hire_consumption_receipts WHERE handoff_id=? AND company_id=?"
        )
    );
    assert_eq!(
        body["data"]["statements"][0]["values"],
        serde_json::json!(["handoff-1", "company"])
    );

    for (payload, expected) in [
        (r#"{"kind":"talent_rd_change_candidate_privacy_row","values":["cand-1","company"]}"#, 422),
        (r#"{"kind":"talent_rd_consume_hire_handoff_receipt","values":["cand-1"]}"#, 422),
    ] {
        let (status, _, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/talent/command-plan",
                "acme.example.test",
                None,
                payload,
            ),
        )
        .await;
        assert_eq!(status, expected);
    }

    server.abort();
}

#[tokio::test]
async fn command_plan_returns_owner_authored_receipt_write_and_witness_guard() {
    let router = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(TalentPlanOnlyBackend::new(Arc::new(Noop))),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    // The hire-consumption receipt insert resolves only through the write
    // branch, byte-identical to the retired caller-unit literal.
    let receipt_values = r#"["receipt-1","handoff-1","company","person-1","engagement-1","compensation-1",4,2,"digest-1","evidence-1","user-1","key-1",123]"#;
    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            &format!(r#"{{"kind":"talent_write_hire_consumption_receipt","values":{receipt_values},"write":true}}"#),
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body["data"]["statements"][0]["sql"],
        serde_json::json!(
            "INSERT INTO talent_hire_consumption_receipts(id,handoff_id,company_id,person_id,engagement_id,compensation_id,source_offer_version,source_candidate_version,source_digest,purpose,actor_id,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)"
        )
    );
    assert_eq!(
        body["data"]["statements"][0]["values"],
        serde_json::json!(["receipt-1", "handoff-1", "company", "person-1", "engagement-1", "compensation-1", 4, 2, "digest-1", "evidence-1", "user-1", "key-1", 123])
    );
    assert_eq!(body["data"]["statements"][0]["guard"], serde_json::json!(false));

    // The owner-source witness guard resolves only through the guard branch:
    // the exact image read wrapped in the fixed witness comparison.
    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            r#"{"kind":"talent_gd_candidate_source_image","values":["cand-1","company","witness-json"],"guard":true}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body["data"]["statements"][0]["sql"],
        serde_json::json!(
            "(SELECT to_jsonb(c)::text image FROM talent_candidates c WHERE c.id=? AND c.company_id=?)=?"
        )
    );
    assert_eq!(body["data"]["statements"][0]["guard"], serde_json::json!(true));

    // The offer composite witness resolves the same way: the exact six-bind
    // owner composite image wrapped in the fixed trailing witness bind. The
    // file variant witnesses the version-stripped record image.
    for (kind, stripped) in [
        ("talent_gd_offer_source_image", false),
        ("talent_gd_offer_source_image_file", true),
    ] {
        let (status, body, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/talent/command-plan",
                "acme.example.test",
                None,
                &format!(
                    r#"{{"kind":"{kind}","values":["offer-1","company","branch","branch",null,null,"witness-json"],"guard":true}}"#
                ),
            ),
        )
        .await;
        assert_eq!(status, 200, "{kind}");
        let sql = body["data"]["statements"][0]["sql"].as_str().unwrap();
        assert!(
            sql.starts_with("(SELECT jsonb_build_object('record',to_jsonb(t)"),
            "{kind}: {sql}"
        );
        assert!(sql.ends_with(")=?"), "{kind}: {sql}");
        assert_eq!(
            sql.contains("to_jsonb(t)-'version'-'updated_at'"),
            stripped,
            "{kind}: {sql}"
        );
        assert_eq!(body["data"]["statements"][0]["guard"], serde_json::json!(true));
        assert_eq!(
            body["data"]["statements"][0]["values"][6],
            serde_json::json!("witness-json")
        );
    }

    for payload in [
        // Receipt kind through the read branch, and with a short bind list.
        format!(r#"{{"kind":"talent_write_hire_consumption_receipt","values":{receipt_values}}}"#),
        r#"{"kind":"talent_write_hire_consumption_receipt","values":["receipt-1"],"write":true}"#.to_owned(),
        // Witness guard with the bare image bind count, and the bare image
        // read kind through the guard branch (registries stay disjoint).
        r#"{"kind":"talent_gd_candidate_source_image","values":["cand-1","company"],"guard":true}"#.to_owned(),
        r#"{"kind":"talent_rd_candidate_source_image","values":["cand-1","company","witness-json"],"guard":true}"#.to_owned(),
        // Forged witness kind and write+guard together fail closed.
        r#"{"kind":"talent_gd_candidate_source_image_missing","values":["cand-1","company","w"],"guard":true}"#.to_owned(),
        // Offer witness with the bare six-bind image list, the bare offer
        // image kind through the guard branch, and a forged offer witness.
        r#"{"kind":"talent_gd_offer_source_image","values":["offer-1","company","branch","branch",null,null],"guard":true}"#.to_owned(),
        r#"{"kind":"talent_rd_offer_source_image","values":["offer-1","company","branch","branch",null,null,"witness-json"],"guard":true}"#.to_owned(),
        r#"{"kind":"talent_gd_offer_source_image_missing","values":["offer-1","company","branch","branch",null,null,"w"],"guard":true}"#.to_owned(),
        format!(r#"{{"kind":"talent_write_hire_consumption_receipt","values":{receipt_values},"write":true,"guard":true}}"#),
    ] {
        let (status, _, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/talent/command-plan",
                "acme.example.test",
                None,
                &payload,
            ),
        )
        .await;
        assert_eq!(status, 422, "{payload}");
    }

    server.abort();
}

#[tokio::test]
async fn command_plan_returns_owner_authored_workspace_list_reads() {
    let router = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(TalentPlanOnlyBackend::new(Arc::new(Noop))),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let cases = [
        (
            "talent_rd_workspace_requisitions",
            r#"["company","branch","branch",null,null]"#,
            "SELECT * FROM talent_requisitions WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY updated_at DESC",
        ),
        (
            "talent_rd_workspace_candidates",
            r#"["company"]"#,
            "SELECT id,legal_name,email,phone,retention_until,status,version,updated_at FROM talent_candidates WHERE company_id=? ORDER BY updated_at DESC",
        ),
    ];
    for (kind, values, sql) in cases {
        let payload = format!(r#"{{"kind":"{kind}","values":{values}}}"#);
        let (status, body, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/talent/command-plan",
                "acme.example.test",
                None,
                &payload,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["statements"][0]["sql"], serde_json::json!(sql));
        assert_eq!(
            body["data"]["statements"][0]["values"],
            serde_json::from_str::<serde_json::Value>(values).unwrap()
        );

        let bad = format!(r#"{{"kind":"{kind}","values":[]}}"#);
        let (status, _, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/talent/command-plan",
                "acme.example.test",
                None,
                &bad,
            ),
        )
        .await;
        assert_eq!(status, 422);
    }

    server.abort();
}

#[tokio::test]
async fn command_plan_returns_owner_authored_sensitive_offer_read() {
    let router = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(TalentPlanOnlyBackend::new(Arc::new(Noop))),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let sql = "SELECT o.company_id,o.version,r.branch_id,r.department_id,a.owner_id,CASE WHEN (o.status<>'accepted' OR EXISTS(SELECT 1 FROM talent_hire_handoffs handoff JOIN talent_hire_consumption_receipts receipt ON receipt.handoff_id=handoff.id AND receipt.company_id=handoff.company_id AND receipt.source_offer_version=handoff.source_offer_version WHERE handoff.offer_id=o.id AND handoff.company_id=o.company_id)) THEN 0 ELSE 1 END pending_hire_delivery FROM talent_offers o JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE o.id=? AND o.company_id=?";
    let payload = r#"{"kind":"talent_rd_sensitive_offer","values":["offer-1","company"]}"#;
    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            payload,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["statements"][0]["sql"], serde_json::json!(sql));
    assert_eq!(
        body["data"]["statements"][0]["values"],
        serde_json::json!(["offer-1", "company"])
    );

    for bad in [
        r#"{"kind":"talent_rd_sensitive_offer","values":["offer-1"]}"#,
        r#"{"kind":"talent_rd_sensitive_offer","values":[]}"#,
    ] {
        let (status, _, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/talent/command-plan",
                "acme.example.test",
                None,
                bad,
            ),
        )
        .await;
        assert_eq!(status, 422);
    }

    server.abort();
}

#[tokio::test]
async fn command_plan_returns_owner_authored_sensitive_application_read() {
    let router = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(TalentPlanOnlyBackend::new(Arc::new(Noop))),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let sql = "SELECT c.company_id,c.version,min(r.branch_id) FILTER (WHERE a.owner_id=?) owner_branch_id,min(r.department_id) FILTER (WHERE a.owner_id=?) owner_department_id,CASE WHEN EXISTS(SELECT 1 FROM talent_applications owned WHERE owned.candidate_id=c.id AND owned.company_id=c.company_id AND owned.owner_id=?) THEN 1 ELSE 0 END is_owner FROM talent_candidates c LEFT JOIN talent_applications a ON a.candidate_id=c.id AND a.company_id=c.company_id LEFT JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE c.id=? AND c.company_id=? GROUP BY c.id,c.company_id,c.version";
    let values = serde_json::json!(["user", "user", "user", "cand-1", "company"]);
    let payload = r#"{"kind":"talent_rd_sensitive_applications","values":["user","user","user","cand-1","company"]}"#;
    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            payload,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["statements"][0]["sql"], serde_json::json!(sql));
    assert_eq!(body["data"]["statements"][0]["values"], values);

    for bad in [
        r#"{"kind":"talent_rd_sensitive_applications","values":["user"]}"#,
        r#"{"kind":"talent_rd_sensitive_applications","values":[]}"#,
    ] {
        let (status, _, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/talent/command-plan",
                "acme.example.test",
                None,
                bad,
            ),
        )
        .await;
        assert_eq!(status, 422);
    }

    server.abort();
}

#[tokio::test]
async fn command_plan_returns_owner_authored_hire_handoff_fact_reads() {
    let router = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(TalentPlanOnlyBackend::new(Arc::new(Noop))),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let cases = [
        (
            "talent_rd_hire_source_row",
            r#"["handoff-1","company"]"#,
            "SELECT h.*,o.version offer_version,o.status offer_status,o.start_date,o.currency,o.base_amount_minor,o.accepted_evidence,r.job_title,c.version candidate_version,c.status candidate_status,c.retention_until,c.legal_name,c.email,c.phone,c.privacy_hold,c.consent_evidence FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id JOIN talent_applications a ON a.id=o.application_id AND a.company_id=h.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=h.company_id AND r.branch_id=h.branch_id AND r.department_id IS NOT DISTINCT FROM h.department_id JOIN talent_candidates c ON c.id=h.candidate_id AND c.id=a.candidate_id AND c.company_id=h.company_id WHERE h.id=? AND h.company_id=?",
        ),
        (
            "talent_rd_hire_handoff_queue",
            r#"["company"]"#,
            "SELECT h.*,o.application_id,o.currency,o.base_amount_minor,o.start_date,o.version offer_version,c.legal_name,c.version candidate_version,c.status candidate_status,r.job_title,x.id receipt_id,x.person_id,x.engagement_id FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id JOIN talent_candidates c ON c.id=h.candidate_id AND c.company_id=h.company_id JOIN talent_applications a ON a.id=o.application_id AND a.company_id=h.company_id AND a.candidate_id=c.id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=h.company_id AND r.branch_id=h.branch_id AND r.department_id IS NOT DISTINCT FROM h.department_id LEFT JOIN talent_hire_consumption_receipts x ON x.handoff_id=h.id AND x.company_id=h.company_id WHERE h.company_id=? ORDER BY h.created_at,h.id",
        ),
    ];
    for (kind, values, sql) in cases {
        let payload = format!(r#"{{"kind":"{kind}","values":{values}}}"#);
        let (status, body, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/talent/command-plan",
                "acme.example.test",
                None,
                &payload,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["statements"][0]["sql"], serde_json::json!(sql));
        assert_eq!(
            body["data"]["statements"][0]["values"],
            serde_json::from_str::<serde_json::Value>(values).unwrap()
        );

        let bad = format!(r#"{{"kind":"{kind}","values":[]}}"#);
        let (status, _, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/talent/command-plan",
                "acme.example.test",
                None,
                &bad,
            ),
        )
        .await;
        assert_eq!(status, 422);
    }

    server.abort();
}

#[tokio::test]
async fn command_plan_resolves_the_native_workspace_record_point_read() {
    const KIND: &str = "talent_rd_workspace_record_source";
    const SQL: &str = "SELECT capability,company_id FROM (SELECT r.id,r.company_id,r.branch_id,r.department_id,'requisition' kind,'recruit.positions' capability FROM talent_requisitions r\n UNION ALL SELECT c.id,c.company_id,NULL,NULL,'candidate','recruit.candidates' FROM talent_candidates c\n UNION ALL SELECT a.id,a.company_id,r.branch_id,r.department_id,'application','recruit.applications' FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id\n UNION ALL SELECT p.id,a.company_id,r.branch_id,r.department_id,'proposal','recruit.applications' FROM talent_proposals p JOIN talent_applications a ON a.id=p.application_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id\n UNION ALL SELECT o.id,o.company_id,r.branch_id,r.department_id,'offer','recruit.offers' FROM talent_offers o JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) actual_talent_source WHERE id=? LIMIT 1";

    let router = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(TalentPlanOnlyBackend::new(Arc::new(Noop))),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let payload = format!(r#"{{"kind":"{KIND}","values":["source-1"]}}"#);
    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            &payload,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["statements"][0]["sql"], serde_json::json!(SQL));
    assert_eq!(body["data"]["statements"][0]["values"], serde_json::json!(["source-1"]));

    let bad = format!(r#"{{"kind":"{KIND}","values":[]}}"#);
    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            &bad,
        ),
    )
    .await;
    assert_eq!(status, 422);
    let injected = r#"{"kind":"SELECT capability,company_id FROM talent_offers","values":[]}"#;
    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/talent/command-plan",
            "acme.example.test",
            None,
            injected,
        ),
    )
    .await;
    assert_eq!(status, 422);

    server.abort();
}

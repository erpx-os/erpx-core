//! Actual owner-local HTTP router tests for the native Projects catch-all.
use erpx_platform_runtime_server::public::http_support::{HeaderMap, serde_json, serve};
use erpx_projects_server::public::project_catchall_http::{
    ProjectsCatchallBackend, ProjectsCatchallCommandRequest, ProjectsCatchallFuture,
    ProjectsCatchallReadRequest, ProjectsCatchallTarget, projects_catchall_router,
};
use std::sync::{Arc, Mutex};

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    bad_receipt: bool,
}

impl ProjectsCatchallBackend for Probe {
    fn read<'a>(
        &'a self,
        request: ProjectsCatchallReadRequest<'a>,
    ) -> ProjectsCatchallFuture<'a, serde_json::Value> {
        let label = match request.kind {
            erpx_projects_server::public::project_catchall_http::ProjectsCatchallReadKind::List => {
                "list".to_owned()
            }
            erpx_projects_server::public::project_catchall_http::ProjectsCatchallReadKind::Detail(
                id,
            ) => format!("detail:{id}"),
            erpx_projects_server::public::project_catchall_http::ProjectsCatchallReadKind::Milestones(
                id,
            ) => format!("milestones:{id}"),
            erpx_projects_server::public::project_catchall_http::ProjectsCatchallReadKind::WorkLogs(
                id,
            ) => format!("work-logs:{id}"),
        };
        self.seen.lock().unwrap().push(label.clone());
        Box::pin(async move { Ok(serde_json::json!({"kind": label})) })
    }

    fn command<'a>(
        &'a self,
        request: ProjectsCatchallCommandRequest<'a>,
    ) -> ProjectsCatchallFuture<'a, serde_json::Value> {
        self.seen.lock().unwrap().push(format!(
            "{:?}:{}:{}",
            request.kind,
            request.project_id.unwrap_or("-"),
            request.record_id.unwrap_or("-")
        ));
        let bad = self.bad_receipt;
        Box::pin(async move {
            use erpx_projects_server::public::project_catchall_http::ProjectsCatchallCommandKind as K;
            if bad {
                return Ok(serde_json::json!(
                    {"id": "project-time-1", "version": 1, "state": "pending"}
                ));
            }
            Ok(match request.kind {
                K::ProjectSave => serde_json::json!({
                    "id": request.project_id.unwrap_or("project-1"), "version": 2
                }),
                K::MilestoneSave => serde_json::json!({
                    "id": request.record_id.unwrap_or("milestone-1"), "version": 1
                }),
                K::MilestoneTransition => serde_json::json!({
                    "id": request.record_id.unwrap_or("milestone-1"),
                    "version": 2,
                    "state": "completed"
                }),
                K::WorkLogSave => serde_json::json!({
                    "id": "project-time-1", "version": 1, "state": "submitted"
                }),
                K::WorkLogReview => serde_json::json!({
                    "id": request.record_id.unwrap_or("log-1"),
                    "version": 2,
                    "state": "approved"
                }),
            })
        })
    }
}

fn target(backend: Arc<dyn ProjectsCatchallBackend>) -> ProjectsCatchallTarget {
    ProjectsCatchallTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes);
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

#[test]
fn target_configuration_requires_distinct_exact_holdings() {
    let backend = Arc::new(Probe {
        seen: Arc::new(Mutex::new(Vec::new())),
        bad_receipt: false,
    });
    assert!(projects_catchall_router(vec![target(backend.clone())]).is_ok());
    assert!(
        projects_catchall_router(vec![target(backend.clone()), target(backend.clone())]).is_err()
    );
    assert!(
        projects_catchall_router(vec![ProjectsCatchallTarget {
            origin: "http://acme.example.test".into(),
            ..target(backend)
        }])
        .is_err()
    );
}

#[tokio::test]
async fn actual_router_dispatches_get_and_post_subpaths() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let probe = Arc::new(Probe {
        seen: seen.clone(),
        bad_receipt: false,
    });
    let router = projects_catchall_router(vec![target(probe)]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let get = |path: &str| {
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")
    };
    let post = |path: &str, body: &str| {
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: key-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    };

    let (status, body) = http(addr, get("/api/v1/holdings/acme/projects")).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["kind"], "list");

    let (status, body) = http(
        addr,
        get("/api/v1/holdings/acme/projects/project-1/milestones"),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["kind"], "milestones:project-1");

    let (status, body) = http(
        addr,
        get("/api/v1/holdings/acme/projects/project-1/work-logs"),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["kind"], "work-logs:project-1");

    let (status, body) = http(addr, get("/api/v1/holdings/acme/projects/project-1")).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["kind"], "detail:project-1");

    let (status, body) = http(
        addr,
        get("/api/v1/holdings/acme/projects/project-1/anything"),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["kind"], "detail:project-1");

    let (status, body) = http(
        addr,
        post(
            "/api/v1/holdings/acme/projects/project-1/milestones/milestone-1/transition",
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], "milestone-1");

    let (status, body) = http(
        addr,
        post("/api/v1/holdings/acme/projects/project-1/bogus", "{}"),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["message"], "Staff action not found.");

    let (status, body) = http(
        addr,
        post(
            "/api/v1/holdings/acme/projects/project-1/work-logs",
            "not json",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "INVALID_JSON");

    let (status, _) = http(addr, get("/api/v1/holdings/missing/projects")).await;
    assert_eq!(status, 404);

    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        seen,
        [
            "list",
            "milestones:project-1",
            "work-logs:project-1",
            "detail:project-1",
            "detail:project-1",
            "MilestoneTransition:project-1:milestone-1",
        ]
    );
    let _ = HeaderMap::new();
    server.abort();
}

#[tokio::test]
async fn receipt_wrapped_router_covers_every_post_subpath() {
    use erpx_projects_server::public::project_catchall_receipt::ReceiptVerifyingProjectsCatchallBackend;

    async fn serve_backend(
        backend: Arc<dyn ProjectsCatchallBackend>,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = projects_catchall_router(vec![target(backend)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        (
            addr,
            tokio::spawn(async move {
                let _ = serve(listener, router).await;
            }),
        )
    }
    fn post(path: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: key-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    let seen = Arc::new(Mutex::new(Vec::new()));
    let wrapped: Arc<dyn ProjectsCatchallBackend> = Arc::new(
        ReceiptVerifyingProjectsCatchallBackend {
            inner: Arc::new(Probe {
                seen: seen.clone(),
                bad_receipt: false,
            }),
        },
    );
    let (addr, server) = serve_backend(wrapped).await;
    let base = "/api/v1/holdings/acme/projects";

    // project.save create (bare) and edit ({project_id}).
    let (status, body) = http(addr, post(base, "{}")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["id"], "project-1");
    let (status, body) = http(addr, post(&format!("{base}/project-1"), "{}")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["id"], "project-1");

    // milestone.save create and edit; milestone.transition.
    let (status, body) = http(addr, post(&format!("{base}/project-1/milestones"), "{}")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["id"], "milestone-1");
    let (status, body) = http(
        addr,
        post(&format!("{base}/project-1/milestones/milestone-1"), "{}"),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["id"], "milestone-1");
    let (status, body) = http(
        addr,
        post(
            &format!("{base}/project-1/milestones/milestone-1/transition"),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["state"], "completed");

    // work-log.save at the collection and at a record subpath (the TS
    // branch drops the record segment); work-log.review with state.
    let (status, body) = http(addr, post(&format!("{base}/project-1/work-logs"), "{}")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["id"], "project-time-1");
    let (status, body) = http(
        addr,
        post(&format!("{base}/project-1/work-logs/project-time-1"), "{}"),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["id"], "project-time-1");
    let (status, body) = http(
        addr,
        post(
            &format!("{base}/project-1/work-logs/project-time-1/review"),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["state"], "approved");

    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        seen,
        [
            "ProjectSave:-:-",
            "ProjectSave:project-1:-",
            "MilestoneSave:project-1:-",
            "MilestoneSave:project-1:milestone-1",
            "MilestoneTransition:project-1:milestone-1",
            "WorkLogSave:project-1:-",
            "WorkLogSave:project-1:-",
            "WorkLogReview:project-1:project-time-1",
        ]
    );
    server.abort();

    // A receipt outside the loopback client's rules answers 503 through
    // the router, never a partial success.
    let bad: Arc<dyn ProjectsCatchallBackend> = Arc::new(
        ReceiptVerifyingProjectsCatchallBackend {
            inner: Arc::new(Probe {
                seen: Arc::new(Mutex::new(Vec::new())),
                bad_receipt: true,
            }),
        },
    );
    let (addr, server) = serve_backend(bad).await;
    let (status, body) = http(addr, post(&format!("{base}/project-1/work-logs"), "{}")).await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(body["error"]["code"], "PROJECTS_CATCHALL_UNAVAILABLE");
    server.abort();
}

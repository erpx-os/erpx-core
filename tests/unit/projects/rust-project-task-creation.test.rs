use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_projects_server::public::project_task_creation::{
    TaskCreationDepartmentOption, TaskCreationFacts, TaskCreationLevelOption, TaskCreationOptions,
    TaskCreationPersonOption, task_creation_data, task_creation_data_with_options,
    task_creation_decision,
};
use erpx_projects_server::public::project_task_creation_http::{
    ProjectTaskCreationHttpBackend, ProjectTaskCreationHttpFuture, ProjectTaskCreationHttpRequest,
    ProjectTaskCreationHttpResponse, ProjectTaskCreationHttpTarget, project_task_creation_router,
};
use std::sync::{Arc, Mutex};

const STAFF_REASON: &str = "An active staff profile is required to own this Project task.";
const GENERIC_REASON: &str =
    "New tasks are unavailable for this Project under your current role and purchase.";

fn allowed() -> TaskCreationFacts {
    TaskCreationFacts {
        beta: false,
        records_write: true,
        wbs_new_work: true,
        tasks_new_work: true,
        linked: true,
    }
}

#[test]
fn decision_allows_only_when_every_gate_passes() {
    assert_eq!(
        task_creation_decision("active", &allowed()),
        erpx_projects_server::public::project_task_creation::TaskCreationDecision {
            can_create: true,
            reason: None,
        }
    );
    for lifecycle in ["handoff_pending", "completed", "cancelled", ""] {
        let found = task_creation_decision(lifecycle, &allowed());
        assert!(!found.can_create, "{lifecycle}");
        assert_eq!(found.reason.as_deref(), Some(GENERIC_REASON), "{lifecycle}");
    }
    let denied = [
        TaskCreationFacts {
            beta: true,
            ..allowed()
        },
        TaskCreationFacts {
            records_write: false,
            ..allowed()
        },
        TaskCreationFacts {
            wbs_new_work: false,
            ..allowed()
        },
        TaskCreationFacts {
            tasks_new_work: false,
            ..allowed()
        },
    ];
    for facts in denied {
        let found = task_creation_decision("active", &facts);
        assert!(!found.can_create, "{facts:?}");
        assert_eq!(found.reason.as_deref(), Some(GENERIC_REASON), "{facts:?}");
    }
}

#[test]
fn decision_staff_gate_wins_and_default_facts_fail_closed() {
    let unlinked = task_creation_decision(
        "active",
        &TaskCreationFacts {
            linked: false,
            ..allowed()
        },
    );
    assert!(!unlinked.can_create);
    assert_eq!(unlinked.reason.as_deref(), Some(STAFF_REASON));
    let unlinked_and_unpurchased = task_creation_decision(
        "completed",
        &TaskCreationFacts {
            wbs_new_work: false,
            tasks_new_work: false,
            linked: false,
            ..allowed()
        },
    );
    assert!(!unlinked_and_unpurchased.can_create);
    assert_eq!(
        unlinked_and_unpurchased.reason.as_deref(),
        Some(STAFF_REASON)
    );
    let defaulted = task_creation_decision("active", &TaskCreationFacts::default());
    assert!(!defaulted.can_create);
    assert_eq!(defaulted.reason.as_deref(), Some(STAFF_REASON));
}

fn sample_options() -> TaskCreationOptions {
    TaskCreationOptions {
        people: vec![TaskCreationPersonOption {
            user_id: "user-1".into(),
            legal_name: "Ada Lovelace".into(),
            department_id: Some("dept-1".into()),
            level_id: None,
            level_name: None,
        }],
        levels: vec![TaskCreationLevelOption {
            id: "level-1".into(),
            name: "Engineer".into(),
            rank: 4,
        }],
        departments: vec![TaskCreationDepartmentOption {
            id: "dept-1".into(),
            display_name: "Engineering".into(),
        }],
    }
}

fn empty_options() -> serde_json::Value {
    serde_json::json!({"people": [], "levels": [], "departments": []})
}

#[test]
fn options_are_typed_and_only_present_when_can_create() {
    let project = serde_json::json!({"id": "project-1", "lifecycle_status": "active"});
    let allowed_data =
        task_creation_data_with_options(project.clone(), "active", &allowed(), sample_options());
    assert_eq!(
        allowed_data["options"],
        serde_json::json!({
            "people": [{
                "user_id": "user-1",
                "legal_name": "Ada Lovelace",
                "department_id": "dept-1",
                "level_id": null,
                "level_name": null,
            }],
            "levels": [{"id": "level-1", "name": "Engineer", "rank": 4}],
            "departments": [{"id": "dept-1", "display_name": "Engineering"}],
        })
    );
    for (lifecycle, facts, reason) in [
        (
            "active",
            TaskCreationFacts {
                beta: true,
                ..allowed()
            },
            GENERIC_REASON,
        ),
        (
            "active",
            TaskCreationFacts {
                linked: false,
                ..allowed()
            },
            STAFF_REASON,
        ),
        (
            "active",
            TaskCreationFacts {
                tasks_new_work: false,
                ..allowed()
            },
            GENERIC_REASON,
        ),
        (
            "active",
            TaskCreationFacts {
                wbs_new_work: false,
                ..allowed()
            },
            GENERIC_REASON,
        ),
        (
            "active",
            TaskCreationFacts {
                records_write: false,
                ..allowed()
            },
            GENERIC_REASON,
        ),
        ("completed", allowed(), GENERIC_REASON),
    ] {
        let denied =
            task_creation_data_with_options(project.clone(), lifecycle, &facts, sample_options());
        assert_eq!(denied["can_create"], serde_json::json!(false), "{facts:?}");
        assert_eq!(denied["reason"], serde_json::json!(reason), "{facts:?}");
        assert_eq!(denied["options"], empty_options(), "{facts:?}");
    }
}

#[test]
fn data_shape_pins_project_can_create_and_reason() {
    let project = serde_json::json!({"id": "project-1", "lifecycle_status": "active"});
    assert_eq!(
        task_creation_data(project.clone(), "active", &allowed()),
        serde_json::json!({
            "project": {"id": "project-1", "lifecycle_status": "active"},
            "can_create": true,
            "reason": null,
            "options": {"people": [], "levels": [], "departments": []},
        })
    );
    assert_eq!(
        task_creation_data(
            project,
            "active",
            &TaskCreationFacts {
                tasks_new_work: false,
                ..allowed()
            },
        ),
        serde_json::json!({
            "project": {"id": "project-1", "lifecycle_status": "active"},
            "can_create": false,
            "reason": GENERIC_REASON,
            "options": {"people": [], "levels": [], "departments": []},
        })
    );
}

struct Noop;

impl ProjectTaskCreationHttpBackend for Noop {
    fn read<'a>(
        &'a self,
        _: ProjectTaskCreationHttpRequest<'a>,
    ) -> ProjectTaskCreationHttpFuture<'a, ProjectTaskCreationHttpResponse> {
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

impl ProjectTaskCreationHttpBackend for Probe {
    fn read<'a>(
        &'a self,
        request: ProjectTaskCreationHttpRequest<'a>,
    ) -> ProjectTaskCreationHttpFuture<'a, ProjectTaskCreationHttpResponse> {
        Box::pin(async move {
            self.seen
                .lock()
                .unwrap()
                .push(format!("read:{}", request.project_id));
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "PROJECT_TASK_CREATION_CHANGED",
                    "Synthetic changed project.",
                ));
            }
            Ok(ProjectTaskCreationHttpResponse {
                data: task_creation_data_with_options(
                    serde_json::json!({
                        "id": request.project_id,
                        "lifecycle_status": "active",
                    }),
                    "active",
                    &allowed(),
                    sample_options(),
                ),
                context: serde_json::json!({"userId": "user"}),
            })
        })
    }
}

#[test]
fn target_configuration_requires_distinct_exact_holdings() {
    let backend = Arc::new(Noop);
    let target = || ProjectTaskCreationHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    };
    assert!(project_task_creation_router(vec![target()]).is_ok());
    assert!(project_task_creation_router(vec![target(), target()]).is_err());
    assert!(
        project_task_creation_router(vec![ProjectTaskCreationHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target()
        }])
        .is_err()
    );
    assert!(
        project_task_creation_router(vec![ProjectTaskCreationHttpTarget {
            host: String::new(),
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

#[tokio::test]
async fn actual_router_retains_target_project_and_error_mapping() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let probe = Arc::new(Probe {
        seen: seen.clone(),
        fail: false,
    });
    let failing = Arc::new(Probe {
        seen: seen.clone(),
        fail: true,
    });
    let router = project_task_creation_router(vec![
        ProjectTaskCreationHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe,
        },
        ProjectTaskCreationHttpTarget {
            host: "fail.example.test".into(),
            holding_slug: "fail".into(),
            origin: "https://fail.example.test".into(),
            backend: failing,
        },
    ])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let get = |path: &str| {
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")
    };
    let (status, body) = http(
        addr,
        get("/api/v1/holdings/acme/projects/project/task-creation"),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["project"]["id"], "project");
    assert_eq!(body["data"]["can_create"], serde_json::json!(true));
    assert_eq!(body["data"]["reason"], serde_json::Value::Null);
    assert_eq!(body["data"]["options"]["people"][0]["user_id"], "user-1");
    assert_eq!(
        body["data"]["options"]["levels"][0]["rank"],
        serde_json::json!(4)
    );
    assert_eq!(
        body["data"]["options"]["departments"][0]["display_name"],
        "Engineering"
    );
    assert_eq!(body["context"]["userId"], "user");

    let oversized = "a".repeat(201);
    let (status, body) = http(
        addr,
        get(&format!(
            "/api/v1/holdings/acme/projects/{oversized}/task-creation"
        )),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "PROJECTS_REQUEST_INVALID");

    let (status, body) = http(
        addr,
        get("/api/v1/holdings/acme/projects/project/task-creation?view=all"),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "PROJECTS_REQUEST_INVALID");

    let (status, body) = http(
        addr,
        get("/api/v1/holdings/missing/projects/project/task-creation"),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    let (status, body) = http(
        addr,
        "GET /api/v1/holdings/fail/projects/project/task-creation HTTP/1.1\r\nHost: fail.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "PROJECT_TASK_CREATION_CHANGED");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen, vec!["read:project", "read:project"]);
    server.abort();
}

#[tokio::test]
async fn response_headers_are_private_and_bounded() {
    let probe = Arc::new(Probe {
        seen: Arc::new(Mutex::new(Vec::new())),
        fail: false,
    });
    let router = project_task_creation_router(vec![ProjectTaskCreationHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: probe,
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(
            b"GET /api/v1/holdings/acme/projects/project/task-creation HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await
        .unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
    assert!(text.contains("cache-control: private, no-store"));
    assert!(text.contains("referrer-policy: no-referrer"));
    assert!(text.contains("x-content-type-options: nosniff"));
    server.abort();
}

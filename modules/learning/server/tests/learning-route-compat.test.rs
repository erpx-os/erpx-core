//! Pin/parity tests for the exact-path native `GET|POST .../learning`
//! dispatch (retained Next `learning/route.ts`).
//!
//! The retained Next route dispatches `GET ?id=` to the assignment detail
//! and bare GET to the workspace, and `POST` by browser `entity`
//! (course create/change, certificate revoke, assignment create/change).
//! These tests drive the real owner router at the exact path over HTTP and
//! pin that dispatch, the `{data,context}` envelope, the
//! `private, no-store` cache header and fail-closed errors. The backend is
//! a recording probe; session, scope, purchase admission and PostgreSQL
//! remain composition responsibilities behind the existing subpath SQL
//! (`PgLearning`, eligibility and benefit ports).
use erpx_learning_server::public::learning_http::{
    LearningHttpBackend, LearningHttpCommand, LearningHttpFuture, LearningHttpRequest,
    LearningHttpResponse, LearningHttpTarget, learning_http_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use std::sync::{Arc, Mutex};

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
}

impl LearningHttpBackend for Probe {
    fn execute<'a>(
        &'a self,
        request: LearningHttpRequest<'a>,
        // (probe records the translated command; response is generic)
    ) -> LearningHttpFuture<'a, LearningHttpResponse> {
        Box::pin(async move {
            let seen = match &request.command {
                LearningHttpCommand::Workspace { personal } => format!("workspace|{personal}"),
                LearningHttpCommand::Detail { assignment_id } => {
                    format!("detail|{assignment_id}")
                }
                LearningHttpCommand::CourseDetail { course_id } => {
                    format!("course-detail|{course_id}")
                }
                LearningHttpCommand::CreateCourse {
                    input,
                    idempotency_key,
                } => format!(
                    "course-create|{idempotency_key}|{}|{}|{:?}",
                    input.title, input.duration_minutes, input.required_for
                ),
                LearningHttpCommand::ChangeCourse {
                    course_id,
                    input,
                    idempotency_key,
                } => format!(
                    "course-change|{course_id}|{idempotency_key}|{}|{}",
                    input.action.as_str(),
                    input.expected_version
                ),
                LearningHttpCommand::CreateAssignment {
                    input,
                    idempotency_key,
                } => format!(
                    "assignment-create|{idempotency_key}|{}|{}|{}|{}",
                    input.course_id, input.course_version, input.learner_id, input.due_date
                ),
                LearningHttpCommand::ChangeAssignment {
                    assignment_id,
                    input,
                    idempotency_key,
                } => format!(
                    "assignment-change|{assignment_id}|{idempotency_key}|{}|{}|{:?}|{:?}|{:?}|{}|{}",
                    input.action.as_str(),
                    input.expected_version,
                    input.attendance,
                    input.score_bps,
                    input.evidence,
                    input.certificate_valid_from.as_deref().unwrap_or("-"),
                    input.attachment_set_ids.len()
                ),
                LearningHttpCommand::RevokeCertificate {
                    certificate_id,
                    input,
                    idempotency_key,
                } => format!(
                    "certificate-revoke|{certificate_id}|{idempotency_key}|{}",
                    input.expected_assignment_version
                ),
                other => format!("other|{other:?}"),
            };
            self.seen.lock().unwrap().push(seen);
            Ok(LearningHttpResponse {
                data: serde_json::json!({"id": "learning-assignment-1", "status": "assigned", "version": 1}),
                context: serde_json::json!({"userId": "reviewer"}),
            })
        })
    }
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

fn post(path: &str, host: &str, key: Option<&str>, origin: Option<&str>, body: &str) -> String {
    let key = key
        .map(|value| format!("Idempotency-Key: {value}\r\n"))
        .unwrap_or_default();
    let origin = origin
        .map(|value| format!("Origin: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{key}{origin}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn target(host: &str, slug: &str, seen: Arc<Mutex<Vec<String>>>) -> LearningHttpTarget {
    LearningHttpTarget {
        host: host.into(),
        holding_slug: slug.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(Probe { seen }),
    }
}

async fn serve_probe(
    seen: Arc<Mutex<Vec<String>>>,
) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let router = learning_http_router(vec![target("acme.example.test", "acme", seen)]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    (addr, handle)
}

const BASE: &str = "/api/v1/holdings/acme/learning";
const HOST: &str = "acme.example.test";
const KEY: &str = "learning-exact-command-1";

#[tokio::test]
async fn exact_get_dispatches_workspace_and_detail_by_id() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (addr, _server) = serve_probe(seen.clone()).await;

    let (status, body, headers) = http(addr, get(BASE, HOST)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], "learning-assignment-1");
    assert_eq!(body["context"]["userId"], "reviewer");
    assert!(headers.contains("cache-control: private, no-store"));

    let (status, _, _) = http(addr, get(&format!("{BASE}?personal=true"), HOST)).await;
    assert_eq!(status, 200);

    let (status, _, _) = http(addr, get(&format!("{BASE}?id=learning-assignment-9"), HOST)).await;
    assert_eq!(status, 200);

    // `id` wins over `personal`, mirroring the Next dispatch.
    let (status, _, _) = http(
        addr,
        get(
            &format!("{BASE}?id=learning-assignment-9&personal=true"),
            HOST,
        ),
    )
    .await;
    assert_eq!(status, 200);

    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            "workspace|false",
            "workspace|true",
            "detail|learning-assignment-9",
            "detail|learning-assignment-9",
        ]
    );
}

#[tokio::test]
async fn course_detail_get_dispatches_by_id_and_rejects_bad_id() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (addr, _server) = serve_probe(seen.clone()).await;

    let (status, body, _) = http(
        addr,
        get(&format!("{BASE}/courses/learning-course-9"), HOST),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["id"], "learning-assignment-1");

    let (status, body, _) = http(
        addr,
        get(
            &format!(
                "{BASE}/courses/learning-course-erpx-v1-06ec3a6881958c29fd6ba5006c844ef8babc0220b884ffc9955b7b88ce9b6fe5"
            ),
            HOST,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");

    let (status, _, _) = http(addr, get(&format!("{BASE}/courses/bad/id"), HOST)).await;
    assert_eq!(status, 404);

    let (status, _, _) = http(
        addr,
        get(&format!("{BASE}/courses/learning-course-9?view=all"), HOST),
    )
    .await;
    assert_eq!(status, 422);

    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            "course-detail|learning-course-9",
            "course-detail|learning-course-erpx-v1-06ec3a6881958c29fd6ba5006c844ef8babc0220b884ffc9955b7b88ce9b6fe5",
        ]
    );
}

#[tokio::test]
async fn exact_get_rejects_unknown_duplicate_and_invalid_selectors() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (addr, _server) = serve_probe(seen.clone()).await;

    for (path, expected) in [
        (format!("{BASE}?bogus=1"), 422),
        (format!("{BASE}?id=a1&id=a2"), 422),
        (format!("{BASE}?personal=yes"), 422),
        (format!("{BASE}?id=bad/id"), 404),
    ] {
        let (status, body, _) = http(addr, get(&path, HOST)).await;
        assert_eq!(status, expected, "{path}");
        assert!(body["error"]["code"].is_string(), "{path}");
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn exact_post_dispatches_every_browser_entity_branch() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (addr, _server) = serve_probe(seen.clone()).await;
    let origin = format!("https://{HOST}");

    let cases: [(&str, &str); 6] = [
        (
            r#"{"entity":"course","title":"Safe equipment operation","description":"Practical operating procedure.","provider":"Internal academy","durationMinutes":90,"requiredFor":"equipment_operator"}"#,
            "course-create|learning-exact-command-1|Safe equipment operation|90|Some(\"equipment_operator\")",
        ),
        (
            r#"{"entity":"course","title":"Safe equipment operation","description":"Practical operating procedure.","provider":"Internal academy","durationMinutes":90}"#,
            "course-create|learning-exact-command-1|Safe equipment operation|90|None",
        ),
        (
            r#"{"entity":"course","id":"learning-course-1","action":"publish","expectedVersion":1,"reason":"Independent review completed"}"#,
            "course-change|learning-course-1|learning-exact-command-1|publish|1",
        ),
        (
            r#"{"entity":"certificate","id":"learning-certificate-1","expectedAssignmentVersion":3,"reason":"Issued against the wrong assignment"}"#,
            "certificate-revoke|learning-certificate-1|learning-exact-command-1|3",
        ),
        (
            r#"{"courseId":"learning-course-1","courseVersion":2,"learnerId":"person-learner","dueDate":"2026-12-01","reason":"Required before solo operation"}"#,
            "assignment-create|learning-exact-command-1|learning-course-1|2|person-learner|2026-12-01",
        ),
        (
            r#"{"id":"learning-assignment-1","action":"complete","expectedVersion":2,"reason":"Course and assessment completed","attendance":"attended","scoreBps":9500,"evidence":"Provider result and practical check","certificateValidFrom":"2026-11-04","certificateExpiresOn":null,"attachmentSetIds":[]}"#,
            "assignment-change|learning-assignment-1|learning-exact-command-1|complete|2|Some(Attended)|Some(9500)|Some(\"Provider result and practical check\")|2026-11-04|0",
        ),
    ];
    for (request_body, expected_seen) in cases {
        let before = seen.lock().unwrap().len();
        let (status, body, _) = http(
            addr,
            post(BASE, HOST, Some(KEY), Some(&origin), request_body),
        )
        .await;
        assert_eq!(status, 200, "{request_body}: {body}");
        let recorded = seen.lock().unwrap();
        assert_eq!(recorded.len(), before + 1, "{request_body}");
        assert_eq!(recorded.last().unwrap(), expected_seen);
    }
}

#[tokio::test]
async fn exact_post_fails_closed_without_key_origin_or_valid_shape() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (addr, _server) = serve_probe(seen.clone()).await;
    let origin = format!("https://{HOST}");
    let start = r#"{"id":"learning-assignment-1","action":"start","expectedVersion":1,"reason":"Learner started the course"}"#;

    // Missing Idempotency-Key.
    let (status, body, _) = http(addr, post(BASE, HOST, None, Some(&origin), start)).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    // Foreign Origin.
    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            Some("https://evil.example.test"),
            start,
        ),
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(body["error"]["code"], "LEARNING_ORIGIN_FORBIDDEN");

    // Unknown assignment action.
    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            Some(&origin),
            r#"{"id":"learning-assignment-1","action":"pause","expectedVersion":1,"reason":"Learner paused the course"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422, "{body}");

    // Certificate revoke without an id.
    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            Some(&origin),
            r#"{"entity":"certificate","expectedAssignmentVersion":1,"reason":"Issued against the wrong assignment"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422, "{body}");

    // Course create with a blank title.
    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            Some(&origin),
            r#"{"entity":"course","title":"   ","description":"Practical operating procedure.","provider":"Internal academy","durationMinutes":90}"#,
        ),
    )
    .await;
    assert_eq!(status, 422, "{body}");

    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn exact_post_carries_attachment_ids_on_complete_and_waive() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (addr, _server) = serve_probe(seen.clone()).await;
    let origin = format!("https://{HOST}");

    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            Some(&origin),
            r#"{"id":"learning-assignment-1","action":"complete","expectedVersion":2,"reason":"Course and assessment completed","attendance":"attended","scoreBps":9500,"evidence":"Provider result and practical check","attachmentSetIds":["learning-file-set-1"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");

    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            Some(&origin),
            r#"{"id":"learning-assignment-1","action":"waive","expectedVersion":2,"reason":"Equivalent external certification verified","attachmentSetIds":["learning-file-set-1","learning-file-set-2"]}"#,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");

    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            "assignment-change|learning-assignment-1|learning-exact-command-1|complete|2|Some(Attended)|Some(9500)|Some(\"Provider result and practical check\")|-|1",
            "assignment-change|learning-assignment-1|learning-exact-command-1|waive|2|None|None|None|-|2"
        ]
    );
}

#[tokio::test]
async fn exact_post_start_action_carries_no_result_fields() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (addr, _server) = serve_probe(seen.clone()).await;

    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            None,
            r#"{"id":"learning-assignment-1","action":"start","expectedVersion":1,"reason":"Learner started the course"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            "assignment-change|learning-assignment-1|learning-exact-command-1|start|1|None|None|None|-|0"
        ]
    );
}

// The retained bridge reads the dispatch id with `optionalString`: only a
// JSON string counts, so a non-string id falls through to the create
// branch (and fails there when the body is change-shaped), while an
// unusable string id reaches the native subpath and 404s.
#[tokio::test]
async fn exact_post_non_string_id_dispatches_like_retained_bridge() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (addr, _server) = serve_probe(seen.clone()).await;
    let origin = format!("https://{HOST}");

    // Numeric id on a course-create body creates, as in the bridge.
    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            Some(&origin),
            r#"{"entity":"course","id":123,"title":"Safe equipment operation","description":"Practical operating procedure.","provider":"Internal academy","durationMinutes":90}"#,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");

    // Boolean id on an assignment-create body creates, as in the bridge.
    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            Some(&origin),
            r#"{"id":true,"courseId":"learning-course-1","courseVersion":2,"learnerId":"person-learner","dueDate":"2026-12-01","reason":"Required before solo operation"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");

    // Numeric id on a change-shaped body takes the create branch and
    // fails closed there (no courseId), never reaching the backend.
    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            Some(&origin),
            r#"{"id":42,"action":"start","expectedVersion":1,"reason":"Learner started the course"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422, "{body}");

    // Certificate revoke still requires a string id.
    let (status, body, _) = http(
        addr,
        post(
            BASE,
            HOST,
            Some(KEY),
            Some(&origin),
            r#"{"entity":"certificate","id":7,"expectedAssignmentVersion":1,"reason":"Issued against the wrong assignment"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422, "{body}");

    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            "course-create|learning-exact-command-1|Safe equipment operation|90|None",
            "assignment-create|learning-exact-command-1|learning-course-1|2|person-learner|2026-12-01",
        ]
    );
}

#[tokio::test]
async fn exact_post_unusable_string_id_is_not_found_like_native_subpath() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (addr, _server) = serve_probe(seen.clone()).await;
    let origin = format!("https://{HOST}");
    let long_id = "a".repeat(201);

    for request_body in [
        r#"{"entity":"course","id":"bad/id","action":"publish","expectedVersion":1,"reason":"Independent review completed"}"#
            .to_owned(),
        r#"{"entity":"certificate","id":"","expectedAssignmentVersion":1,"reason":"Issued against the wrong assignment"}"#
            .to_owned(),
        format!(
            r#"{{"id":"{long_id}","action":"cancel","expectedVersion":1,"reason":"No longer required"}}"#
        ),
    ] {
        let (status, body, _) = http(
            addr,
            post(BASE, HOST, Some(KEY), Some(&origin), &request_body),
        )
        .await;
        assert_eq!(status, 404, "{request_body}: {body}");
        assert_eq!(body["error"]["code"], "NOT_FOUND", "{request_body}");
    }
    assert!(seen.lock().unwrap().is_empty());
}

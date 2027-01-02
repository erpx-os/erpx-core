//! Actual owner-local HTTP router tests for the native Learning owner.
use erpx_learning_server::public::learning_http::{
    LearningHttpBackend, LearningHttpCommand, LearningHttpFuture, LearningHttpRequest,
    LearningHttpResponse, LearningHttpTarget, learning_http_router,
};
use erpx_learning_server::public::executive_evidence::LearningMetricProjection;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, serde_json, serve,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

struct Noop;

impl LearningHttpBackend for Noop {
    fn execute<'a>(
        &'a self,
        _: LearningHttpRequest<'a>,
    ) -> LearningHttpFuture<'a, LearningHttpResponse> {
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

impl LearningHttpBackend for Probe {
    fn execute<'a>(
        &'a self,
        request: LearningHttpRequest<'a>,
    ) -> LearningHttpFuture<'a, LearningHttpResponse> {
        Box::pin(async move {
            let seen = match &request.command {
                LearningHttpCommand::Workspace { personal } => format!("workspace|{personal}"),
                LearningHttpCommand::AssignmentQueue { personal, query } => format!(
                    "queue|{personal}|{}|{}|{}|{}",
                    query.search.as_deref().unwrap_or_default(),
                    query.status.as_deref().unwrap_or_default(),
                    query.limit,
                    query.cursor.as_ref().map_or_else(
                        || "-".to_owned(),
                        |cursor| format!("{}:{}", cursor.updated_at, cursor.id),
                    ),
                ),
                LearningHttpCommand::Detail { assignment_id } => {
                    format!("detail|{assignment_id}")
                }
                LearningHttpCommand::CourseDetail { course_id } => {
                    format!("course-detail|{course_id}")
                }
                LearningHttpCommand::EligibilityFacts { query } => format!(
                    "eligibility|{}|{}|{}",
                    query.person_id, query.eligibility_code, query.effective_date
                ),
                LearningHttpCommand::ExecutiveMetric {
                    projection,
                    source,
                    access_only,
                } => {
                    let metric = match projection {
                        LearningMetricProjection::Completions {
                            from,
                            to_exclusive,
                            breakdown,
                        } => format!("completions|{from}|{to_exclusive}|{breakdown:?}"),
                        LearningMetricProjection::OverdueRequired { breakdown } => {
                            format!("overdue|{breakdown:?}")
                        }
                    };
                    match source {
                        Some(source) => {
                            let selection = source.selection();
                            format!(
                                "metric|{metric}|{}|{}|{}|{}",
                                selection.label,
                                selection.unit.unwrap_or_default(),
                                selection.page,
                                selection.record_id.unwrap_or_default(),
                            )
                        }
                        None if *access_only => format!("metric-access|{metric}"),
                        None => format!("metric|{metric}"),
                    }
                }
                LearningHttpCommand::CreateCourse {
                    input,
                    idempotency_key,
                } => format!("course-create|{idempotency_key}|{}", input.title),
                LearningHttpCommand::ChangeCourse {
                    course_id,
                    input,
                    idempotency_key,
                } => format!(
                    "course-change|{course_id}|{idempotency_key}|{}",
                    input.action.as_str()
                ),
                LearningHttpCommand::CreateAssignment {
                    input,
                    idempotency_key,
                } => format!(
                    "assignment-create|{idempotency_key}|{}|{}",
                    input.course_id, input.learner_id
                ),
                LearningHttpCommand::ChangeAssignment {
                    assignment_id,
                    input,
                    idempotency_key,
                } => format!(
                    "assignment-change|{assignment_id}|{idempotency_key}|{}",
                    input.action.as_str()
                ),
                LearningHttpCommand::RevokeCertificate {
                    certificate_id,
                    input,
                    idempotency_key,
                } => format!(
                    "certificate-revoke|{certificate_id}|{idempotency_key}|{}",
                    input.expected_assignment_version
                ),
                LearningHttpCommand::ConsumeBenefit {
                    input,
                    idempotency_key,
                } => format!(
                    "benefit-consume|{idempotency_key}|{}|{}|{}",
                    input.person_id, input.required_code, input.election_id
                ),
            };
            self.seen.lock().unwrap().push(seen);
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "LEARNING_STATE_CHANGED",
                    "Synthetic changed Learning source.",
                ));
            }
            Ok(LearningHttpResponse {
                data: match request.command {
                    LearningHttpCommand::Workspace { .. } => serde_json::json!({
                        "courses": [],
                        "assignments": [],
                        "people": [],
                        "canWrite": true,
                        "canReview": true,
                        "actorId": "reviewer"
                    }),
                    LearningHttpCommand::Detail { .. } => serde_json::json!({
                        "assignment": {
                            "id": "learning-assignment-1",
                            "status": "completed",
                            "attendance": "attended",
                            "score_bps": 9500,
                            "result_evidence": "Provider result and practical check",
                            "completion_reason": "Course and assessment completed"
                        },
                        "history": [],
                        "handoff": null,
                        "certificate": null
                    }),
                    LearningHttpCommand::CourseDetail { course_id } => serde_json::json!({
                        "id": course_id,
                        "status": "published",
                        "version": 2
                    }),
                    LearningHttpCommand::EligibilityFacts { .. } => serde_json::json!({
                        "person_id": "person-learner",
                        "eligibility_code": "equipment_operator",
                        "effective_date": "2026-11-04",
                        "eligible": true,
                        "certificates": []
                    }),
                    LearningHttpCommand::ExecutiveMetric {
                        access_only: true, ..
                    } => {
                        serde_json::json!({"available": true})
                    }
                    LearningHttpCommand::ExecutiveMetric { source: None, .. } => {
                        serde_json::json!([{"label": "2025-01", "value": "2"}])
                    }
                    LearningHttpCommand::ExecutiveMetric {
                        source: Some(source),
                        ..
                    } => serde_json::json!({"rows": [], "page": source.page, "hasNext": false}),
                    LearningHttpCommand::AssignmentQueue { .. } => serde_json::json!({
                        "courses": [],
                        "assignments": [],
                        "people": [],
                        "canWrite": true,
                        "canReview": true,
                        "actorId": "reviewer",
                        "assignmentQueue": {"next": null}
                    }),
                    LearningHttpCommand::CreateCourse { .. }
                    | LearningHttpCommand::ChangeCourse { .. }
                    | LearningHttpCommand::CreateAssignment { .. }
                    | LearningHttpCommand::ChangeAssignment { .. }
                    | LearningHttpCommand::RevokeCertificate { .. }
                    | LearningHttpCommand::ConsumeBenefit { .. } => serde_json::json!({
                        "id": "learning-assignment-1",
                        "status": "assigned",
                        "version": 1
                    }),
                },
                context: serde_json::json!({"userId": "reviewer"}),
            })
        })
    }
}

#[test]
fn target_configuration_requires_distinct_exact_holdings() {
    let backend = Arc::new(Noop);
    let target = || LearningHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    };
    assert!(learning_http_router(vec![target()]).is_ok());
    assert!(learning_http_router(vec![target(), target()]).is_err());
    assert!(
        learning_http_router(vec![LearningHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target()
        }])
        .is_err()
    );
    assert!(
        learning_http_router(vec![LearningHttpTarget {
            origin: "https://acme.example.test/path".into(),
            ..target()
        }])
        .is_err()
    );
    assert!(
        learning_http_router(vec![LearningHttpTarget {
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

fn target(host: &str, slug: &str, seen: Arc<Mutex<Vec<String>>>, fail: bool) -> LearningHttpTarget {
    LearningHttpTarget {
        host: host.into(),
        holding_slug: slug.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(Probe { seen, fail }),
    }
}

#[tokio::test]
async fn executive_metric_router_maps_bounded_aggregate_and_source_requests() {
    const HOST: &str = "acme.example.test";
    const PATH: &str = "/api/v1/holdings/acme/learning/executive-metric";
    const AGGREGATE: &str =
        r#"{"metric":"learning-completions","breakdown":"default","from":100,"toExclusive":200}"#;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = learning_http_router(vec![
        target(HOST, "acme", seen.clone(), false),
        target("fail.example.test", "fail", seen.clone(), true),
    ])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body, response) = http(addr, post(PATH, HOST, None, AGGREGATE)).await;
    assert_eq!(status, 200);
    assert_eq!(
        body["data"],
        serde_json::json!([{"label": "2025-01", "value": "2"}])
    );
    assert_eq!(body["context"]["userId"], "reviewer");
    assert!(
        response
            .to_lowercase()
            .contains("cache-control: private, no-store")
    );

    let source = post(
        PATH,
        HOST,
        None,
        r#"{"metric":"overdue-required-learning","breakdown":"status","source":{"label":"assigned","page":2,"recordId":"assignment-1"}}"#,
    )
    .replace("Content-Type:", "Origin: https://acme.example.test\r\nContent-Type:");
    let (status, body, _) = http(addr, source).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["page"], 2);
    assert_eq!(body["data"]["hasNext"], false);

    let access = post(
        PATH,
        HOST,
        None,
        r#"{"metric":"overdue-required-learning","breakdown":"default","accessOnly":true}"#,
    );
    let (status, body, _) = http(addr, access).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"], serde_json::json!({"available": true}));

    for body in [
        r#"{"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200}"#,
        r#"{"metric":"learning-completions","breakdown":"branch","from":100,"toExclusive":200}"#,
        r#"{"metric":"learning-completions","breakdown":"department","from":100,"toExclusive":200,"source":{"label":"Ops","page":1}}"#,
        r#"{"metric":"overdue-required-learning","breakdown":"branch"}"#,
        r#"{"metric":"overdue-required-learning","breakdown":"department","source":{"label":"Ops","page":1}}"#,
    ] {
        assert_eq!(
            http(addr, post(PATH, HOST, None, body)).await.0,
            200,
            "{body}"
        );
    }

    for invalid in [
        r#"{"metric":"learning-completions","breakdown":"default","from":100,"toExclusive":100}"#,
        r#"{"metric":"learning-completions","breakdown":"status","from":100,"toExclusive":200}"#,
        r#"{"metric":"overdue-required-learning","breakdown":"month"}"#,
        r#"{"metric":"overdue-required-learning","breakdown":"status","from":100}"#,
        r#"{"metric":"overdue-required-learning","breakdown":"status","companyId":"elsewhere"}"#,
        r#"{"metric":"overdue-required-learning","breakdown":"status","breakdown":"default"}"#,
        r#"{"metric":"overdue-required-learning","breakdown":"status","source":{"label":"assigned","page":0}}"#,
        r#"{"metric":"overdue-required-learning","breakdown":"status","source":{"label":"assigned","page":1,"companyId":"elsewhere"}}"#,
        r#"{"metric":"overdue-required-learning","breakdown":"status","accessOnly":true,"source":{"label":"assigned","page":1}}"#,
    ] {
        assert_eq!(
            http(addr, post(PATH, HOST, None, invalid)).await.0,
            422,
            "{invalid}"
        );
    }
    assert_eq!(http(addr, get(PATH, HOST)).await.0, 405);
    assert_eq!(
        http(addr, post(PATH, "wrong.example.test", None, AGGREGATE))
            .await
            .0,
        404
    );
    assert_eq!(
        http(
            addr,
            post(
                &format!("{PATH}?companyId=elsewhere"),
                HOST,
                None,
                AGGREGATE
            )
        )
        .await
        .0,
        422
    );
    let wrong_origin = post(PATH, HOST, None, AGGREGATE).replace(
        "Content-Type:",
        "Origin: https://wrong.example.test\r\nContent-Type:",
    );
    let (status, body, _) = http(addr, wrong_origin).await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "LEARNING_ORIGIN_FORBIDDEN");
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "metric|completions|100|200|Month",
            "metric|overdue|Status|assigned||2|assignment-1",
            "metric-access|overdue|Course",
            "metric|completions|100|200|Month",
            "metric|completions|100|200|Branch",
            "metric|completions|100|200|Department|Ops||1|",
            "metric|overdue|Branch",
            "metric|overdue|Department|Ops||1|",
        ]
    );
    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/fail/learning/executive-metric",
            "fail.example.test",
            None,
            AGGREGATE,
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "LEARNING_STATE_CHANGED");
}

#[tokio::test]
async fn actual_router_forwards_every_learning_command_and_bounded_read() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = learning_http_router(vec![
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
            "/api/v1/holdings/acme/learning/workspace?personal=true",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["actorId"], "reviewer");
    assert_eq!(body["context"]["userId"], "reviewer");
    assert!(headers.contains("cache-control: private, no-store"));
    assert!(headers.contains("referrer-policy: no-referrer"));
    assert!(headers.contains("x-content-type-options: nosniff"));

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/learning/workspace?personal=false&q=learner&status=assigned&limit=2&after_updated_at=123&after_id=learning-assignment-1",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["assignments"], serde_json::json!([]));
    assert_eq!(body["data"]["assignmentQueue"]["next"], serde_json::Value::Null);
    assert_eq!(body["data"]["actorId"], "reviewer");

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/learning/assignments/learning-assignment-1",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["assignment"]["id"], "learning-assignment-1");
    assert_eq!(body["data"]["assignment"]["attendance"], "attended");
    assert_eq!(body["data"]["assignment"]["score_bps"], 9500);
    assert_eq!(
        body["data"]["assignment"]["result_evidence"],
        "Provider result and practical check"
    );

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/learning/courses/learning-course-1",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], "learning-course-1");
    assert_eq!(body["data"]["status"], "published");

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/learning/eligibility/person-learner?code=equipment_operator&effectiveDate=2026-11-04",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["person_id"], "person-learner");
    assert_eq!(body["data"]["eligible"], true);

    let course = r#"{"title":"Safe equipment operation","description":"Practical operating procedure.","provider":"Internal academy","durationMinutes":90,"requiredFor":"equipment_operator"}"#;
    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/courses",
            "acme.example.test",
            Some("learning-course-command-1"),
            course,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["status"], "assigned");

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/courses/learning-course-1",
            "acme.example.test",
            Some("learning-course-command-2"),
            r#"{"action":"publish","expectedVersion":1,"reason":"Independent review completed"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);

    let assignment = r#"{"courseId":"learning-course-1","courseVersion":2,"learnerId":"learner","dueDate":"2026-11-30","reason":"Required before operating equipment"}"#;
    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/assignments",
            "acme.example.test",
            Some("learning-assignment-command-1"),
            assignment,
        ),
    )
    .await;
    assert_eq!(status, 200);

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/assignments/learning-assignment-1",
            "acme.example.test",
            Some("learning-assignment-command-2"),
            r#"{"action":"complete","expectedVersion":2,"reason":"Course and assessment completed","attendance":"attended","scoreBps":9500,"evidence":"Provider result and practical check","certificateValidFrom":"2026-11-04","certificateExpiresOn":"2028-11-04"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/certificates/learning-certificate-key-1/revoke",
            "acme.example.test",
            Some("learning-certificate-command-1"),
            r#"{"expectedAssignmentVersion":3,"reason":"Independent owner retires this certificate"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/benefits/consumption",
            "acme.example.test",
            Some("benefit-election-learning-1"),
            r#"{"personId":"person-learner","requiredCode":"equipment_operator","effectiveDate":"2026-11-04","electionId":"election-learning"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);

    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        seen,
        vec![
            "workspace|true",
            "queue|false|learner|assigned|2|123:learning-assignment-1",
            "detail|learning-assignment-1",
            "course-detail|learning-course-1",
            "eligibility|person-learner|equipment_operator|2026-11-04",
            "course-create|learning-course-command-1|Safe equipment operation",
            "course-change|learning-course-1|learning-course-command-2|publish",
            "assignment-create|learning-assignment-command-1|learning-course-1|learner",
            "assignment-change|learning-assignment-1|learning-assignment-command-2|complete",
            "certificate-revoke|learning-certificate-key-1|learning-certificate-command-1|3",
            "benefit-consume|benefit-election-learning-1|person-learner|equipment_operator|election-learning",
        ]
    );

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/fail/learning/workspace",
            "fail.example.test",
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "LEARNING_STATE_CHANGED");
}

#[tokio::test]
async fn router_rejects_unknown_scope_bad_keys_bodies_and_queries() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = learning_http_router(vec![target(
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

    let (status, _, _) = http(
        addr,
        get(
            "/api/v1/holdings/other/learning/workspace",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 404);

    let (status, _, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/learning/workspace?personal=maybe",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 422);

    let (status, _, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/learning/workspace?personal=true&personal=false",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 422);

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/courses",
            "acme.example.test",
            None,
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 422);

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/courses",
            "acme.example.test",
            Some("short"),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 422);

    let (status, body, _) = http(
        addr,
        "POST /api/v1/holdings/acme/learning/courses HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: text/plain\r\nIdempotency-Key: learning-course-command-3\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_string(),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "LEARNING_REQUEST_INVALID");

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/courses",
            "acme.example.test",
            Some("learning-course-command-4"),
            r#"{"title":"Safe equipment","description":"Practical procedure","provider":"Academy","durationMinutes":90,"requiredFor":null,"extra":"field"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);

    let body = "{\"action\":\"start\",\"expectedVersion\":1,\"reason\":\"Learner starts\"}";
    let (status, _, _) = http(
        addr,
        format!(
            "GET /api/v1/holdings/acme/learning/workspace HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: learning-command-5\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ),
    )
    .await;
    assert_eq!(status, 422);

    let (status, _, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/learning/assignments/learning-assignment-1",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 200);

    let (status, _, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/learning/assignments/bad%20id",
            "acme.example.test",
        ),
    )
    .await;
    assert_eq!(status, 404);

    for path in [
        "/api/v1/holdings/acme/learning/eligibility/person-learner",
        "/api/v1/holdings/acme/learning/eligibility/person-learner?code=equipment_operator",
        "/api/v1/holdings/acme/learning/eligibility/person-learner?effectiveDate=2026-11-04",
        "/api/v1/holdings/acme/learning/eligibility/person-learner?code=equipment_operator&code=other&effectiveDate=2026-11-04",
        "/api/v1/holdings/acme/learning/eligibility/person-learner?code=equipment_operator&effectiveDate=2026-11-04&extra=1",
        "/api/v1/holdings/acme/learning/eligibility/person-learner?code=equipment_operator&effectiveDate=2026-02-30",
        "/api/v1/holdings/acme/learning/eligibility/person-learner?code=%20equipment_operator&effectiveDate=2026-11-04",
        "/api/v1/holdings/acme/learning/eligibility/bad%20id?code=equipment_operator&effectiveDate=2026-11-04",
    ] {
        let (status, _, _) = http(addr, get(path, "acme.example.test")).await;
        assert_eq!(
            status,
            if path.contains("bad%20id") { 404 } else { 422 },
            "{path}"
        );
    }

    let (status, _, _) = http(
        addr,
        "GET /api/v1/holdings/acme/learning/eligibility/person-learner?code=equipment_operator&effectiveDate=2026-11-04 HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_string(),
    )
    .await;
    assert_eq!(status, 422);

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/benefits/consumption",
            "acme.example.test",
            Some("benefit-election-learning-2"),
            r#"{"personId":"person-learner","requiredCode":"equipment_operator","effectiveDate":"2026-11-04","electionId":"election-learning","extra":true}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/learning/benefits/consumption",
            "acme.example.test",
            None,
            r#"{"personId":"person-learner","requiredCode":"equipment_operator","effectiveDate":"2026-11-04","electionId":"election-learning"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);

    assert_eq!(
        seen.lock().unwrap().clone(),
        vec!["detail|learning-assignment-1".to_owned()]
    );
}

fn header_values(headers: &HeaderMap, name: &'static str) -> String {
    headers
        .get_all(HeaderName::from_static(name))
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect::<Vec<_>>()
        .join(",")
}

/// Records the transport facts composition uses to derive the current
/// signed context (Host/Holding plus the `x-erpx-context-*` headers, the
/// `x-erpx-workspace-*` branch/department selectors and session cookie) and
/// renders them back as the response context, mirroring the split between
/// `LearningBackend` (signed proof/context headers) and
/// `LearningService::executive_metric` (current context plus the
/// purchased-history access gate) in the composed PostgreSQL fixture. The
/// owner router must forward those headers untouched and keep the
/// `accessOnly` gate distinct from aggregate and source-drilldown reads.
struct ContextProbe {
    seen: Arc<Mutex<Vec<String>>>,
}

impl LearningHttpBackend for ContextProbe {
    fn execute<'a>(
        &'a self,
        request: LearningHttpRequest<'a>,
    ) -> LearningHttpFuture<'a, LearningHttpResponse> {
        Box::pin(async move {
            let company = header_values(request.headers, "x-erpx-context-company");
            let assignment = header_values(request.headers, "x-erpx-context-assignment");
            let version = header_values(request.headers, "x-erpx-context-assignment-version");
            let revision = header_values(request.headers, "x-erpx-context-revision");
            let branch = header_values(request.headers, "x-erpx-workspace-branch");
            let department = header_values(request.headers, "x-erpx-workspace-department");
            let metric = match &request.command {
                LearningHttpCommand::ExecutiveMetric {
                    projection,
                    source,
                    access_only,
                } => {
                    let base = match projection {
                        LearningMetricProjection::Completions {
                            from,
                            to_exclusive,
                            breakdown,
                        } => format!("completions|{from}|{to_exclusive}|{breakdown:?}"),
                        LearningMetricProjection::OverdueRequired { breakdown } => {
                            format!("overdue|{breakdown:?}")
                        }
                    };
                    match source {
                        Some(source) => {
                            let selection = source.selection();
                            format!(
                                "source|{base}|{}|{}|{}|{}",
                                selection.label,
                                // Distinguish an explicitly empty unit from an
                                // absent one so forwarding cannot drop it.
                                selection.unit.map_or("<none>", |unit| unit),
                                selection.page,
                                selection.record_id.unwrap_or_default(),
                            )
                        }
                        None if *access_only => format!("access|{base}"),
                        None => format!("aggregate|{base}"),
                    }
                }
                _ => "other".to_owned(),
            };
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                header_values(request.headers, "cookie"),
                company,
                assignment,
                version,
                revision,
                branch,
                department,
                metric,
            ));
            let revision_value = revision.parse::<i64>().map_or_else(
                |_| serde_json::json!(revision),
                |value| serde_json::json!(value),
            );
            Ok(LearningHttpResponse {
                data: match request.command {
                    LearningHttpCommand::ExecutiveMetric {
                        access_only: true, ..
                    } => serde_json::json!({"available": true}),
                    LearningHttpCommand::ExecutiveMetric {
                        source: Some(source),
                        ..
                    } => serde_json::json!({"rows": [], "page": source.page, "hasNext": false}),
                    _ => serde_json::json!([{"label": "2025-01", "value": "1"}]),
                },
                context: serde_json::json!({
                    "companyId": company,
                    "assignmentId": assignment,
                    "assignmentVersion": version,
                    "revision": revision_value,
                    "branchSlug": branch,
                    "departmentSlug": department,
                }),
            })
        })
    }
}

fn post_headers(path: &str, host: &str, extra: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn executive_metric_forwards_current_context_and_keeps_access_gate_distinct() {
    fn seen_len(seen: &Arc<Mutex<Vec<String>>>) -> usize {
        seen.lock().unwrap().len()
    }

    const HOST: &str = "acme.example.test";
    const PATH: &str = "/api/v1/holdings/acme/learning/executive-metric";
    const CONTEXT: &str = "Cookie: __Host-erpx-product=signed-proof-token\r\nX-Erpx-Context-Company: company\r\nX-Erpx-Context-Assignment: learning-assignment\r\nX-Erpx-Context-Assignment-Version: 3\r\nX-Erpx-Context-Revision: 7\r\nX-Erpx-Workspace-Branch: ops-branch\r\nX-Erpx-Workspace-Department: ops-department\r\n";
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = learning_http_router(vec![LearningHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: format!("https://{HOST}"),
        backend: Arc::new(ContextProbe { seen: seen.clone() }),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    // Aggregate read: signed-context and workspace-selector headers reach
    // the backend untouched and its rendered current context is returned
    // verbatim; the success envelope is bounded/private like every read.
    let aggregate =
        r#"{"metric":"learning-completions","breakdown":"default","from":-100,"toExclusive":0}"#;
    let (status, body, response) = http(addr, post_headers(PATH, HOST, CONTEXT, aggregate)).await;
    assert_eq!(status, 200);
    assert_eq!(
        body["data"],
        serde_json::json!([{"label": "2025-01", "value": "1"}])
    );
    assert_eq!(
        body["context"],
        serde_json::json!({
            "companyId": "company",
            "assignmentId": "learning-assignment",
            "assignmentVersion": "3",
            "revision": 7,
            "branchSlug": "ops-branch",
            "departmentSlug": "ops-department",
        })
    );
    assert!(response.contains("cache-control: private, no-store"));
    assert!(response.contains("referrer-policy: no-referrer"));
    assert!(response.contains("x-content-type-options: nosniff"));

    // Purchased-history access gate: accessOnly (for completions too, not
    // only overdue) is forwarded as its own command shape, never as data.
    let access = r#"{"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"accessOnly":true}"#;
    let (status, body, _) = http(addr, post_headers(PATH, HOST, CONTEXT, access)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"], serde_json::json!({"available": true}));
    assert_eq!(body["context"]["revision"], 7);

    // Source drill-down: explicit accessOnly=false plus unit/recordId are
    // forwarded, not rejected or dropped.
    let source = r#"{"metric":"overdue-required-learning","breakdown":"status","accessOnly":false,"source":{"label":"assigned","unit":"assignments","page":2,"recordId":"assignment-1"}}"#;
    let (status, body, _) = http(addr, post_headers(PATH, HOST, CONTEXT, source)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["page"], 2);

    // Duplicate current-context headers are forwarded untouched (both
    // values) for the composition backend's unique-header check to reject.
    let duplicate_revision = CONTEXT.replace(
        "X-Erpx-Context-Revision: 7\r\n",
        "X-Erpx-Context-Revision: 7\r\nX-Erpx-Context-Revision: 7\r\n",
    );
    let (status, body, _) = http(
        addr,
        post_headers(PATH, HOST, &duplicate_revision, aggregate),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["context"]["revision"], "7,7");

    assert_eq!(
        *seen.lock().unwrap(),
        [
            "acme.example.test|acme|__Host-erpx-product=signed-proof-token|company|learning-assignment|3|7|ops-branch|ops-department|aggregate|completions|-100|0|Month",
            "acme.example.test|acme|__Host-erpx-product=signed-proof-token|company|learning-assignment|3|7|ops-branch|ops-department|access|completions|100|200|Month",
            "acme.example.test|acme|__Host-erpx-product=signed-proof-token|company|learning-assignment|3|7|ops-branch|ops-department|source|overdue|Status|assigned|assignments|2|assignment-1",
            "acme.example.test|acme|__Host-erpx-product=signed-proof-token|company|learning-assignment|3|7,7|ops-branch|ops-department|aggregate|completions|-100|0|Month",
        ]
    );

    // Boundary-valid source selection still reaches the backend.
    let boundary = serde_json::json!({
        "metric": "learning-completions",
        "breakdown": "month",
        "from": 100,
        "toExclusive": 200,
        "source": {"label": "x".repeat(1024), "unit": "u".repeat(128), "page": 1},
    })
    .to_string();
    let before = seen_len(&seen);
    let (status, _, _) = http(addr, post_headers(PATH, HOST, CONTEXT, &boundary)).await;
    assert_eq!(status, 200);
    assert_eq!(seen_len(&seen), before + 1);
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert!(last.contains(&"x".repeat(1024)));
    assert!(last.contains(&"u".repeat(128)));

    // An explicitly empty source unit is accepted and forwarded as
    // `Some("")`, distinct from an absent unit (`None`); neither is
    // dropped or rewritten by the router.
    let empty_unit = r#"{"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"source":{"label":"assigned","unit":"","page":1}}"#;
    let before = seen_len(&seen);
    let (status, _, _) = http(addr, post_headers(PATH, HOST, CONTEXT, empty_unit)).await;
    assert_eq!(status, 200);
    let absent_unit = r#"{"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"source":{"label":"assigned","page":1}}"#;
    let (status, _, _) = http(addr, post_headers(PATH, HOST, CONTEXT, absent_unit)).await;
    assert_eq!(status, 200);
    assert_eq!(seen_len(&seen), before + 2);
    let entries = seen.lock().unwrap();
    assert!(
        entries[before].ends_with("|assigned||1|"),
        "{}",
        entries[before]
    );
    assert!(
        entries[before + 1].ends_with("|assigned|<none>|1|"),
        "{}",
        entries[before + 1]
    );
    drop(entries);

    // Every invalid variant is rejected at the router: the backend (and
    // therefore current-context/purchase authorization) is never invoked.
    let before = seen_len(&seen);
    for invalid in [
        serde_json::json!({"metric":"learning-completions-x","breakdown":"month","from":100,"toExclusive":200}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"accessOnly":true,"source":{"label":"2025-01","page":1}}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"source":{"label":"","page":1}}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"source":{"label":"x".repeat(1025),"page":1}}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"source":{"label":"2025-01","unit":"u".repeat(129),"page":1}}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"source":{"label":"2025-01","page":1,"recordId":"bad id"}}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"source":{"label":"2025-01"}}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"source":{"label":"2025-01","page":1,"companyId":"elsewhere"}}).to_string(),
        // Unknown breakdown enum, completions without a closed range (or a
        // reversed/non-integer one), and an empty record id all fall
        // through the bounded command mapping to 422.
        serde_json::json!({"metric":"learning-completions","breakdown":"year","from":100,"toExclusive":200}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","toExclusive":200}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":100}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month"}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":200,"toExclusive":100}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":100.5,"toExclusive":200}).to_string(),
        serde_json::json!({"metric":"learning-completions","breakdown":"month","from":100,"toExclusive":200,"source":{"label":"2025-01","page":1,"recordId":""}}).to_string(),
        // The access-only gate does not bypass projection validation: a
        // breakdown the metric cannot produce is still 422.
        serde_json::json!({"metric":"learning-completions","breakdown":"status","from":100,"toExclusive":200,"accessOnly":true}).to_string(),
        serde_json::json!({"metric":"overdue-required-learning","breakdown":"month","accessOnly":true}).to_string(),
    ] {
        let (status, _, _) = http(addr, post_headers(PATH, HOST, CONTEXT, &invalid)).await;
        assert_eq!(status, 422, "{invalid}");
    }
    let no_content_type = format!(
        "POST {PATH} HTTP/1.1\r\nHost: {HOST}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{aggregate}",
        aggregate.len()
    );
    assert_eq!(http(addr, no_content_type).await.0, 422);
    let put = format!(
        "PUT {PATH} HTTP/1.1\r\nHost: {HOST}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    assert_eq!(http(addr, put).await.0, 405);

    // Raw-body and target rejections on this route likewise never reach
    // the backend: empty/malformed/non-object bodies, a non-JSON content
    // type, a body past the 32 KiB bound (whitespace padding over an
    // otherwise valid aggregate isolates the body limit), a duplicated
    // Origin, and an unregistered Holding slug.
    for raw_body in ["", "{", "[1,2]"] {
        assert_eq!(
            http(addr, post_headers(PATH, HOST, CONTEXT, raw_body))
                .await
                .0,
            422,
            "{raw_body:?}"
        );
    }
    let text_plain = format!(
        "POST {PATH} HTTP/1.1\r\nHost: {HOST}\r\n{CONTEXT}Content-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{aggregate}",
        aggregate.len()
    );
    assert_eq!(http(addr, text_plain).await.0, 422);
    let padded = format!("{aggregate}{}", " ".repeat(33_000));
    assert_eq!(
        http(addr, post_headers(PATH, HOST, CONTEXT, &padded))
            .await
            .0,
        422
    );
    let duplicate_origin = format!(
        "{CONTEXT}Origin: https://acme.example.test\r\nOrigin: https://acme.example.test\r\n"
    );
    let (status, _, _) = http(addr, post_headers(PATH, HOST, &duplicate_origin, aggregate)).await;
    assert_eq!(status, 422);
    assert_eq!(
        http(
            addr,
            post_headers(
                "/api/v1/holdings/other/learning/executive-metric",
                HOST,
                CONTEXT,
                aggregate,
            ),
        )
        .await
        .0,
        404
    );
    assert_eq!(seen_len(&seen), before);
}

#[tokio::test]
async fn command_plan_renders_source_scope_without_backend() {
    const HOST: &str = "acme.example.test";
    const PATH: &str = "/api/v1/holdings/acme/learning/command-plan";
    const BODY: &str = r#"{"sourceScope":{"surface":"inbox","actor":{"companyId":"company-1","branchId":null,"departmentId":null,"assignmentId":"assignment-1","userId":"user-1","role":"employee","permissions":["records.read"],"modules":["learning"],"historyCourses":true,"historyAssignments":true,"historyResults":false,"historyCertificates":true},"scheduled":"TRUE"}}"#;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = learning_http_router(vec![target(HOST, "acme", seen.clone(), false)]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body, _) = http(addr, post(PATH, HOST, None, BODY)).await;
    assert_eq!(status, 200);
    let statements = body["data"]["statements"].as_array().expect("one statement");
    assert_eq!(statements.len(), 1);
    let values = statements[0]["values"].as_array().expect("binds");
    assert_eq!(values.len(), 9);
    assert_eq!(values[0], serde_json::Value::Null);
    assert_eq!(values[2], serde_json::Value::Null);
    assert!(seen.lock().unwrap().is_empty());

    // Kind bodies plan through the native registry without the backend.
    let kind_body = |kind: &str, values: serde_json::Value| {
        serde_json::json!({"kind": kind, "values": values}).to_string()
    };
    let (status, body, _) = http(
        addr,
        post(
            PATH,
            HOST,
            None,
            &kind_body(
                "learning_lock_benefit_eligibility_sources",
                serde_json::json!([]),
            ),
        ),
    )
    .await;
    assert_eq!(status, 200);
    let statements = body["data"]["statements"].as_array().expect("one statement");
    assert_eq!(statements.len(), 1);
    assert_eq!(statements[0]["values"], serde_json::json!([]));
    let (status, body, _) = http(
        addr,
        post(
            PATH,
            HOST,
            None,
            &kind_body(
                "learning_rd_benefit_eligibility_witness",
                serde_json::json!(["company-1", "election-1"]),
            ),
        ),
    )
    .await;
    assert_eq!(status, 200);
    let statements = body["data"]["statements"].as_array().expect("one statement");
    assert_eq!(
        statements[0]["values"],
        serde_json::json!(["company-1", "election-1"])
    );
    // Guard and write kinds plan with numeric binds.
    for (kind, values) in [
        (
            "learning_guard_sensitive_attachment_course_version",
            serde_json::json!(["target-1", "company-1", 3]),
        ),
        (
            "learning_wr_sensitive_attachment_course_version",
            serde_json::json!([42, "target-1", 3]),
        ),
    ] {
        let (status, _, _) = http(addr, post(PATH, HOST, None, &kind_body(kind, values))).await;
        assert_eq!(status, 200, "{kind}");
    }
    // Scheduled kinds fail closed while the compiled artifact is unbuilt.
    let scheduled = serde_json::Value::Array(
        (0..12)
            .map(|_| serde_json::json!("v"))
            .collect::<Vec<_>>(),
    );
    let (status, _, _) = http(
        addr,
        post(
            PATH,
            HOST,
            None,
            &kind_body(
                "learning_rd_people_evaluation_image_scheduled_built_permitted",
                scheduled,
            ),
        ),
    )
    .await;
    assert_eq!(status, 422);
    // Unknown kinds and hostile binds are malformed.
    for body in [
        kind_body("learning_rd_unknown", serde_json::json!([])),
        kind_body(
            "learning_rd_benefit_eligibility_witness",
            serde_json::json!(["company-1"]),
        ),
        kind_body(
            "learning_rd_benefit_eligibility_witness",
            serde_json::json!(["company-1", -1]),
        ),
        kind_body(
            "learning_rd_benefit_eligibility_witness",
            serde_json::json!(["company-1", true]),
        ),
        "{\"kind\":\"learning_rd_benefit_eligibility_witness\"}".to_owned(),
    ] {
        let (status, _, _) = http(addr, post(PATH, HOST, None, &body)).await;
        assert_eq!(status, 422, "{body}");
    }
    assert!(seen.lock().unwrap().is_empty());

    let (status, _, _) = http(addr, post(PATH, "unknown.example.test", None, BODY)).await;
    assert_eq!(status, 404);
    let (status, _, _) = http(addr, post(&format!("{PATH}?probe=1"), HOST, None, BODY)).await;
    assert_eq!(status, 422);
    let (status, _, _) = http(addr, get(PATH, HOST)).await;
    assert_eq!(status, 405);
}

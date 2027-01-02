//! Owner-local HTTP ingress for native Projects work-structure and handoff
//! commands.
//!
//! The router validates the exact Host/Holding target, Origin,
//! Idempotency-Key, media type, query and body bounds, parses camel-case
//! command input, then forwards only transport facts and normalized owner
//! input. Account/session, Company scope, purchase admission and the
//! serializable owner unit remain composition responsibilities supplied through
//! the backend trait.
use crate::structure::domain_project_structure::ProjectStructureCommand;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type ProjectStructureHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct ProjectStructureHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub project_id: &'a str,
    pub key: &'a str,
    pub headers: &'a HeaderMap,
    pub input: &'a ProjectStructureCommand,
}

#[derive(Clone, Debug)]
pub struct ProjectStructureHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

/// The native owner is the single source of receipt semantics. Composition
/// supplies the snake-case `ProjectStructureReceipt`; the HTTP response shapes
/// it into the exact camel-case acknowledgement the Projects console consumes,
/// so no TypeScript transport re-derives task/actual/handoff ids, versions,
/// statuses or snapshot expectations.
const RECEIPT_RENAMES: [(&str, &str); 5] = [
    ("task_id", "taskId"),
    ("binding_version", "bindingVersion"),
    ("actual_id", "actualId"),
    ("handoff_id", "handoffId"),
    ("snapshot_sha256", "snapshotSha256"),
];

pub fn structure_acknowledgement(data: &serde_json::Value) -> serde_json::Value {
    let Some(receipt) = data.as_object() else {
        return serde_json::Value::Null;
    };
    let mut acknowledgement = serde_json::Map::new();
    for (key, value) in receipt {
        if value.is_null() {
            continue;
        }
        let target = RECEIPT_RENAMES
            .iter()
            .find(|(from, _)| *from == key.as_str())
            .map_or(key.as_str(), |(_, to)| *to);
        acknowledgement.insert(target.to_owned(), value.clone());
    }
    serde_json::Value::Object(acknowledgement)
}

impl ProjectStructureHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": structure_acknowledgement(&self.data), "context": self.context})
    }
}

pub trait ProjectStructureHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: ProjectStructureHttpRequest<'a>,
    ) -> ProjectStructureHttpFuture<'a, ProjectStructureHttpResponse>;
}

pub struct ProjectStructureHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn ProjectStructureHttpBackend>,
}

struct ProjectStructureHttpState {
    targets: BTreeMap<(String, String), ProjectStructureHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Projects command request.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

pub fn project_structure_router(
    targets: Vec<ProjectStructureHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PROJECTS_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/structure",
            post(structure),
        )
        .with_state(Arc::new(ProjectStructureHttpState {
            targets: configured,
        })))
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn target<'a>(
    state: &'a ProjectStructureHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProjectStructureHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn command_facts<'a>(
    target: &'a ProjectStructureHttpTarget,
    headers: &'a HeaderMap,
    key: Option<&'a str>,
) -> Result<&'a str, BusinessError> {
    let key = key.ok_or_else(command_key_required)?;
    let origin = unique_header(headers, "origin")?.ok_or_else(origin_forbidden)?;
    if origin != target.origin {
        return Err(origin_forbidden());
    }
    let content_type = unique_header(headers, "content-type")?
        .ok_or_else(request_invalid)?
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
    if content_type != "application/json" {
        return Err(request_invalid());
    }
    Ok(key)
}

async fn body<T: for<'de> serde::Deserialize<'de>>(request: Request) -> Result<T, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| request_invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| request_invalid())
}

async fn structure(
    State(state): State<Arc<ProjectStructureHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        let key = unique_header(request.headers(), "idempotency-key")?;
        let key = command_facts(target, request.headers(), key)?.to_owned();
        let headers = request.headers().clone();
        let project_id = RecordId::new(project_id).map_err(|_| request_invalid())?;
        let input: ProjectStructureCommand = body(request).await?;
        let input = input.normalize();
        input.validate()?;
        target
            .backend
            .execute(ProjectStructureHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                project_id: project_id.as_str(),
                key: &key,
                headers: &headers,
                input: &input,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(data: serde_json::Value) -> ProjectStructureHttpResponse {
        ProjectStructureHttpResponse {
            data,
            context: serde_json::json!({"revision": 7}),
        }
    }

    #[test]
    fn native_response_shapes_the_exact_camel_case_acknowledgement() {
        let value = reply(serde_json::json!({
            "id": "p1", "version": 5, "status": "active",
            "task_id": "t1", "binding_version": 2,
            "actual_id": null, "handoff_id": null, "snapshot_sha256": null,
        }))
        .value();
        assert_eq!(
            value["data"],
            serde_json::json!({
                "id": "p1", "version": 5, "status": "active",
                "taskId": "t1", "bindingVersion": 2,
            })
        );
        assert_eq!(value["context"], serde_json::json!({"revision": 7}));
    }

    #[test]
    fn native_response_shapes_handoff_and_snapshot_fields() {
        let value = reply(serde_json::json!({
            "id": "p1", "version": 6, "status": "handoff_pending",
            "handoff_id": "project-handoff-key", "snapshot_sha256": "a".repeat(64),
        }))
        .value();
        assert_eq!(value["data"]["handoffId"], "project-handoff-key");
        assert_eq!(value["data"]["snapshotSha256"], "a".repeat(64));
        assert!(value["data"].get("handoff_id").is_none());
        assert!(value["data"].get("snapshot_sha256").is_none());
    }

    #[test]
    fn non_object_receipt_is_rejected() {
        assert_eq!(
            structure_acknowledgement(&serde_json::json!([])),
            serde_json::Value::Null
        );
    }

    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    const STRUCTURE_URI: &str = "/api/v1/holdings/acme/projects/project-1/structure";
    const GOOD_HEADERS: [(&str, &str); 4] = [
        ("host", "acme.jesadakorn.com"),
        ("origin", "https://acme.jesadakorn.com"),
        ("content-type", "application/json"),
        ("idempotency-key", "command-key-0001"),
    ];
    const ASSIGN_TASK_BODY: &str = r#"{"action":"assign-task","expectedVersion":4,"taskId":"task-1","taskVersion":2,"milestoneId":"m-root","milestoneVersion":3,"bindingVersion":1,"reason":"Assign the current task."}"#;
    const PREPARE_HANDOFF_BODY: &str = r#"{"action":"prepare-handoff","expectedVersion":5,"recipientId":"member-1","evidence":"All fictional work is ready for acceptance.","reason":"Send for independent acceptance."}"#;
    const NOT_FOUND_BODY: &[u8] = br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const REQUEST_INVALID_BODY: &[u8] = br#"{"error":{"code":"PROJECTS_REQUEST_INVALID","message":"Use one unambiguous Projects command request."}}"#;
    const COMMAND_KEY_REQUIRED_BODY: &[u8] =
        br#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#;
    const ORIGIN_FORBIDDEN_BODY: &[u8] =
        br#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
    const STRUCTURE_INVALID_BODY: &[u8] = br#"{"error":{"code":"PROJECT_STRUCTURE_INVALID","message":"Review the current project version and reason before changing its structure."}}"#;
    const BACKEND_CONFLICT_BODY: &[u8] =
        br#"{"error":{"code":"PROJECT_STRUCTURE_CHANGED","message":"Synthetic changed structure."}}"#;

    #[derive(Clone, Copy)]
    enum FakeMode {
        AssignTask,
        Handoff,
        Conflict,
    }

    struct Fake {
        mode: FakeMode,
        seen: Arc<Mutex<Vec<(String, String, String, String, String)>>>,
    }

    impl ProjectStructureHttpBackend for Fake {
        fn execute<'a>(
            &'a self,
            request: ProjectStructureHttpRequest<'a>,
        ) -> ProjectStructureHttpFuture<'a, ProjectStructureHttpResponse> {
            self.seen.lock().unwrap().push((
                request.host.to_owned(),
                request.holding_slug.to_owned(),
                request.project_id.to_owned(),
                request.key.to_owned(),
                request.input.action().to_owned(),
            ));
            Box::pin(async move {
                match self.mode {
                    FakeMode::AssignTask => Ok(ProjectStructureHttpResponse {
                        data: serde_json::json!({
                            "id": "project-1", "version": 5, "status": "active",
                            "task_id": "task-1", "binding_version": 2,
                            "actual_id": null, "handoff_id": null, "snapshot_sha256": null,
                        }),
                        context: serde_json::json!({"revision": 7}),
                    }),
                    FakeMode::Handoff => Ok(ProjectStructureHttpResponse {
                        data: serde_json::json!({
                            "id": "project-1", "version": 6, "status": "handoff_pending",
                            "handoff_id": "project-handoff-command-key-0001",
                            "snapshot_sha256": "a".repeat(64),
                        }),
                        context: serde_json::json!({"revision": 7}),
                    }),
                    FakeMode::Conflict => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "PROJECT_STRUCTURE_CHANGED",
                        "Synthetic changed structure.",
                    )),
                }
            })
        }
    }

    fn target() -> ProjectStructureHttpTarget {
        ProjectStructureHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Fake {
                mode: FakeMode::AssignTask,
                seen: Arc::new(Mutex::new(Vec::new())),
            }) as Arc<dyn ProjectStructureHttpBackend>,
        }
    }

    fn fake_state(
        mode: FakeMode,
    ) -> (
        Arc<Mutex<Vec<(String, String, String, String, String)>>>,
        Arc<ProjectStructureHttpState>,
    ) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let target = ProjectStructureHttpTarget {
            backend: Arc::new(Fake {
                mode,
                seen: seen.clone(),
            }) as Arc<dyn ProjectStructureHttpBackend>,
            ..target()
        };
        let mut targets = BTreeMap::new();
        targets.insert((target.host.clone(), target.holding_slug.clone()), target);
        (seen, Arc::new(ProjectStructureHttpState { targets }))
    }

    fn post_request(uri: &str, headers: &[(&str, &str)], body: String) -> Request {
        let mut builder = Request::builder().method("POST").uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body)).unwrap()
    }

    async fn call(
        state: Arc<ProjectStructureHttpState>,
        slug: &str,
        project_id: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> (StatusCode, Vec<u8>) {
        let response = structure(
            State(state),
            Path((slug.to_owned(), project_id.to_owned())),
            post_request(uri, headers, body.to_owned()),
        )
        .await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, bytes.to_vec())
    }

    #[test]
    fn structure_configuration_pins_exact_error() {
        let expected = BusinessError::invalid(
            "PROJECTS_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        );
        assert_eq!(
            project_structure_router(vec![target(), target()])
                .err()
                .unwrap(),
            expected
        );
        assert_eq!(
            project_structure_router(vec![ProjectStructureHttpTarget {
                host: String::new(),
                ..target()
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            project_structure_router(vec![ProjectStructureHttpTarget {
                holding_slug: String::new(),
                ..target()
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            project_structure_router(vec![ProjectStructureHttpTarget {
                origin: "http://acme.jesadakorn.com".into(),
                ..target()
            }])
            .err()
            .unwrap(),
            expected
        );
        assert!(valid_origin("https://acme.jesadakorn.com"));
        assert!(valid_origin("https://acme.jesadakorn.com:8443"));
        assert!(!valid_origin("http://acme.jesadakorn.com"));
        assert!(!valid_origin("https://acme.jesadakorn.com/path"));
        assert!(!valid_origin("https://acme.jesadakorn.com?view=all"));
        assert!(!valid_origin("https://acme.jesadakorn.com:0"));
        assert!(!valid_origin("https://acme.jesadakorn.com:99999"));
        assert!(!valid_origin("https://user@acme.jesadakorn.com"));
        assert!(!valid_origin("https://"));
    }

    #[tokio::test]
    async fn structure_success_pins_exact_body_and_headers() {
        let (seen, state) = fake_state(FakeMode::AssignTask);
        let response = structure(
            State(state),
            Path(("acme".to_owned(), "project-1".to_owned())),
            post_request(STRUCTURE_URI, &GOOD_HEADERS, ASSIGN_TASK_BODY.to_owned()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        for (name, expected) in [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_TYPE, "application/json"),
        ] {
            assert_eq!(
                response.headers().get(name).unwrap().to_str().unwrap(),
                expected
            );
        }
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            serde_json::json!({
                "data": {
                    "id": "project-1", "version": 5, "status": "active",
                    "taskId": "task-1", "bindingVersion": 2,
                },
                "context": {"revision": 7},
            })
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [(
                "acme.jesadakorn.com".to_owned(),
                "acme".to_owned(),
                "project-1".to_owned(),
                "command-key-0001".to_owned(),
                "assign-task".to_owned(),
            )]
        );
    }

    #[tokio::test]
    async fn structure_handoff_success_pins_exact_camel_case_body() {
        let (seen, state) = fake_state(FakeMode::Handoff);
        let (status, bytes) = call(
            state,
            "acme",
            "project-1",
            STRUCTURE_URI,
            &GOOD_HEADERS,
            PREPARE_HANDOFF_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            serde_json::json!({
                "data": {
                    "id": "project-1", "version": 6, "status": "handoff_pending",
                    "handoffId": "project-handoff-command-key-0001",
                    "snapshotSha256": "a".repeat(64),
                },
                "context": {"revision": 7},
            })
        );
        assert_eq!(seen.lock().unwrap()[0].4, "prepare-handoff");
    }

    #[tokio::test]
    async fn structure_backend_error_pins_exact_body() {
        let (_seen, state) = fake_state(FakeMode::Conflict);
        let (status, bytes) = call(
            state,
            "acme",
            "project-1",
            STRUCTURE_URI,
            &GOOD_HEADERS,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(bytes.as_slice(), BACKEND_CONFLICT_BODY);
    }

    #[tokio::test]
    async fn structure_transport_rejections_pin_exact_bodies() {
        let (_seen, state) = fake_state(FakeMode::AssignTask);

        let (status, bytes) = call(
            state.clone(),
            "other",
            "project-1",
            "/api/v1/holdings/other/projects/project-1/structure",
            &GOOD_HEADERS,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let no_host: [(&str, &str); 3] = [
            ("origin", "https://acme.jesadakorn.com"),
            ("content-type", "application/json"),
            ("idempotency-key", "command-key-0001"),
        ];
        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            STRUCTURE_URI,
            &no_host,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let unknown_host: [(&str, &str); 4] = [
            ("host", "other.jesadakorn.com"),
            ("origin", "https://acme.jesadakorn.com"),
            ("content-type", "application/json"),
            ("idempotency-key", "command-key-0001"),
        ];
        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            STRUCTURE_URI,
            &unknown_host,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            "/api/v1/holdings/acme/projects/project-1/structure?view=all",
            &GOOD_HEADERS,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let duplicate_host: [(&str, &str); 5] = [
            ("host", "acme.jesadakorn.com"),
            ("host", "other.jesadakorn.com"),
            ("origin", "https://acme.jesadakorn.com"),
            ("content-type", "application/json"),
            ("idempotency-key", "command-key-0001"),
        ];
        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            STRUCTURE_URI,
            &duplicate_host,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let duplicate_key: [(&str, &str); 5] = [
            ("host", "acme.jesadakorn.com"),
            ("origin", "https://acme.jesadakorn.com"),
            ("content-type", "application/json"),
            ("idempotency-key", "command-key-0001"),
            ("idempotency-key", "command-key-0002"),
        ];
        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            STRUCTURE_URI,
            &duplicate_key,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let no_key: [(&str, &str); 3] = [
            ("host", "acme.jesadakorn.com"),
            ("origin", "https://acme.jesadakorn.com"),
            ("content-type", "application/json"),
        ];
        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            STRUCTURE_URI,
            &no_key,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), COMMAND_KEY_REQUIRED_BODY);

        let no_origin: [(&str, &str); 3] = [
            ("host", "acme.jesadakorn.com"),
            ("content-type", "application/json"),
            ("idempotency-key", "command-key-0001"),
        ];
        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            STRUCTURE_URI,
            &no_origin,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_FORBIDDEN_BODY);

        let wrong_origin: [(&str, &str); 4] = [
            ("host", "acme.jesadakorn.com"),
            ("origin", "https://other.jesadakorn.com"),
            ("content-type", "application/json"),
            ("idempotency-key", "command-key-0001"),
        ];
        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            STRUCTURE_URI,
            &wrong_origin,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_FORBIDDEN_BODY);

        let no_content_type: [(&str, &str); 3] = [
            ("host", "acme.jesadakorn.com"),
            ("origin", "https://acme.jesadakorn.com"),
            ("idempotency-key", "command-key-0001"),
        ];
        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            STRUCTURE_URI,
            &no_content_type,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let wrong_content_type: [(&str, &str); 4] = [
            ("host", "acme.jesadakorn.com"),
            ("origin", "https://acme.jesadakorn.com"),
            ("content-type", "text/plain"),
            ("idempotency-key", "command-key-0001"),
        ];
        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            STRUCTURE_URI,
            &wrong_content_type,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let (seen, state) = fake_state(FakeMode::AssignTask);
        let (status, bytes) = call(
            state,
            "acme",
            "bad\u{1}id",
            STRUCTURE_URI,
            &GOOD_HEADERS,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);
        assert!(seen.lock().unwrap().is_empty());

        let long_id = "a".repeat(201);
        let (_seen, state) = fake_state(FakeMode::AssignTask);
        let (status, bytes) = call(
            state,
            "acme",
            &long_id,
            STRUCTURE_URI,
            &GOOD_HEADERS,
            ASSIGN_TASK_BODY,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let (_seen, state) = fake_state(FakeMode::AssignTask);
        let (status, bytes) = call(
            state,
            "acme",
            "project-1",
            STRUCTURE_URI,
            &GOOD_HEADERS,
            "{",
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let (_seen, state) = fake_state(FakeMode::AssignTask);
        let oversized = " ".repeat(BODY_LIMIT + 1);
        let (status, bytes) = call(
            state,
            "acme",
            "project-1",
            STRUCTURE_URI,
            &GOOD_HEADERS,
            &oversized,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let (_seen, state) = fake_state(FakeMode::AssignTask);
        let stale_version = r#"{"action":"assign-task","expectedVersion":0,"taskId":"task-1","taskVersion":2,"milestoneId":"m-root","milestoneVersion":3,"bindingVersion":1,"reason":"Assign the current task."}"#;
        let (status, bytes) = call(
            state,
            "acme",
            "project-1",
            STRUCTURE_URI,
            &GOOD_HEADERS,
            stale_version,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), STRUCTURE_INVALID_BODY);
    }
}

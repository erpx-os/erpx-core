//! Owner-local HTTP ingress for the native Projects attachment bind.
//!
//! The router validates exact Host/Holding targets, Origin, Idempotency-Key,
//! media type, query and body bounds, then forwards only transport facts.
//! Account/session resolution, Company scope, purchase admission, the
//! serializable owner unit and the Files bind remain composition
//! responsibilities supplied through the backend trait.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde::Deserialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type ProjectAttachmentHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct ProjectAttachmentBindHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub set_id: &'a str,
    pub expected_version: i64,
}

#[derive(Clone, Debug)]
pub struct ProjectAttachmentHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl ProjectAttachmentHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, purchase and owner-unit adapter.
/// The router never mints a session, actor, Company or purchase.
pub trait ProjectAttachmentBindHttpBackend: Send + Sync {
    fn bind<'a>(
        &'a self,
        request: ProjectAttachmentBindHttpRequest<'a>,
    ) -> ProjectAttachmentHttpFuture<'a, ProjectAttachmentHttpResponse>;
}

pub struct ProjectAttachmentHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn ProjectAttachmentBindHttpBackend>,
}

struct ProjectAttachmentHttpState {
    targets: BTreeMap<(String, String), ProjectAttachmentHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Project file bind request.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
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

pub fn project_attachment_router(
    targets: Vec<ProjectAttachmentHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/project-attachments/{set_id}/bind",
            post(bind),
        )
        .with_state(Arc::new(ProjectAttachmentHttpState {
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
    state: &'a ProjectAttachmentHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProjectAttachmentHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn command_facts<'a>(
    target: &'a ProjectAttachmentHttpTarget,
    headers: &'a HeaderMap,
    key: Option<&'a str>,
) -> Result<&'a str, BusinessError> {
    let key = key.ok_or_else(|| {
        BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
    })?;
    CommandKey::new(key)?;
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BindBody {
    expected_target_version: i64,
}

async fn body(request: Request) -> Result<BindBody, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| request_invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| request_invalid())
}

async fn bind(
    State(state): State<Arc<ProjectAttachmentHttpState>>,
    Path((slug, set_id)): Path<(String, String)>,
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
        let set_id = RecordId::new(set_id).map_err(|_| request_invalid())?;
        let input = body(request).await?;
        if input.expected_target_version < 1 {
            return Err(request_invalid());
        }
        target
            .backend
            .bind(ProjectAttachmentBindHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                set_id: set_id.as_str(),
                expected_version: input.expected_target_version,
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
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    const PATH: &str = "/api/v1/holdings/acme/project-attachments/set-1/bind";
    const GOOD_HEADERS: [(&str, &str); 4] = [
        ("host", "acme.example.test"),
        ("origin", "https://acme.example.test"),
        ("idempotency-key", "bind-key-0001"),
        ("content-type", "application/json"),
    ];
    const BIND_BODY: &[u8] = br#"{"expectedTargetVersion":4}"#;
    const NOT_FOUND_BODY: &[u8] = br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const REQUEST_INVALID_BODY: &[u8] =
        br#"{"error":{"code":"PROJECTS_REQUEST_INVALID","message":"Use one unambiguous Project file bind request."}}"#;
    const ORIGIN_FORBIDDEN_BODY: &[u8] =
        br#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
    const COMMAND_KEY_REQUIRED_BODY: &[u8] =
        br#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#;
    const COMMAND_KEY_INVALID_BODY: &[u8] =
        br#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}"#;
    const SET_CHANGED_BODY: &[u8] =
        br#"{"error":{"code":"ATTACHMENT_SET_CHANGED","message":"The original file binding changed. Refresh before retrying."}}"#;

    #[derive(Clone, Copy)]
    enum FakeMode {
        Ok,
        Conflict,
    }

    struct Fake {
        mode: FakeMode,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl ProjectAttachmentBindHttpBackend for Fake {
        fn bind<'a>(
            &'a self,
            request: ProjectAttachmentBindHttpRequest<'a>,
        ) -> ProjectAttachmentHttpFuture<'a, ProjectAttachmentHttpResponse> {
            Box::pin(async move {
                if matches!(self.mode, FakeMode::Conflict) {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "ATTACHMENT_SET_CHANGED",
                        "The original file binding changed. Refresh before retrying.",
                    ));
                }
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.set_id,
                    request.expected_version,
                    request.key
                ));
                Ok(ProjectAttachmentHttpResponse {
                    data: serde_json::json!({
                        "id": "attachment-1",
                        "version": 5,
                        "status": "bound",
                    }),
                    context: serde_json::json!({"userId": "user-1"}),
                })
            })
        }
    }

    fn plain_target() -> ProjectAttachmentHttpTarget {
        ProjectAttachmentHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Fake {
                mode: FakeMode::Ok,
                seen: Arc::new(Mutex::new(Vec::new())),
            }),
        }
    }

    fn fake_state(
        mode: FakeMode,
    ) -> (
        Arc<Mutex<Vec<String>>>,
        Arc<ProjectAttachmentHttpState>,
    ) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let target = ProjectAttachmentHttpTarget {
            backend: Arc::new(Fake {
                mode,
                seen: seen.clone(),
            }),
            ..plain_target()
        };
        let mut targets = BTreeMap::new();
        targets.insert(
            (target.host.clone(), target.holding_slug.clone()),
            target,
        );
        (
            seen,
            Arc::new(ProjectAttachmentHttpState { targets }),
        )
    }

    fn request(
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Request {
        let mut builder = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body.to_vec())).unwrap()
    }

    async fn result(response: Response) -> (StatusCode, Vec<u8>) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, bytes.to_vec())
    }

    #[test]
    fn project_attachment_configuration_pins_exact_error() {
        let expected = BusinessError::invalid(
            "PROJECTS_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        );
        assert!(project_attachment_router(vec![plain_target()]).is_ok());
        assert_eq!(
            project_attachment_router(vec![plain_target(), plain_target()])
                .err()
                .unwrap(),
            expected
        );
        assert_eq!(
            project_attachment_router(vec![ProjectAttachmentHttpTarget {
                origin: "http://acme.example.test".into(),
                ..plain_target()
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            project_attachment_router(vec![ProjectAttachmentHttpTarget {
                host: String::new(),
                ..plain_target()
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            project_attachment_router(vec![ProjectAttachmentHttpTarget {
                holding_slug: String::new(),
                ..plain_target()
            }])
            .err()
            .unwrap(),
            expected
        );
    }

    #[tokio::test]
    async fn project_attachment_bind_success_pins_exact_body() {
        let (seen, state) = fake_state(FakeMode::Ok);
        let response = bind(
            State(state),
            Path(("acme".to_owned(), "set-1".to_owned())),
            request("POST", PATH, &GOOD_HEADERS, BIND_BODY),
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
        let (_, bytes) = result(response).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"id":"attachment-1","status":"bound","version":5}}"#
                as &[u8]
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test:acme:set-1:4:bind-key-0001"]
        );
    }

    #[tokio::test]
    async fn project_attachment_bind_backend_error_pins_exact_body() {
        let (_seen, state) = fake_state(FakeMode::Conflict);
        let response = bind(
            State(state),
            Path(("acme".to_owned(), "set-1".to_owned())),
            request("POST", PATH, &GOOD_HEADERS, BIND_BODY),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::CONFLICT);
        assert_eq!(bytes.as_slice(), SET_CHANGED_BODY);
    }

    #[tokio::test]
    async fn project_attachment_bind_transport_rejections_pin_exact_bodies() {
        let (seen, state) = fake_state(FakeMode::Ok);
        let slug = || Path(("acme".to_owned(), "set-1".to_owned()));

        let response = bind(
            State(state.clone()),
            Path(("other".to_owned(), "set-1".to_owned())),
            request(
                "POST",
                "/api/v1/holdings/other/project-attachments/set-1/bind",
                &GOOD_HEADERS,
                BIND_BODY,
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let query = format!("{PATH}?set=2");
        let response = bind(
            State(state.clone()),
            slug(),
            request("POST", &query, &GOOD_HEADERS, BIND_BODY),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let no_key: [(&str, &str); 3] = [
            ("host", "acme.example.test"),
            ("origin", "https://acme.example.test"),
            ("content-type", "application/json"),
        ];
        let response = bind(
            State(state.clone()),
            slug(),
            request("POST", PATH, &no_key, BIND_BODY),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), COMMAND_KEY_REQUIRED_BODY);

        let short_key: [(&str, &str); 4] = [
            ("host", "acme.example.test"),
            ("origin", "https://acme.example.test"),
            ("idempotency-key", "short"),
            ("content-type", "application/json"),
        ];
        let response = bind(
            State(state.clone()),
            slug(),
            request("POST", PATH, &short_key, BIND_BODY),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), COMMAND_KEY_INVALID_BODY);

        let wrong_origin: [(&str, &str); 4] = [
            ("host", "acme.example.test"),
            ("origin", "https://other.example.test"),
            ("idempotency-key", "bind-key-0001"),
            ("content-type", "application/json"),
        ];
        let response = bind(
            State(state.clone()),
            slug(),
            request("POST", PATH, &wrong_origin, BIND_BODY),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_FORBIDDEN_BODY);

        let wrong_content_type: [(&str, &str); 4] = [
            ("host", "acme.example.test"),
            ("origin", "https://acme.example.test"),
            ("idempotency-key", "bind-key-0001"),
            ("content-type", "text/plain"),
        ];
        let response = bind(
            State(state.clone()),
            slug(),
            request("POST", PATH, &wrong_content_type, BIND_BODY),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        for body in [
            br#"{"expectedTargetVersion":4,"linkIds":["link-1"]}"#.as_slice(),
            br#"{"expectedTargetVersion":0}"#.as_slice(),
            br#"{"expectedTargetVersion":4"#.as_slice(),
        ] {
            let response = bind(
                State(state.clone()),
                slug(),
                request("POST", PATH, &GOOD_HEADERS, body),
            )
            .await;
            let (code, bytes) = result(response).await;
            assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);
        }

        let mut padded = BIND_BODY.to_vec();
        padded.extend(std::iter::repeat_n(b' ', BODY_LIMIT));
        let response = bind(
            State(state.clone()),
            slug(),
            request("POST", PATH, &GOOD_HEADERS, &padded),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let response = bind(
            State(state.clone()),
            Path(("acme".to_owned(), String::new())),
            request("POST", PATH, &GOOD_HEADERS, BIND_BODY),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        assert!(seen.lock().unwrap().is_empty());
    }
}

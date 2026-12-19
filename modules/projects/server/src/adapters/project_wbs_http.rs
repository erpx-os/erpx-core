//! Owner-local HTTP ingress for the native Projects detail and WBS read.
//!
//! Transport facts only: registered Host/Holding target, project identity,
//! bounded private JSON and business-error mapping. Normal Account session
//! resolution, current Company scope, purchase admission and the serializable
//! owner read remain composition responsibilities supplied through the backend
//! trait.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type ProjectWbsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct ProjectWbsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub project_id: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct ProjectWbsHttpResponse {
    /// Owner read data. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl ProjectWbsHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, purchase and owner-unit adapter.
/// The router never mints a session, actor, Company project membership or
/// purchase.
pub trait ProjectWbsHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: ProjectWbsHttpRequest<'a>,
    ) -> ProjectWbsHttpFuture<'a, ProjectWbsHttpResponse>;
}

pub struct ProjectWbsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn ProjectWbsHttpBackend>,
}

struct ProjectWbsHttpState {
    targets: BTreeMap<(String, String), ProjectWbsHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Projects work-structure request.",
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

pub fn projects_router(targets: Vec<ProjectWbsHttpTarget>) -> Result<Router, BusinessError> {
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
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/wbs",
            get(read_wbs),
        )
        .with_state(Arc::new(ProjectWbsHttpState {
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
    state: &'a ProjectWbsHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProjectWbsHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn read_wbs(
    State(state): State<Arc<ProjectWbsHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        let project_id = RecordId::new(project_id).map_err(|_| request_invalid())?;
        target
            .backend
            .read(ProjectWbsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                project_id: project_id.as_str(),
                headers: request.headers(),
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
    use erpx_platform_runtime_server::public::http_support::{body::Body, body::to_bytes};
    use std::sync::Mutex;

    const WBS_URI: &str = "/api/v1/holdings/acme/projects/project-1/wbs";
    const GOOD_HEADERS: [(&str, &str); 1] = [("host", "acme.jesadakorn.com")];
    const NOT_FOUND_BODY: &[u8] = br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const REQUEST_INVALID_BODY: &[u8] = br#"{"error":{"code":"PROJECTS_REQUEST_INVALID","message":"Use one unambiguous Projects work-structure request."}}"#;

    #[derive(Clone, Copy)]
    enum FakeMode {
        Ok,
        Conflict,
    }

    struct Fake {
        mode: FakeMode,
        seen: Arc<Mutex<Vec<(String, String, String)>>>,
    }

    impl ProjectWbsHttpBackend for Fake {
        fn read<'a>(
            &'a self,
            request: ProjectWbsHttpRequest<'a>,
        ) -> ProjectWbsHttpFuture<'a, ProjectWbsHttpResponse> {
            self.seen.lock().unwrap().push((
                request.host.to_owned(),
                request.holding_slug.to_owned(),
                request.project_id.to_owned(),
            ));
            Box::pin(async move {
                match self.mode {
                    FakeMode::Ok => Ok(ProjectWbsHttpResponse {
                        data: serde_json::json!({
                            "project": {"id": request.project_id},
                            "milestones": []
                        }),
                        context: serde_json::json!({"userId": "user-1"}),
                    }),
                    FakeMode::Conflict => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "PROJECT_WBS_CHANGED",
                        "Synthetic changed project structure.",
                    )),
                }
            })
        }
    }

    fn target() -> ProjectWbsHttpTarget {
        ProjectWbsHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Fake {
                mode: FakeMode::Ok,
                seen: Arc::new(Mutex::new(Vec::new())),
            }) as Arc<dyn ProjectWbsHttpBackend>,
        }
    }

    fn fake_state(
        mode: FakeMode,
    ) -> (
        Arc<Mutex<Vec<(String, String, String)>>>,
        Arc<ProjectWbsHttpState>,
    ) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let target = ProjectWbsHttpTarget {
            backend: Arc::new(Fake {
                mode,
                seen: seen.clone(),
            }) as Arc<dyn ProjectWbsHttpBackend>,
            ..target()
        };
        let mut targets = BTreeMap::new();
        targets.insert((target.host.clone(), target.holding_slug.clone()), target);
        (seen, Arc::new(ProjectWbsHttpState { targets }))
    }

    fn get_request(uri: &str, headers: &[(&str, &str)]) -> Request {
        let mut builder = Request::builder().method("GET").uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::empty()).unwrap()
    }

    async fn call(
        state: Arc<ProjectWbsHttpState>,
        slug: &str,
        project_id: &str,
        uri: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, Vec<u8>) {
        let response = read_wbs(
            State(state),
            Path((slug.to_owned(), project_id.to_owned())),
            get_request(uri, headers),
        )
        .await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, bytes.to_vec())
    }

    #[test]
    fn wbs_configuration_pins_exact_error() {
        let expected = BusinessError::invalid(
            "PROJECTS_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        );
        assert_eq!(
            projects_router(vec![target(), target()]).err().unwrap(),
            expected
        );
        assert_eq!(
            projects_router(vec![ProjectWbsHttpTarget {
                host: String::new(),
                ..target()
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            projects_router(vec![ProjectWbsHttpTarget {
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
    async fn wbs_success_pins_exact_body_and_headers() {
        let (seen, state) = fake_state(FakeMode::Ok);
        let response = read_wbs(
            State(state),
            Path(("acme".to_owned(), "project-1".to_owned())),
            get_request(WBS_URI, &GOOD_HEADERS),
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
                "data": {"project": {"id": "project-1"}, "milestones": []},
                "context": {"userId": "user-1"}
            })
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [(
                "acme.jesadakorn.com".to_owned(),
                "acme".to_owned(),
                "project-1".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn wbs_backend_error_pins_exact_body() {
        let (_seen, state) = fake_state(FakeMode::Conflict);
        let (status, bytes) = call(state, "acme", "project-1", WBS_URI, &GOOD_HEADERS).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            bytes.as_slice(),
            br#"{"error":{"code":"PROJECT_WBS_CHANGED","message":"Synthetic changed project structure."}}"#
                as &[u8]
        );
    }

    #[tokio::test]
    async fn wbs_transport_rejections_pin_exact_bodies() {
        let (_seen, state) = fake_state(FakeMode::Ok);
        let (status, bytes) = call(
            state.clone(),
            "other",
            "project-1",
            "/api/v1/holdings/other/projects/project-1/wbs",
            &GOOD_HEADERS,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let (status, bytes) = call(state.clone(), "acme", "project-1", WBS_URI, &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            "/api/v1/holdings/acme/projects/project-1/wbs?view=all",
            &GOOD_HEADERS,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let duplicate_host: [(&str, &str); 2] = [
            ("host", "acme.jesadakorn.com"),
            ("host", "other.jesadakorn.com"),
        ];
        let (status, bytes) =
            call(state.clone(), "acme", "project-1", WBS_URI, &duplicate_host).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let (seen, state) = fake_state(FakeMode::Ok);
        let (status, bytes) = call(state, "acme", "bad\u{1}id", WBS_URI, &GOOD_HEADERS).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);
        assert!(seen.lock().unwrap().is_empty());

        let long_id = "a".repeat(201);
        let (_seen, state) = fake_state(FakeMode::Ok);
        let (status, bytes) = call(state, "acme", &long_id, WBS_URI, &GOOD_HEADERS).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);
    }
}

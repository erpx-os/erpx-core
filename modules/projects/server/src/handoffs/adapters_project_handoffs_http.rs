//! Owner-local HTTP ingress for the native Projects handoff-view read.
//!
//! Transport facts only: exact Host/Holding target, bounded Company and user
//! context headers, project identity and query rejection. Account/session
//! resolution, purchase admission, the cost capability and the same-person
//! predicate are composition responsibilities supplied through the backend
//! trait. No TypeScript prepares or executes the owner SQL.

use crate::handoffs::application_project_handoffs::HandoffViewActor;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");

pub type HandoffViewHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct HandoffViewHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub company: &'a str,
    pub user: &'a str,
    pub project_id: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct HandoffViewHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl HandoffViewHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait HandoffViewHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        actor: &'a HandoffViewActor,
        request: HandoffViewHttpRequest<'a>,
    ) -> HandoffViewHttpFuture<'a, HandoffViewHttpResponse>;
}

pub struct HandoffViewHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub actor: HandoffViewActor,
    pub backend: Arc<dyn HandoffViewHttpBackend>,
}

struct HandoffViewHttpState {
    targets: BTreeMap<(String, String), HandoffViewHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Projects handoff request.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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

pub fn handoff_views_router(
    targets: Vec<HandoffViewHttpTarget>,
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
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/handoffs",
            get(read_views),
        )
        .with_state(Arc::new(HandoffViewHttpState {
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

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn required_context(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique_header(headers, name)?
        .filter(|value| RecordId::new(*value).is_ok())
        .ok_or_else(request_invalid)?;
    Ok(value.to_owned())
}

fn target<'a>(
    state: &'a HandoffViewHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a HandoffViewHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn read_views(
    State(state): State<Arc<HandoffViewHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        let company = required_context(request.headers(), CONTEXT_COMPANY)?;
        let user = required_context(request.headers(), CONTEXT_USER)?;
        let project_id = RecordId::new(project_id).map_err(|_| request_invalid())?;
        target
            .backend
            .read(
                &target.actor,
                HandoffViewHttpRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    company: &company,
                    user: &user,
                    project_id: project_id.as_str(),
                    headers: request.headers(),
                },
            )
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

    const HANDOFFS_URI: &str = "/api/v1/holdings/acme/projects/project-1/handoffs";
    const GOOD_HEADERS: [(&str, &str); 3] = [
        ("host", "acme.jesadakorn.com"),
        ("x-erpx-context-company", "company-1"),
        ("x-erpx-context-user", "user-1"),
    ];
    const NOT_FOUND_BODY: &[u8] = br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const REQUEST_INVALID_BODY: &[u8] = br#"{"error":{"code":"PROJECTS_REQUEST_INVALID","message":"Use one unambiguous Projects handoff request."}}"#;

    #[derive(Clone, Copy)]
    enum FakeMode {
        Ok,
        Conflict,
    }

    struct Fake {
        mode: FakeMode,
        seen: Arc<Mutex<Vec<(String, String, String, String, String)>>>,
    }

    impl HandoffViewHttpBackend for Fake {
        fn read<'a>(
            &'a self,
            _: &'a HandoffViewActor,
            request: HandoffViewHttpRequest<'a>,
        ) -> HandoffViewHttpFuture<'a, HandoffViewHttpResponse> {
            self.seen.lock().unwrap().push((
                request.host.to_owned(),
                request.holding_slug.to_owned(),
                request.company.to_owned(),
                request.user.to_owned(),
                request.project_id.to_owned(),
            ));
            Box::pin(async move {
                match self.mode {
                    FakeMode::Ok => Ok(HandoffViewHttpResponse {
                        data: serde_json::json!([{"id": "handoff-1"}]),
                        context: serde_json::json!({
                            "companyId": "company-1",
                            "userId": "user-1"
                        }),
                    }),
                    FakeMode::Conflict => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "PROJECT_HANDOFF_CHANGED",
                        "Synthetic changed handoff.",
                    )),
                }
            })
        }
    }

    fn target_with(backend: Arc<dyn HandoffViewHttpBackend>) -> HandoffViewHttpTarget {
        HandoffViewHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            actor: HandoffViewActor {
                can_read_costs: false,
                same_person: Arc::new(|_| false),
            },
            backend,
        }
    }

    fn fake_state(
        mode: FakeMode,
    ) -> (
        Arc<Mutex<Vec<(String, String, String, String, String)>>>,
        Arc<HandoffViewHttpState>,
    ) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let target = target_with(Arc::new(Fake {
            mode,
            seen: seen.clone(),
        }));
        let mut targets = BTreeMap::new();
        targets.insert(
            (target.host.clone(), target.holding_slug.clone()),
            target,
        );
        (seen, Arc::new(HandoffViewHttpState { targets }))
    }

    fn target() -> HandoffViewHttpTarget {
        target_with(Arc::new(Fake {
            mode: FakeMode::Ok,
            seen: Arc::new(Mutex::new(Vec::new())),
        }))
    }

    fn get_request(uri: &str, headers: &[(&str, &str)]) -> Request {
        let mut builder = Request::builder().method("GET").uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::empty()).unwrap()
    }

    async fn call(
        state: Arc<HandoffViewHttpState>,
        slug: &str,
        project_id: &str,
        uri: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, Vec<u8>) {
        let response = read_views(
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
    fn configuration_pins_exact_error() {
        let expected = BusinessError::invalid(
            "PROJECTS_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        );
        assert_eq!(
            handoff_views_router(vec![target(), target()]).err().unwrap(),
            expected
        );
        assert_eq!(
            handoff_views_router(vec![HandoffViewHttpTarget {
                host: String::new(),
                ..target()
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            handoff_views_router(vec![HandoffViewHttpTarget {
                holding_slug: String::new(),
                ..target()
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            handoff_views_router(vec![HandoffViewHttpTarget {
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
    async fn handoff_views_success_pins_exact_body_and_headers() {
        let (seen, state) = fake_state(FakeMode::Ok);
        let response = read_views(
            State(state),
            Path(("acme".to_owned(), "project-1".to_owned())),
            get_request(HANDOFFS_URI, &GOOD_HEADERS),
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
            &bytes[..],
            br#"{"context":{"companyId":"company-1","userId":"user-1"},"data":[{"id":"handoff-1"}]}"#
                as &[u8]
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [(
                "acme.jesadakorn.com".to_owned(),
                "acme".to_owned(),
                "company-1".to_owned(),
                "user-1".to_owned(),
                "project-1".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn handoff_views_backend_error_pins_exact_body() {
        let (_seen, state) = fake_state(FakeMode::Conflict);
        let (status, bytes) =
            call(state, "acme", "project-1", HANDOFFS_URI, &GOOD_HEADERS).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            bytes.as_slice(),
            br#"{"error":{"code":"PROJECT_HANDOFF_CHANGED","message":"Synthetic changed handoff."}}"#
                as &[u8]
        );
    }

    #[tokio::test]
    async fn handoff_views_transport_rejections_pin_exact_bodies() {
        let (_seen, state) = fake_state(FakeMode::Ok);
        let (status, bytes) = call(
            state.clone(),
            "other",
            "project-1",
            "/api/v1/holdings/other/projects/project-1/handoffs",
            &GOOD_HEADERS,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let no_host: [(&str, &str); 2] = [
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
        ];
        let (status, bytes) = call(state.clone(), "acme", "project-1", HANDOFFS_URI, &no_host).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let (status, bytes) = call(
            state.clone(),
            "acme",
            "project-1",
            "/api/v1/holdings/acme/projects/project-1/handoffs?view=all",
            &GOOD_HEADERS,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let duplicate_host: [(&str, &str); 4] = [
            ("host", "acme.jesadakorn.com"),
            ("host", "other.jesadakorn.com"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
        ];
        let (status, bytes) =
            call(state.clone(), "acme", "project-1", HANDOFFS_URI, &duplicate_host).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let no_company: [(&str, &str); 2] = [
            ("host", "acme.jesadakorn.com"),
            ("x-erpx-context-user", "user-1"),
        ];
        let (status, bytes) =
            call(state.clone(), "acme", "project-1", HANDOFFS_URI, &no_company).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let no_user: [(&str, &str); 2] = [
            ("host", "acme.jesadakorn.com"),
            ("x-erpx-context-company", "company-1"),
        ];
        let (status, bytes) =
            call(state.clone(), "acme", "project-1", HANDOFFS_URI, &no_user).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let duplicate_company: [(&str, &str); 4] = [
            ("host", "acme.jesadakorn.com"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-company", "company-2"),
            ("x-erpx-context-user", "user-1"),
        ];
        let (status, bytes) =
            call(state.clone(), "acme", "project-1", HANDOFFS_URI, &duplicate_company).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let (seen, state) = fake_state(FakeMode::Ok);
        let (status, bytes) =
            call(state, "acme", "bad\u{1}id", HANDOFFS_URI, &GOOD_HEADERS).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);
        assert!(seen.lock().unwrap().is_empty());

        let long_id = "a".repeat(201);
        let (_seen, state) = fake_state(FakeMode::Ok);
        let (status, bytes) = call(state, "acme", &long_id, HANDOFFS_URI, &GOOD_HEADERS).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);
    }
}

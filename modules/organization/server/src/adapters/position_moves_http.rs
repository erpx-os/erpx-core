//! Owner-local HTTP ingress for native position-move commands.
//!
//! Transport facts only: registered Host/Holding targets, exact origin,
//! Idempotency-Key, bounded JSON input and business-error mapping. The normal
//! Account session, current Holding authority and serializable owner unit are
//! supplied by the composition backend through `PositionMoveHttpBackend`.
use crate::domain::position_moves::PositionMoveInput;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, get, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type PositionMoveHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

pub struct PositionMoveListHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub move_id: Option<&'a str>,
}

pub struct PositionMovePreviewHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub input: &'a PositionMoveInput,
}

pub struct PositionMoveSubmitHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub input: &'a PositionMoveInput,
    pub preview_token: &'a str,
    pub expires_at: i64,
}

pub struct CancelPositionMoveHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub move_id: &'a str,
    pub expected_version: i64,
}

/// Composition-owned Account session, current IAM authority and Company unit.
pub trait PositionMoveHttpBackend: Send + Sync {
    fn list<'a>(&'a self, request: PositionMoveListHttpRequest<'a>) -> PositionMoveHttpFuture<'a>;

    fn preview<'a>(
        &'a self,
        request: PositionMovePreviewHttpRequest<'a>,
    ) -> PositionMoveHttpFuture<'a>;

    fn submit<'a>(
        &'a self,
        request: PositionMoveSubmitHttpRequest<'a>,
    ) -> PositionMoveHttpFuture<'a>;

    fn cancel<'a>(
        &'a self,
        request: CancelPositionMoveHttpRequest<'a>,
    ) -> PositionMoveHttpFuture<'a>;
}

pub struct PositionMoveHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn PositionMoveHttpBackend>,
}

pub struct PositionMoveHttpState {
    targets: BTreeMap<(String, String), PositionMoveHttpTarget>,
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Provide a complete position move request.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POSITION_MOVE_SOURCE_INVALID",
        "The position-move command reply was invalid.",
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
                (1..=5).contains(&port.len()) && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

fn identifier(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn secured(mut response: Response) -> Response {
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

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

fn parse_body(value: &[u8]) -> Result<Value, BusinessError> {
    if value.len() > BODY_LIMIT {
        return Err(request_invalid());
    }
    serde_json::from_slice(value).map_err(|_| request_invalid())
}

impl PositionMoveHttpState {
    pub fn new(
        targets: Vec<PositionMoveHttpTarget>,
    ) -> Result<PositionMoveHttpState, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.host.chars().count() > 253
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "ORGANIZATION_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<(&'a PositionMoveHttpTarget, &'a str), BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok((target, host))
    }

    fn content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
        let content_type = unique_header(headers, "content-type")?
            .ok_or_else(request_invalid)?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        Ok(())
    }

    fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        CommandKey::new(key)
    }

    pub async fn list(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        move_id: Option<&str>,
    ) -> Response {
        let result = async {
            let (target, host) = self.target(headers, holding_slug)?;
            if move_id.is_some_and(|id| !identifier(id)) {
                return Err(request_invalid());
            }
            let value = target
                .backend
                .list(PositionMoveListHttpRequest {
                    host,
                    holding_slug: &target.holding_slug,
                    headers,
                    move_id,
                })
                .await?;
            if !value.is_array() && !value.is_object() {
                return Err(source_invalid());
            }
            Ok::<_, BusinessError>(json_response(StatusCode::OK, json!({"data": value})))
        }
        .await;
        match result {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    pub async fn preview(&self, headers: &HeaderMap, holding_slug: &str, body: &[u8]) -> Response {
        let result = async {
            let (target, host) = self.target(headers, holding_slug)?;
            Self::content_type(headers)?;
            if unique_header(headers, "idempotency-key")?.is_some() {
                return Err(request_invalid());
            }
            let input = PositionMoveInput::parse(&parse_body(body)?)?;
            let value = target
                .backend
                .preview(PositionMovePreviewHttpRequest {
                    host,
                    holding_slug: &target.holding_slug,
                    headers,
                    input: &input,
                })
                .await?;
            if !value.is_object() {
                return Err(source_invalid());
            }
            Ok::<_, BusinessError>(json_response(StatusCode::OK, json!({"data": value})))
        }
        .await;
        match result {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    pub async fn submit(&self, headers: &HeaderMap, holding_slug: &str, body: &[u8]) -> Response {
        let result = async {
            let (target, host) = self.target(headers, holding_slug)?;
            Self::content_type(headers)?;
            let key = Self::command_key(headers)?;
            let value = parse_body(body)?;
            let preview_token = value
                .get("previewToken")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(request_invalid)?
                .to_owned();
            let expires_at = value
                .get("expiresAt")
                .and_then(Value::as_i64)
                .filter(|value| *value > 0)
                .ok_or_else(request_invalid)?;
            let input = PositionMoveInput::parse(&value)?;
            let value = target
                .backend
                .submit(PositionMoveSubmitHttpRequest {
                    host,
                    holding_slug: &target.holding_slug,
                    headers,
                    key: key.as_str(),
                    input: &input,
                    preview_token: &preview_token,
                    expires_at,
                })
                .await?;
            if !value.is_object() {
                return Err(source_invalid());
            }
            Ok::<_, BusinessError>(json_response(StatusCode::OK, json!({"data": value})))
        }
        .await;
        match result {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    pub async fn cancel(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        move_id: &str,
        body: &[u8],
    ) -> Response {
        let result = async {
            let (target, host) = self.target(headers, holding_slug)?;
            Self::content_type(headers)?;
            let key = Self::command_key(headers)?;
            if !identifier(move_id) {
                return Err(request_invalid());
            }
            let value = parse_body(body)?;
            let expected_version = value
                .get("expectedVersion")
                .and_then(Value::as_i64)
                .filter(|value| *value > 0)
                .ok_or_else(request_invalid)?;
            let value = target
                .backend
                .cancel(CancelPositionMoveHttpRequest {
                    host,
                    holding_slug: &target.holding_slug,
                    headers,
                    key: key.as_str(),
                    move_id,
                    expected_version,
                })
                .await?;
            if !value.is_object() {
                return Err(source_invalid());
            }
            Ok::<_, BusinessError>(json_response(StatusCode::OK, json!({"data": value})))
        }
        .await;
        match result {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }
}

/// Router is mounted by the composition root after it implements the backend
/// with the normal Account session, current IAM authority and owner unit.
pub fn position_moves_router(
    targets: Vec<PositionMoveHttpTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/position-moves",
            get(list_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/position-moves/preview",
            post(preview_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/position-moves/submit",
            post(submit_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/position-moves/{move_id}",
            get(list_one_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/position-moves/{move_id}/cancel",
            post(cancel_handler),
        )
        .with_state(Arc::new(PositionMoveHttpState::new(targets)?)))
}

async fn read_body(request: Request) -> Result<Vec<u8>, BusinessError> {
    to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map(|body| body.to_vec())
        .map_err(|_| request_invalid())
}

async fn list_handler(
    State(state): State<Arc<PositionMoveHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    state.list(request.headers(), &holding_slug, None).await
}

async fn list_one_handler(
    State(state): State<Arc<PositionMoveHttpState>>,
    Path((holding_slug, move_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    state
        .list(request.headers(), &holding_slug, Some(&move_id))
        .await
}

async fn preview_handler(
    State(state): State<Arc<PositionMoveHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let body = match read_body(request).await {
        Ok(body) => body,
        Err(error) => return error_response(error),
    };
    state.preview(&headers, &holding_slug, &body).await
}

async fn submit_handler(
    State(state): State<Arc<PositionMoveHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let body = match read_body(request).await {
        Ok(body) => body,
        Err(error) => return error_response(error),
    };
    state.submit(&headers, &holding_slug, &body).await
}

async fn cancel_handler(
    State(state): State<Arc<PositionMoveHttpState>>,
    Path((holding_slug, move_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let body = match read_body(request).await {
        Ok(body) => body,
        Err(error) => return error_response(error),
    };
    state.cancel(&headers, &holding_slug, &move_id, &body).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const INPUT: &str = r#"{"positionId":"position-2","expectedVersion":3,"targetKind":"level","targetId":"level-3","effectiveAt":1800003600000,"reason":"Promote the reviewed position","managerAssignments":[]}"#;
    const VALIDATION: &str = r#"{"error":{"code":"VALIDATION_FAILED","message":"Provide a complete position move request."}}"#;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl PositionMoveHttpBackend for Probe {
        fn list<'a>(
            &'a self,
            request: PositionMoveListHttpRequest<'a>,
        ) -> PositionMoveHttpFuture<'a> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("list:{:?}", request.move_id));
                Ok(json!([{"id": "position-move-key", "status": "scheduled"}]))
            })
        }

        fn preview<'a>(
            &'a self,
            request: PositionMovePreviewHttpRequest<'a>,
        ) -> PositionMoveHttpFuture<'a> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("preview:{}", request.input.position_id));
                Ok(json!({"ready": true, "previewToken": "preview-token", "expiresAt": 2000}))
            })
        }

        fn submit<'a>(
            &'a self,
            request: PositionMoveSubmitHttpRequest<'a>,
        ) -> PositionMoveHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "submit:{}:{}:{}:{}",
                    request.key, request.input.position_id, request.preview_token, request.expires_at
                ));
                Ok(json!({"id": "position-move-key", "version": 1, "status": "scheduled", "effectiveAt": 1800003600000_i64}))
            })
        }

        fn cancel<'a>(
            &'a self,
            request: CancelPositionMoveHttpRequest<'a>,
        ) -> PositionMoveHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "cancel:{}:{}:{}",
                    request.key, request.move_id, request.expected_version
                ));
                Ok(json!({"id": "position-move-key", "version": 2, "status": "cancelled"}))
            })
        }
    }

    struct Failing;

    impl PositionMoveHttpBackend for Failing {
        fn list<'a>(&'a self, _: PositionMoveListHttpRequest<'a>) -> PositionMoveHttpFuture<'a> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Conflict,
                    "POSITION_MOVE_CHANGED",
                    "The reviewed organization changed. Preview the entire move again.",
                ))
            })
        }

        fn preview<'a>(
            &'a self,
            _: PositionMovePreviewHttpRequest<'a>,
        ) -> PositionMoveHttpFuture<'a> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Conflict,
                    "POSITION_MOVE_CHANGED",
                    "The reviewed organization changed. Preview the entire move again.",
                ))
            })
        }

        fn submit<'a>(
            &'a self,
            _: PositionMoveSubmitHttpRequest<'a>,
        ) -> PositionMoveHttpFuture<'a> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Conflict,
                    "POSITION_MOVE_CHANGED",
                    "The reviewed organization changed. Preview the entire move again.",
                ))
            })
        }

        fn cancel<'a>(
            &'a self,
            _: CancelPositionMoveHttpRequest<'a>,
        ) -> PositionMoveHttpFuture<'a> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Conflict,
                    "POSITION_MOVE_CHANGED",
                    "The reviewed organization changed. Preview the entire move again.",
                ))
            })
        }
    }

    fn target(backend: Arc<dyn PositionMoveHttpBackend>) -> PositionMoveHttpTarget {
        PositionMoveHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_https_holdings() {
        let backend: Arc<dyn PositionMoveHttpBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        assert!(position_moves_router(vec![target(backend.clone())]).is_ok());
        assert!(position_moves_router(vec![target(backend.clone()), target(backend.clone())]).is_err());
        assert!(
            position_moves_router(vec![PositionMoveHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target(backend.clone())
            }])
            .is_err()
        );
        assert!(
            position_moves_router(vec![PositionMoveHttpTarget {
                holding_slug: "Acme".into(),
                ..target(backend)
            }])
            .is_err()
        );
    }

    async fn start(
        backend: Arc<dyn PositionMoveHttpBackend>,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = position_moves_router(vec![target(backend)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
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
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (status, head.to_lowercase(), body.to_owned())
    }

    fn post(path: &str, body: &str, key: Option<&str>) -> String {
        let key_header = key.map_or(String::new(), |value| format!("Idempotency-Key: {value}\r\n"));
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\n{key_header}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn actual_router_pins_success_envelopes_and_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = start(Arc::new(Probe { seen: seen.clone() })).await;
        let base = "/api/v1/holdings/acme/people/organization/position-moves";

        let (status, head, body) = http(
            addr,
            format!("GET {base} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(status, 200);
        assert!(head.contains("content-type: application/json"));
        assert!(head.contains("cache-control: private, no-store"));
        assert_eq!(body, r#"{"data":[{"id":"position-move-key","status":"scheduled"}]}"#);

        let (status, _, body) = http(
            addr,
            format!("GET {base}/position-move-key HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, r#"{"data":[{"id":"position-move-key","status":"scheduled"}]}"#);

        let (status, _, body) = http(addr, post(&format!("{base}/preview"), INPUT, None)).await;
        assert_eq!(status, 200);
        assert_eq!(body, r#"{"data":{"expiresAt":2000,"previewToken":"preview-token","ready":true}}"#);

        let submit_body = INPUT.replacen('}', r#","previewToken":"preview-token","expiresAt":2000}"#, 1);
        let (status, _, body) = http(
            addr,
            post(&format!("{base}/submit"), &submit_body, Some("organization-key-0001")),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            r#"{"data":{"effectiveAt":1800003600000,"id":"position-move-key","status":"scheduled","version":1}}"#
        );

        let (status, _, body) = http(
            addr,
            post(
                &format!("{base}/position-move-key/cancel"),
                r#"{"expectedVersion":1}"#,
                Some("organization-key-0002"),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, r#"{"data":{"id":"position-move-key","status":"cancelled","version":2}}"#);

        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &[
                "list:None".to_owned(),
                "list:Some(\"position-move-key\")".to_owned(),
                "preview:position-2".to_owned(),
                "submit:organization-key-0001:position-2:preview-token:2000".to_owned(),
                "cancel:organization-key-0002:position-move-key:1".to_owned(),
            ]
        );
        server.abort();
    }

    #[tokio::test]
    async fn actual_router_pins_exact_error_bytes() {
        let (addr, server) = start(Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
        }))
        .await;
        let base = "/api/v1/holdings/acme/people/organization/position-moves";

        let (status, _, body) = http(
            addr,
            format!("GET {base} HTTP/1.1\r\nHost: unknown.example.test\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#);

        let forbidden = post(&format!("{base}/submit"), INPUT, Some("organization-key-0001"))
            .replace("https://acme.example.test", "https://other.example.test");
        let (status, _, body) = http(addr, forbidden).await;
        assert_eq!(status, 403);
        assert_eq!(body, r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#);

        let (status, _, body) = http(
            addr,
            post(&format!("{base}/preview"), INPUT, Some("organization-key-0001")),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body, VALIDATION);

        let (status, _, body) = http(addr, post(&format!("{base}/submit"), INPUT, None)).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}"#
        );

        let (status, _, body) = http(
            addr,
            post(&format!("{base}/submit"), INPUT, Some("organization-key-0001")),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body, VALIDATION);

        let (status, _, body) = http(
            addr,
            post(
                &format!("{base}/position-move-key/cancel"),
                r#"{"expectedVersion":0}"#,
                Some("organization-key-0002"),
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body, VALIDATION);

        let (status, _, body) = http(addr, post(&format!("{base}/preview"), "{", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body, VALIDATION);

        let wrong_type = post(&format!("{base}/submit"), INPUT, Some("organization-key-0001"))
            .replace("application/json", "text/plain");
        let (status, _, body) = http(addr, wrong_type).await;
        assert_eq!(status, 422);
        assert_eq!(body, VALIDATION);
        server.abort();
    }

    #[tokio::test]
    async fn actual_router_maps_backend_conflict_exactly() {
        let (addr, server) = start(Arc::new(Failing)).await;
        let (status, _, body) = http(
            addr,
            post(
                "/api/v1/holdings/acme/people/organization/position-moves/preview",
                INPUT,
                None,
            ),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            r#"{"error":{"code":"POSITION_MOVE_CHANGED","message":"The reviewed organization changed. Preview the entire move again."}}"#
        );
        server.abort();
    }
}

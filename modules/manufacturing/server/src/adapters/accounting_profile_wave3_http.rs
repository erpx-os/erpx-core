//! Owner-local HTTP ingress for the native Manufacturing accounting-profile
//! command (wave 3). Transport facts only: exact registered Host/Holding,
//! exact browser Origin for mutations, one Idempotency-Key, bounded JSON and
//! business-error mapping. Session, scope, the serializable transaction and
//! the owner repository are composition responsibilities behind
//! [`ProfileHttpBackend`]; this router never executes SQL.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type ProfileHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Typed command kind. Only the write side lives on this native route.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProfileHttpKind {
    Create,
    Review { profile_id: String },
}

impl ProfileHttpKind {
    pub fn is_mutation(&self) -> bool {
        true
    }
}

pub struct ProfileHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: ProfileHttpKind,
    pub body: &'a serde_json::Value,
    pub key: Option<&'a CommandKey>,
}

#[derive(Clone, Debug)]
pub struct ProfileHttpResponse {
    pub data: serde_json::Value,
}

impl ProfileHttpResponse {
    pub fn value(self) -> serde_json::Value {
        self.data
    }
}

pub trait ProfileHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: ProfileHttpRequest<'a>,
    ) -> ProfileHttpFuture<'a, ProfileHttpResponse>;
}

pub struct ProfileHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn ProfileHttpBackend>,
}

struct ProfileHttpState {
    targets: BTreeMap<(String, String), ProfileHttpTarget>,
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ACCOUNTING_REQUEST_INVALID",
        "Use one bounded accounting profile command.",
    )
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ACCOUNTING_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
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

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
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

fn bounded(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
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
    state: &'a ProfileHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProfileHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

pub fn accounting_profile_wave3_http_router(
    targets: Vec<ProfileHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/manufacturing/accounting-profile",
            post(create),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/manufacturing/accounting-profile/{profile_id}",
            post(review),
        )
        .with_state(Arc::new(ProfileHttpState {
            targets: configured,
        })))
}

fn mutation_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    unique_header(headers, KEY_HEADER)?
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })
        .and_then(CommandKey::new)
}

async fn bounded_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    if request.uri().query().is_some() {
        return Err(malformed());
    }
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    let body: serde_json::Value = serde_json::from_slice(&body).map_err(|_| malformed())?;
    if !body.is_object() {
        return Err(malformed());
    }
    Ok(body)
}

async fn create(
    State(state): State<Arc<ProfileHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    dispatch(&state, &slug, request, ProfileHttpKind::Create).await
}

async fn review(
    State(state): State<Arc<ProfileHttpState>>,
    Path((slug, profile_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    if !valid_id(&profile_id) {
        return error_response(malformed());
    }
    dispatch(
        &state,
        &slug,
        request,
        ProfileHttpKind::Review { profile_id },
    )
    .await
}

async fn dispatch(
    state: &ProfileHttpState,
    slug: &str,
    request: Request,
    kind: ProfileHttpKind,
) -> Response {
    let result = async move {
        let target = target(state, request.headers(), slug)?;
        let origin = unique_header(request.headers(), ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let key = mutation_key(request.headers())?;
        let headers = request.headers().clone();
        let body = bounded_body(request).await?;
        target
            .backend
            .command(ProfileHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
                body: &body,
                key: Some(&key),
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.value()})),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
    }
    impl Probe {
        fn ok(seen: Arc<Mutex<Vec<String>>>) -> Arc<dyn ProfileHttpBackend> {
            Arc::new(Self { seen, fail: None })
        }
        fn failing(
            error: BusinessError,
            seen: Arc<Mutex<Vec<String>>>,
        ) -> Arc<dyn ProfileHttpBackend> {
            Arc::new(Self {
                seen,
                fail: Some(error),
            })
        }
    }
    impl ProfileHttpBackend for Probe {
        fn command<'a>(
            &'a self,
            request: ProfileHttpRequest<'a>,
        ) -> ProfileHttpFuture<'a, ProfileHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{:?}",
                    request.key.map(CommandKey::as_str).unwrap_or("-"),
                    request.kind
                ));
                if let Some(error) = &self.fail {
                    return Err(BusinessError::new(error.kind, error.code, error.message));
                }
                Ok(ProfileHttpResponse {
                    data: serde_json::json!({"id":"profile-1","status":"draft","version":1}),
                })
            })
        }
    }

    fn header_value(response: &Response, name: &str) -> Option<String> {
        response
            .headers()
            .get(name)
            .map(|value| value.to_str().unwrap().to_owned())
    }

    const MALFORMED_BODY: &str = "{\"error\":{\"code\":\"MANUFACTURING_ACCOUNTING_REQUEST_INVALID\",\"message\":\"Use one bounded accounting profile command.\"}}";
    const FORBIDDEN_BODY: &str = "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the registered application origin.\"}}";
    const KEY_REQUIRED_BODY: &str = "{\"error\":{\"code\":\"COMMAND_KEY_REQUIRED\",\"message\":\"Use a valid Idempotency-Key for this action.\"}}";
    const NOT_FOUND_BODY: &str = "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}";
    const SUCCESS_BODY: &str =
        "{\"data\":{\"id\":\"profile-1\",\"status\":\"draft\",\"version\":1}}";

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend = Probe::ok(Arc::new(Mutex::new(Vec::new())));
        let target = || ProfileHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(accounting_profile_wave3_http_router(vec![target()]).is_ok());
        assert!(accounting_profile_wave3_http_router(vec![target(), target()]).is_err());
        assert!(
            accounting_profile_wave3_http_router(vec![ProfileHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
        let empty = accounting_profile_wave3_http_router(vec![]).unwrap_err();
        assert_eq!(
            (empty.kind, empty.code, empty.message),
            (
                FailureKind::InvalidInput,
                "MANUFACTURING_ACCOUNTING_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets."
            )
        );
        for bad in [
            ProfileHttpTarget {
                host: String::new(),
                ..target()
            },
            ProfileHttpTarget {
                holding_slug: "Acme".into(),
                ..target()
            },
            ProfileHttpTarget {
                holding_slug: "acme holding".into(),
                ..target()
            },
            ProfileHttpTarget {
                origin: "https://acme.example.test:0".into(),
                ..target()
            },
            ProfileHttpTarget {
                origin: "https://acme.example.test/path".into(),
                ..target()
            },
        ] {
            assert!(accounting_profile_wave3_http_router(vec![bad]).is_err());
        }
        assert!(
            accounting_profile_wave3_http_router(vec![ProfileHttpTarget {
                origin: "https://acme.example.test:8443".into(),
                ..target()
            }])
            .is_ok()
        );
    }

    #[test]
    fn transport_failures_serialize_exact_ts_error_bytes() {
        for (error, kind, code, message) in [
            (
                malformed(),
                FailureKind::InvalidInput,
                "MANUFACTURING_ACCOUNTING_REQUEST_INVALID",
                "Use one bounded accounting profile command.",
            ),
            (
                forbidden(),
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the registered application origin.",
            ),
            (missing(), FailureKind::NotFound, "NOT_FOUND", "Not found."),
            (
                configuration_invalid(),
                FailureKind::InvalidInput,
                "MANUFACTURING_ACCOUNTING_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ),
        ] {
            assert_eq!(
                (error.kind, error.code, error.message),
                (kind, code, message)
            );
        }
        for (kind, expected) in [
            (FailureKind::InvalidInput, StatusCode::UNPROCESSABLE_ENTITY),
            (FailureKind::Unauthenticated, StatusCode::UNAUTHORIZED),
            (FailureKind::Forbidden, StatusCode::FORBIDDEN),
            (FailureKind::NotFound, StatusCode::NOT_FOUND),
            (FailureKind::Conflict, StatusCode::CONFLICT),
            (FailureKind::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            assert_eq!(status(kind), expected);
        }
        let response = error_response(malformed());
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            header_value(&response, "content-type").as_deref(),
            Some("application/json")
        );
        // Success-only no-store headers: errors carry the JSON type alone.
        assert_eq!(header_value(&response, "cache-control"), None);
        assert_eq!(header_value(&response, "referrer-policy"), None);
        assert_eq!(header_value(&response, "x-content-type-options"), None);
    }

    #[test]
    fn bounded_success_envelope_and_headers_match_ts_client_contract() {
        // The retained TS client requires a {data:{id,status,version}} envelope.
        let response = bounded(serde_json::json!({"data": serde_json::json!({
            "id": "profile-1", "status": "draft", "version": 1
        })}));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, "content-type").as_deref(),
            Some("application/json")
        );
        assert_eq!(
            header_value(&response, "cache-control").as_deref(),
            Some("private, no-store")
        );
        assert_eq!(
            header_value(&response, "referrer-policy").as_deref(),
            Some("no-referrer")
        );
        assert_eq!(
            header_value(&response, "x-content-type-options").as_deref(),
            Some("nosniff")
        );
    }

    #[test]
    fn origin_slug_and_id_validation_match_registered_target_bounds() {
        for valid in [
            "https://acme.example.test",
            "https://acme.example.test:8443",
            "https://acme.example.test:1",
            "https://acme.example.test:65535",
        ] {
            assert!(valid_origin(valid), "{valid}");
        }
        for invalid in [
            "http://acme.example.test",
            "https://",
            "https://acme.example.test/",
            "https://acme.example.test/path",
            "https://user@acme.example.test",
            "https://acme.example.test:0",
            "https://acme.example.test:65536",
            "https://acme.example.test:abc",
            "https://acme.example.test:",
            "acme.example.test",
            "",
        ] {
            assert!(!valid_origin(invalid), "{invalid}");
        }
        assert!(valid_slug("acme"));
        assert!(valid_slug("a-1_x"));
        assert!(valid_slug(&"a".repeat(128)));
        for invalid in ["", "Acme", "a b", "a/b", "a.b"] {
            assert!(!valid_slug(invalid), "{invalid}");
        }
        assert!(!valid_slug(&"a".repeat(129)));
        for valid in ["profile-1", "mfg-accounting-profile-key-1", "a.b:c_d"] {
            assert!(valid_id(valid), "{valid}");
        }
        for invalid in ["", "bad id", "a/b", "a?b"] {
            assert!(!valid_id(invalid), "{invalid}");
        }
        assert!(!valid_id(&"a".repeat(201)));
    }

    #[test]
    fn mutation_key_and_unique_header_reject_missing_invalid_and_duplicate() {
        let missing_key = mutation_key(&HeaderMap::new()).unwrap_err();
        assert_eq!(
            (missing_key.kind, missing_key.code),
            (FailureKind::InvalidInput, "COMMAND_KEY_REQUIRED")
        );
        let mut short = HeaderMap::new();
        short.insert(KEY_HEADER, HeaderValue::from_static("short"));
        let invalid_key = mutation_key(&short).unwrap_err();
        assert_eq!(invalid_key.code, "COMMAND_KEY_REQUIRED");
        assert_eq!(
            invalid_key.message,
            "Use a valid Idempotency-Key for this action."
        );
        let mut duplicate = HeaderMap::new();
        duplicate.append(KEY_HEADER, HeaderValue::from_static("profile-key-1"));
        duplicate.append(KEY_HEADER, HeaderValue::from_static("profile-key-2"));
        let duplicate_error = mutation_key(&duplicate).unwrap_err();
        assert_eq!(
            (duplicate_error.kind, duplicate_error.code),
            (
                FailureKind::InvalidInput,
                "MANUFACTURING_ACCOUNTING_REQUEST_INVALID"
            )
        );
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        (status, head.to_owned(), body.to_owned())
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
    async fn actual_router_retains_target_origin_key_and_error_mapping() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = accounting_profile_wave3_http_router(vec![ProfileHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Probe::ok(seen.clone()),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let body = r#"{"chartId":"chart-1","inventoryAccountId":"inv","wipAccountId":"wip","laborAccountId":"labor","overheadAccountId":"overhead","scrapAccountId":"scrap"}"#;
        let response = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/manufacturing/accounting-profile HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: profile-key-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(response.0, 200);
        assert_eq!(
            response.1,
            serde_json::json!({"data":{"id":"profile-1","status":"draft","version":1}})
        );
        assert_eq!(response.1["data"]["version"], 1);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["profile-key-1:Create".to_owned()]
        );
        let forbidden = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/manufacturing/accounting-profile HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nIdempotency-Key: profile-key-2\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(forbidden.0, 403);
        let _ = server.abort();
    }

    fn raw_post(path: &str, extra_headers: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\n{extra_headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    const VALID_HEADERS: &str =
        "Origin: https://acme.example.test\r\nIdempotency-Key: profile-key-1\r\n";
    const CREATE_PATH: &str = "/api/v1/holdings/acme/manufacturing/accounting-profile";
    const CREATE_BODY: &str = r#"{"chartId":"chart-1","inventoryAccountId":"inv","wipAccountId":"wip","laborAccountId":"labor","overheadAccountId":"overhead","scrapAccountId":"scrap"}"#;

    async fn spawn_router(
        backend: Arc<dyn ProfileHttpBackend>,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = accounting_profile_wave3_http_router(vec![ProfileHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    #[tokio::test]
    async fn actual_router_success_and_transport_rejections_use_exact_bytes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = spawn_router(Probe::ok(seen.clone())).await;

        let created = http_raw(addr, raw_post(CREATE_PATH, VALID_HEADERS, CREATE_BODY)).await;
        assert_eq!(created.0, 200);
        assert_eq!(created.2, SUCCESS_BODY);
        let head = created.1.to_ascii_lowercase();
        for expected in [
            "content-type: application/json",
            "cache-control: private, no-store",
            "referrer-policy: no-referrer",
            "x-content-type-options: nosniff",
        ] {
            assert!(head.contains(expected), "{expected} in {head}");
        }

        let review_body =
            r#"{"action":"approve","expectedVersion":1,"reason":"Independent review"}"#;
        let reviewed = http_raw(
            addr,
            raw_post(
                &format!("{CREATE_PATH}/profile-99"),
                "Origin: https://acme.example.test\r\nIdempotency-Key: profile-key-2\r\n",
                review_body,
            ),
        )
        .await;
        assert_eq!(reviewed.0, 200);
        assert_eq!(reviewed.2, SUCCESS_BODY);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &[
                "profile-key-1:Create".to_owned(),
                "profile-key-2:Review { profile_id: \"profile-99\" }".to_owned(),
            ]
        );

        let cases: Vec<(String, u16, &str)> = vec![
            (
                raw_post(
                    CREATE_PATH,
                    "Origin: https://other.example.test\r\nIdempotency-Key: profile-key-3\r\n",
                    CREATE_BODY,
                ),
                403,
                FORBIDDEN_BODY,
            ),
            (
                raw_post(
                    CREATE_PATH,
                    "Idempotency-Key: profile-key-3\r\n",
                    CREATE_BODY,
                ),
                403,
                FORBIDDEN_BODY,
            ),
            (
                raw_post(
                    CREATE_PATH,
                    "Origin: https://acme.example.test\r\n",
                    CREATE_BODY,
                ),
                422,
                KEY_REQUIRED_BODY,
            ),
            (
                raw_post(
                    CREATE_PATH,
                    "Origin: https://acme.example.test\r\nIdempotency-Key: short\r\n",
                    CREATE_BODY,
                ),
                422,
                KEY_REQUIRED_BODY,
            ),
            (
                raw_post(
                    CREATE_PATH,
                    "Origin: https://acme.example.test\r\nIdempotency-Key: profile-key-3\r\nIdempotency-Key: profile-key-4\r\n",
                    CREATE_BODY,
                ),
                422,
                MALFORMED_BODY,
            ),
            (
                raw_post(
                    CREATE_PATH,
                    "Origin: https://acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: profile-key-3\r\n",
                    CREATE_BODY,
                ),
                422,
                MALFORMED_BODY,
            ),
            (
                raw_post(
                    "/api/v1/holdings/other/manufacturing/accounting-profile",
                    VALID_HEADERS,
                    CREATE_BODY,
                ),
                404,
                NOT_FOUND_BODY,
            ),
            (
                raw_post(
                    &format!("{CREATE_PATH}?probe=1"),
                    VALID_HEADERS,
                    CREATE_BODY,
                ),
                422,
                MALFORMED_BODY,
            ),
        ];
        for (raw, expected_status, expected_body) in cases {
            let (status, head, body) = http_raw(addr, raw).await;
            assert_eq!(status, expected_status);
            assert_eq!(body, expected_body);
            assert!(
                !head.to_ascii_lowercase().contains("cache-control"),
                "errors carry no success headers: {head}"
            );
        }
        let unknown_host = http_raw(
            addr,
            raw_post(CREATE_PATH, VALID_HEADERS, CREATE_BODY)
                .replace("Host: acme.example.test", "Host: other.example.test"),
        )
        .await;
        assert_eq!(
            (unknown_host.0, unknown_host.2.as_str()),
            (404, NOT_FOUND_BODY)
        );
        assert_eq!(seen.lock().unwrap().len(), 2);
        let _ = server.abort();
    }

    #[tokio::test]
    async fn actual_router_rejects_unbounded_bodies_and_invalid_review_ids() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = spawn_router(Probe::ok(seen.clone())).await;
        let oversized = format!("{{\"pad\":\"{}\"}}", "a".repeat(17_000));
        for (raw, expected_status, expected_body) in [
            (
                raw_post(CREATE_PATH, VALID_HEADERS, "[1,2]"),
                422,
                MALFORMED_BODY,
            ),
            (
                raw_post(CREATE_PATH, VALID_HEADERS, "{"),
                422,
                MALFORMED_BODY,
            ),
            (
                raw_post(CREATE_PATH, VALID_HEADERS, &oversized),
                422,
                MALFORMED_BODY,
            ),
            (
                raw_post(
                    &format!("{CREATE_PATH}/bad%20id"),
                    VALID_HEADERS,
                    r#"{"action":"approve","expectedVersion":1,"reason":"Independent review"}"#,
                ),
                422,
                MALFORMED_BODY,
            ),
        ] {
            let (status, _, body) = http_raw(addr, raw).await;
            assert_eq!((status, body.as_str()), (expected_status, expected_body));
        }
        let get = http_raw(
            addr,
            format!(
                "GET {CREATE_PATH} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(get.0, 405);
        assert!(seen.lock().unwrap().is_empty());
        let _ = server.abort();
    }

    #[tokio::test]
    async fn actual_router_maps_backend_conflict_to_exact_error_bytes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = Probe::failing(
            BusinessError::new(
                FailureKind::Conflict,
                "CONFLICT",
                "An independent current review is required.",
            ),
            seen.clone(),
        );
        let (addr, server) = spawn_router(backend).await;
        let (status, head, body) = http_raw(
            addr,
            raw_post(
                &format!("{CREATE_PATH}/profile-99"),
                VALID_HEADERS,
                r#"{"action":"approve","expectedVersion":1,"reason":"Independent review"}"#,
            ),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"CONFLICT\",\"message\":\"An independent current review is required.\"}}"
        );
        assert!(!head.to_ascii_lowercase().contains("cache-control"));
        assert_eq!(seen.lock().unwrap().len(), 1);
        let _ = server.abort();
    }
}

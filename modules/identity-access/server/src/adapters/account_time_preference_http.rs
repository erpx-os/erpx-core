//! Owner-local HTTP ingress for the native Account time-preference command.
//!
//! Transport facts only: exact registered Host/Holding target, exact browser
//! origin for mutations, one Idempotency-Key, bounded JSON object and business
//! error mapping. Account session resolution, selected scope, the serializable
//! Control transaction and the owner repository are composition
//! responsibilities behind [`AccountTimePreferenceHttpBackend`]. The router
//! never executes SQL itself.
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

pub type AccountTimePreferenceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Typed command kind. Only the write side lives on this native route; the
/// retained read stays on the existing Control read path (CQRS separation).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AccountTimePreferenceHttpKind {
    Change { user_id: String },
}

impl AccountTimePreferenceHttpKind {
    pub fn is_mutation(&self) -> bool {
        matches!(self, Self::Change { .. })
    }
}

pub struct AccountTimePreferenceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: AccountTimePreferenceHttpKind,
    pub body: &'a serde_json::Value,
    pub key: Option<&'a CommandKey>,
}

#[derive(Clone, Debug)]
pub struct AccountTimePreferenceHttpResponse {
    pub data: serde_json::Value,
}

impl AccountTimePreferenceHttpResponse {
    pub fn value(self) -> serde_json::Value {
        self.data
    }
}

/// Composition-owned session/scope/transaction adapter. The router never mints
/// a session, resolves an identity, or opens a transaction.
pub trait AccountTimePreferenceHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: AccountTimePreferenceHttpRequest<'a>,
    ) -> AccountTimePreferenceHttpFuture<'a, AccountTimePreferenceHttpResponse>;
}

pub struct AccountTimePreferenceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn AccountTimePreferenceHttpBackend>,
}

struct AccountTimePreferenceHttpState {
    targets: BTreeMap<(String, String), AccountTimePreferenceHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_TIME_PREFERENCE_REQUEST_INVALID",
        "Use one bounded account time-preference command.",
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
        "ACCOUNT_TIME_PREFERENCE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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

fn valid_user_id(value: &str) -> bool {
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
    state: &'a AccountTimePreferenceHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a AccountTimePreferenceHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

pub fn account_time_preference_http_router(
    targets: Vec<AccountTimePreferenceHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/account/time-preference",
            post(change),
        )
        .with_state(Arc::new(AccountTimePreferenceHttpState {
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

async fn change(
    State(state): State<Arc<AccountTimePreferenceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let origin = unique_header(request.headers(), ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let key = mutation_key(request.headers())?;
        let headers = request.headers().clone();
        // The aggregate key is carried in the body by the private caller; the
        // registered Holding target bounds which backend may resolve it.
        let body = bounded_body(request).await?;
        let user_id = match body.get("userId") {
            Some(serde_json::Value::String(value)) if valid_user_id(value) => value.clone(),
            _ => return Err(malformed()),
        };
        target
            .backend
            .command(AccountTimePreferenceHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: AccountTimePreferenceHttpKind::Change { user_id },
                body: &body,
                key: Some(&key),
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
    use std::sync::Mutex;

    struct Noop;
    impl AccountTimePreferenceHttpBackend for Noop {
        fn command<'a>(
            &'a self,
            _: AccountTimePreferenceHttpRequest<'a>,
        ) -> AccountTimePreferenceHttpFuture<'a, AccountTimePreferenceHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend = Arc::new(Noop);
        let target = || AccountTimePreferenceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(account_time_preference_http_router(vec![target()]).is_ok());
        assert!(account_time_preference_http_router(vec![]).is_err());
        assert!(
            account_time_preference_http_router(vec![AccountTimePreferenceHttpTarget {
                host: String::new(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            account_time_preference_http_router(vec![AccountTimePreferenceHttpTarget {
                holding_slug: "BAD".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(account_time_preference_http_router(vec![target(), target()]).is_err());
        assert!(
            account_time_preference_http_router(vec![AccountTimePreferenceHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
    }
    impl AccountTimePreferenceHttpBackend for Probe {
        fn command<'a>(
            &'a self,
            request: AccountTimePreferenceHttpRequest<'a>,
        ) -> AccountTimePreferenceHttpFuture<'a, AccountTimePreferenceHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{:?}",
                    request.key.map(CommandKey::as_str).unwrap_or("-"),
                    request.kind
                ));
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                // The exact envelope the composition backend returns.
                Ok(AccountTimePreferenceHttpResponse {
                    data: serde_json::json!({"preference": {"mode": "system", "timeZone": null, "hourCycle": "h23", "version": 1}}),
                })
            })
        }
    }

    // Returns (status, head, exact body text) so tests pin bytes and headers.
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
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_ref(), ""));
        (status, head.to_owned(), body.to_owned())
    }

    async fn serve_probe(probe: Probe) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = account_time_preference_http_router(vec![AccountTimePreferenceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(probe),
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

    fn post(path: &str, host: &str, headers: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn valid_headers(key: &str) -> String {
        format!("Origin: https://acme.example.test\r\nIdempotency-Key: {key}\r\n")
    }

    const PATH: &str = "/api/v1/holdings/acme/account/time-preference";
    const MALFORMED_BODY: &str = r#"{"error":{"code":"ACCOUNT_TIME_PREFERENCE_REQUEST_INVALID","message":"Use one bounded account time-preference command."}}"#;
    const FORBIDDEN_BODY: &str = r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the registered application origin."}}"#;
    const NOT_FOUND_BODY: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const KEY_REQUIRED_BODY: &str = r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}"#;

    #[tokio::test]
    async fn actual_router_retains_target_origin_key_and_error_mapping() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_probe(Probe {
            seen: seen.clone(),
            fail: None,
        })
        .await;
        let body =
            r#"{"userId":"user-1","mode":"system","timeZone":null,"hourCycle":"h23","version":0}"#;
        let response = http(
            addr,
            post(
                PATH,
                "acme.example.test",
                &valid_headers("time-pref-key-1"),
                body,
            ),
        )
        .await;
        assert_eq!(response.0, 200);
        let expected = serde_json::json!({"preference": {"mode": "system", "timeZone": null, "hourCycle": "h23", "version": 1}});
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&response.2).unwrap(),
            expected
        );
        assert_eq!(response.2, serde_json::to_string(&expected).unwrap());
        let head = response.1.to_ascii_lowercase();
        for expected in [
            "content-type: application/json",
            "cache-control: private, no-store",
            "referrer-policy: no-referrer",
            "x-content-type-options: nosniff",
        ] {
            assert!(head.contains(expected), "missing header {expected}: {head}");
        }
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["time-pref-key-1:Change { user_id: \"user-1\" }".to_owned()]
        );

        let cases: Vec<(String, u16, &str)> = vec![
            // Wrong and missing Origin: exact 403, backend never reached.
            (
                post(
                    PATH,
                    "acme.example.test",
                    "Origin: https://other.example.test\r\nIdempotency-Key: time-pref-key-2\r\n",
                    body,
                ),
                403,
                FORBIDDEN_BODY,
            ),
            (
                post(
                    PATH,
                    "acme.example.test",
                    "Idempotency-Key: time-pref-key-2\r\n",
                    body,
                ),
                403,
                FORBIDDEN_BODY,
            ),
            // Unknown Host and unknown Holding slug: exact 404.
            (
                post(
                    PATH,
                    "other.example.test",
                    &valid_headers("time-pref-key-2"),
                    body,
                ),
                404,
                NOT_FOUND_BODY,
            ),
            (
                post(
                    "/api/v1/holdings/other/account/time-preference",
                    "acme.example.test",
                    &valid_headers("time-pref-key-2"),
                    body,
                ),
                404,
                NOT_FOUND_BODY,
            ),
            // Missing and invalid Idempotency-Key: exact 422.
            (
                post(
                    PATH,
                    "acme.example.test",
                    "Origin: https://acme.example.test\r\n",
                    body,
                ),
                422,
                KEY_REQUIRED_BODY,
            ),
            (
                post(PATH, "acme.example.test", &valid_headers("bad!"), body),
                422,
                KEY_REQUIRED_BODY,
            ),
            // Duplicate Origin / Idempotency-Key headers: exact 422 malformed.
            (
                post(
                    PATH,
                    "acme.example.test",
                    "Origin: https://acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: time-pref-key-2\r\n",
                    body,
                ),
                422,
                MALFORMED_BODY,
            ),
            (
                post(
                    PATH,
                    "acme.example.test",
                    "Origin: https://acme.example.test\r\nIdempotency-Key: time-pref-key-2\r\nIdempotency-Key: time-pref-key-3\r\n",
                    body,
                ),
                422,
                MALFORMED_BODY,
            ),
            // Query string, malformed / non-object JSON, missing or invalid
            // userId, and an over-limit body: exact 422 malformed.
            (
                post(
                    &format!("{PATH}?x=1"),
                    "acme.example.test",
                    &valid_headers("time-pref-key-2"),
                    body,
                ),
                422,
                MALFORMED_BODY,
            ),
            (
                post(
                    PATH,
                    "acme.example.test",
                    &valid_headers("time-pref-key-2"),
                    "{not json",
                ),
                422,
                MALFORMED_BODY,
            ),
            (
                post(
                    PATH,
                    "acme.example.test",
                    &valid_headers("time-pref-key-2"),
                    "[1,2]",
                ),
                422,
                MALFORMED_BODY,
            ),
            (
                post(
                    PATH,
                    "acme.example.test",
                    &valid_headers("time-pref-key-2"),
                    "{}",
                ),
                422,
                MALFORMED_BODY,
            ),
            (
                post(
                    PATH,
                    "acme.example.test",
                    &valid_headers("time-pref-key-2"),
                    r#"{"userId":"bad user!"}"#,
                ),
                422,
                MALFORMED_BODY,
            ),
            (
                post(
                    PATH,
                    "acme.example.test",
                    &valid_headers("time-pref-key-2"),
                    r#"{"userId":7}"#,
                ),
                422,
                MALFORMED_BODY,
            ),
            (
                post(
                    PATH,
                    "acme.example.test",
                    &valid_headers("time-pref-key-2"),
                    &format!(r#"{{"userId":"user-1","pad":"{}"}}"#, "a".repeat(17_000)),
                ),
                422,
                MALFORMED_BODY,
            ),
        ];
        for (raw, status, expected_body) in cases {
            let rejected = http(addr, raw).await;
            assert_eq!(rejected.0, status);
            assert_eq!(rejected.2, expected_body);
        }
        let wrong_method = http(
            addr,
            format!("GET {PATH} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(wrong_method.0, 405);
        // Every rejection above failed closed before the backend.
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["time-pref-key-1:Change { user_id: \"user-1\" }".to_owned()]
        );
        let _ = server.abort();
    }

    #[tokio::test]
    async fn backend_errors_map_to_exact_status_and_bytes() {
        let body =
            r#"{"userId":"user-1","mode":"system","timeZone":null,"hourCycle":"h23","version":0}"#;
        for (fail, status, expected_body) in [
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "TIME_PREFERENCE_CHANGED",
                    "Reload your time settings and try again.",
                ),
                409,
                r#"{"error":{"code":"TIME_PREFERENCE_CHANGED","message":"Reload your time settings and try again."}}"#,
            ),
            (
                BusinessError::new(
                    FailureKind::Unavailable,
                    "TIME_PREFERENCE_UNAVAILABLE",
                    "The native time preference service is unavailable.",
                ),
                503,
                r#"{"error":{"code":"TIME_PREFERENCE_UNAVAILABLE","message":"The native time preference service is unavailable."}}"#,
            ),
        ] {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let (addr, server) = serve_probe(Probe {
                seen: seen.clone(),
                fail: Some(fail),
            })
            .await;
            let response = http(
                addr,
                post(
                    PATH,
                    "acme.example.test",
                    &valid_headers("time-pref-key-9"),
                    body,
                ),
            )
            .await;
            assert_eq!(response.0, status);
            assert_eq!(response.2, expected_body);
            assert_eq!(seen.lock().unwrap().len(), 1);
            let _ = server.abort();
        }
    }
}

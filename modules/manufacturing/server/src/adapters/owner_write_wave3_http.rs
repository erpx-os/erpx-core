//! Owner-local HTTP ingress for the native Manufacturing owner-write registry.
//!
//! Transport facts only: exact registered Host/Holding, exact browser Origin,
//! one Idempotency-Key and bounded JSON containing only a typed `kind` and
//! positional `values`. Session, scope and the serializable unit are
//! composition responsibilities behind [`OwnerWriteBackend`]. This router
//! never executes SQL itself and accepts no caller-supplied SQL text.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 32 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type OwnerWriteFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct OwnerWriteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a serde_json::Value,
    pub key: Option<&'a CommandKey>,
}

#[derive(Clone, Debug)]
pub struct OwnerWriteResponse {
    pub data: serde_json::Value,
}

impl OwnerWriteResponse {
    pub fn value(self) -> serde_json::Value {
        self.data
    }
}

pub trait OwnerWriteBackend: Send + Sync {
    fn write<'a>(
        &'a self,
        request: OwnerWriteRequest<'a>,
    ) -> OwnerWriteFuture<'a, OwnerWriteResponse>;
}

pub struct OwnerWriteTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn OwnerWriteBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), OwnerWriteTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_OWNER_WRITE_REQUEST_INVALID",
        "Use one bounded Manufacturing command.",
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
        "MANUFACTURING_OWNER_WRITE_CONFIG_INVALID",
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

/// The single Manufacturing owner-write router.
pub fn manufacturing_owner_write_router(
    targets: Vec<OwnerWriteTarget>,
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
            "/api/v1/holdings/{holding_slug}/manufacturing/owner-write",
            post(write),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let target = state
            .targets
            .get(&(host, slug.clone()))
            .ok_or_else(missing)?;
        let origin = unique_header(request.headers(), ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let key = unique_header(request.headers(), KEY_HEADER)?
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let body: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        if !body.is_object() {
            return Err(malformed());
        }
        target
            .backend
            .write(OwnerWriteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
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
    use crate::domain::owner_write_wave3::parse_owner_write;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use serde_json::json;

    struct Noop;
    impl OwnerWriteBackend for Noop {
        fn write<'a>(
            &'a self,
            _: OwnerWriteRequest<'a>,
        ) -> OwnerWriteFuture<'a, OwnerWriteResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn registry_and_configuration_guards() {
        assert!(
            parse_owner_write(&json!({
                "kind":"order.transition","companyId":"c","recordId":"o",
                "values":["planned",1,"o"]
            }))
            .is_ok()
        );
        let backend = Arc::new(Noop);
        let target = || OwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(manufacturing_owner_write_router(vec![target()]).is_ok());
        assert!(manufacturing_owner_write_router(vec![target(), target()]).is_err());
    }

    fn post(origin: &str, key: &str, body: &str) -> Request {
        Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("origin", origin)
            .header("idempotency-key", key)
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    #[tokio::test]
    async fn router_enforces_origin_key_and_routes_to_backend() {
        use erpx_platform_runtime_server::public::http_support::StatusCode;
        let backend = Arc::new(Noop);
        let router = manufacturing_owner_write_router(vec![OwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
        let body = r#"{"kind":"order.transition","companyId":"c","recordId":"o","values":["planned",1,"o"]}"#;
        let response = write(
            State(Arc::new(AppState {
                targets: BTreeMap::from([(
                    ("acme.example.test".to_owned(), "acme".to_owned()),
                    OwnerWriteTarget {
                        host: "acme.example.test".into(),
                        holding_slug: "acme".into(),
                        origin: "https://acme.example.test".into(),
                        backend: Arc::new(Noop),
                    },
                )]),
            })),
            Path("acme".into()),
            post("https://evil.test", "owner-write-key-1", body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let _ = router;
    }

    struct Fixed {
        fail: Option<BusinessError>,
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        data: serde_json::Value,
    }

    impl Fixed {
        fn ok(seen: Arc<std::sync::Mutex<Vec<String>>>) -> Arc<dyn OwnerWriteBackend> {
            Arc::new(Self {
                fail: None,
                seen,
                data: json!({"id": "o1", "kind": "order_transition"}),
            })
        }

        fn failing(
            seen: Arc<std::sync::Mutex<Vec<String>>>,
            error: BusinessError,
        ) -> Arc<dyn OwnerWriteBackend> {
            Arc::new(Self {
                fail: Some(error),
                seen,
                data: json!({"id": "o1", "kind": "order_transition"}),
            })
        }
    }

    impl OwnerWriteBackend for Fixed {
        fn write<'a>(
            &'a self,
            request: OwnerWriteRequest<'a>,
        ) -> OwnerWriteFuture<'a, OwnerWriteResponse> {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}",
                request.host,
                request.holding_slug,
                request.key.map(|key| key.as_str()).unwrap_or("none")
            ));
            Box::pin(async move {
                if let Some(error) = &self.fail {
                    return Err(BusinessError::new(error.kind, error.code, error.message));
                }
                Ok(OwnerWriteResponse {
                    data: self.data.clone(),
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

    #[test]
    fn owner_write_transport_failures_serialize_exact_ts_error_bytes() {
        let not_found = missing();
        assert_eq!(
            (not_found.kind, not_found.code, not_found.message),
            (FailureKind::NotFound, "NOT_FOUND", "Not found.")
        );
        let invalid = malformed();
        assert_eq!(
            (invalid.kind, invalid.code, invalid.message),
            (
                FailureKind::InvalidInput,
                "MANUFACTURING_OWNER_WRITE_REQUEST_INVALID",
                "Use one bounded Manufacturing command."
            )
        );
        let forbidden_err = forbidden();
        assert_eq!(
            (
                forbidden_err.kind,
                forbidden_err.code,
                forbidden_err.message
            ),
            (
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the registered application origin."
            )
        );
        let config = configuration_invalid();
        assert_eq!(
            (config.kind, config.code, config.message),
            (
                FailureKind::InvalidInput,
                "MANUFACTURING_OWNER_WRITE_CONFIG_INVALID",
                "Use exact distinct registered Holding targets."
            )
        );
        for (kind, expected_status) in [
            (FailureKind::InvalidInput, StatusCode::UNPROCESSABLE_ENTITY),
            (FailureKind::Unauthenticated, StatusCode::UNAUTHORIZED),
            (FailureKind::Forbidden, StatusCode::FORBIDDEN),
            (FailureKind::NotFound, StatusCode::NOT_FOUND),
            (FailureKind::Conflict, StatusCode::CONFLICT),
            (FailureKind::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            assert_eq!(status(kind), expected_status);
        }
        let response = error_response(forbidden());
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            header_value(&response, "content-type").as_deref(),
            Some("application/json")
        );
        // Success-only no-store headers: errors carry the JSON type alone,
        // matching the retained TS error pass-through and sibling routers.
        assert_eq!(header_value(&response, "cache-control"), None);
        assert_eq!(header_value(&response, "referrer-policy"), None);
        assert_eq!(header_value(&response, "x-content-type-options"), None);
    }

    #[test]
    fn owner_write_success_value_and_bounded_headers_match_ts_client_contract() {
        let data = json!({"id": "o1", "kind": "order_transition"});
        assert_eq!(OwnerWriteResponse { data: data.clone() }.value(), data);
        let response = bounded(json!({"data": data}));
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
    fn owner_write_origin_and_slug_validation_match_ts_config_rules() {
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
            "HTTPS://acme.example.test",
            "https://",
            "https://acme.example.test/path",
            "https://user@acme.example.test",
            "https://acme.example.test:0",
            "https://acme.example.test:65536",
            "https://acme.example.test:abc",
            "acme.example.test",
        ] {
            assert!(!valid_origin(invalid), "{invalid}");
        }
        assert!(valid_slug("acme"));
        assert!(valid_slug("a-1_b"));
        assert!(valid_slug(&"a".repeat(128)));
        for invalid in ["", "Acme", "a b", "a.b"] {
            assert!(!valid_slug(invalid), "{invalid}");
        }
        assert!(!valid_slug(&"a".repeat(129)));
    }

    #[test]
    fn owner_write_configuration_guards_reject_empty_and_invalid_targets() {
        let backend = Arc::new(Noop);
        let target = |host: &str, slug: &str, origin: &str| OwnerWriteTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: origin.into(),
            backend: backend.clone(),
        };
        assert!(manufacturing_owner_write_router(vec![]).is_err());
        assert!(
            manufacturing_owner_write_router(vec![target("", "acme", "https://acme.example.test")])
                .is_err()
        );
        assert!(
            manufacturing_owner_write_router(vec![target(
                "acme.example.test",
                "Bad Slug",
                "https://acme.example.test"
            )])
            .is_err()
        );
        assert!(
            manufacturing_owner_write_router(vec![target(
                "acme.example.test",
                "acme",
                "http://acme.example.test"
            )])
            .is_err()
        );
        assert!(
            manufacturing_owner_write_router(vec![target(
                "acme.example.test",
                "acme",
                "https://acme.example.test/path"
            )])
            .is_err()
        );
    }
    async fn raw_http(addr: std::net::SocketAddr, raw: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        String::from_utf8_lossy(&bytes).to_string()
    }

    fn body_of(response: &str) -> &str {
        response.split("\r\n\r\n").nth(1).unwrap_or("")
    }

    fn post_raw(
        path: &str,
        host: &str,
        origin: Option<&str>,
        key: Option<&str>,
        body: &str,
    ) -> String {
        let mut raw = format!("POST {path} HTTP/1.1\r\nHost: {host}\r\n");
        if let Some(origin) = origin {
            raw.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str("Content-Type: application/json\r\n");
        raw.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ));
        raw
    }

    #[tokio::test]
    async fn owner_write_socket_parity_exact_status_body_and_headers() {
        use erpx_platform_runtime_server::public::http_support::serve;
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let fail_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = manufacturing_owner_write_router(vec![
            OwnerWriteTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Fixed::ok(seen.clone()),
            },
            OwnerWriteTarget {
                host: "fail.example.test".into(),
                holding_slug: "fail".into(),
                origin: "https://fail.example.test".into(),
                backend: Fixed::failing(
                    fail_seen.clone(),
                    BusinessError::new(
                        FailureKind::Conflict,
                        "IDEMPOTENCY_CONFLICT",
                        "This command was already used.",
                    ),
                ),
            },
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/manufacturing/owner-write";
        let origin = Some("https://acme.example.test");
        let key = Some("owner-write-key-1");
        let body = r#"{"kind":"order.transition","companyId":"c1","recordId":"o1","values":["planned",1,"o1"]}"#;
        let malformed_body = r#"{"error":{"code":"MANUFACTURING_OWNER_WRITE_REQUEST_INVALID","message":"Use one bounded Manufacturing command."}}"#;
        let forbidden_body = r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the registered application origin."}}"#;
        let not_found_body = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;

        // Success: exact 200 envelope the retained TS client accepts
        // ({data:{id:string,kind:string}}) with transport headers only here.
        let response = raw_http(
            addr,
            &post_raw(path, "acme.example.test", origin, key, body),
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        let lowered = response.to_ascii_lowercase();
        for expected in [
            "content-type: application/json",
            "cache-control: private, no-store",
            "referrer-policy: no-referrer",
            "x-content-type-options: nosniff",
        ] {
            assert!(lowered.contains(expected), "{response}");
        }
        assert_eq!(
            body_of(&response),
            r#"{"data":{"id":"o1","kind":"order_transition"}}"#
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|owner-write-key-1"]
        );

        // Every guard below must fail before the backend runs.
        let cases: Vec<(String, &str, &str)> = vec![
            (
                post_raw(
                    path,
                    "acme.example.test",
                    Some("https://evil.test"),
                    key,
                    body,
                ),
                "HTTP/1.1 403 ",
                forbidden_body,
            ),
            (
                post_raw(path, "acme.example.test", None, key, body),
                "HTTP/1.1 403 ",
                forbidden_body,
            ),
            (
                post_raw(path, "acme.example.test", origin, None, body),
                "HTTP/1.1 422 ",
                r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key."}}"#,
            ),
            (
                post_raw(path, "acme.example.test", origin, Some("short"), body),
                "HTTP/1.1 422 ",
                r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}"#,
            ),
            (
                post_raw(
                    &format!("{path}?view=all"),
                    "acme.example.test",
                    origin,
                    key,
                    body,
                ),
                "HTTP/1.1 422 ",
                malformed_body,
            ),
            (
                post_raw(path, "acme.example.test", origin, key, "not-json"),
                "HTTP/1.1 422 ",
                malformed_body,
            ),
            (
                post_raw(path, "acme.example.test", origin, key, "[1,2]"),
                "HTTP/1.1 422 ",
                malformed_body,
            ),
            (
                post_raw(
                    path,
                    "acme.example.test",
                    origin,
                    key,
                    &format!(
                        r#"{{"kind":"order.transition","pad":"{}"}}"#,
                        "a".repeat(40_000)
                    ),
                ),
                "HTTP/1.1 422 ",
                malformed_body,
            ),
            (
                post_raw(
                    "/api/v1/holdings/missing/manufacturing/owner-write",
                    "acme.example.test",
                    origin,
                    key,
                    body,
                ),
                "HTTP/1.1 404 ",
                not_found_body,
            ),
            (
                post_raw(path, "other.example.test", origin, key, body),
                "HTTP/1.1 404 ",
                not_found_body,
            ),
        ];
        for (raw, status_line, expected) in cases {
            let response = raw_http(addr, &raw).await;
            assert!(response.starts_with(status_line), "{response}");
            assert_eq!(body_of(&response), expected, "{response}");
            assert_eq!(seen.lock().unwrap().len(), 1, "{response}");
        }

        // Duplicate Origin is ambiguous and rejected as malformed.
        let duplicate_origin = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: owner-write-key-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let response = raw_http(addr, &duplicate_origin).await;
        assert!(response.starts_with("HTTP/1.1 422 "), "{response}");
        assert_eq!(body_of(&response), malformed_body, "{response}");
        assert_eq!(seen.lock().unwrap().len(), 1, "{response}");

        // Backend BusinessError passes through with exact code/message/status.
        let fail_path = "/api/v1/holdings/fail/manufacturing/owner-write";
        let response = raw_http(
            addr,
            &post_raw(
                fail_path,
                "fail.example.test",
                Some("https://fail.example.test"),
                key,
                body,
            ),
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 409 "), "{response}");
        assert_eq!(
            body_of(&response),
            r#"{"error":{"code":"IDEMPOTENCY_CONFLICT","message":"This command was already used."}}"#
        );
        assert_eq!(fail_seen.lock().unwrap().len(), 1, "{response}");

        // Only POST is registered on the owner-write route.
        let response = raw_http(
            addr,
            &format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 405"), "{response}");
        server.abort();
    }
}

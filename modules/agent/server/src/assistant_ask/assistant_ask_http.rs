//! Owner-local axum ingress for `POST /assistant` (the retained ask route).
//! Transport facts only, mirroring the Next route: exact Host/Holding
//! target, registered Origin, `Idempotency-Key` 8..100 unreserved chars, a
//! 24_000-byte body cap and the `{data}` envelope. Authority, governance,
//! generation and SQL stay behind `AssistantAskHttpBackend`.
use crate::assistant_ask::domain_assistant_ask::{AssistantAskRequest, parse_ask_body};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 24_000;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const IDEMPOTENCY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type AssistantAskHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssistantAskHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub holding_id: &'a str,
    pub headers: &'a HeaderMap,
    pub ask: &'a AssistantAskRequest,
    pub key: &'a str,
}

pub trait AssistantAskHttpBackend: Send + Sync {
    fn ask<'a>(&'a self, request: AssistantAskHttpRequest<'a>) -> AssistantAskHttpFuture<'a>;
}

pub struct AssistantAskHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding_id: String,
    pub origin: String,
    pub backend: Arc<dyn AssistantAskHttpBackend>,
}

struct StateData {
    targets: BTreeMap<(String, String), AssistantAskHttpTarget>,
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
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
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "AI_ASK_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn command_key_required() -> BusinessError {
    invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
}
fn too_large() -> Response {
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        Json(serde_json::json!({"error":{"code":"MESSAGE_TOO_LARGE","message":"Shorten this message."}})),
    )
        .into_response()
}
fn single_header(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?.to_str().ok()?;
    if values.next().is_some() {
        return None;
    }
    Some(first)
}
fn length_limit(error: &dyn std::error::Error) -> bool {
    let mut source = error.source();
    while let Some(current) = source {
        if current.to_string() == "length limit exceeded" {
            return true;
        }
        source = current.source();
    }
    false
}

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}
fn origin_host(value: &str) -> Option<&str> {
    let host = value.strip_prefix("https://")?;
    let (host, port) = match host.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host, None),
    };
    if host.is_empty()
        || host
            .bytes()
            .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    {
        return None;
    }
    if port.is_some_and(|port| {
        !(1..=5).contains(&port.chars().count())
            || !port.bytes().all(|byte| byte.is_ascii_digit())
            || port.parse::<u16>().is_err()
    }) {
        return None;
    }
    Some(host)
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid(
            "VALIDATION_FAILED",
            "Use a valid assistant question.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| invalid("VALIDATION_FAILED", "Use a valid assistant question."))
        })
        .transpose()
}
fn valid_key(value: &str) -> bool {
    (8..=100).contains(&value.chars().count())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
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
fn respond(result: Result<Value, BusinessError>) -> Response {
    match result {
        Ok(data) => {
            let mut response =
                (StatusCode::OK, Json(serde_json::json!({ "data": data }))).into_response();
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
        Err(error) => (
            status(error.kind),
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response(),
    }
}

async fn ask(
    State(state): State<Arc<StateData>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    // Retained-route order: exact target, registered Origin, Idempotency-Key,
    // then the bounded body. Content-Type is not consulted, as in the route.
    let host = match unique_header(&headers, header::HOST) {
        Ok(Some(host)) if !host.is_empty() => host.to_owned(),
        Ok(_) => return respond(Err(missing())),
        Err(error) => return respond(Err(error)),
    };
    let Some(target) = state.targets.get(&(host.clone(), slug.clone())) else {
        return respond(Err(missing()));
    };
    if single_header(&headers, ORIGIN_HEADER.clone()) != Some(target.origin.as_str()) {
        return respond(Err(origin_forbidden()));
    }
    let Some(key) = single_header(&headers, IDEMPOTENCY_HEADER.clone())
        .filter(|value| valid_key(value))
    else {
        return respond(Err(command_key_required()));
    };
    let body = match to_bytes(request.into_body(), BODY_LIMIT + 1).await {
        Ok(body) if body.len() <= BODY_LIMIT => body,
        Ok(_) => return too_large(),
        Err(error) if length_limit(&error) => return too_large(),
        Err(_) => {
            return respond(Err(invalid(
                "VALIDATION_FAILED",
                "Use a valid assistant question.",
            )));
        }
    };
    if body.is_empty() {
        return respond(Err(invalid("INVALID_JSON", "A message is required.")));
    }
    let result = async {
        let value: Value = serde_json::from_slice(&body)
            .map_err(|_| invalid("INVALID_JSON", "Use valid JSON."))?;
        let ask = parse_ask_body(&value)?;
        target
            .backend
            .ask(AssistantAskHttpRequest {
                host: &host,
                holding_slug: &slug,
                holding_id: &target.holding_id,
                headers: &headers,
                ask: &ask,
                key,
            })
            .await
    }
    .await;
    respond(result)
}

/// Build the exact POST router from distinct registered Holding targets.
pub fn assistant_ask_router_for_holdings(
    targets: Vec<AssistantAskHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    let mut holding_ids = BTreeSet::new();
    for target in targets {
        if target.host.is_empty()
            || target.host.chars().count() > 255
            || target.host != origin_host(&target.origin).unwrap_or("")
            || !valid_slug(&target.holding_slug)
            || target.holding_id.is_empty()
            || target.holding_id.chars().count() > 200
            || !origin_host(&target.origin).is_some()
            || !holding_ids.insert(target.holding_id.clone())
            || map
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/assistant", post(ask))
        .with_state(Arc::new(StateData { targets: map })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idempotency_key_matches_the_retained_route() {
        assert!(valid_key("12345678"));
        assert!(valid_key("AbZ09_-uuid-value"));
        assert!(!valid_key("short"));
        assert!(!valid_key("has space in key"));
        assert!(!valid_key(&"x".repeat(101)));
    }

    struct Noop;
    impl AssistantAskHttpBackend for Noop {
        fn ask<'a>(&'a self, _: AssistantAskHttpRequest<'a>) -> AssistantAskHttpFuture<'a> {
            Box::pin(async { Ok(serde_json::json!({"id": "x"})) })
        }
    }

    fn target() -> AssistantAskHttpTarget {
        AssistantAskHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "holding-1".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Noop),
        }
    }

    #[test]
    fn configuration_requires_exact_distinct_targets() {
        assert!(assistant_ask_router_for_holdings(vec![target()]).is_ok());
        assert!(assistant_ask_router_for_holdings(vec![target(), target()]).is_err());
        assert!(
            assistant_ask_router_for_holdings(vec![AssistantAskHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    struct Failing;
    impl AssistantAskHttpBackend for Failing {
        fn ask<'a>(&'a self, _: AssistantAskHttpRequest<'a>) -> AssistantAskHttpFuture<'a> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Conflict,
                    "AI_SOURCE_CHANGED",
                    "The source changed while AI was working. Review and ask again.",
                ))
            })
        }
    }

    async fn serve_router(router: Router) -> std::net::SocketAddr {
        use erpx_platform_runtime_server::public::http_support::serve;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn raw(addr: std::net::SocketAddr, request: &str) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body)
    }

    fn request(path: &str, host: &str, headers: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn padded(len: usize) -> String {
        let mut body = r#"{"path":"/work","question":"What next?"}"#.to_owned();
        while body.len() < len {
            body.push(' ');
        }
        body
    }

    #[tokio::test]
    async fn router_pins_exact_retained_bytes() {
        let router = assistant_ask_router_for_holdings(vec![
            target(),
            AssistantAskHttpTarget {
                host: "fail.example.test".into(),
                holding_slug: "fail".into(),
                holding_id: "holding-2".into(),
                origin: "https://fail.example.test".into(),
                backend: Arc::new(Failing),
            },
        ])
        .unwrap();
        let addr = serve_router(router).await;
        let path = "/api/v1/holdings/acme/assistant";
        let good = "Origin: https://acme.example.test\r\nIdempotency-Key: key-12345678\r\nContent-Type: application/json\r\n";
        let payload = r#"{"path":"/work","question":"What next?"}"#;

        // Success envelope and the exact 24_000-byte boundary.
        for body in [payload.to_owned(), padded(24_000)] {
            let (status, text) = raw(addr, &request(path, "acme.example.test", good, &body)).await;
            assert_eq!((status, text.as_str()), (200, r#"{"data":{"id":"x"}}"#));
        }
        // One byte over, and well over, both pin the retained 413 bytes.
        for body in [padded(24_001), padded(30_000)] {
            let (status, text) = raw(addr, &request(path, "acme.example.test", good, &body)).await;
            assert_eq!(
                (status, text.as_str()),
                (
                    413,
                    r#"{"error":{"code":"MESSAGE_TOO_LARGE","message":"Shorten this message."}}"#
                )
            );
        }
        // Bad JSON and an absent body pin the retained INVALID_JSON pair.
        let (status, text) = raw(addr, &request(path, "acme.example.test", good, "not-json")).await;
        assert_eq!(
            (status, text.as_str()),
            (422, r#"{"error":{"code":"INVALID_JSON","message":"Use valid JSON."}}"#)
        );
        let (status, text) = raw(addr, &request(path, "acme.example.test", good, "")).await;
        assert_eq!(
            (status, text.as_str()),
            (
                422,
                r#"{"error":{"code":"INVALID_JSON","message":"A message is required."}}"#
            )
        );
        // The retained route never consults Content-Type.
        let no_type = "Origin: https://acme.example.test\r\nIdempotency-Key: key-12345678\r\n";
        let (status, text) = raw(addr, &request(path, "acme.example.test", no_type, payload)).await;
        assert_eq!((status, text.as_str()), (200, r#"{"data":{"id":"x"}}"#));
        // Wrong and duplicated Origin both pin the retained 403 bytes.
        for headers in [
            "Origin: https://evil.example.test\r\nIdempotency-Key: key-12345678\r\n",
            "Origin: https://acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: key-12345678\r\n",
        ] {
            let (status, text) = raw(addr, &request(path, "acme.example.test", headers, payload)).await;
            assert_eq!(
                (status, text.as_str()),
                (
                    403,
                    r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
                )
            );
        }
        // Missing and duplicated Idempotency-Key both pin the retained 422 bytes.
        for headers in [
            "Origin: https://acme.example.test\r\n",
            "Origin: https://acme.example.test\r\nIdempotency-Key: key-12345678\r\nIdempotency-Key: key-12345678\r\n",
        ] {
            let (status, text) = raw(addr, &request(path, "acme.example.test", headers, payload)).await;
            assert_eq!(
                (status, text.as_str()),
                (
                    422,
                    r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key."}}"#
                )
            );
        }
        // Header failures precede the body: oversize with no key is not a 413.
        let (status, text) =
            raw(addr, &request(path, "acme.example.test", "Origin: https://acme.example.test\r\n", &padded(24_001))).await;
        assert_eq!(
            (status, text.as_str()),
            (
                422,
                r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key."}}"#
            )
        );
        // Unknown target, schema violation and backend failure bytes.
        let (status, text) = raw(addr, &request(path, "other.example.test", good, payload)).await;
        assert_eq!(
            (status, text.as_str()),
            (404, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#)
        );
        let (status, text) =
            raw(addr, &request(path, "acme.example.test", good, r#"{"path":"/work","question":"x","extra":1}"#)).await;
        assert_eq!(
            (status, text.as_str()),
            (
                422,
                r#"{"error":{"code":"VALIDATION_FAILED","message":"Use a valid assistant question."}}"#
            )
        );
        let fail_headers =
            "Origin: https://fail.example.test\r\nIdempotency-Key: key-12345678\r\nContent-Type: application/json\r\n";
        let (status, text) =
            raw(addr, &request("/api/v1/holdings/fail/assistant", "fail.example.test", fail_headers, payload)).await;
        assert_eq!(
            (status, text.as_str()),
            (
                409,
                r#"{"error":{"code":"AI_SOURCE_CHANGED","message":"The source changed while AI was working. Review and ask again."}}"#
            )
        );
    }
}

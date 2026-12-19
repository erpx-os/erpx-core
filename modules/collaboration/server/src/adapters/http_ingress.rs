//! Shared transport facts for Collaboration owner HTTP ingress.
//!
//! These helpers only validate the exact registered Holding host/origin, one
//! bounded command key, a bounded JSON object and stable error envelopes. They
//! never resolve a session, Company membership or owner authority.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Request, Response, StatusCode,
    body::to_bytes, header,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use serde_json::{Value, json};

pub(crate) const BODY_LIMIT: usize = 192_000;

pub(crate) fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "COLLABORATION_REQUEST_INVALID",
        "Use one unambiguous request header value.",
    )
}

pub(crate) fn content_invalid() -> BusinessError {
    BusinessError::invalid(
        "COLLABORATION_INPUT_INVALID",
        "Provide a valid collaboration value.",
    )
}

pub(crate) fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

pub(crate) fn valid_origin(host: &str, origin: &str) -> bool {
    let expected = format!("https://{host}");
    if origin != expected || host.is_empty() {
        return false;
    }
    if !host
        .bytes()
        .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    {
        return true;
    }
    // The keyed contributor workspace uses its exact local HTTPS port.
    // The name before the port stays a plain subdomain of
    // `.erpx.localhost`: no separators, edge dots or empty labels.
    host.strip_suffix(":3443").is_some_and(|name| {
        name.strip_suffix(".erpx.localhost").is_some_and(|prefix| {
            !prefix.is_empty()
                && !prefix.starts_with('.')
                && !prefix.ends_with('.')
                && !prefix.contains("..")
                && !name
                    .bytes()
                    .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
        })
    })
}

fn key_valid(value: &str) -> bool {
    let len = value.chars().count();
    (8..=180).contains(&len)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

pub(crate) fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    let value = unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .filter(|value| key_valid(value))
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "A valid Idempotency-Key is required.",
            )
        })?;
    CommandKey::new(value)
}

pub(crate) fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub(crate) fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

pub(crate) fn bounded<T: Serialize>(body: T) -> Response {
    let mut response = (StatusCode::OK, Json(json!({ "data": body }))).into_response();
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

pub(crate) async fn json_body(request: Request) -> Result<Value, BusinessError> {
    json_body_with_source(request, false)
        .await
        .map(|(value, _)| value)
}

pub(crate) async fn json_body_with_source(
    request: Request,
    retain_source: bool,
) -> Result<(Value, Option<String>), BusinessError> {
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| {
            BusinessError::invalid("INPUT_TOO_LARGE", "Shorten the content before saving.")
        })?;
    let raw: Value = serde_json::from_slice(&body).map_err(|_| {
        BusinessError::invalid("INVALID_JSON", "Provide a valid collaboration command.")
    })?;
    if !raw.is_object() {
        return Err(content_invalid());
    }
    let source = if retain_source {
        Some(
            std::str::from_utf8(&body)
                .map_err(|_| content_invalid())?
                .to_owned(),
        )
    } else {
        None
    };
    Ok((raw, source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;

    #[test]
    fn origins_require_the_exact_https_holding_or_local_port() {
        assert!(valid_origin(
            "acme.example.test",
            "https://acme.example.test"
        ));
        assert!(valid_origin(
            "acme.erpx.localhost:3443",
            "https://acme.erpx.localhost:3443"
        ));
        assert!(!valid_origin(
            "acme.example.test",
            "http://acme.example.test"
        ));
        assert!(!valid_origin("acme.example.test", "https://evil.test"));
        assert!(!valid_origin("acme:3443", "https://acme:3443"));
        assert!(!valid_origin("", "https://"));
        assert!(!valid_origin(
            "acme.example.test/evil",
            "https://acme.example.test/evil"
        ));
        assert!(!valid_origin(
            "acme.example.test?x=1",
            "https://acme.example.test?x=1"
        ));
        assert!(!valid_origin(
            "acme.example.test:8080",
            "https://acme.example.test:8080"
        ));
        assert!(!valid_origin(
            "acme.erpx.localhost:3443",
            "https://acme.erpx.localhost"
        ));
        assert!(valid_origin(
            "north-star.erpx.localhost:3443",
            "https://north-star.erpx.localhost:3443"
        ));
        // Separator or empty-label hosts must not pass through the
        // local-port suffix.
        assert!(!valid_origin(
            "a/b.erpx.localhost:3443",
            "https://a/b.erpx.localhost:3443"
        ));
        assert!(!valid_origin(
            "a@b.erpx.localhost:3443",
            "https://a@b.erpx.localhost:3443"
        ));
        assert!(!valid_origin(
            "a:b.erpx.localhost:3443",
            "https://a:b.erpx.localhost:3443"
        ));
        assert!(!valid_origin(
            ".erpx.localhost:3443",
            "https://.erpx.localhost:3443"
        ));
        assert!(!valid_origin(
            "a..erpx.localhost:3443",
            "https://a..erpx.localhost:3443"
        ));
    }

    #[test]
    fn command_keys_are_bounded_and_unambiguous() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "idempotency-key",
            HeaderValue::from_static("collab-key-0001"),
        );
        assert_eq!(command_key(&headers).unwrap().as_str(), "collab-key-0001");
        headers.append(
            "idempotency-key",
            HeaderValue::from_static("collab-key-0002"),
        );
        assert_eq!(
            command_key(&headers).unwrap_err().code,
            "COLLABORATION_REQUEST_INVALID"
        );
        let mut headers = HeaderMap::new();
        headers.insert("idempotency-key", HeaderValue::from_static("short"));
        assert_eq!(
            command_key(&headers).unwrap_err().code,
            "COMMAND_KEY_REQUIRED"
        );
    }

    #[test]
    fn unique_headers_reject_duplicates_and_invalid_bytes() {
        assert_eq!(
            unique_header(&HeaderMap::new(), header::HOST).unwrap(),
            None
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            HeaderValue::from_bytes(&[b'a', 0xff]).unwrap(),
        );
        assert_eq!(
            unique_header(&headers, header::HOST).unwrap_err().code,
            "COLLABORATION_REQUEST_INVALID"
        );
        let error = request_invalid();
        assert_eq!(
            (error.code, error.message, error.kind),
            (
                "COLLABORATION_REQUEST_INVALID",
                "Use one unambiguous request header value.",
                FailureKind::InvalidInput,
            )
        );
        let error = content_invalid();
        assert_eq!(
            (error.code, error.message, error.kind),
            (
                "COLLABORATION_INPUT_INVALID",
                "Provide a valid collaboration value.",
                FailureKind::InvalidInput,
            )
        );
    }

    #[test]
    fn command_keys_require_the_full_bounded_charset() {
        assert_eq!(
            command_key(&HeaderMap::new()).unwrap_err().code,
            "COMMAND_KEY_REQUIRED"
        );
        for (value, valid) in [
            ("a".repeat(7), false),
            ("a".repeat(8), true),
            ("a".repeat(180), true),
            ("a".repeat(181), false),
            ("bad key-0001".to_owned(), false),
            ("ok_key:1.2-3".to_owned(), true),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert("idempotency-key", HeaderValue::from_str(&value).unwrap());
            let result = command_key(&headers);
            assert_eq!(result.is_ok(), valid, "{value:?}");
            if valid {
                assert_eq!(result.unwrap().as_str(), value);
            }
        }
    }

    #[test]
    fn failure_kinds_keep_their_http_status() {
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            status(FailureKind::Unauthenticated),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(status(FailureKind::Forbidden), StatusCode::FORBIDDEN);
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(status(FailureKind::Conflict), StatusCode::CONFLICT);
        assert_eq!(
            status(FailureKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[tokio::test]
    async fn envelopes_keep_data_error_and_security_headers() {
        let response = bounded(json!({"ok": true}));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"data": {"ok": true}})
        );

        let response = error_response(BusinessError::new(
            FailureKind::Conflict,
            "VERSION_CONFLICT",
            "Reload.",
        ));
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"error": {"code": "VERSION_CONFLICT", "message": "Reload."}})
        );
    }

    #[tokio::test]
    async fn bodies_reject_oversize_and_keep_source_on_request() {
        let filler = "x".repeat(BODY_LIMIT);
        let request = Request::builder()
            .body(Body::from(format!(r#"{{"a":"{filler}"}}"#)))
            .unwrap();
        assert_eq!(
            json_body(request).await.unwrap_err().code,
            "INPUT_TOO_LARGE"
        );

        let request = Request::builder().body(Body::from(r#"{"a":1}"#)).unwrap();
        let (value, source) = json_body_with_source(request, true).await.unwrap();
        assert_eq!(value["a"], 1);
        assert_eq!(source.as_deref(), Some(r#"{"a":1}"#));

        let request = Request::builder().body(Body::from(r#"{"a":1}"#)).unwrap();
        let (_, source) = json_body_with_source(request, false).await.unwrap();
        assert_eq!(source, None);

        let request = Request::builder().body(Body::from("")).unwrap();
        assert_eq!(json_body(request).await.unwrap_err().code, "INVALID_JSON");
    }

    #[tokio::test]
    async fn bodies_are_bounded_json_objects() {
        let request = Request::builder().body(Body::from(r#"{"a":1}"#)).unwrap();
        assert_eq!(json_body(request).await.unwrap()["a"], 1);
        let request = Request::builder().body(Body::from("[]")).unwrap();
        assert_eq!(
            json_body(request).await.unwrap_err().code,
            "COLLABORATION_INPUT_INVALID"
        );
        let request = Request::builder().body(Body::from("not json")).unwrap();
        assert_eq!(json_body(request).await.unwrap_err().code, "INVALID_JSON");
    }
}

//! Shared transport facts for the owner-local Support HTTP routers.
//!
//! These helpers never resolve an Account session, Company scope, purchase
//! entitlement or owner transaction. They validate the registered target,
//! origin/idempotency/bounded JSON and map `BusinessError` to the wire shape.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Request, Response, StatusCode,
    body::to_bytes, header, json, serde_json::Value,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin};

pub type SupportHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OriginPolicy {
    /// The request must carry the exact registered browser origin.
    Required,
    /// The origin header is optional; a supplied value must still match.
    Optional,
}

/// A registered Host/Holding target. The backend owns all session, scope and
/// transaction work behind the target.
pub trait SupportHttpTargetSpec {
    fn host(&self) -> &str;
    fn holding_slug(&self) -> &str;
    fn origin(&self) -> &str;
}

pub fn configuration_invalid(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "Use exact distinct registered Holding targets.")
}

pub fn configure_targets<T: SupportHttpTargetSpec>(
    targets: Vec<T>,
    code: &'static str,
) -> Result<BTreeMap<(String, String), T>, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host().is_empty()
            || target.holding_slug().is_empty()
            || !valid_origin(target.origin())
            || configured
                .insert(
                    (target.host().to_owned(), target.holding_slug().to_owned()),
                    target,
                )
                .is_some()
        {
            return Err(configuration_invalid(code));
        }
    }
    Ok(configured)
}

pub fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Provide a valid Support request.")
}

pub fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "SUPPORT_REQUEST_INVALID",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                BusinessError::invalid("SUPPORT_REQUEST_INVALID", "Use a valid request header.")
            })
        })
        .transpose()
}

pub fn valid_origin(origin: &str) -> bool {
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
                (1..=5).contains(&port.chars().count()) && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

fn target_host(headers: &HeaderMap) -> Result<&str, BusinessError> {
    unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)
}

pub fn selected_target<'a, T>(
    targets: &'a BTreeMap<(String, String), T>,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a T, BusinessError> {
    let host = target_host(headers)?;
    targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

pub struct ParsedSupportBody {
    pub headers: HeaderMap,
    pub body: Value,
}

/// Validate origin and bounded JSON for a preview/read-only POST with no command
/// key. A supplied origin must still match the registered target.
pub async fn parse_json_body(
    request: Request,
    target_origin: &str,
    origin_policy: OriginPolicy,
    body_limit: usize,
) -> Result<ParsedSupportBody, BusinessError> {
    let origin = unique_header(request.headers(), header::ORIGIN)?;
    match origin_policy {
        OriginPolicy::Required if origin != Some(target_origin) => {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        OriginPolicy::Optional if origin.is_some_and(|origin| origin != target_origin) => {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        _ => {}
    }
    if let Some(length) = unique_header(request.headers(), header::CONTENT_LENGTH)?
        && length
            .parse::<usize>()
            .is_ok_and(|length| length > body_limit)
    {
        return Err(too_large(body_limit));
    }
    let headers = request.headers().clone();
    let bytes = to_bytes(request.into_body(), body_limit)
        .await
        .map_err(|_| too_large(body_limit))?;
    let body = serde_json::from_slice::<Value>(&bytes)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
    Ok(ParsedSupportBody { headers, body })
}

pub struct ParsedSupportCommand {
    pub headers: HeaderMap,
    pub key: CommandKey,
    pub body: Value,
}

/// Validate origin, idempotency key and bounded JSON before any business work.
pub async fn parse_command(
    request: Request,
    target_origin: &str,
    origin_policy: OriginPolicy,
    body_limit: usize,
) -> Result<ParsedSupportCommand, BusinessError> {
    let origin = unique_header(request.headers(), header::ORIGIN)?;
    match origin_policy {
        OriginPolicy::Required if origin != Some(target_origin) => {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        OriginPolicy::Optional if origin.is_some_and(|origin| origin != target_origin) => {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        _ => {}
    }
    let key = unique_header(
        request.headers(),
        HeaderName::from_static("idempotency-key"),
    )?
    .filter(|value| !value.is_empty())
    .ok_or_else(|| {
        BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        )
    })
    .and_then(CommandKey::new)?;
    if let Some(length) = unique_header(request.headers(), header::CONTENT_LENGTH)?
        && length
            .parse::<usize>()
            .is_ok_and(|length| length > body_limit)
    {
        return Err(too_large(body_limit));
    }
    let headers = request.headers().clone();
    let bytes = to_bytes(request.into_body(), body_limit)
        .await
        .map_err(|_| too_large(body_limit))?;
    let body = serde_json::from_slice::<Value>(&bytes)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
    Ok(ParsedSupportCommand { headers, key, body })
}

fn too_large(limit: usize) -> BusinessError {
    // `BusinessError` has no 413 kind; `error_response` maps this exact code.
    BusinessError::invalid(
        "BODY_TOO_LARGE",
        if limit >= 100_000 {
            "Shorten the content before saving."
        } else {
            "Use a smaller Support command."
        },
    )
}

/// Parse either no query or exactly one bounded `ticketId` selector.
pub fn ticket_selection_query(raw: Option<&str>) -> Result<Option<String>, BusinessError> {
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let mut selected = None;
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(missing)?;
        if key != "ticketId" || selected.is_some() {
            return Err(missing());
        }
        if value.is_empty()
            || value.chars().count() > 200
            || value
                .bytes()
                .any(|byte| byte.is_ascii_control() || matches!(byte, b'%' | b'+' | b' '))
        {
            return Err(validation_failed());
        }
        selected = Some(value.to_owned());
    }
    Ok(selected)
}

/// Reject all query selectors on endpoints that accept none.
pub fn no_query(raw: Option<&str>) -> Result<(), BusinessError> {
    match raw {
        None | Some("") => Ok(()),
        Some(_) => Err(validation_failed()),
    }
}

pub fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub fn error_response(error: BusinessError) -> Response {
    let status = if error.code == "BODY_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        status(error.kind)
    };
    (
        status,
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

pub fn data_response(value: Value, status: StatusCode) -> Response {
    let mut response = (status, Json(json!({"data": value}))).into_response();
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

pub fn ok(value: Value) -> Response {
    data_response(value, StatusCode::OK)
}

pub fn created(value: Value) -> Response {
    data_response(value, StatusCode::CREATED)
}

pub fn not_found_source() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "RECORD_NOT_FOUND",
        "The notification source is not available.",
    )
}

#[cfg(test)]
pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};

    struct ThreadWake(std::thread::Thread);
    impl Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = Waker::from(Arc::new(ThreadWake(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = Box::pin(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_and_selection_validation_is_strict() {
        assert!(valid_origin("https://acme.example.test"));
        assert!(valid_origin("https://acme.example.test:8443"));
        for invalid in [
            "http://acme.example.test",
            "https://",
            "https://acme.example.test/path",
            "https://acme.example.test:",
            "https://acme.example.test:abc",
        ] {
            assert!(!valid_origin(invalid), "{invalid}");
        }
        assert_eq!(
            ticket_selection_query(Some("ticketId=ticket-1")).unwrap(),
            Some("ticket-1".into())
        );
        assert_eq!(ticket_selection_query(None).unwrap(), None);
        for invalid in [
            "ticketId=",
            "ticketId=a&ticketId=b",
            "bindingId=binding-1",
            "ticketId=a&other=b",
            "ticketId=a%20b",
        ] {
            assert!(ticket_selection_query(Some(invalid)).is_err(), "{invalid}");
        }
        assert!(no_query(None).is_ok());
        assert!(no_query(Some("ticketId=a")).is_err());
    }

    fn body_bytes(response: Response) -> Vec<u8> {
        block_on(to_bytes(response.into_body(), 65_536)).unwrap().to_vec()
    }

    fn error_triple(error: &BusinessError) -> (FailureKind, &'static str, &'static str) {
        (error.kind, error.code, error.message)
    }

    #[test]
    fn error_response_pins_exact_status_and_bytes_for_every_kind() {
        use FailureKind::*;
        let cases = [
            (InvalidInput, "VALIDATION_FAILED", "Provide a valid Support request.", StatusCode::UNPROCESSABLE_ENTITY),
            (Unauthenticated, "AUTH_REQUIRED", "Sign in.", StatusCode::UNAUTHORIZED),
            (Forbidden, "ORIGIN_FORBIDDEN", "Use the application origin.", StatusCode::FORBIDDEN),
            (NotFound, "NOT_FOUND", "Not found.", StatusCode::NOT_FOUND),
            (Conflict, "VERSION_CONFLICT", "Stale version.", StatusCode::CONFLICT),
            (Unavailable, "TARGET_UNAVAILABLE", "Unavailable.", StatusCode::SERVICE_UNAVAILABLE),
        ];
        for (kind, code, message, expected_status) in cases {
            let response = error_response(BusinessError::new(kind, code, message));
            assert_eq!(response.status(), expected_status, "{code}");
            assert_eq!(
                body_bytes(response),
                format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#).as_bytes(),
                "{code}"
            );
        }
        // BODY_TOO_LARGE is the one code with a dedicated status, from either limit message.
        for message in ["Use a smaller Support command.", "Shorten the content before saving."] {
            let response = error_response(BusinessError::invalid("BODY_TOO_LARGE", message));
            assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE, "{message}");
            assert_eq!(
                body_bytes(response),
                format!(r#"{{"error":{{"code":"BODY_TOO_LARGE","message":"{message}"}}}}"#).as_bytes(),
                "{message}"
            );
        }
    }

    #[test]
    fn data_responses_pin_exact_bytes_and_security_headers() {
        let response = ok(json!({"ready": true}));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "private, no-store");
        assert_eq!(response.headers().get(header::REFERRER_POLICY).unwrap(), "no-referrer");
        assert_eq!(response.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(), "nosniff");
        assert_eq!(body_bytes(response), br#"{"data":{"ready":true}}"#.as_slice());

        let response = created(json!({"id": "ticket-1"}));
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "private, no-store");
        assert_eq!(body_bytes(response), br#"{"data":{"id":"ticket-1"}}"#.as_slice());
    }

    #[test]
    fn shared_errors_pin_exact_code_message_and_kind() {
        assert_eq!(
            error_triple(&missing()),
            (FailureKind::NotFound, "NOT_FOUND", "Not found.")
        );
        assert_eq!(
            error_triple(&validation_failed()),
            (FailureKind::InvalidInput, "VALIDATION_FAILED", "Provide a valid Support request.")
        );
        assert_eq!(
            error_triple(&not_found_source()),
            (FailureKind::NotFound, "RECORD_NOT_FOUND", "The notification source is not available.")
        );
        assert_eq!(
            error_triple(&configuration_invalid("SUPPORT_READ_CONFIGURATION_INVALID")),
            (FailureKind::InvalidInput, "SUPPORT_READ_CONFIGURATION_INVALID", "Use exact distinct registered Holding targets.")
        );
        // The same pairs survive the wire mapping unchanged.
        let response = error_response(not_found_source());
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            body_bytes(response),
            br#"{"error":{"code":"RECORD_NOT_FOUND","message":"The notification source is not available."}}"#.as_slice()
        );
    }

    #[test]
    fn selection_errors_distinguish_not_found_from_validation() {
        for raw in ["ticketId", "bindingId=binding-1", "ticketId=a&ticketId=b", "ticketId=a&other=b"] {
            assert_eq!(
                error_triple(&ticket_selection_query(Some(raw)).err().unwrap()),
                (FailureKind::NotFound, "NOT_FOUND", "Not found."),
                "{raw}"
            );
        }
        for raw in ["ticketId=", "ticketId=a%20b", "ticketId=a+b", "ticketId=a b"] {
            assert_eq!(
                error_triple(&ticket_selection_query(Some(raw)).err().unwrap()),
                (FailureKind::InvalidInput, "VALIDATION_FAILED", "Provide a valid Support request."),
                "{raw}"
            );
        }
        let too_long = format!("ticketId={}", "a".repeat(201));
        assert_eq!(ticket_selection_query(Some(&too_long)).err().unwrap().code, "VALIDATION_FAILED");
        let at_limit = format!("ticketId={}", "a".repeat(200));
        assert_eq!(ticket_selection_query(Some(&at_limit)).unwrap(), Some("a".repeat(200)));
        assert_eq!(
            error_triple(&no_query(Some("ticketId=a")).err().unwrap()),
            (FailureKind::InvalidInput, "VALIDATION_FAILED", "Provide a valid Support request.")
        );
        assert!(no_query(Some("")).is_ok());
    }

    #[test]
    fn origin_validation_pins_port_and_host_boundaries() {
        assert!(valid_origin("https://acme.example.test:65535"));
        for invalid in [
            "https://acme.example.test:655350",
            "https://user@acme.example.test",
            "https://acme.example.test?x=1",
            "https://acme.example.test#frag",
            "https://acme.example.test:443:8443",
            "https://:443",
        ] {
            assert!(!valid_origin(invalid), "{invalid}");
        }
    }

    #[derive(Clone)]
    struct RawTarget {
        host: &'static str,
        slug: &'static str,
        origin: &'static str,
    }

    impl SupportHttpTargetSpec for RawTarget {
        fn host(&self) -> &str {
            self.host
        }
        fn holding_slug(&self) -> &str {
            self.slug
        }
        fn origin(&self) -> &str {
            self.origin
        }
    }

    fn raw_target() -> RawTarget {
        RawTarget {
            host: "acme.example.test",
            slug: "acme",
            origin: "https://acme.example.test",
        }
    }

    #[test]
    fn configure_targets_rejects_duplicates_empty_and_bad_origin() {
        let configured = configure_targets(vec![raw_target()], "SUPPORT_TEST_CONFIGURATION_INVALID").unwrap();
        assert_eq!(configured.len(), 1);
        let expected = (
            FailureKind::InvalidInput,
            "SUPPORT_TEST_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        );
        for targets in [
            vec![raw_target(), raw_target()],
            vec![RawTarget { host: "", ..raw_target() }],
            vec![RawTarget { slug: "", ..raw_target() }],
            vec![RawTarget { origin: "http://acme.example.test", ..raw_target() }],
        ] {
            assert_eq!(
                error_triple(&configure_targets(targets, "SUPPORT_TEST_CONFIGURATION_INVALID").err().unwrap()),
                expected
            );
        }
    }

    #[test]
    fn selected_target_requires_registered_host_and_slug() {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let targets = configure_targets(vec![raw_target()], "SUPPORT_TEST_CONFIGURATION_INVALID").unwrap();
        let with_host = |host: Option<&str>| {
            let mut builder = Request::builder().uri("/support");
            if let Some(host) = host {
                builder = builder.header("host", host);
            }
            builder.body(Body::empty()).unwrap()
        };
        assert_eq!(selected_target(&targets, with_host(Some("acme.example.test")).headers(), "acme").unwrap().origin, "https://acme.example.test");
        for (host, slug) in [(None, "acme"), (Some("other.example.test"), "acme"), (Some("acme.example.test"), "other")] {
            assert_eq!(
                error_triple(&selected_target(&targets, with_host(host).headers(), slug).err().unwrap()),
                (FailureKind::NotFound, "NOT_FOUND", "Not found."),
                "{host:?}/{slug}"
            );
        }
    }

    fn request(headers: &[(&str, &str)], body: &str) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let mut builder = Request::builder().uri("/support").method("POST");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    #[test]
    fn parse_json_body_pins_origin_json_and_size_errors() {
        let origin = "https://acme.example.test";
        let forbidden = (FailureKind::Forbidden, "ORIGIN_FORBIDDEN", "Use the application origin.");
        // Required: missing or foreign origin is forbidden before the body is read.
        for headers in [&[][..], &[("origin", "https://evil.example.test")][..]] {
            assert_eq!(
                error_triple(&block_on(parse_json_body(request(headers, "{}"), origin, OriginPolicy::Required, 1024)).err().unwrap()),
                forbidden
            );
        }
        // Optional: absent origin passes, a foreign one does not, the registered one does.
        assert!(block_on(parse_json_body(request(&[], "{}"), origin, OriginPolicy::Optional, 1024)).is_ok());
        assert_eq!(
            error_triple(&block_on(parse_json_body(request(&[("origin", "https://evil.example.test")], "{}"), origin, OriginPolicy::Optional, 1024)).err().unwrap()),
            forbidden
        );
        let parsed = block_on(parse_json_body(
            request(&[("origin", origin)], r#"{"ticketId":"ticket-1"}"#),
            origin,
            OriginPolicy::Required,
            1024,
        ))
        .unwrap();
        assert_eq!(parsed.body, json!({"ticketId": "ticket-1"}));
        // Invalid JSON and both size messages keep their exact pair.
        assert_eq!(
            error_triple(&block_on(parse_json_body(request(&[("origin", origin)], "{"), origin, OriginPolicy::Required, 1024)).err().unwrap()),
            (FailureKind::InvalidInput, "INVALID_JSON", "Use valid JSON.")
        );
        assert_eq!(
            error_triple(&block_on(parse_json_body(request(&[("origin", origin), ("content-length", "2048")], "{}"), origin, OriginPolicy::Required, 1024)).err().unwrap()),
            (FailureKind::InvalidInput, "BODY_TOO_LARGE", "Use a smaller Support command.")
        );
        assert_eq!(
            error_triple(&block_on(parse_json_body(request(&[("origin", origin), ("content-length", "200000")], "{}"), origin, OriginPolicy::Required, 100_000)).err().unwrap()),
            (FailureKind::InvalidInput, "BODY_TOO_LARGE", "Shorten the content before saving.")
        );
        // A streamed body past the limit is too large even without Content-Length.
        assert!(block_on(parse_json_body(
            request(&[("origin", origin)], &" ".repeat(2048)),
            origin,
            OriginPolicy::Required,
            1024,
        ))
        .is_err());
    }

    #[test]
    fn parse_command_pins_key_origin_and_duplicate_header_errors() {
        let origin = "https://acme.example.test";
        let key_required = (
            FailureKind::InvalidInput,
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        );
        // Missing and malformed keys share the exact pair the TS native command raises.
        for headers in [&[][..], &[("idempotency-key", "short")][..], &[("idempotency-key", "bad key!")][..]] {
            assert_eq!(
                error_triple(&block_on(parse_command(request(headers, "{}"), origin, OriginPolicy::Optional, 1024)).err().unwrap()),
                key_required
            );
        }
        let parsed = block_on(parse_command(
            request(&[("idempotency-key", "command-key-0001")], r#"{"ok":true}"#),
            origin,
            OriginPolicy::Optional,
            1024,
        ))
        .unwrap();
        assert_eq!(parsed.key.as_str(), "command-key-0001");
        assert_eq!(parsed.body, json!({"ok": true}));
        // Duplicate single-value headers are ambiguous, on either guarded header.
        assert_eq!(
            error_triple(&block_on(parse_command(
                request(&[("idempotency-key", "command-key-0001"), ("idempotency-key", "command-key-0002")], "{}"),
                origin,
                OriginPolicy::Optional,
                1024,
            ))
            .err().unwrap()),
            (FailureKind::InvalidInput, "SUPPORT_REQUEST_INVALID", "Use one unambiguous request header value.")
        );
        assert_eq!(
            error_triple(&block_on(parse_json_body(
                request(&[("origin", origin), ("origin", origin)], "{}"),
                origin,
                OriginPolicy::Required,
                1024,
            ))
            .err().unwrap()),
            (FailureKind::InvalidInput, "SUPPORT_REQUEST_INVALID", "Use one unambiguous request header value.")
        );
    }

    #[test]
    fn errors_map_to_the_expected_status_and_shape() {
        let response = error_response(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Not found.",
        ));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let response = error_response(BusinessError::invalid(
            "BODY_TOO_LARGE",
            "Use a smaller Support command.",
        ));
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        let response = ok(json!({"ready": true}));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
    }

    #[test]
    fn ticket_selection_bounds_count_unicode_scalars() {
        let at_limit = format!("ticketId={}", "ก".repeat(200));
        assert!(ticket_selection_query(Some(&at_limit)).is_ok());
        let over = format!("ticketId={}", "😀".repeat(201));
        assert!(ticket_selection_query(Some(&over)).is_err());
    }
}

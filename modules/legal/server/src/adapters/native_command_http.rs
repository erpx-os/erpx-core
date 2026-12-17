//! Owner-local ingress for the ledger-only Legal workflow command.
//!
//! The envelope carries the caller's exact workflow receipt facts. Transport
//! facts only: registered Host/Holding target, exact origin, one
//! Idempotency-Key, bounded JSON and the three required caller context headers.
//! No session, authority, SQL or business write lives here; the composition
//! backend owns the serializable Holding unit and the receipt/audit/outbox
//! ledger.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;

pub(crate) const CONTEXT_COMPANY_HEADER: HeaderName =
    HeaderName::from_static("x-erpx-context-company");
pub(crate) const CONTEXT_USER_HEADER: HeaderName = HeaderName::from_static("x-erpx-context-user");
pub(crate) const CONTEXT_ASSIGNMENT_HEADER: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment");

/// The single bounded workflow receipt envelope admitted by this route.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeLegalCommand {
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
    #[serde(default)]
    pub now: i64,
}

pub type NativeLegalCommandFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct NativeLegalCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a NativeLegalCommand,
    pub key: &'a CommandKey,
}

/// Composition-owned ledger backend. It opens the one serializable Holding unit.
pub trait NativeLegalCommandBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: NativeLegalCommandRequest<'a>,
    ) -> NativeLegalCommandFuture<'a, Value>;
}

pub struct NativeLegalCommandTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact registered browser origin for this Holding.
    pub origin: String,
    pub backend: Arc<dyn NativeLegalCommandBackend>,
}

struct LegalNativeCommandState {
    targets: BTreeMap<(String, String), NativeLegalCommandTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_NATIVE_COMMAND_INVALID",
        "Use one bounded Legal native command.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn error_response(error: BusinessError) -> Response {
    let status = if error.code == "BODY_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        match error.kind {
            FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
            FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
            FailureKind::Forbidden => StatusCode::FORBIDDEN,
            FailureKind::NotFound => StatusCode::NOT_FOUND,
            FailureKind::Conflict => StatusCode::CONFLICT,
            FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        }
    };
    (
        status,
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn ok(value: Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": value}))).into_response();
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

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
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
            })
    })
}

fn configure_targets(
    targets: Vec<NativeLegalCommandTarget>,
) -> Result<BTreeMap<(String, String), NativeLegalCommandTarget>, BusinessError> {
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
                "LEGAL_NATIVE_COMMAND_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(configured)
}

fn selected_target<'a>(
    targets: &'a BTreeMap<(String, String), NativeLegalCommandTarget>,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeLegalCommandTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

struct ParsedLegalCommand {
    headers: HeaderMap,
    key: CommandKey,
    body: Value,
}

/// Validate the exact origin, one Idempotency-Key and bounded JSON before any
/// ledger work. The origin is required for a Legal workflow command.
async fn parse_command(
    request: Request,
    target_origin: &str,
    body_limit: usize,
) -> Result<ParsedLegalCommand, BusinessError> {
    let origin = unique_header(request.headers(), header::ORIGIN)?;
    if origin != Some(target_origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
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
        return Err(BusinessError::invalid(
            "BODY_TOO_LARGE",
            "Shorten the content before saving.",
        ));
    }
    let headers = request.headers().clone();
    let bytes = to_bytes(request.into_body(), body_limit)
        .await
        .map_err(|_| {
            BusinessError::invalid("BODY_TOO_LARGE", "Shorten the content before saving.")
        })?;
    let body = serde_json::from_slice::<Value>(&bytes)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
    Ok(ParsedLegalCommand { headers, key, body })
}

fn no_query(raw: Option<&str>) -> Result<(), BusinessError> {
    match raw {
        None | Some("") => Ok(()),
        Some(_) => Err(invalid()),
    }
}

/// Reject any envelope that is malformed before any owner I/O. The result and
/// authority byte bounds match the caller's workflow receipt contract.
pub fn admit(command: &NativeLegalCommand) -> Result<(), BusinessError> {
    if command.operation.is_empty()
        || command.operation.chars().count() > 180
        || !command
            .operation
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        || command.record_id.is_empty()
        || command.record_id.chars().count() > 200
        || command
            .record_id
            .bytes()
            .any(|byte| byte.is_ascii_control())
        || command.request_hash.chars().count() != 64
        || !command
            .request_hash
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
        || !command.authority.is_object()
        || command.result.to_string().chars().count() > 64 * 1024
        || command.authority.to_string().chars().count() > 16 * 1024
        || command.now < 0
    {
        return Err(invalid());
    }
    Ok(())
}

/// Read one required, unambiguous caller context header.
pub(crate) fn context_header(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
}

fn require_context(headers: &HeaderMap) -> Result<(), BusinessError> {
    for name in [
        CONTEXT_COMPANY_HEADER.clone(),
        CONTEXT_USER_HEADER.clone(),
        CONTEXT_ASSIGNMENT_HEADER.clone(),
    ] {
        if unique_header(headers, name)?
            .filter(|value| !value.is_empty())
            .is_none()
        {
            return Err(BusinessError::invalid(
                "LEGAL_NATIVE_COMMAND_CONTEXT_REQUIRED",
                "The current caller context is unavailable.",
            ));
        }
    }
    Ok(())
}

/// Router for the one Legal workflow receipt route. Composition mounts this on
/// the private native listener; there is no TypeScript ledger fallback.
pub fn native_legal_command_router(
    targets: Vec<NativeLegalCommandTarget>,
) -> Result<Router, BusinessError> {
    let configured = configure_targets(targets)?;
    if configured.is_empty() {
        return Err(invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/legal/native-command",
            post(native_command),
        )
        .with_state(Arc::new(LegalNativeCommandState {
            targets: configured,
        })))
}

async fn native_command(
    State(state): State<Arc<LegalNativeCommandState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = selected_target(&state.targets, request.headers(), &slug)?;
        no_query(request.uri().query())?;
        let parsed = parse_command(request, &target.origin, BODY_LIMIT).await?;
        require_context(&parsed.headers)?;
        let command: NativeLegalCommand =
            serde_json::from_value(parsed.body).map_err(|_| invalid())?;
        admit(&command)?;
        target
            .backend
            .execute(NativeLegalCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                command: &command,
                key: &parsed.key,
            })
            .await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn command() -> NativeLegalCommand {
        NativeLegalCommand {
            operation: "legal.item.create".to_owned(),
            record_id: "item-1".to_owned(),
            request_hash: "a".repeat(64),
            result: serde_json::json!({"id":"item-1","version":1}),
            authority: serde_json::json!({"companyId":"company","assignmentId":"assignment"}),
            now: 1,
        }
    }

    #[derive(Default)]
    struct Backend {
        calls: AtomicUsize,
    }

    impl NativeLegalCommandBackend for Backend {
        fn execute<'a>(
            &'a self,
            _request: NativeLegalCommandRequest<'a>,
        ) -> NativeLegalCommandFuture<'a, Value> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(serde_json::json!({"stored":true})) })
        }
    }

    fn target(backend: Arc<Backend>) -> NativeLegalCommandTarget {
        NativeLegalCommandTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend,
        }
    }

    fn post(uri: &str) -> Request {
        Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("idempotency-key", "legal-command-key-1")
            .header("content-type", "application/json")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-assignment", "assignment-1")
            .body(Body::from(serde_json::to_vec(&command()).unwrap()))
            .unwrap()
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::sync::Arc;
        use std::task::{Context, Poll, Wake, Waker};
        struct ThreadWake(std::thread::Thread);
        impl Wake for ThreadWake {
            fn wake(self: Arc<Self>) {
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

    #[test]
    fn admits_only_a_bounded_envelope() {
        assert!(admit(&command()).is_ok());
        let mut bad = command();
        bad.operation = "bad operation".to_owned();
        assert!(admit(&bad).is_err());
        bad = command();
        bad.record_id = "bad\nid".to_owned();
        assert!(admit(&bad).is_err());
        bad = command();
        bad.request_hash = "xyz".to_owned();
        assert!(admit(&bad).is_err());
        bad = command();
        bad.authority = serde_json::json!(["array"]);
        assert!(admit(&bad).is_err());
        bad = command();
        bad.result = serde_json::json!("x".repeat(64 * 1024 + 1));
        assert!(admit(&bad).is_err());
        bad = command();
        bad.authority = serde_json::json!({"x": "y".repeat(16 * 1024 + 1)});
        assert!(admit(&bad).is_err());
    }

    #[test]
    fn envelope_bounds_count_unicode_scalars() {
        let mut wide = command();
        wide.record_id = "\u{00e9}".repeat(200);
        assert!(admit(&wide).is_ok());
        wide.record_id = "\u{00e9}".repeat(201);
        assert!(admit(&wide).is_err());
        let mut wide_result = command();
        wide_result.result = serde_json::json!({"note": "\u{00e9}".repeat(65_525)});
        assert!(admit(&wide_result).is_ok());
        wide_result.result = serde_json::json!({"note": "\u{00e9}".repeat(65_526)});
        assert!(admit(&wide_result).is_err());
        let mut wide_authority = command();
        wide_authority.authority = serde_json::json!({"companyId": "\u{00e9}".repeat(16_368)});
        assert!(admit(&wide_authority).is_ok());
        wide_authority.authority = serde_json::json!({"companyId": "\u{00e9}".repeat(16_369)});
        assert!(admit(&wide_authority).is_err());
    }

    #[test]
    fn accepts_a_valid_command_and_fails_closed_on_missing_context() {
        let backend = Arc::new(Backend::default());
        let configured = configure_targets(vec![target(backend.clone())]).unwrap();
        let state = Arc::new(LegalNativeCommandState {
            targets: configured,
        });
        let response = block_on(native_command(
            State(state.clone()),
            Path("acme".to_owned()),
            post("/api/v1/holdings/acme/legal/native-command"),
        ));
        assert_eq!(response.status(), 200);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);

        let mut request = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/legal/native-command")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("idempotency-key", "legal-command-key-1")
            .header("content-type", "application/json")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-user", "user-1")
            .body(Body::from(serde_json::to_vec(&command()).unwrap()))
            .unwrap();
        request.headers_mut().remove("x-erpx-context-assignment");
        let response = block_on(native_command(
            State(state),
            Path("acme".to_owned()),
            request,
        ));
        assert_eq!(response.status(), 422);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn duplicate_targets_are_rejected() {
        let backend = Arc::new(Backend::default());
        assert!(native_legal_command_router(vec![target(backend)]).is_ok());
        let backend = Arc::new(Backend::default());
        assert!(
            native_legal_command_router(vec![target(backend.clone()), target(backend),]).is_err()
        );
    }
}

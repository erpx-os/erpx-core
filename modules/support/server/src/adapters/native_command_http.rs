//! Owner-local ingress for the ledger-only Support workflow command.
//!
//! The envelope carries the caller's exact workflow receipt facts. Transport
//! facts only: registered Host/Holding target, exact origin, one Idempotency-Key,
//! bounded JSON and the three required caller context headers. No session,
//! authority, SQL or business write lives here; the composition backend owns
//! the serializable Holding unit and the receipt/audit/outbox ledger.
use crate::adapters::support_http::{
    OriginPolicy, SupportHttpFuture, SupportHttpTargetSpec, configure_targets, error_response,
    no_query, ok, parse_command, selected_target, unique_header,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, Path, Request, Response, Router, State, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;

pub(crate) const CONTEXT_COMPANY_HEADER: HeaderName =
    HeaderName::from_static("x-erpx-context-company");
pub(crate) const CONTEXT_USER_HEADER: HeaderName = HeaderName::from_static("x-erpx-context-user");
pub(crate) const CONTEXT_ASSIGNMENT_HEADER: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment");

/// The single bounded workflow receipt envelope admitted by this route.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeSupportCommand {
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
    #[serde(default)]
    pub now: i64,
}

pub type NativeSupportCommandFuture<'a, T> = SupportHttpFuture<'a, T>;

pub struct NativeSupportCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a NativeSupportCommand,
    pub key: &'a CommandKey,
}

/// Composition-owned ledger backend. It opens the one serializable Holding unit.
pub trait NativeSupportCommandBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: NativeSupportCommandRequest<'a>,
    ) -> NativeSupportCommandFuture<'a, Value>;
}

pub struct NativeSupportCommandTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact registered browser origin for this Holding.
    pub origin: String,
    pub backend: Arc<dyn NativeSupportCommandBackend>,
}

impl SupportHttpTargetSpec for NativeSupportCommandTarget {
    fn host(&self) -> &str {
        &self.host
    }
    fn holding_slug(&self) -> &str {
        &self.holding_slug
    }
    fn origin(&self) -> &str {
        &self.origin
    }
}

struct SupportNativeCommandState {
    targets: BTreeMap<(String, String), NativeSupportCommandTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "SUPPORT_NATIVE_COMMAND_INVALID",
        "Use one bounded Support native command.",
    )
}

/// Reject any envelope that is malformed before any owner I/O. The result and
/// authority byte bounds match the caller's workflow receipt contract.
pub fn admit(command: &NativeSupportCommand) -> Result<(), BusinessError> {
    if command.operation.is_empty()
        || command.operation.chars().count() > 180
        || !command
            .operation
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        || command.record_id.is_empty()
        || command.record_id.chars().count() > 200
        || command.record_id.bytes().any(|byte| byte.is_ascii_control())
        || command.request_hash.chars().count() != 64
        || !command.request_hash.bytes().all(|byte| byte.is_ascii_hexdigit())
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
        if unique_header(headers, name)?.filter(|value| !value.is_empty()).is_none() {
            return Err(BusinessError::invalid(
                "SUPPORT_NATIVE_COMMAND_CONTEXT_REQUIRED",
                "The current caller context is unavailable.",
            ));
        }
    }
    Ok(())
}

/// Router for the one Support workflow receipt route. Composition mounts this
/// on the private native listener; there is no TypeScript ledger fallback.
pub fn native_support_command_router(
    targets: Vec<NativeSupportCommandTarget>,
) -> Result<Router, BusinessError> {
    let configured = configure_targets(targets, "SUPPORT_NATIVE_COMMAND_CONFIG_INVALID")?;
    if configured.is_empty() {
        return Err(invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/support/native-command",
            post(native_command),
        )
        .with_state(Arc::new(SupportNativeCommandState {
            targets: configured,
        })))
}

async fn native_command(
    State(state): State<Arc<SupportNativeCommandState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = selected_target(&state.targets, request.headers(), &slug)?;
        no_query(request.uri().query())?;
        let parsed = parse_command(request, &target.origin, OriginPolicy::Required, BODY_LIMIT).await?;
        require_context(&parsed.headers)?;
        let command: NativeSupportCommand =
            serde_json::from_value(parsed.body).map_err(|_| invalid())?;
        admit(&command)?;
        target
            .backend
            .execute(NativeSupportCommandRequest {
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
    use crate::adapters::support_http::block_on;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn command() -> NativeSupportCommand {
        NativeSupportCommand {
            operation: "support.ticket.approve".to_owned(),
            record_id: "ticket-1".to_owned(),
            request_hash: "a".repeat(64),
            result: serde_json::json!({"id":"ticket-1","version":1}),
            authority: serde_json::json!({"companyId":"company","assignmentId":"assignment"}),
            now: 1,
        }
    }

    #[derive(Default)]
    struct Backend {
        calls: AtomicUsize,
    }

    impl NativeSupportCommandBackend for Backend {
        fn execute<'a>(
            &'a self,
            _request: NativeSupportCommandRequest<'a>,
        ) -> NativeSupportCommandFuture<'a, Value> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(serde_json::json!({"stored":true})) })
        }
    }

    fn target(backend: Arc<Backend>) -> NativeSupportCommandTarget {
        NativeSupportCommandTarget {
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
            .header("idempotency-key", "support-command-key-1")
            .header("content-type", "application/json")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-assignment", "assignment-1")
            .body(Body::from(serde_json::to_vec(&command()).unwrap()))
            .unwrap()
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
    fn accepts_a_valid_command_and_fails_closed_on_missing_context() {
        let backend = Arc::new(Backend::default());
        let configured = configure_targets(vec![target(backend.clone())], "INVALID").unwrap();
        let state = Arc::new(SupportNativeCommandState { targets: configured });
        let response = block_on(native_command(
            State(state.clone()),
            Path("acme".to_owned()),
            post("/api/v1/holdings/acme/support/native-command"),
        ));
        assert_eq!(response.status(), 200);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);

        let mut request = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/support/native-command")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("idempotency-key", "support-command-key-1")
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
        let error = match native_support_command_router(vec![
            target(backend.clone()),
            target(backend),
        ]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(error.code, "SUPPORT_NATIVE_COMMAND_CONFIG_INVALID");
    }

    #[test]
    fn admit_bounds_count_unicode_scalars() {
        let mut wide = command();
        wide.record_id = "😀".repeat(200);
        assert!(admit(&wide).is_ok());
        wide.record_id = "😀".repeat(201);
        assert!(admit(&wide).is_err());
        let mut wide = command();
        wide.result = serde_json::json!("é".repeat(64 * 1024 - 2));
        assert!(admit(&wide).is_ok());
        wide.result = serde_json::json!("é".repeat(64 * 1024 - 1));
        assert!(admit(&wide).is_err());
    }
}

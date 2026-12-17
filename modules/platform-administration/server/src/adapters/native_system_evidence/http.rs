//! Owner-local axum ingress for the native system-evidence bind.
//!
//! Transport facts only: exact registered Holding Host/Origin, one bounded
//! JSON body, one strict Idempotency-Key, and business-error mapping. The
//! composition backend resolves the Account session, Company scope, fresh
//! MFA and the serializable owner unit behind [`SystemEvidenceHttpBackend`];
//! this router never mints an actor and contains no SQL.

use crate::adapters::native_system_evidence::domain::{SystemEvidenceTarget, valid_id};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::Arc,
};

const BODY_LIMIT: usize = 256 * 1024;
const KEY_LIMIT: usize = 180;

pub type SystemEvidenceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// One evidence-bind command transported to the composition backend.
#[derive(Clone, Debug)]
pub struct SystemEvidenceBindCommand {
    pub target: SystemEvidenceTarget,
    pub id: String,
    pub input: Value,
    pub idempotency_key: String,
}

pub struct SystemEvidenceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: SystemEvidenceBindCommand,
}

#[derive(Clone, Debug, Default)]
pub struct SystemEvidenceHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl SystemEvidenceHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned session/scope/MFA/owner-unit adapter.
pub trait SystemEvidenceHttpBackend: Send + Sync {
    fn bind<'a>(
        &'a self,
        request: SystemEvidenceHttpRequest<'a>,
    ) -> SystemEvidenceHttpFuture<'a, SystemEvidenceHttpResponse>;
}

pub struct SystemEvidenceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn SystemEvidenceHttpBackend>,
}

struct SystemEvidenceHttpState {
    targets: BTreeMap<(String, String), SystemEvidenceHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "SYSTEM_EVIDENCE_REQUEST_INVALID",
        "Invalid system-evidence request.",
    )
}
fn key_required() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "COMMAND_KEY_REQUIRED",
        "Idempotency-Key is required.",
    )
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
        "SYSTEM_EVIDENCE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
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
fn valid_key(key: &str) -> bool {
    (8..=KEY_LIMIT).contains(&key.chars().count())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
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
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}
fn bounded_headers(response: &mut Response) {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
}
fn respond(result: Result<SystemEvidenceHttpResponse, BusinessError>) -> Response {
    match result {
        Ok(response) => {
            let mut out = (StatusCode::OK, Json(response.value())).into_response();
            bounded_headers(&mut out);
            out
        }
        Err(error) => error_response(error),
    }
}
fn target<'a>(
    state: &'a SystemEvidenceHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SystemEvidenceHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn require_origin(
    target: &SystemEvidenceHttpTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)?.is_some_and(|value| value != target.origin) {
        return Err(origin_forbidden());
    }
    Ok(())
}
async fn command_body(request: Request) -> Result<(HeaderMap, String, Value), Box<Response>> {
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return Err(Box::new(error_response(malformed()))),
    };
    let key = match unique_header(&headers, HeaderName::from_static("idempotency-key")) {
        Ok(Some(key)) if valid_key(key) => key.to_owned(),
        _ => return Err(Box::new(error_response(key_required()))),
    };
    match unique_header(&headers, header::CONTENT_TYPE) {
        Ok(Some(value)) if value.starts_with("application/json") => {}
        _ => return Err(Box::new(error_response(malformed()))),
    }
    let value: Value = match serde_json::from_slice::<Value>(&body) {
        Ok(value) if value.is_object() => value,
        _ => return Err(Box::new(error_response(malformed()))),
    };
    Ok((headers, key, value))
}
async fn run(
    state: &SystemEvidenceHttpState,
    slug: &str,
    headers: &HeaderMap,
    command: SystemEvidenceBindCommand,
) -> Result<SystemEvidenceHttpResponse, BusinessError> {
    if !valid_id(&command.id) {
        return Err(malformed());
    }
    let found = target(state, headers, slug)?;
    require_origin(found, headers)?;
    let host = unique_header(headers, header::HOST)?.ok_or_else(missing)?.to_owned();
    found
        .backend
        .bind(SystemEvidenceHttpRequest {
            host: &host,
            holding_slug: slug,
            headers,
            command,
        })
        .await
}

macro_rules! evidence_command {
    ($name:ident, $target:expr) => {
        async fn $name(
            State(state): State<Arc<SystemEvidenceHttpState>>,
            Path((slug, id)): Path<(String, String)>,
            request: Request,
        ) -> Response {
            let (headers, key, value) = match command_body(request).await {
                Ok(parts) => parts,
                Err(response) => return *response,
            };
            respond(
                run(
                    &state,
                    &slug,
                    &headers,
                    SystemEvidenceBindCommand {
                        target: $target,
                        id,
                        input: value,
                        idempotency_key: key,
                    },
                )
                .await,
            )
        }
    };
}

evidence_command!(review_evidence, SystemEvidenceTarget::IamReview);
evidence_command!(migration_evidence, SystemEvidenceTarget::IamMigration);
evidence_command!(
    provisioning_evidence,
    SystemEvidenceTarget::PeopleProvisionOperation
);

/// Router for the three retained evidence-bind POST routes.
pub fn system_evidence_router(
    targets: Vec<SystemEvidenceHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/iam/reviews/{review_id}/evidence",
            post(review_evidence),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/migrations/{migration_id}/evidence",
            post(migration_evidence),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/provisioning/{operation_id}/evidence",
            post(provisioning_evidence),
        )
        .with_state(Arc::new(SystemEvidenceHttpState {
            targets: configured,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    impl SystemEvidenceHttpBackend for Probe {
        fn bind<'a>(
            &'a self,
            request: SystemEvidenceHttpRequest<'a>,
        ) -> SystemEvidenceHttpFuture<'a, SystemEvidenceHttpResponse> {
            self.seen.lock().unwrap().push(format!(
                "{:?}:{}:{}",
                request.command.target, request.command.id, request.command.idempotency_key
            ));
            Box::pin(async {
                Ok(SystemEvidenceHttpResponse {
                    data: serde_json::json!({"id": "ok", "version": 2}),
                    context: serde_json::json!({"companyId": "c-1"}),
                })
            })
        }
    }

    fn target() -> SystemEvidenceHttpTarget {
        SystemEvidenceHttpTarget {
            host: "erpx-internal.example.test".into(),
            holding_slug: "erpx".into(),
            origin: "https://erpx-internal.example.test".into(),
            backend: Arc::new(Probe {
                seen: Mutex::new(Vec::new()),
            }),
        }
    }

    #[test]
    fn router_targets_are_exact_and_distinct() {
        assert!(system_evidence_router(vec![target()]).is_ok());
        assert!(system_evidence_router(vec![target(), target()]).is_err());
        assert!(system_evidence_router(vec![]).is_err());
        assert!(system_evidence_router(vec![SystemEvidenceHttpTarget {
            holding_slug: "Bad Slug".into(),
            ..target()
        }])
        .is_err());
    }
}

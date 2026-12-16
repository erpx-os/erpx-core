//! Owner-local HTTP ingress for the native final-pay cancellation read and
//! cancel command.
//!
//! Transport facts only: exact registered Host/Holding target, exact browser
//! origin for the mutation, one Idempotency-Key, bounded JSON object and
//! business error mapping. Session, purchase boundary and the serializable
//! owner transaction remain composition responsibilities behind
//! [`FinalPayCancellationHttpBackend`].
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type FinalPayCancellationHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FinalPayCancellationHttpKind {
    Read { run_id: String },
    Cancel { run_id: String },
}

impl FinalPayCancellationHttpKind {
    pub fn run_id(&self) -> &str {
        match self {
            Self::Read { run_id } | Self::Cancel { run_id } => run_id,
        }
    }

    pub fn is_mutation(&self) -> bool {
        matches!(self, Self::Cancel { .. })
    }
}

pub struct FinalPayCancellationHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: FinalPayCancellationHttpKind,
    pub body: &'a serde_json::Value,
    pub key: Option<&'a CommandKey>,
}

#[derive(Clone, Debug)]
pub struct FinalPayCancellationHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl FinalPayCancellationHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account/IAM/purchase/owner-unit adapter.
pub trait FinalPayCancellationHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: FinalPayCancellationHttpRequest<'a>,
    ) -> FinalPayCancellationHttpFuture<'a, FinalPayCancellationHttpResponse>;
}

pub struct FinalPayCancellationHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinalPayCancellationHttpBackend>,
}

struct FinalPayCancellationHttpState {
    targets: BTreeMap<(String, String), FinalPayCancellationHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_FINAL_PAY_CANCELLATION_REQUEST_INVALID",
        "Use one bounded final-pay cancellation request.",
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
        "PEOPLE_PAYROLL_FINAL_PAY_CANCELLATION_CONFIGURATION_INVALID",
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
            && !host.bytes().any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.len())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_run_id(value: &str) -> bool {
    erpx_platform_shared_server::public::RecordId::new(value).is_ok()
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
    state: &'a FinalPayCancellationHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a FinalPayCancellationHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

pub fn people_final_pay_cancellation_router(
    targets: Vec<FinalPayCancellationHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/final-pay-cancellation",
            get(read_final_pay).post(cancel_final_pay),
        )
        .with_state(Arc::new(FinalPayCancellationHttpState {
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

async fn read_final_pay(
    State(state): State<Arc<FinalPayCancellationHttpState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    if !valid_run_id(&run_id) {
        return error_response(missing());
    }
    dispatch(
        state,
        slug,
        request,
        FinalPayCancellationHttpKind::Read { run_id },
    )
    .await
}

async fn cancel_final_pay(
    State(state): State<Arc<FinalPayCancellationHttpState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    if !valid_run_id(&run_id) {
        return error_response(missing());
    }
    dispatch(
        state,
        slug,
        request,
        FinalPayCancellationHttpKind::Cancel { run_id },
    )
    .await
}

async fn dispatch(
    state: Arc<FinalPayCancellationHttpState>,
    slug: String,
    request: Request,
    kind: FinalPayCancellationHttpKind,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        let (body, key) = if kind.is_mutation() {
            let origin = unique_header(&headers, ORIGIN_HEADER)?.ok_or_else(forbidden)?;
            if origin != target.origin {
                return Err(forbidden());
            }
            let key = mutation_key(&headers)?;
            let body = bounded_body(request).await?;
            (body, Some(key))
        } else {
            if request.uri().query().is_some() {
                return Err(malformed());
            }
            (serde_json::json!({}), None)
        };
        target
            .backend
            .command(FinalPayCancellationHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
                body: &body,
                key: key.as_ref(),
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

    struct Noop;
    impl FinalPayCancellationHttpBackend for Noop {
        fn command<'a>(
            &'a self,
            _: FinalPayCancellationHttpRequest<'a>,
        ) -> FinalPayCancellationHttpFuture<'a, FinalPayCancellationHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend = Arc::new(Noop);
        let target = || FinalPayCancellationHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(people_final_pay_cancellation_router(vec![target()]).is_ok());
        assert!(people_final_pay_cancellation_router(vec![target(), target()]).is_err());
        assert!(people_final_pay_cancellation_router(vec![
            FinalPayCancellationHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }
        ])
        .is_err());
    }
}

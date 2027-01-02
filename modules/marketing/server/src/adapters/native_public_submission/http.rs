//! Owner-local axum ingress for the native anonymous public-form submission.
//!
//! Transport facts only: a registered Host/Holding/origin target, the
//! idempotency key, the edge public-IP header and one bounded JSON body.
//! No session, cookie or work-context header is read or forwarded. The
//! injected backend owns the serializable transaction and purchase witness;
//! the default backend fails closed until composition binds a real one.
//! Route: `POST /api/v1/holdings/{slug}/marketing/public-forms/{formId}/submissions`
//! answering `201 {data:{id,status:"pending"}}` with `Cache-Control: no-store`.
use super::application::Receipt;
use super::domain::{self, Body};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{future::Future, pin::Pin, sync::Arc};

pub type SubmissionFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Receipt, BusinessError>> + Send + 'a>>;

pub struct SubmissionRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub form_id: &'a str,
    pub key: &'a str,
    pub ip: &'a str,
    pub versioned: bool,
    pub body: &'a Body,
    pub now_ms: i64,
}

/// Composition binds the transaction + purchase witness behind this trait.
/// The default implementation fails closed (503) so an unmounted router can
/// never accept an anonymous submission by accident.
pub trait Backend: Send + Sync {
    fn submit<'a>(&'a self, request: SubmissionRequest<'a>) -> SubmissionFuture<'a>;
}

pub struct UnmountedBackend;

impl Backend for UnmountedBackend {
    fn submit<'a>(&'a self, _request: SubmissionRequest<'a>) -> SubmissionFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "MARKETING_PUBLIC_SUBMISSION_UNAVAILABLE",
                "The native Marketing public submission service is unavailable.",
            ))
        })
    }
}

pub struct Target {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn Backend>,
}

struct StateInner {
    targets: BTreeMap<(String, String), Target>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}
pub(crate) fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_PUBLIC_SUBMISSION_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
pub(crate) fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(domain::invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| domain::invalid()))
        .transpose()
}
fn status(error: &BusinessError) -> StatusCode {
    match error.code {
        "FORM_RATE_LIMIT" => return StatusCode::TOO_MANY_REQUESTS,
        "BODY_TOO_LARGE" => return StatusCode::PAYLOAD_TOO_LARGE,
        "CONTENT_TYPE_UNSUPPORTED" => {
            return StatusCode::UNSUPPORTED_MEDIA_TYPE;
        }
        _ => {}
    }
    match error.kind {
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
        status(&error),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}
fn receipt_response(receipt: Receipt) -> Response {
    let mut response = (
        StatusCode::CREATED,
        Json(serde_json::json!({"data":{"id":receipt.id,"status":receipt.status}})),
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn now_ms() -> Result<i64, BusinessError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .map_err(|_| domain::unavailable())
}

async fn submit(
    State(state): State<Arc<StateInner>>,
    Path((slug, form_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    match submit_inner(&state, &slug, &form_id, request).await {
        Ok(receipt) => receipt_response(receipt),
        Err(error) => error_response(error),
    }
}

async fn submit_inner(
    state: &StateInner,
    slug: &str,
    form_id: &str,
    request: Request,
) -> Result<Receipt, BusinessError> {
    if request.uri().query().is_some() || !domain::valid_id(form_id) || !valid_slug(slug) {
        return Err(domain::invalid());
    }
    let headers = request.headers().clone();
    let host = unique_header(&headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    if unique_header(&headers, header::ORIGIN)?.is_none_or(|value| value != target.origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    if !unique_header(&headers, header::CONTENT_TYPE)?.is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(invalid(
            "CONTENT_TYPE_UNSUPPORTED",
            "Use form submission JSON.",
        ));
    }
    let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
        .filter(|value| {
            (8..=180).contains(&value.chars().count())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
        })
        .ok_or_else(|| invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."))?;
    let ip = unique_header(&headers, HeaderName::from_static("x-erpx-public-ip"))?
        .filter(|value| {
            !value.is_empty()
                && value.chars().count() <= 200
                && !value.chars().any(|c| c.is_whitespace() || c == ',')
        })
        .ok_or_else(domain::invalid)?;
    let bytes = to_bytes(request.into_body(), domain::BODY_LIMIT)
        .await
        .map_err(|_| invalid("BODY_TOO_LARGE", "Form submission is too large."))?;
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|_| invalid("INVALID_JSON", "Invalid form submission."))?;
    let wire = domain::parse_wire(&value)?;
    target
        .backend
        .submit(SubmissionRequest {
            host,
            holding_slug: slug,
            form_id,
            key,
            ip,
            versioned: wire.versioned,
            body: &wire.body,
            now_ms: now_ms()?,
        })
        .await
}

/// Router over one injected backend per registered Holding target.
pub fn router(targets: Vec<Target>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !target.origin.starts_with("https://")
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
            "/api/v1/holdings/{holding_slug}/marketing/public-forms/{form_id}/submissions",
            post(submit),
        )
        .with_state(Arc::new(StateInner {
            targets: configured,
        })))
}

/// Router whose backends all fail closed until composition binds the real
/// purchase-wrapped backend per Holding. Kept so a mount can never silently
/// accept anonymous submissions through the unmounted default.
pub fn router_unmounted(targets: Vec<(String, String, String)>) -> Result<Router, BusinessError> {
    router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin)| Target {
                host,
                holding_slug,
                origin,
                backend: Arc::new(UnmountedBackend),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn router_rejects_empty_duplicate_and_bad_slug_targets() {
        let target = || Target {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(UnmountedBackend),
        };
        assert!(router(vec![target()]).is_ok());
        assert!(router(vec![]).is_err());
        assert!(router(vec![target(), target()]).is_err());
        let mut bad = target();
        bad.holding_slug = "Acme".into();
        assert!(router(vec![bad]).is_err());
    }

    #[test]
    fn status_pins_rate_limit_and_body_codes() {
        assert_eq!(
            status(&domain::rate_limited()),
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            status(&invalid("BODY_TOO_LARGE", "x")),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        assert_eq!(status(&domain::missing()), StatusCode::NOT_FOUND);
        assert_eq!(status(&domain::changed()), StatusCode::CONFLICT);
    }
}

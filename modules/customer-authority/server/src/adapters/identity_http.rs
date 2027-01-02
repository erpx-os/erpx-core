//! Native Customer Authority customer identity-change HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, the retained
//! `/api/v1/holdings/{holding_slug}/customer-identity` shape, strict bounded
//! bodies and business-error mapping. Normal Account session resolution,
//! selected Company scope, purchase admission and the serializable owner unit
//! remain composition responsibilities behind [`CustomerIdentityHttpBackend`].
use crate::domain::identity::{change_not_found, request_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Query, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type CustomerIdentityHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum CustomerIdentityHttpCommand {
    Workspace,
    Detail {
        change_id: String,
    },
    Request {
        body: Value,
        idempotency_key: String,
    },
    Change {
        change_id: String,
        body: Value,
        idempotency_key: String,
    },
}

pub struct CustomerIdentityHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: CustomerIdentityHttpCommand,
}

#[derive(Clone, Debug)]
pub struct CustomerIdentityHttpResponse {
    /// Owner data. The backend adds the validated current context.
    pub data: Value,
    pub context: Value,
}

impl CustomerIdentityHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or purchase.
pub trait CustomerIdentityHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: CustomerIdentityHttpRequest<'a>,
    ) -> CustomerIdentityHttpFuture<'a, CustomerIdentityHttpResponse>;
}

pub struct CustomerIdentityHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn CustomerIdentityHttpBackend>,
}

struct CustomerIdentityHttpState {
    targets: BTreeMap<(String, String, String), CustomerIdentityHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_IDENTITY_CONFIGURATION_INVALID",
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
fn valid_id(value: &str) -> bool {
    RecordId::new(value.to_owned()).is_ok()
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
fn bounded(body: Value) -> Response {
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
    state: &'a CustomerIdentityHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CustomerIdentityHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let requested = unique_header(headers, HeaderName::from_static("x-erpx-context-company"))?;
    if let Some(target) = requested.and_then(|company| {
        state
            .targets
            .get(&(host.to_owned(), slug.to_owned(), company.to_owned()))
    }) {
        return Ok(target);
    }
    let mut candidates = state
        .targets
        .iter()
        .filter(|((h, s, _), _)| h == host && s == slug);
    let (_, target) = candidates.next().ok_or_else(missing)?;
    if candidates.next().is_some() || requested.is_some() {
        return Err(if requested.is_some() {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            )
        } else {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )
        });
    }
    Ok(target)
}
fn ensure_no_query<T>(query: &BTreeMap<String, T>) -> Result<(), BusinessError> {
    if query.is_empty() {
        Ok(())
    } else {
        Err(malformed())
    }
}
async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), 0)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(malformed())
    }
}
async fn strict_body(request: Request) -> Result<Value, BusinessError> {
    let content_type =
        unique_header(request.headers(), header::CONTENT_TYPE)?.ok_or_else(malformed)?;
    if content_type.split(';').next().map(str::trim) != Some("application/json") {
        return Err(malformed());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        return Err(malformed());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    if !value.is_object() {
        return Err(malformed());
    }
    Ok(value)
}
fn strict_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let value =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required for this customer identity command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

pub fn customer_identity_http_router(
    targets: Vec<CustomerIdentityHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || target.company_id.is_empty()
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.company_id.clone(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/customer-identity",
            get(read).post(command),
        )
        .with_state(Arc::new(CustomerIdentityHttpState {
            targets: configured,
        })))
}

async fn read(
    State(state): State<Arc<CustomerIdentityHttpState>>,
    Path(slug): Path<String>,
    Query(query): Query<BTreeMap<String, String>>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        let command = match query.get("id") {
            Some(id) => {
                if query.len() != 1 || !valid_id(id) {
                    return Err(change_not_found());
                }
                CustomerIdentityHttpCommand::Detail {
                    change_id: id.clone(),
                }
            }
            None => {
                ensure_no_query(&query)?;
                CustomerIdentityHttpCommand::Workspace
            }
        };
        target
            .backend
            .execute(CustomerIdentityHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn command(
    State(state): State<Arc<CustomerIdentityHttpState>>,
    Path(slug): Path<String>,
    Query(query): Query<BTreeMap<String, String>>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&query)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let command = match body.get("id") {
            Some(Value::String(id)) if valid_id(id) => CustomerIdentityHttpCommand::Change {
                change_id: id.clone(),
                body,
                idempotency_key: key,
            },
            Some(_) => return Err(request_invalid()),
            None => CustomerIdentityHttpCommand::Request {
                body,
                idempotency_key: key,
            },
        };
        target
            .backend
            .execute(CustomerIdentityHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command,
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

    struct Probe(String);

    impl CustomerIdentityHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            _request: CustomerIdentityHttpRequest<'a>,
        ) -> CustomerIdentityHttpFuture<'a, CustomerIdentityHttpResponse> {
            Box::pin(async move {
                Ok(CustomerIdentityHttpResponse {
                    data: serde_json::json!({"target": self.0.clone()}),
                    context: serde_json::json!({}),
                })
            })
        }
    }

    fn identity_target(company_id: &str) -> CustomerIdentityHttpTarget {
        CustomerIdentityHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company_id.into(),
            backend: Arc::new(Probe(company_id.into())),
        }
    }

    fn state(targets: Vec<CustomerIdentityHttpTarget>) -> CustomerIdentityHttpState {
        CustomerIdentityHttpState {
            targets: targets
                .into_iter()
                .map(|target| {
                    (
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.company_id.clone(),
                        ),
                        target,
                    )
                })
                .collect(),
        }
    }

    fn err(result: Result<&CustomerIdentityHttpTarget, BusinessError>) -> BusinessError {
        match result {
            Err(error) => error,
            Ok(_) => panic!("expected target selection error"),
        }
    }

    fn headers(company: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.example.test"));
        if let Some(company) = company {
            headers.insert(
                HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_str(company).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn configuration_keys_by_exact_host_holding_company_triple() {
        assert!(customer_identity_http_router(vec![identity_target("company-1")]).is_ok());
        assert!(
            customer_identity_http_router(vec![
                identity_target("company-1"),
                identity_target("company-2"),
            ])
            .is_ok()
        );
        assert!(
            customer_identity_http_router(vec![
                identity_target("company-1"),
                identity_target("company-1"),
            ])
            .is_err()
        );
        assert!(customer_identity_http_router(vec![identity_target("")]).is_err());
    }

    #[test]
    fn selection_picks_exact_company_and_preserves_single_target() {
        let multi = state(vec![
            identity_target("company-1"),
            identity_target("company-2"),
        ]);
        let picked = target(&multi, &headers(Some("company-2")), "acme").unwrap();
        assert_eq!(picked.company_id, "company-2");
        let single = state(vec![identity_target("company-1")]);
        assert_eq!(
            target(&single, &headers(None), "acme").unwrap().company_id,
            "company-1"
        );
        assert_eq!(
            target(&single, &headers(Some("company-1")), "acme")
                .unwrap()
                .company_id,
            "company-1"
        );
    }

    #[test]
    fn selection_fails_closed_on_ambiguous_missing_or_mismatched_company() {
        let multi = state(vec![
            identity_target("company-1"),
            identity_target("company-2"),
        ]);
        let missing = err(target(&multi, &headers(None), "acme"));
        assert_eq!(missing.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing.kind, FailureKind::Conflict);
        let forged = err(target(&multi, &headers(Some("company-unknown")), "acme"));
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let single = state(vec![identity_target("company-1")]);
        let mismatched = err(target(&single, &headers(Some("company-unknown")), "acme"));
        assert_eq!(mismatched.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(mismatched.kind, FailureKind::Conflict);
        let mut duplicate = headers(Some("company-1"));
        duplicate.append(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        let duplicate = err(target(&multi, &duplicate, "acme"));
        assert_eq!(duplicate.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn selection_404s_unknown_host_or_slug() {
        let known = state(vec![identity_target("company-1")]);
        let mut wrong_host = headers(Some("company-1"));
        wrong_host.insert(
            header::HOST,
            HeaderValue::from_static("unknown.example.test"),
        );
        assert_eq!(
            err(target(&known, &wrong_host, "acme")).code,
            "NOT_FOUND"
        );
        assert_eq!(
            err(target(&known, &headers(Some("company-1")), "unknown")).code,
            "NOT_FOUND"
        );
    }
}

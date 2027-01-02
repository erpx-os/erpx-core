//! Owner-local HTTP ingress for the native Finance refund export
//! recovery read.
//!
//! Canonical public successor of the TS catch-all GET arm
//! `refund-instructions/{id}/export`. Transport facts only:
//! registered Host/Holding target, exact origin, the path id and
//! an empty query. The Account session, `finance.read` and
//! `finance.pay` permissions, the purchased history gate, actor
//! scope and person aliases, and the serializable owner unit
//! (including `lock_finance_refund_export_recovery_sources` and
//! the `read_finance_refund_export_recovery` reader in
//! `finance_refund_export_recovery`) remain composition
//! responsibilities supplied through the backend trait; the router
//! never mints a session, actor, Company scope or permission. The
//! composition backend runs the owner read on the Holding unit and
//! returns the retained receipt result as the route's `data`.
#[cfg(test)]
use erpx_platform_runtime_server::public::http_support::to_bytes;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceRefundExportRecoveryHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceRefundExportRecoveryHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned session, authority and owner-unit adapter.
/// The method resolves the full selected WorkContext (including
/// `finance.read` and `finance.pay`, the purchased history gate
/// over the export's sibling instructions, and actor scope/person
/// aliases), locks the workspace sources and runs the
/// `read_finance_refund_export_recovery` reader on that unit. The
/// returned receipt result is the route's `data` payload.
pub trait FinanceRefundExportRecoveryHttpBackend: Send + Sync {
    fn finance_refund_export_recovery<'a>(
        &'a self,
        request: FinanceRefundExportRecoveryHttpRequest<'a>,
        id: String,
    ) -> FinanceRefundExportRecoveryHttpFuture<'a, Value>;
}

pub struct FinanceRefundExportRecoveryHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceRefundExportRecoveryHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceRefundExportRecoveryOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceRefundExportRecoveryHttpState {
    targets: BTreeMap<(String, String), FinanceRefundExportRecoveryHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceRefundExportRecoveryHttpTarget,
    host: &'a str,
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

fn query_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_REFUND_EXPORT_RECOVERY_QUERY_INVALID",
        "Use a valid Finance refund export recovery query.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(query_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| query_invalid()))
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: FinanceRefundExportRecoveryOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceRefundExportRecoveryOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn parse_empty_query(raw: Option<&str>) -> Result<(), BusinessError> {
    match raw {
        None | Some("") => Ok(()),
        Some(_) => Err(query_invalid()),
    }
}

fn status_code(kind: FailureKind) -> StatusCode {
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
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: impl serde::Serialize) -> Response {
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

impl FinanceRefundExportRecoveryHttpState {
    pub fn new(targets: Vec<FinanceRefundExportRecoveryHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceRefundExportRecoveryOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceRefundExportRecoveryHttpTarget>,
        policy: FinanceRefundExportRecoveryOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || target.host.contains('/')
                || target.host.contains(':')
                || !valid_origin(&target.origin, &target.host, policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "FINANCE_REFUND_EXPORT_RECOVERY_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    fn request<'a>(
        parsed: &ParsedTarget<'a>,
        headers: &'a HeaderMap,
    ) -> FinanceRefundExportRecoveryHttpRequest<'a> {
        FinanceRefundExportRecoveryHttpRequest {
            host: parsed.host,
            holding_slug: &parsed.target.holding_slug,
            headers,
        }
    }

    /// Exact `GET refund-instructions/{id}/export` handler.
    pub async fn finance_refund_export_recovery(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .workspace_inner(headers, holding_slug, id, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn workspace_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        parse_empty_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_refund_export_recovery(Self::request(&parsed, headers), id)
            .await
    }
}

async fn refund_export_recovery_handler(
    State(state): State<Arc<FinanceRefundExportRecoveryHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_refund_export_recovery(&parts.headers, &slug, id, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_refund_export_recovery_http_router(
    targets: Vec<FinanceRefundExportRecoveryHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_refund_export_recovery_http_router_with_origin_policy(
        targets,
        FinanceRefundExportRecoveryOriginPolicy::Production,
    )
}

pub fn finance_refund_export_recovery_http_router_with_origin_policy(
    targets: Vec<FinanceRefundExportRecoveryHttpTarget>,
    policy: FinanceRefundExportRecoveryOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceRefundExportRecoveryHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/refund-instructions/{id}/export",
            get(refund_export_recovery_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeBackend {
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FakeBackend {
        fn finish(&self, value: Value) -> FinanceRefundExportRecoveryHttpFuture<'_, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(value) }),
            }
        }
    }

    impl FinanceRefundExportRecoveryHttpBackend for FakeBackend {
        fn finance_refund_export_recovery<'a>(
            &'a self,
            _request: FinanceRefundExportRecoveryHttpRequest<'a>,
            id: String,
        ) -> FinanceRefundExportRecoveryHttpFuture<'a, Value> {
            self.finish(serde_json::json!({
                "id": "cmd-1",
                "format": "csv",
                "content": "i1",
                "sha256": "abc",
                "instruction": id,
            }))
        }
    }

    fn fake_state(
        error: Option<(FailureKind, &'static str, &'static str)>,
    ) -> FinanceRefundExportRecoveryHttpState {
        FinanceRefundExportRecoveryHttpState::new(vec![FinanceRefundExportRecoveryHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend { error }),
        }])
        .unwrap()
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("acme.jesadakorn.com"));
        headers.insert(
            "origin",
            HeaderValue::from_static("https://acme.jesadakorn.com"),
        );
        headers
    }

    async fn body_text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn export_recovery_success() {
        let state = fake_state(None);
        let (status, body) = body_text(
            state
                .finance_refund_export_recovery(&headers(), "acme", "i1".to_owned(), None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            "{\"data\":{\"content\":\"i1\",\"format\":\"csv\",\"id\":\"cmd-1\",\"instruction\":\"i1\",\"sha256\":\"abc\"}}"
        );
    }

    #[tokio::test]
    async fn backend_error_and_bad_query_pins() {
        let state = fake_state(Some((
            FailureKind::NotFound,
            "REFUND_EXPORT_NOT_FOUND",
            "No export receipt exists for this instruction.",
        )));
        let (status, body) = body_text(
            state
                .finance_refund_export_recovery(&headers(), "acme", "i1".to_owned(), None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"REFUND_EXPORT_NOT_FOUND\",\"message\":\"No export receipt exists for this instruction.\"}}"
        );
        let (status, body) = body_text(
            state
                .finance_refund_export_recovery(&headers(), "acme", "i1".to_owned(), Some("x=1"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("FINANCE_REFUND_EXPORT_RECOVERY_QUERY_INVALID"));
    }
}

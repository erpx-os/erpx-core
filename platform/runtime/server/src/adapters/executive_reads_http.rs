//! Owner-local HTTP ingress for the native Ezze demo reads.
//!
//! Transport facts only: exact registered Holding Host, bounded narrative
//! body and the `{data, context}` envelope shared with the composition
//! `ezze-demo/access` and `metric-sources` routes. The demo gate, SQL and
//! narrative transport stay in [`super::executive_reads`]; the composition
//! backend resolves Account proof + selected Work authority (yielding the
//! actor and context echo), then calls `read_ezze_metrics`,
//! `read_ezze_example_documents` or `generate_ezze_narrative` with the
//! Holding pool and its `EzzeNarrativeTransport`. This router mints no
//! session, scope or permission and executes no SQL itself.
use crate::adapters::executive_reads::EzzeMetrics;
use crate::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, get, header, json, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 4096;

pub type ExecutiveReadsHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ExecutiveReadsHttpReply, BusinessError>> + Send + 'a>>;

pub struct ExecutiveReadsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// One settled read: the Ezze payload plus the verified context echo the
/// native client checks, mirroring the access/metric-sources envelope.
pub struct ExecutiveReadsHttpReply {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

/// Composition-owned Account session, selected Work authority and owner reads.
pub trait ExecutiveReadsHttpBackend: Send + Sync {
    fn ezze_metrics<'a>(
        &'a self,
        request: ExecutiveReadsHttpRequest<'a>,
    ) -> ExecutiveReadsHttpFuture<'a>;
    fn ezze_documents<'a>(
        &'a self,
        request: ExecutiveReadsHttpRequest<'a>,
    ) -> ExecutiveReadsHttpFuture<'a>;
    fn ezze_narrative<'a>(
        &'a self,
        request: ExecutiveReadsHttpRequest<'a>,
        metrics: &'a EzzeMetrics,
    ) -> ExecutiveReadsHttpFuture<'a>;
}

pub struct ExecutiveReadsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn ExecutiveReadsHttpBackend>,
}

struct ExecutiveReadsHttpState {
    targets: BTreeMap<(String, String), ExecutiveReadsHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_READS_UNAVAILABLE",
        "The native Executive reads are unavailable.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "EXECUTIVE_READS_REQUEST_INVALID",
        "Provide one bounded Ezze narrative request.",
    )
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

fn headers(response: &mut Response) {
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

fn error_response(error: BusinessError) -> Response {
    let mut response = (
        status(error.kind),
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response();
    headers(&mut response);
    response
}

fn bounded(reply: ExecutiveReadsHttpReply) -> Response {
    let mut response = (
        StatusCode::OK,
        Json(json!({"data": reply.data, "context": reply.context})),
    )
        .into_response();
    headers(&mut response);
    response
}

fn unique_header<'a>(
    headers: &'a HeaderMap,
    name: HeaderName,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn target<'a>(
    state: &'a ExecutiveReadsHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ExecutiveReadsHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// Build the owner router bound to the supplied registered Holding targets.
/// The lead mounts the returned Router (beside `executive_reads_router`).
pub fn executive_reads_http_router(
    targets: Vec<ExecutiveReadsHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(unavailable());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/executive/ezze-demo/metrics",
            get(ezze_metrics),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/ezze-demo/documents",
            get(ezze_documents),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/ezze-demo/narrative",
            post(ezze_narrative),
        )
        .with_state(Arc::new(ExecutiveReadsHttpState {
            targets: configured,
        })))
}

async fn ezze_metrics(
    State(state): State<Arc<ExecutiveReadsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        target
            .backend
            .ezze_metrics(ExecutiveReadsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply),
        Err(error) => error_response(error),
    }
}

async fn ezze_documents(
    State(state): State<Arc<ExecutiveReadsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        target
            .backend
            .ezze_documents(ExecutiveReadsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply),
        Err(error) => error_response(error),
    }
}

#[derive(Deserialize)]
struct NarrativeRequest {
    metrics: EzzeMetrics,
}

async fn ezze_narrative(
    State(state): State<Arc<ExecutiveReadsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        let (parts, body) = request.into_parts();
        let bytes = to_bytes(body, BODY_LIMIT).await.map_err(|_| invalid())?;
        let parsed: NarrativeRequest = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        target
            .backend
            .ezze_narrative(
                ExecutiveReadsHttpRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &parts.headers,
                },
                &parsed.metrics,
            )
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Noop;
    impl ExecutiveReadsHttpBackend for Noop {
        fn ezze_metrics<'a>(
            &'a self,
            _: ExecutiveReadsHttpRequest<'a>,
        ) -> ExecutiveReadsHttpFuture<'a> {
            Box::pin(async { Err(missing()) })
        }
        fn ezze_documents<'a>(
            &'a self,
            _: ExecutiveReadsHttpRequest<'a>,
        ) -> ExecutiveReadsHttpFuture<'a> {
            Box::pin(async { Err(missing()) })
        }
        fn ezze_narrative<'a>(
            &'a self,
            _: ExecutiveReadsHttpRequest<'a>,
            _: &'a EzzeMetrics,
        ) -> ExecutiveReadsHttpFuture<'a> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend = Arc::new(Noop);
        let target = || ExecutiveReadsHttpTarget {
            host: "ezze-dev.jesadakorn.com".into(),
            holding_slug: "ezze".into(),
            backend: backend.clone(),
        };
        assert!(executive_reads_http_router(vec![target()]).is_ok());
        assert!(executive_reads_http_router(vec![target(), target()]).is_err());
        assert!(
            executive_reads_http_router(vec![ExecutiveReadsHttpTarget {
                host: String::new(),
                ..target()
            }])
            .is_err()
        );
    }
}

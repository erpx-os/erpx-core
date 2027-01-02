//! Brand executive-metric axum ingress. Transport facts only: exact
//! Host/Holding targets with one dedicated pool each, the verified Company
//! scope carried in `x-erpx-context-company`, one registered `RD_METRIC_*`
//! kind and the optional Branch/range facts. The owner reader executes the
//! registered statement and projects `label,value` rows.

use crate::adapters::brand_metric::application::{read_brand_metric, BrandMetricRead};
use crate::adapters::brand_metric::domain::{BrandMetricRequest, MetricKind};
use crate::adapters::brand_metric::postgres::PgBrandMetricRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const BODY_LIMIT: usize = 8 * 1024;
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

/// The exact private target mounted by composition. The Holding owns the host;
/// the slug selects the branded workspace inside it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MetricTarget {
    pub host: String,
    pub holding_slug: String,
}

struct AppState {
    targets: BTreeMap<(String, String), Arc<dyn BrandMetricRead>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MetricBody {
    kind: String,
    branch_id: Option<String>,
    from: Option<i64>,
    to_exclusive: Option<i64>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "BRAND_METRIC_REQUEST_INVALID",
        "Use one bounded Brand metric read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "BRAND_METRIC_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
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

/// Build the owner metric router with one shared pool. Composition mounts it
/// beside the workspace-choice/management-guard Brand routers; no composition module is edited here.
pub fn router(
    pool: DatabasePool,
    targets: Vec<MetricTarget>,
) -> Result<Router, BusinessError> {
    router_for_holdings(targets.into_iter().map(|target| (target, pool.clone())).collect())
}

/// Build the owner metric router with one dedicated pool per Holding. Targets
/// are keyed by `(host, holding_slug)` so a request can never reach a
/// different Holding's reader; duplicate or malformed targets fail closed.
pub fn router_for_holdings(
    targets: Vec<(MetricTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pool) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    Arc::new(PgBrandMetricRead::new(pool)) as Arc<dyn BrandMetricRead>,
                )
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
            "/api/v1/holdings/{holding_slug}/branding/executive-metric",
            post(metric),
        )
        .with_state(Arc::new(AppState { targets: configured })))
}

async fn metric(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let host = unique_header(&headers, header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company_id = unique_header(&headers, CONTEXT_COMPANY)?
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(invalid)?
            .to_owned();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let body: MetricBody = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let request = BrandMetricRequest {
            kind: MetricKind::parse(&body.kind)?,
            // The verified Company header is authoritative; the wire carries
            // no Company identity and no SQL.
            company_id,
            branch_id: body.branch_id,
            from: body.from,
            to_exclusive: body.to_exclusive,
        };
        read_brand_metric(reader.as_ref(), request).await
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_helpers_validate_slug_and_status() {
        assert!(valid_slug("acme"));
        assert!(valid_slug("erpx-internal_1"));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug("bad/slug"));
        assert!(!valid_slug(""));
        assert_eq!(status(FailureKind::InvalidInput), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(status(FailureKind::Unavailable), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
    }
}

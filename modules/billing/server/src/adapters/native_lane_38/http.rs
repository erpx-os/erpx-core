//! Owner-local axum read router for native lane 38. Host/Holding target
//! isolation, exact company-header scope and error mapping follow the Commerce
//! `quality_product_read` reference. No session, actor or Holding authority is
//! minted here; the caller's private transport supplies the bound context.
use super::application::{
    BillingEvidenceRead, BillingMetricRead, BillingWatermarkRead, read_commercial_point,
    read_commercial_search, read_metric_projection, read_overdue_point, read_overdue_search,
    read_watermark_body,
};
use super::domain::{
    CommercialPointInput, CommercialSearchInput, MetricProjectionInput, OverduePointInput,
    OverdueSearchInput, invalid, validate_commercial_point, validate_commercial_search,
    validate_metric_projection, validate_overdue_point, validate_overdue_search,
};
use super::postgres::{PgBillingEvidenceRead, PgBillingMetricRead, PgBillingWatermarkRead};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

type SharedWatermarkRead = Arc<dyn BillingWatermarkRead>;

/// Exact registered Holding target; the lead mounts one router per owner.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaneTarget {
    pub host: String,
    pub holding_slug: String,
}

/// Retained name for callers written against the first lane-38 export.
pub type NativeLane38Target = LaneTarget;

struct Lane38State {
    targets: BTreeMap<(String, String), SharedWatermarkRead>,
    evidence: BTreeMap<(String, String), Arc<dyn BillingEvidenceRead>>,
    metrics: BTreeMap<(String, String), Arc<dyn BillingMetricRead>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn proof_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_LANE_38_BILLING_GATEWAY_PROOF_REQUIRED",
        "Gateway-verified Billing context required.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "NATIVE_LANE_38_BILLING_CONFIG_INVALID",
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

/// Build the validated `(host, holding_slug) -> reader` state map. Each entry
/// carries its own reader, so distinct Holdings may use distinct pools.
fn build_state(
    entries: impl IntoIterator<Item = (LaneTarget, SharedWatermarkRead)>,
) -> Result<Arc<Lane38State>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in entries {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), reader)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Arc::new(Lane38State {
        targets: configured,
        evidence: BTreeMap::new(),
        metrics: BTreeMap::new(),
    }))
}

/// Attach one evidence reader per Holding target. The target set is the same
/// validated `(host, slug)` set used for the watermark reader map.
fn with_evidence(
    state: &Lane38State,
    targets: Vec<(LaneTarget, DatabasePool)>,
) -> Result<Arc<Lane38State>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pool) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    Arc::new(PgBillingEvidenceRead::new(pool)) as Arc<dyn BillingEvidenceRead>,
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Arc::new(Lane38State {
        targets: state.targets.clone(),
        evidence: configured,
        metrics: state.metrics.clone(),
    }))
}

/// Attach one metric-projection reader per Holding target, keyed exactly like
/// the watermark and evidence maps.
fn with_metrics(
    state: &Lane38State,
    targets: Vec<(LaneTarget, Arc<dyn BillingMetricRead>)>,
) -> Result<Arc<Lane38State>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), reader)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Arc::new(Lane38State {
        targets: state.targets.clone(),
        evidence: state.evidence.clone(),
        metrics: configured,
    }))
}

fn build_router(state: Arc<Lane38State>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/native-lane-38/watermarks",
            get(watermarks),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/native-lane-38/evidence/commercial-subscriptions",
            post(commercial_subscriptions),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/native-lane-38/evidence/commercial-subscription",
            post(commercial_subscription),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/native-lane-38/evidence/overdue-invoices",
            post(overdue_invoices),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/native-lane-38/evidence/overdue-invoice",
            post(overdue_invoice),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/native-lane-38/executive-metric-projections",
            post(metric_projection),
        )
        .with_state(state)
}

fn router_for_readers(
    targets: Vec<(LaneTarget, SharedWatermarkRead)>,
) -> Result<Router, BusinessError> {
    Ok(build_router(build_state(targets)?))
}

/// Build with one caller-supplied reader shared by every Holding target. Kept
/// for tests and for the single-pool contract.
pub fn router_with_reader(
    reader: SharedWatermarkRead,
    targets: Vec<LaneTarget>,
) -> Result<Router, BusinessError> {
    router_for_readers(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )
}

/// Pool-backed variant matching the lane contract. The lead mounts this router.
pub fn router(pool: DatabasePool, targets: Vec<LaneTarget>) -> Result<Router, BusinessError> {
    let state = build_state(
        targets
            .iter()
            .map(|target| {
                (
                    target.clone(),
                    Arc::new(PgBillingWatermarkRead::new(pool.clone())) as SharedWatermarkRead,
                )
            })
            .collect::<Vec<_>>(),
    )?;
    let metric_targets: Vec<(LaneTarget, Arc<dyn BillingMetricRead>)> = targets
        .iter()
        .map(|target| {
            (
                target.clone(),
                Arc::new(PgBillingMetricRead::new(pool.clone())) as Arc<dyn BillingMetricRead>,
            )
        })
        .collect();
    let with = with_evidence(
        &state,
        targets
            .into_iter()
            .map(|target| (target, pool.clone()))
            .collect(),
    )?;
    let with = with_metrics(&with, metric_targets)?;
    Ok(build_router(with))
}

/// Per-Holding constructor: one `PgBillingWatermarkRead` (and therefore one
/// database pool) per registered target. The state map stays keyed by
/// `(host, holding_slug)`, so a request can only reach its own Holding's pool.
pub fn router_for_holdings(
    targets: Vec<(LaneTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let state = build_state(
        targets
            .iter()
            .map(|(target, pool)| {
                (
                    target.clone(),
                    Arc::new(PgBillingWatermarkRead::new(pool.clone())) as SharedWatermarkRead,
                )
            })
            .collect::<Vec<_>>(),
    )?;
    let metric_targets: Vec<(LaneTarget, Arc<dyn BillingMetricRead>)> = targets
        .iter()
        .map(|(target, pool)| {
            (
                target.clone(),
                Arc::new(PgBillingMetricRead::new(pool.clone())) as Arc<dyn BillingMetricRead>,
            )
        })
        .collect();
    let with = with_evidence(&state, targets)?;
    let with = with_metrics(&with, metric_targets)?;
    Ok(build_router(with))
}

async fn watermarks(
    State(state): State<Arc<Lane38State>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let holding = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| super::domain::valid_holding(value))
            .ok_or_else(invalid)?;
        let _ = (reader, holding);
        Err(proof_required())
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn parse_body<T: DeserializeOwned>(request: Request) -> Result<T, BusinessError> {
    let bytes = to_bytes(request.into_body(), 64 * 1024)
        .await
        .map_err(|_| invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| invalid())
}

async fn commercial_subscriptions(
    State(state): State<Arc<Lane38State>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .evidence
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| super::domain::valid_holding(value))
            .ok_or_else(invalid)?
            .to_owned();
        let input: CommercialSearchInput = parse_body(request).await?;
        validate_commercial_search(&input)?;
        let _ = (reader, &company, &input);
        Err(proof_required())
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn commercial_subscription(
    State(state): State<Arc<Lane38State>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .evidence
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| super::domain::valid_holding(value))
            .ok_or_else(invalid)?
            .to_owned();
        let input: CommercialPointInput = parse_body(request).await?;
        validate_commercial_point(&input)?;
        let _ = (reader, &company, &input);
        Err(proof_required())
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn overdue_invoices(
    State(state): State<Arc<Lane38State>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .evidence
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| super::domain::valid_holding(value))
            .ok_or_else(invalid)?
            .to_owned();
        let input: OverdueSearchInput = parse_body(request).await?;
        validate_overdue_search(&input)?;
        let _ = (reader, &company, &input);
        Err(proof_required())
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn overdue_invoice(
    State(state): State<Arc<Lane38State>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .evidence
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| super::domain::valid_holding(value))
            .ok_or_else(invalid)?
            .to_owned();
        let input: OverduePointInput = parse_body(request).await?;
        validate_overdue_point(&input)?;
        let _ = (reader, &company, &input);
        Err(proof_required())
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn metric_projection(
    State(state): State<Arc<Lane38State>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .metrics
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| super::domain::valid_holding(value))
            .ok_or_else(invalid)?
            .to_owned();
        let input: MetricProjectionInput = parse_body(request).await?;
        validate_metric_projection(&input)?;
        let _ = (reader, &company, &input);
        Err(proof_required())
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
    use crate::adapters::native_lane_38::application::Lane38Future;
    use crate::adapters::native_lane_38::domain::WatermarkRow;

    struct Fake;
    impl BillingWatermarkRead for Fake {
        fn watermarks<'a>(&'a self, _holding: &'a str) -> Lane38Future<'a, Option<WatermarkRow>> {
            Box::pin(async { Ok(None) })
        }
    }

    fn target(host: &str, slug: &str) -> LaneTarget {
        LaneTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
        }
    }

    #[test]
    fn native_lane_38_targets_are_exact_and_distinct() {
        let configured = build_state(vec![(
            target("acme.jesadakorn.com", "acme"),
            Arc::new(Fake) as SharedWatermarkRead,
        )])
        .expect("one valid target");
        assert_eq!(configured.targets.len(), 1);
        assert!(router_with_reader(Arc::new(Fake), vec![]).is_err());
        assert!(router_with_reader(Arc::new(Fake), vec![target("", "acme")]).is_err());
        assert!(
            router_with_reader(Arc::new(Fake), vec![target("acme.jesadakorn.com", "Bad")]).is_err()
        );
        assert!(
            router_with_reader(
                Arc::new(Fake),
                vec![
                    target("acme.jesadakorn.com", "acme"),
                    target("acme.jesadakorn.com", "acme"),
                ],
            )
            .is_err()
        );
        // Distinct hosts with the same slug are separate targets.
        assert!(
            router_with_reader(
                Arc::new(Fake),
                vec![
                    target("a.example.com", "acme"),
                    target("b.example.com", "acme"),
                ],
            )
            .is_ok()
        );
    }

    #[test]
    fn native_lane_38_status_mapping_is_fail_closed() {
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            status(FailureKind::Unauthenticated),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(status(FailureKind::Forbidden), StatusCode::FORBIDDEN);
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(status(FailureKind::Conflict), StatusCode::CONFLICT);
        assert_eq!(
            status(FailureKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            super::super::domain::unavailable().kind,
            FailureKind::Unavailable
        );
    }

    struct FakeMetric;
    impl BillingMetricRead for FakeMetric {
        fn metric_projection<'a>(
            &'a self,
            holding: &'a str,
            input: &'a MetricProjectionInput,
        ) -> Lane38Future<'a, Vec<serde_json::Value>> {
            let holding = holding.to_owned();
            let metric_id = input.metric_id.clone();
            Box::pin(async move {
                assert_eq!(holding, "acme");
                assert_eq!(metric_id, "active-subscriptions");
                Ok(vec![serde_json::json!({"label": "active", "value": "3"})])
            })
        }
    }

    fn metric_router() -> Router {
        let state = build_state(vec![(
            target("acme.jesadakorn.com", "acme"),
            Arc::new(Fake) as SharedWatermarkRead,
        )])
        .expect("state");
        let state = with_metrics(
            &state,
            vec![(
                target("acme.jesadakorn.com", "acme"),
                Arc::new(FakeMetric) as Arc<dyn BillingMetricRead>,
            )],
        )
        .expect("metrics state");
        build_router(state)
    }

    async fn raw_http(addr: std::net::SocketAddr, request: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let body = text
            .split_once("\r\n\r\n")
            .map(|(_, body)| body)
            .unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    fn metric_request(host: &str, body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/billing/native-lane-38/executive-metric-projections HTTP/1.1\r\n\
             Host: {host}\r\n\
             Content-Type: application/json\r\n\
             Content-Length: {}\r\n\
             x-erpx-context-company: acme\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn native_lane_38_metric_projection_route_is_target_bound() {
        use erpx_platform_runtime_server::public::http_support::serve;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, metric_router()).await;
        });
        let valid = r#"{"metricId":"active-subscriptions","breakdown":"status","fromMs":null,"toExclusiveMs":null,"now":1000}"#;
        let (status, body) = raw_http(addr, metric_request("acme.jesadakorn.com", valid)).await;
        assert_eq!(status, 503);
        assert_eq!(
            body["error"]["code"],
            "NATIVE_LANE_38_BILLING_GATEWAY_PROOF_REQUIRED"
        );
        let (status, body) = raw_http(addr, metric_request("other.jesadakorn.com", valid)).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let invalid_body = r#"{"metricId":"receivables","breakdown":"status","fromMs":null,"toExclusiveMs":null,"now":1000}"#;
        let (status, body) =
            raw_http(addr, metric_request("acme.jesadakorn.com", invalid_body)).await;
        assert_eq!(status, 422);
        assert_eq!(
            body["error"]["code"],
            "NATIVE_LANE_38_BILLING_METRIC_REQUEST_INVALID"
        );
        server.abort();
    }
}

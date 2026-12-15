//! Owner-local HTTP ingress for the native Executive evidence search/read
//! GETs, in the live canvas (report-scoped) shape:
//!
//! - `GET /api/v1/holdings/{slug}/executive/{reportId}/evidence`
//! - `GET /api/v1/holdings/{slug}/executive/{reportId}/evidence/{metric}/{recordId}`
//!
//! Shape decision (f34 L1, settled here): the canvas calls only the
//! report-scoped form (`canvas.tsx` `loadEvidence` / `openEvidenceRecord`);
//! the retained TS catch-all serves only the literal
//! `/executive/evidence[/{metric}/{recordId}]` form, so report-scoped calls
//! currently fall through to its 404. This router registers the live canvas
//! shape only; the literal TS shape is intentionally not served (f34 L1:
//! decide one contract, do not ship both). The TS catch-all keeps serving
//! the literal shape until the lead deletes it after mount + pins land.
//!
//! Transport facts only: exact registered Holding Host/slug targets, the
//! retained query validation (`filtersSchema` defaults and bounds,
//! `commonFilters` query/cursor/limit) and the `{data}` envelope with
//! `private, no-store`. Session/WorkContext resolution, the report-access
//! gate for `reportId`, the per-metric dispatch, the search/open
//! evidence-access audit write (existing
//! `POST /executive/evidence-access` stack) and payload validation stay
//! composition responsibilities behind [`ExecutiveEvidenceReadBackend`].
//! This router mints no session and executes no SQL. Metric validation here
//! is the full canvas `metricIds` list (the TS read route's
//! `z.enum(metricIds)`); the searchable subset and dispatch stay backend
//! responsibilities.
use crate::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

/// Canvas metric ids (`platform/runtime/ui/src/lib/executive/canvas-domain.ts`).
pub const EXECUTIVE_EVIDENCE_METRICS: [&str; 94] = [
    "legal-records",
    "legal-contract-value",
    "legal-exposure",
    "active-legal-obligations",
    "active-legal-holds",
    "active-subscriptions",
    "overdue-invoices",
    "receivables",
    "payables",
    "invoiced-sales",
    "cash-receipts",
    "close-blockers",
    "sales-orders",
    "sales-fulfillment-rate",
    "sales-cancellations",
    "sales-cancellation-value",
    "purchase-orders",
    "open-po-receipts",
    "invoice-match-exceptions",
    "headcount",
    "approved-leave-duration",
    "authorized-overtime-duration",
    "payroll-summary",
    "my-tasks",
    "open-operations-exceptions",
    "exception-resolution-time",
    "operations-escalations",
    "inventory",
    "available-stock",
    "inventory-shortages",
    "inventory-movements",
    "pos-sales",
    "net-pos-sales",
    "pos-payment-mix",
    "hotel-rooms",
    "hotel-occupancy",
    "hotel-adr",
    "hotel-revpar",
    "hotel-guest-account-balance",
    "hotel-night-audit-blockers",
    "projects",
    "overdue-project-milestones",
    "project-actual-hours",
    "project-posted-cost",
    "project-dependency-blockers",
    "routines",
    "active-customers",
    "recent-customer-activity",
    "duplicate-reviews-pending",
    "identity-change-events",
    "open-support-tickets",
    "overdue-support-sla",
    "active-support-incidents",
    "active-assets",
    "asset-condition-location",
    "asset-retirements",
    "open-work-orders",
    "asset-downtime",
    "blocked-maintenance",
    "quality-holds",
    "quality-releases",
    "inspection-pass-rate",
    "opportunity-pipeline",
    "overdue-followups",
    "brand-profiles",
    "brand-profile-updates",
    "active-assignments",
    "pending-access-reviews",
    "active-organization-nodes",
    "pending-structure-changes",
    "marketing-lead-candidates",
    "marketing-engagement-events",
    "completed-manufacturing-orders",
    "manufacturing-orders-with-scrap",
    "production-cost",
    "planning-shortage-scenarios",
    "proposed-planning-recommendations",
    "capacity-feasible-recommendations",
    "open-ecommerce-carts",
    "completed-ecommerce-checkouts",
    "ecommerce-return-links",
    "ecommerce-fulfillment-links",
    "active-benefit-elections",
    "published-benefit-plans",
    "learning-completions",
    "overdue-required-learning",
    "open-requisitions",
    "application-stage-counts",
    "open-service-orders",
    "service-billing-releases",
    "field-visit-completion",
    "approved-agent-versions",
    "agent-invocation-outcomes",
    "collaboration-thread-activity",
];

const DEFAULT_FROM: &str = "2026-01-01";
const DEFAULT_TO: &str = "2026-12-31";
const DEFAULT_CURRENCY: &str = "THB";
const MAX_SPAN_DAYS: i64 = 366;
const MAX_QUERY_CHARS: usize = 100;
const MAX_CURSOR_CHARS: usize = 2000;
const MAX_ID_CHARS: usize = 320;
const DEFAULT_LIMIT: u32 = 25;
const MAX_LIMIT: u32 = 50;

pub type ExecutiveEvidenceReadFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

/// Validated `from`/`to`/`currency` filters (retained `filtersSchema`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidenceFilters {
    pub from: String,
    pub to: String,
    pub currency: String,
}

pub struct ExecutiveEvidenceSearchRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub report_id: &'a str,
    pub metric: &'a str,
    pub filters: &'a EvidenceFilters,
    pub query: &'a str,
    pub cursor: Option<&'a str>,
    pub limit: u32,
}

pub struct ExecutiveEvidenceReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub report_id: &'a str,
    pub metric: &'a str,
    pub record_id: &'a str,
    pub filters: &'a EvidenceFilters,
}

/// Composition-owned WorkContext/report-access/dispatch/audit adapter.
/// Each method returns the inner evidence payload (search result or record
/// detail); the router wraps it in the `{data}` envelope.
pub trait ExecutiveEvidenceReadBackend: Send + Sync {
    fn search<'a>(
        &'a self,
        request: ExecutiveEvidenceSearchRequest<'a>,
    ) -> ExecutiveEvidenceReadFuture<'a>;
    fn read<'a>(
        &'a self,
        request: ExecutiveEvidenceReadRequest<'a>,
    ) -> ExecutiveEvidenceReadFuture<'a>;
}

pub struct ExecutiveEvidenceReadHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn ExecutiveEvidenceReadBackend>,
}

struct ExecutiveEvidenceReadState {
    targets: BTreeMap<(String, String), ExecutiveEvidenceReadHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "EXECUTIVE_EVIDENCE_REQUEST_INVALID",
        "Use one bounded Executive evidence search or read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "EXECUTIVE_EVIDENCE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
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

fn secure(response: &mut Response) {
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
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response();
    secure(&mut response);
    response
}

fn bounded(payload: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": payload}))).into_response();
    secure(&mut response);
    response
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

/// Path ids (report/record): bounded, no whitespace or control characters.
/// Per-metric record-id decoding and validation stay backend responsibilities.
fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn valid_metric(metric: &str) -> bool {
    EXECUTIVE_EVIDENCE_METRICS.contains(&metric)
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

fn target<'a>(
    state: &'a ExecutiveEvidenceReadState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ExecutiveEvidenceReadHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    if !valid_slug(slug) {
        return Err(missing());
    }
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// Build the owner router bound to the supplied registered Holding targets.
/// GET reads carry no Origin requirement (retained TS GET behavior).
pub fn executive_evidence_read_http_router(
    targets: Vec<ExecutiveEvidenceReadHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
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
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/evidence",
            get(search),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/evidence/{metric}/{record_id}",
            get(read),
        )
        .with_state(Arc::new(ExecutiveEvidenceReadState {
            targets: configured,
        })))
}

/// Raw query pairs preserving duplicates: `get` mirrors
/// `URLSearchParams.get` (first value), as the retained TS route reads.
struct RawQuery {
    pairs: Vec<(String, String)>,
}

impl RawQuery {
    fn from_uri(uri: &str) -> Self {
        let query = uri.split_once('?').map_or("", |(_, query)| query);
        let pairs = url::form_urlencoded::parse(query.as_bytes())
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        Self { pairs }
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Days-from-civil (Howard Hinnant's algorithm); input is pre-validated.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Strict `YYYY-MM-DD` real-calendar date -> epoch days (retained
/// `z.iso.date()`), or `None` when malformed or impossible.
fn parse_day(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = &value[range];
        if !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let year = num(0..4)?;
    let month = num(5..7)?;
    let day = num(8..10)?;
    if !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day > max_day {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

/// Retained `filtersSchema`: defaults `2026-01-01`/`2026-12-31`/`THB`,
/// currency `[A-Z]{3}`, `from <= to`, span at most 366 days.
fn parse_filters(query: &RawQuery) -> Result<EvidenceFilters, BusinessError> {
    let from = query.get("from").unwrap_or(DEFAULT_FROM);
    let to = query.get("to").unwrap_or(DEFAULT_TO);
    let currency = query.get("currency").unwrap_or(DEFAULT_CURRENCY);
    let from_day = parse_day(from).ok_or_else(malformed)?;
    let to_day = parse_day(to).ok_or_else(malformed)?;
    if from_day > to_day || to_day - from_day > MAX_SPAN_DAYS {
        return Err(malformed());
    }
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(malformed());
    }
    Ok(EvidenceFilters {
        from: from.to_owned(),
        to: to.to_owned(),
        currency: currency.to_owned(),
    })
}

/// Retained `commonFilters.limit`: coerced integer 1..=50, default 25.
fn parse_limit(query: &RawQuery) -> Result<u32, BusinessError> {
    match query.get("limit") {
        None => Ok(DEFAULT_LIMIT),
        Some(raw) => {
            let value: i64 = raw.parse().map_err(|_| malformed())?;
            if !(1..=i64::from(MAX_LIMIT)).contains(&value) {
                return Err(malformed());
            }
            Ok(value as u32)
        }
    }
}

async fn search(
    State(state): State<Arc<ExecutiveEvidenceReadState>>,
    Path((slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if !valid_id(&report_id) {
            return Err(malformed());
        }
        let query = RawQuery::from_uri(request.uri().path_and_query().map_or("", |pq| pq.as_str()));
        let metric = query
            .get("metric")
            .filter(|value| valid_metric(value))
            .ok_or_else(malformed)?;
        let filters = parse_filters(&query)?;
        let text = query.get("query").unwrap_or("");
        let text = text.trim();
        if text.chars().count() > MAX_QUERY_CHARS {
            return Err(malformed());
        }
        let cursor = query.get("cursor").filter(|value| !value.is_empty());
        if cursor.is_some_and(|value| value.chars().count() > MAX_CURSOR_CHARS) {
            return Err(malformed());
        }
        let limit = parse_limit(&query)?;
        target
            .backend
            .search(ExecutiveEvidenceSearchRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
                report_id: &report_id,
                metric,
                filters: &filters,
                query: text,
                cursor,
                limit,
            })
            .await
    }
    .await;
    match result {
        Ok(payload) => bounded(payload),
        Err(error) => error_response(error),
    }
}

async fn read(
    State(state): State<Arc<ExecutiveEvidenceReadState>>,
    Path((slug, report_id, metric, record_id)): Path<(String, String, String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if !valid_id(&report_id) || !valid_id(&record_id) || !valid_metric(&metric) {
            return Err(malformed());
        }
        let query = RawQuery::from_uri(request.uri().path_and_query().map_or("", |pq| pq.as_str()));
        let filters = parse_filters(&query)?;
        target
            .backend
            .read(ExecutiveEvidenceReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
                report_id: &report_id,
                metric: &metric,
                record_id: &record_id,
                filters: &filters,
            })
            .await
    }
    .await;
    match result {
        Ok(payload) => bounded(payload),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        deny: bool,
    }

    impl ExecutiveEvidenceReadBackend for Probe {
        fn search<'a>(
            &'a self,
            request: ExecutiveEvidenceSearchRequest<'a>,
        ) -> ExecutiveEvidenceReadFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "search:{}:{}:{}:{}:{}:{}:{}",
                    request.report_id,
                    request.metric,
                    request.filters.from,
                    request.filters.to,
                    request.filters.currency,
                    request.query,
                    request.cursor.map_or_else(|| "-".to_owned(), str::to_owned),
                ));
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("limit:{}", request.limit));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "EVIDENCE_FORBIDDEN",
                        "This source record is not available.",
                    ));
                }
                Ok(serde_json::json!({
                    "provider": "brand-profile-records",
                    "metric": request.metric,
                    "fields": ["id"],
                    "items": [{"id": "rec-1"}],
                    "hasMore": false,
                    "nextCursor": null,
                    "queryHash": "abc123",
                }))
            })
        }

        fn read<'a>(
            &'a self,
            request: ExecutiveEvidenceReadRequest<'a>,
        ) -> ExecutiveEvidenceReadFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "read:{}:{}:{}:{}",
                    request.report_id, request.metric, request.record_id, request.filters.currency,
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "EVIDENCE_FORBIDDEN",
                        "This source record is not available.",
                    ));
                }
                Ok(serde_json::json!({
                    "provider": "brand-profile-records",
                    "metric": request.metric,
                    "fields": ["id"],
                    "record": {"id": request.record_id},
                    "queryHash": "abc123",
                }))
            })
        }
    }

    fn target(backend: Arc<dyn ExecutiveEvidenceReadBackend>) -> ExecutiveEvidenceReadHttpTarget {
        ExecutiveEvidenceReadHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            backend,
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend: Arc<dyn ExecutiveEvidenceReadBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            deny: false,
        });
        assert!(executive_evidence_read_http_router(vec![target(backend.clone())]).is_ok());
        assert!(
            executive_evidence_read_http_router(vec![
                target(backend.clone()),
                target(backend.clone())
            ])
            .is_err()
        );
        assert!(
            executive_evidence_read_http_router(vec![ExecutiveEvidenceReadHttpTarget {
                host: String::new(),
                ..target(backend.clone())
            }])
            .is_err()
        );
        assert!(
            executive_evidence_read_http_router(vec![ExecutiveEvidenceReadHttpTarget {
                holding_slug: "Acme Bad".into(),
                ..target(backend)
            }])
            .is_err()
        );
    }

    #[test]
    fn metric_list_matches_canvas_ids() {
        assert_eq!(EXECUTIVE_EVIDENCE_METRICS.len(), 94);
        assert!(valid_metric("receivables"));
        assert!(valid_metric("field-visit-completion"));
        assert!(valid_metric("collaboration-thread-activity"));
        assert!(!valid_metric("evidence"));
        assert!(!valid_metric(""));
        assert!(!valid_metric("Receivables"));
    }

    fn query_of(raw: &str) -> RawQuery {
        RawQuery::from_uri(&format!("/x?{raw}"))
    }

    #[test]
    fn filters_default_and_validate_like_retained_schema() {
        let defaults = parse_filters(&query_of("metric=receivables")).unwrap();
        assert_eq!(defaults.from, "2026-01-01");
        assert_eq!(defaults.to, "2026-12-31");
        assert_eq!(defaults.currency, "THB");
        assert!(parse_filters(&query_of("from=2024-02-29&to=2024-03-01")).is_ok());
        assert!(parse_filters(&query_of("from=2026-02-30")).is_err());
        assert!(parse_filters(&query_of("from=2026-13-01")).is_err());
        assert!(parse_filters(&query_of("from=2026-1-01")).is_err());
        assert!(parse_filters(&query_of("from=2026-12-31&to=2026-01-01")).is_err());
        assert!(parse_filters(&query_of("from=2025-01-01&to=2026-12-31")).is_err());
        assert!(parse_filters(&query_of("from=2026-01-01&to=2027-01-02")).is_ok());
        assert!(parse_filters(&query_of("from=2026-01-01&to=2027-01-03")).is_err());
        assert!(parse_filters(&query_of("currency=thb")).is_err());
        assert!(parse_filters(&query_of("currency=THBA")).is_err());
        assert!(parse_filters(&query_of("currency=T1B")).is_err());
        let first =
            parse_filters(&query_of("from=2026-03-01&from=2020-01-01&to=2026-04-01")).unwrap();
        assert_eq!(first.from, "2026-03-01");
    }

    #[test]
    fn limit_defaults_and_bounds() {
        assert_eq!(parse_limit(&query_of("")).unwrap(), 25);
        assert_eq!(parse_limit(&query_of("limit=1")).unwrap(), 1);
        assert_eq!(parse_limit(&query_of("limit=50")).unwrap(), 50);
        assert!(parse_limit(&query_of("limit=0")).is_err());
        assert!(parse_limit(&query_of("limit=51")).is_err());
        assert!(parse_limit(&query_of("limit=-1")).is_err());
        assert!(parse_limit(&query_of("limit=abc")).is_err());
        assert!(parse_limit(&query_of("limit=2.5")).is_err());
        assert!(parse_limit(&query_of("limit=")).is_err());
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        let parsed = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
        (status, text, parsed)
    }

    fn get(path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")
    }

    #[tokio::test]
    async fn actual_router_search_read_validation_and_error_mapping() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = executive_evidence_read_http_router(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            deny: false,
        }))])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = crate::public::http_support::serve(listener, router).await;
        });

        let (code, raw, body) = http(
            addr,
            get("/api/v1/holdings/acme/executive/report-1/evidence?metric=brand-profiles&from=2026-01-01&to=2026-06-30&currency=THB&query=acme&limit=25"),
        )
        .await;
        assert_eq!(code, 200);
        assert!(raw.to_ascii_lowercase().contains("private, no-store"));
        assert_eq!(body["data"]["metric"], "brand-profiles");
        assert_eq!(body["data"]["items"][0]["id"], "rec-1");

        let (code, _raw, body) = http(
            addr,
            get("/api/v1/holdings/acme/executive/report-1/evidence/brand-profiles/rec%3A1?from=2026-01-01&to=2026-06-30&currency=USD"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["record"]["id"], "rec:1");

        let (code, _raw, _body) = http(
            addr,
            get("/api/v1/holdings/acme/executive/report-1/evidence?metric=receivables"),
        )
        .await;
        assert_eq!(code, 200);

        for path in [
            "/api/v1/holdings/acme/executive/report-1/evidence?metric=nope",
            "/api/v1/holdings/acme/executive/report-1/evidence",
            "/api/v1/holdings/acme/executive/report-1/evidence?metric=receivables&currency=thb",
            "/api/v1/holdings/acme/executive/report-1/evidence?metric=receivables&from=2026-12-31&to=2026-01-01",
            "/api/v1/holdings/acme/executive/report-1/evidence?metric=receivables&limit=51",
            "/api/v1/holdings/acme/executive/report-1/evidence/nope/rec-1",
        ] {
            let (code, _raw, body) = http(addr, get(path)).await;
            assert_eq!(code, 422, "path: {path}");
            assert_eq!(body["error"]["code"], "EXECUTIVE_EVIDENCE_REQUEST_INVALID");
        }

        let (code, _raw, _body) = http(
            addr,
            get("/api/v1/holdings/other/executive/report-1/evidence?metric=receivables"),
        )
        .await;
        assert_eq!(code, 404);

        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &[
                "search:report-1:brand-profiles:2026-01-01:2026-06-30:THB:acme:-".to_owned(),
                "limit:25".to_owned(),
                "read:report-1:brand-profiles:rec:1:USD".to_owned(),
                "search:report-1:receivables:2026-01-01:2026-12-31:THB::-".to_owned(),
                "limit:25".to_owned(),
            ]
        );
        let _ = server.abort();

        let router = executive_evidence_read_http_router(vec![target(Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            deny: true,
        }))])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = crate::public::http_support::serve(listener, router).await;
        });
        let (code, _raw, body) = http(
            addr,
            get("/api/v1/holdings/acme/executive/report-1/evidence?metric=receivables"),
        )
        .await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], "EVIDENCE_FORBIDDEN");
        let _ = server.abort();
    }
}

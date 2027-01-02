//! Owner-local HTTP ingress for the Holding-owner target billing read.
//!
//! This is the native authority for `GET
//! /api/v1/holdings/{holding_slug}/billing/target`, replacing the retained
//! TypeScript route (`billingHandler` in transport code), which returned the
//! full `readTargetBillingPeriod` view. The Holding-owner projection in
//! [`holding_target_data`] deliberately narrows that view at this owner
//! boundary: the retained panel renders `approval`, `sources`,
//! `statementReconciliation`, AI `sources` and provider costs only on the
//! Platform surface, so they never leave it here.
//! Transport facts only: exact registered Host/Holding target, exact browser
//! Origin, one bounded `month` query and business-error mapping. The
//! Account session, Holding-owner authority and company authority are
//! composition responsibilities supplied through the backend trait; the SQL
//! lives in [`crate::adapters::target::read_target_billing_period`], which the
//! composition backend calls on a Control connection. This handler never
//! prepares or executes SQL and never reads a Holding database.
//!
//! The `{data, context}` envelope and `Cache-Control: private, no-store`
//! match the sibling native Billing routers. The retained route wrapped its
//! payload in `canonicalDestinationLinks`, which is the identity transform
//! for this payload (it carries no destination href fields), so no link
//! rewriting is reproduced here.
use crate::adapters::native_r3_platform_billing_target::valid_month;
use crate::domain::forecast_read::billing_month;
use crate::domain::target::TargetBillingPeriodView;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

pub type BillingHoldingTargetHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingHoldingTargetHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// Validated `YYYY-MM` billing month; the current month is supplied when
    /// the browser sent no `month` query.
    pub month: &'a str,
}

#[derive(Clone, Debug)]
pub struct BillingHoldingTargetHttpResponse {
    /// Exact typed target period read from Control evidence.
    pub view: TargetBillingPeriodView,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

/// Composition owns the session, Holding-owner/company authority and the
/// Control connection used by the target-period SQL read.
pub trait BillingHoldingTargetHttpBackend: Send + Sync {
    fn target<'a>(
        &'a self,
        request: BillingHoldingTargetHttpRequest<'a>,
    ) -> BillingHoldingTargetHttpFuture<'a, BillingHoldingTargetHttpResponse>;
}

pub struct BillingHoldingTargetHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BillingHoldingTargetHttpBackend>,
}

pub struct BillingHoldingTargetHttpState {
    targets: BTreeMap<(String, String, String), BillingHoldingTargetHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingHoldingTargetHttpTarget,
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

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "BILLING_HOLDING_TARGET_REQUEST_INVALID",
        "Use one bounded Holding billing target request.",
    )
}

fn invalid_month() -> BusinessError {
    BusinessError::invalid("INVALID_MONTH", "Use a month in YYYY-MM format.")
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_HOLDING_TARGET_SOURCE_INVALID",
        "The native Billing target response is unavailable.",
    )
}

/// The Holding-owner projection of the retained target view: snapshot
/// and AI evidence slimmed to the owner-visible fields, completeness reasons
/// reduced to their de-duplicated prefixes, AI verification counts derived
/// from `sources`, and per-seat lines dropped when a source key is present.
/// `approval`, `sources`, `statementReconciliation` and `operatingCosts`
/// never leave this owner boundary on the Holding surface.
pub fn holding_target_data(view: &TargetBillingPeriodView) -> Result<Value, BusinessError> {
    let snapshot = view
        .measured_evidence
        .snapshot
        .as_ref()
        .map(|snapshot| {
            json!({
                "refreshedAt": snapshot.refreshed_at,
                "sourceCount": snapshot.source_count,
                "seatSourceCount": snapshot.seat_source_count,
                "aiCoverage": snapshot.ai_coverage,
                "storageCoverage": snapshot.storage_coverage,
                "seatCoverage": snapshot.seat_coverage,
            })
        })
        .unwrap_or(Value::Null);
    let ai = &view.measured_evidence.ai;
    let mut missing: Vec<Value> = Vec::new();
    let mut seen_reasons: BTreeSet<String> = BTreeSet::new();
    for reason in &view.completeness.missing {
        let prefix = reason.split(':').next().unwrap_or_default().to_owned();
        if seen_reasons.insert(prefix.clone()) {
            missing.push(json!(prefix));
        }
    }
    let required = view
        .sources
        .iter()
        .filter(|line| line.kind == "ai" && line.reconciliation_status != "not_required")
        .count();
    let verified = view
        .sources
        .iter()
        .filter(|line| line.kind == "ai" && line.reconciliation_status == "verified")
        .count();
    let lines: Vec<Value> = view
        .lines
        .iter()
        .filter(|line| line.kind != "seat" || line.source_key.is_none())
        .map(|line| {
            json!({
                "kind": line.kind,
                "description": line.description,
                "amountSatang": line.amount_satang,
                "measuredQuantity": line.measured_quantity,
            })
        })
        .collect();
    Ok(json!({
        "holdingId": view.holding_id,
        "month": view.month,
        "assignment": serde_json::to_value(&view.assignment).map_err(|_| source_invalid())?,
        "price": serde_json::to_value(&view.price).map_err(|_| source_invalid())?,
        "measuredEvidence": {
            "snapshot": snapshot,
            "ai": {
                "requests": ai.requests,
                "inputTokens": ai.input_tokens,
                "outputTokens": ai.output_tokens,
                "platformSucceeded": ai.platform_succeeded,
                "platformVerified": ai.platform_verified,
                "platformPending": ai.platform_pending,
                "byok": ai.byok,
                "failed": ai.failed,
                "simulation": ai.simulation,
                "unknown": ai.unknown,
            },
            "storage": serde_json::to_value(&view.measured_evidence.storage).map_err(|_| source_invalid())?,
            "seats": serde_json::to_value(&view.measured_evidence.seats).map_err(|_| source_invalid())?,
        },
        "completeness": {
            "ready": view.completeness.ready,
            "missing": missing,
            "meterSnapshotId": view.completeness.meter_snapshot_id,
        },
        "measuredSourceCount": view.measured_evidence.snapshot.as_ref().map(|snapshot| snapshot.source_count),
        "verification": {"required": required, "verified": verified},
        "lines": lines,
        "totalSatang": view.total_satang,
        "invoice": serde_json::to_value(&view.invoice).map_err(|_| source_invalid())?,
        "state": view.state,
    }))
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    }) || origin
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| {
            !port.is_empty() && port.chars().count() <= 5 && port.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

/// One bounded `month` query. An absent month selects the current billing
/// month, exactly as the retained route defaulted it; any other parameter,
/// a repeated selector or a malformed month fails closed before the backend
/// or its SQL read is touched.
fn month_query(query: Option<&str>) -> Result<String, BusinessError> {
    match query {
        None => billing_month(now_millis()).map_err(|_| source_invalid()),
        Some(query) => {
            let month = query
                .strip_prefix("month=")
                .filter(|value| !value.contains(['&', '#']))
                .ok_or_else(request_invalid)?;
            if valid_month(month) {
                Ok(month.to_owned())
            } else {
                Err(invalid_month())
            }
        }
    }
}

impl BillingHoldingTargetHttpState {
    pub fn new(targets: Vec<BillingHoldingTargetHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.company_id.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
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
                return Err(BusinessError::invalid(
                    "BILLING_HOLDING_TARGET_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn resolve<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let requested = unique_header(headers, "x-erpx-context-company")?;
        let selected = requested.and_then(|company| {
            self.targets.get(&(
                host.to_owned(),
                holding_slug.to_owned(),
                company.to_owned(),
            ))
        });
        let target = match selected {
            Some(target) => target,
            None => {
                let mut candidates = self
                    .targets
                    .iter()
                    .filter(|((h, s, _), _)| h == host && s == holding_slug);
                let (_, target) = candidates.next().ok_or_else(missing)?;
                if requested.is_some() {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "WORK_CONTEXT_CHANGED",
                        "Your work role changed. Reload and review before submitting.",
                    ));
                }
                if candidates.next().is_some() {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "WORK_COMPANY_REQUIRED",
                        "Select the Company before reading this Holding workspace.",
                    ));
                }
                target
            }
        };
        if unique_header(headers, "origin")?.is_none_or(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn holding_target(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self
            .holding_target_inner(headers, holding_slug, query)
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn holding_target_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<Response, BusinessError> {
        let month = month_query(query)?;
        let target = self.resolve(headers, holding_slug)?;
        let response = target
            .target
            .backend
            .target(BillingHoldingTargetHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                month: &month,
            })
            .await?;
        if !response.context.is_object() {
            return Err(source_invalid());
        }
        let data = holding_target_data(&response.view)?;
        Ok(json_response(
            StatusCode::OK,
            json!({"data": data, "context": response.context}),
        ))
    }
}

async fn holding_target_handler(
    State(state): State<Arc<BillingHoldingTargetHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .holding_target(request.headers(), &holding_slug, query.as_deref())
        .await
}

pub fn billing_holding_target_router(
    targets: Vec<BillingHoldingTargetHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingHoldingTargetHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/target",
            get(holding_target_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::target::{
        MeasuredActiveNow, MeasuredAi, MeasuredAiSource, MeasuredOperatingCosts, MeasuredSeats,
        MeasuredStorage, OperatingCategories, OperatingCategory, PeriodApproval, PeriodAssignment,
        PeriodCompleteness, PeriodInvoice, TargetMeasuredEvidence, TargetMeasuredEvidenceSnapshot,
        TargetPriceView, TargetRatedLine,
    };
    use std::sync::Mutex;

    fn line(kind: &str, source_key: Option<&str>, reconciliation: &str) -> TargetRatedLine {
        TargetRatedLine {
            kind: kind.to_owned(),
            description: format!("{kind} line"),
            amount_satang: Some(100),
            source_key: source_key.map(str::to_owned),
            measured_quantity: Some("1".to_owned()),
            verified_provider_cost_satang: None,
            evidence_id: None,
            statement_id: None,
            reconciliation_status: reconciliation.to_owned(),
            provider: None,
            funding_source: None,
            request_status: None,
            provider_units: None,
        }
    }

    fn fixture() -> TargetBillingPeriodView {
        TargetBillingPeriodView {
            holding_id: "h001".into(),
            month: "2026-11".into(),
            assignment: Some(PeriodAssignment {
                effective_month: "2026-11".into(),
                mode: "shadow".into(),
                price_id: "price-1".into(),
                service_started_at: 1761955200000,
            }),
            price: Some(TargetPriceView {
                id: "price-1".into(),
                effective_month: "2026-11".into(),
                base_monthly_satang: 9900,
                included_original_bytes: 1073741824,
                storage_satang_per_gb_month: 250,
                ai_markup_percent: Some(20),
                seat_terms_status: "defined".into(),
                included_seats: Some(3),
                seat_monthly_satang: Some(4900),
                storage_allowance_mode: "per_paid_seat_time".into(),
                rating_enabled: true,
            }),
            measured_evidence: TargetMeasuredEvidence {
                snapshot: Some(TargetMeasuredEvidenceSnapshot {
                    id: "snapshot-1".into(),
                    refreshed_at: 1764326400000,
                    source_count: 7,
                    seat_source_count: 2,
                    ai_coverage: "measured".into(),
                    storage_coverage: "partial".into(),
                    seat_coverage: "measured".into(),
                }),
                ai: MeasuredAi {
                    requests: Some(11),
                    input_tokens: Some(1000),
                    output_tokens: Some(500),
                    platform_succeeded: 3,
                    platform_verified: 2,
                    platform_pending: 1,
                    byok: 4,
                    failed: 5,
                    simulation: 6,
                    unknown: 7,
                    verified_provider_cost_satang: Some(800),
                    chargeable_verified_provider_cost_satang: Some(700),
                    total_provider_cost_satang: Some(900),
                    sources: vec![MeasuredAiSource {
                        source_key: "a".repeat(64),
                        company_id: "c001".into(),
                        branch_id: None,
                        provider: Some("provider-x".into()),
                        funding_source: "erpx".into(),
                        request_status: None,
                        gateway_status: None,
                        provider_units: None,
                        cost_status: None,
                        verified_provider_cost_satang: Some(800),
                        cost_evidence_key: None,
                        billable_status: "verified_cost".into(),
                    }],
                },
                storage: MeasuredStorage {
                    original_count: Some(4),
                    active_bytes_at_end: Some(2048),
                    byte_milliseconds: Some("123".into()),
                    coverage: "measured".into(),
                },
                seats: MeasuredSeats {
                    distinct_users: Some(2),
                    active_seat_milliseconds: Some("456".into()),
                    coverage: "measured".into(),
                    active_now: MeasuredActiveNow {
                        status: "measured".into(),
                        count: Some(2),
                        as_of: Some(1764326400000),
                    },
                },
                operating_costs: MeasuredOperatingCosts {
                    categories: OperatingCategories {
                        infrastructure: OperatingCategory {
                            status: "verified".into(),
                            amount_satang: Some(100),
                        },
                        backup: OperatingCategory {
                            status: "unavailable".into(),
                            amount_satang: None,
                        },
                        stripe: OperatingCategory {
                            status: "verified".into(),
                            amount_satang: Some(30),
                        },
                        support: OperatingCategory {
                            status: "verified".into(),
                            amount_satang: Some(0),
                        },
                    },
                    total_verified_satang: Some(130),
                },
            },
            completeness: PeriodCompleteness {
                ready: false,
                missing: vec![
                    "ai_unverified:provider-x".into(),
                    "ai_unverified:provider-y".into(),
                    "snapshot_missing".into(),
                    "snapshot_missing:extra".into(),
                ],
                meter_snapshot_id: Some("snapshot-1".into()),
            },
            approval: PeriodApproval {
                eligible: false,
                blockers: vec!["ai_unverified".into()],
            },
            lines: vec![
                line("base", None, "not_required"),
                line("seat", Some("seat-source"), "not_required"),
                line("seat", None, "not_required"),
                line("ai", Some("ai-source"), "verified"),
            ],
            sources: vec![
                line("ai", Some("s1"), "verified"),
                line("ai", Some("s2"), "missing"),
                line("ai", Some("s3"), "not_required"),
                line("storage", Some("s4"), "verified"),
            ],
            statement_reconciliation: vec![],
            total_satang: Some(12345),
            invoice: Some(PeriodInvoice {
                id: "inv-1".into(),
                total_satang: 12345,
                status: "draft".into(),
                stripe_id: None,
            }),
            state: "held".into(),
        }
    }

    struct Fake {
        seen: Mutex<Vec<String>>,
        context: Value,
        error: Option<BusinessError>,
    }

    impl BillingHoldingTargetHttpBackend for Fake {
        fn target<'a>(
            &'a self,
            request: BillingHoldingTargetHttpRequest<'a>,
        ) -> BillingHoldingTargetHttpFuture<'a, BillingHoldingTargetHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}",
                    request.host, request.holding_slug, request.month
                ));
                if let Some(error) = &self.error {
                    return Err(error.clone());
                }
                Ok(BillingHoldingTargetHttpResponse {
                    view: fixture(),
                    context: self.context.clone(),
                })
            })
        }
    }

    fn make_state(context: Value) -> (BillingHoldingTargetHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            context,
            error: None,
        });
        let state = BillingHoldingTargetHttpState::new(vec![BillingHoldingTargetHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    fn headers(origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        headers
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    async fn body_of(response: Response) -> Value {
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            64 * 1024,
        )
        .await
        .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[test]
    fn projection_matches_the_retained_holding_target_route() {
        let data = holding_target_data(&fixture()).unwrap();
        let object = data.as_object().unwrap();
        assert_eq!(object.len(), 12);
        for key in [
            "holdingId",
            "month",
            "assignment",
            "price",
            "measuredEvidence",
            "completeness",
            "measuredSourceCount",
            "verification",
            "lines",
            "totalSatang",
            "invoice",
            "state",
        ] {
            assert!(object.contains_key(key), "missing {key}");
        }
        assert_eq!(data["holdingId"], json!("h001"));
        assert_eq!(data["assignment"]["priceId"], json!("price-1"));
        assert_eq!(data["price"]["baseMonthlySatang"], json!(9900));

        let evidence = data["measuredEvidence"].as_object().unwrap();
        assert_eq!(evidence.len(), 4);
        assert!(!evidence.contains_key("operatingCosts"));
        let snapshot = evidence["snapshot"].as_object().unwrap();
        assert_eq!(snapshot.len(), 6);
        assert!(!snapshot.contains_key("id"));
        assert_eq!(snapshot["sourceCount"], json!(7));
        assert_eq!(snapshot["seatSourceCount"], json!(2));
        let ai = evidence["ai"].as_object().unwrap();
        assert_eq!(ai.len(), 10);
        assert_eq!(ai["requests"], json!(11));
        assert_eq!(ai["platformPending"], json!(1));
        assert!(!ai.contains_key("sources"));
        assert!(!ai.contains_key("verifiedProviderCostSatang"));

        assert_eq!(
            data["completeness"]["missing"],
            json!(["ai_unverified", "snapshot_missing"])
        );
        assert_eq!(data["completeness"]["meterSnapshotId"], json!("snapshot-1"));
        assert_eq!(data["measuredSourceCount"], json!(7));
        assert_eq!(data["verification"], json!({"required": 2, "verified": 1}));

        let lines = data["lines"].as_array().unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines
                .iter()
                .map(|line| line["kind"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["base", "seat", "ai"]
        );
        assert_eq!(lines[0].as_object().unwrap().len(), 4);
        assert_eq!(data["totalSatang"], json!(12345));
        assert_eq!(data["invoice"]["id"], json!("inv-1"));
        assert_eq!(data["state"], json!("held"));
    }

    #[test]
    fn projection_without_snapshot_emits_nulls() {
        let mut view = fixture();
        view.measured_evidence.snapshot = None;
        let data = holding_target_data(&view).unwrap();
        assert!(data["measuredEvidence"]["snapshot"].is_null());
        assert!(data["measuredSourceCount"].is_null());
    }

    #[test]
    fn handler_returns_slimmed_payload_and_forwards_exact_month() {
        let (state, fake) = make_state(json!({
            "userId": "owner-1", "holdingId": "h001", "companyId": "c001"
        }));
        let response = block_on(state.holding_target(
            &headers(Some("http://127.0.0.1:3102")),
            "acme",
            Some("month=2026-11"),
        ));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:2026-11"]
        );
        let body = block_on(body_of(response));
        assert_eq!(body["data"]["month"], json!("2026-11"));
        assert_eq!(body["data"].as_object().unwrap().len(), 12);
        assert_eq!(body["context"]["holdingId"], json!("h001"));
    }

    #[test]
    fn handler_defaults_to_the_current_billing_month() {
        let (state, fake) = make_state(json!({"userId": "owner-1"}));
        let response =
            block_on(state.holding_target(&headers(Some("http://127.0.0.1:3102")), "acme", None));
        assert_eq!(response.status(), StatusCode::OK);
        let seen = fake.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1);
        let month = seen[0].rsplit(':').next().unwrap();
        assert!(valid_month(month), "default month {month} is not YYYY-MM");
    }

    #[test]
    fn handler_rejects_bad_months_and_queries_before_the_backend() {
        let (state, fake) = make_state(json!({"userId": "owner-1"}));
        for query in [
            Some("month=2026-13"),
            Some("month=2026-00"),
            Some("month="),
            Some("month=202611"),
            Some("holdingId=h001"),
            Some("month=2026-11&month=2026-12"),
        ] {
            let response = block_on(state.holding_target(
                &headers(Some("http://127.0.0.1:3102")),
                "acme",
                query,
            ));
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "{query:?}"
            );
        }
        assert!(fake.seen.lock().unwrap().is_empty());
        let response = block_on(state.holding_target(
            &headers(Some("http://127.0.0.1:3102")),
            "acme",
            Some("month=2026-13"),
        ));
        let body = block_on(body_of(response));
        assert_eq!(body["error"]["code"], json!("INVALID_MONTH"));
        assert_eq!(
            body["error"]["message"],
            json!("Use a month in YYYY-MM format.")
        );
    }

    #[test]
    fn handler_rejects_foreign_targets_and_non_object_contexts() {
        let (state, fake) = make_state(json!({"userId": "owner-1"}));
        let foreign = block_on(state.holding_target(
            &headers(Some("https://evil.test")),
            "acme",
            Some("month=2026-11"),
        ));
        assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
        let unknown = block_on(state.holding_target(
            &headers(Some("http://127.0.0.1:3102")),
            "other",
            Some("month=2026-11"),
        ));
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        assert!(fake.seen.lock().unwrap().is_empty());

        let (state, _fake) = make_state(json!("not-an-object"));
        let response = block_on(state.holding_target(
            &headers(Some("http://127.0.0.1:3102")),
            "acme",
            Some("month=2026-11"),
        ));
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn routes_by_context_company_and_rejects_closed() {
        fn fake() -> Arc<Fake> {
            Arc::new(Fake {
                seen: Mutex::new(Vec::new()),
                context: json!({}),
                error: None,
            })
        }
        fn target(company_id: &str, backend: Arc<Fake>) -> BillingHoldingTargetHttpTarget {
            BillingHoldingTargetHttpTarget {
                host: "holding.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                company_id: company_id.into(),
                origin: "http://127.0.0.1:3102".into(),
                backend,
            }
        }
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers = headers(Some("http://127.0.0.1:3102"));
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        let state = BillingHoldingTargetHttpState::new(vec![
            target("acme-co", fake()),
            target("beacon-co", fake()),
        ])
        .unwrap();
        let beacon_headers = company_headers(Some("beacon-co"));
        let parsed = state.resolve(&beacon_headers, "acme").unwrap();
        assert_eq!(parsed.target.company_id, "beacon-co");
        let acme_headers = company_headers(Some("acme-co"));
        let parsed = state.resolve(&acme_headers, "acme").unwrap();
        assert_eq!(parsed.target.company_id, "acme-co");
        let error = state
            .resolve(&company_headers(Some("other-co")), "acme")
            .err()
            .unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let error = state.resolve(&company_headers(None), "acme").err().unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_COMPANY_REQUIRED");
    }

    #[test]
    fn router_rejects_invalid_target_configuration() {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            context: json!({}),
            error: None,
        });
        let bad_origin = BillingHoldingTargetHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "https://evil.test/path".into(),
            backend: fake.clone(),
        };
        assert!(BillingHoldingTargetHttpState::new(vec![bad_origin]).is_err());
        let bad_slug = BillingHoldingTargetHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "Acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake,
        };
        assert!(BillingHoldingTargetHttpState::new(vec![bad_slug]).is_err());
    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    const REQUEST_INVALID: (&str, &str) = (
        "BILLING_HOLDING_TARGET_REQUEST_INVALID",
        "Use one bounded Holding billing target request.",
    );
    const INVALID_MONTH: (&str, &str) = ("INVALID_MONTH", "Use a month in YYYY-MM format.");
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_HOLDING_TARGET_SOURCE_INVALID",
        "The native Billing target response is unavailable.",
    );
    const SUCCESS_BODY: &str = r#"{"context":{"companyId":"c001","holdingId":"h001","userId":"owner-1"},"data":{"assignment":{"effectiveMonth":"2026-11","mode":"shadow","priceId":"price-1","serviceStartedAt":1761955200000},"completeness":{"meterSnapshotId":"snapshot-1","missing":["ai_unverified","snapshot_missing"],"ready":false},"holdingId":"h001","invoice":{"id":"inv-1","status":"draft","stripeId":null,"totalSatang":12345},"lines":[{"amountSatang":100,"description":"base line","kind":"base","measuredQuantity":"1"},{"amountSatang":100,"description":"seat line","kind":"seat","measuredQuantity":"1"},{"amountSatang":100,"description":"ai line","kind":"ai","measuredQuantity":"1"}],"measuredEvidence":{"ai":{"byok":4,"failed":5,"inputTokens":1000,"outputTokens":500,"platformPending":1,"platformSucceeded":3,"platformVerified":2,"requests":11,"simulation":6,"unknown":7},"seats":{"activeNow":{"asOf":1764326400000,"count":2,"status":"measured"},"activeSeatMilliseconds":"456","coverage":"measured","distinctUsers":2},"snapshot":{"aiCoverage":"measured","refreshedAt":1764326400000,"seatCoverage":"measured","seatSourceCount":2,"sourceCount":7,"storageCoverage":"partial"},"storage":{"activeBytesAtEnd":2048,"byteMilliseconds":"123","coverage":"measured","originalCount":4}},"measuredSourceCount":7,"month":"2026-11","price":{"aiMarkupPercent":20,"baseMonthlySatang":9900,"effectiveMonth":"2026-11","id":"price-1","includedOriginalBytes":1073741824,"includedSeats":3,"ratingEnabled":true,"seatMonthlySatang":4900,"seatTermsStatus":"defined","storageAllowanceMode":"per_paid_seat_time","storageSatangPerGbMonth":250},"state":"held","totalSatang":12345,"verification":{"required":2,"verified":1}}}"#;

    fn assert_secured(response: &Response) {
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    fn body_text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = block_on(
            erpx_platform_runtime_server::public::http_support::body::to_bytes(
                response.into_body(),
                64 * 1024,
            ),
        )
        .unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_error(response: Response, status: StatusCode, error: (&str, &str)) {
        assert_secured(&response);
        let (actual, body) = body_text(response);
        assert_eq!(actual, status);
        assert_eq!(body, exact_error(error.0, error.1));
    }

    fn assert_success(response: Response) {
        assert_secured(&response);
        let (status, body) = body_text(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, SUCCESS_BODY);
    }

    fn success_context() -> Value {
        json!({"userId": "owner-1", "holdingId": "h001", "companyId": "c001"})
    }

    fn make_failing_state(error: BusinessError) -> (BillingHoldingTargetHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            context: json!({}),
            error: Some(error),
        });
        let state = BillingHoldingTargetHttpState::new(vec![BillingHoldingTargetHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    #[test]
    fn success_bytes_headers_and_absent_origin_denied_are_exact() {
        let (state, fake) = make_state(success_context());
        assert_success(block_on(state.holding_target(
            &headers(Some("http://127.0.0.1:3102")),
            "acme",
            Some("month=2026-11"),
        )));
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:2026-11"]
        );
        let (state, fake) = make_state(success_context());
        assert_error(
            block_on(state.holding_target(&headers(None), "acme", Some("month=2026-11"))),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn replayed_requests_keep_origin_and_company_denials() {
        let (state, fake) = make_state(success_context());
        let valid = || headers(Some("http://127.0.0.1:3102"));
        assert_success(block_on(
            state.holding_target(&valid(), "acme", Some("month=2026-11")),
        ));
        assert_success(block_on(
            state.holding_target(&valid(), "acme", Some("month=2026-11")),
        ));
        let mut stale_company = valid();
        stale_company.insert("x-erpx-context-company", "other-co".parse().unwrap());
        assert_error(
            block_on(state.holding_target(&stale_company, "acme", Some("month=2026-11"))),
            StatusCode::CONFLICT,
            (
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            ),
        );
        assert_error(
            block_on(state.holding_target(&headers(None), "acme", Some("month=2026-11"))),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert_success(block_on(
            state.holding_target(&valid(), "acme", Some("month=2026-11")),
        ));
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "holding.erpxbrowser.test:3102:acme:2026-11",
                "holding.erpxbrowser.test:3102:acme:2026-11",
                "holding.erpxbrowser.test:3102:acme:2026-11",
            ]
        );
    }

    #[test]
    fn invalid_month_and_query_errors_are_exact_and_never_reach_the_backend() {
        let (state, fake) = make_state(success_context());
        for query in [Some("month=2026-13"), Some("month="), Some("month=202611")] {
            assert_error(
                block_on(state.holding_target(
                    &headers(Some("http://127.0.0.1:3102")),
                    "acme",
                    query,
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
                INVALID_MONTH,
            );
        }
        for query in [
            Some("holdingId=h001"),
            Some("month=2026-11&month=2026-12"),
            Some("month=2026-11&extra=1"),
        ] {
            assert_error(
                block_on(state.holding_target(
                    &headers(Some("http://127.0.0.1:3102")),
                    "acme",
                    query,
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            );
        }
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn missing_target_and_origin_errors_are_exact() {
        let (state, fake) = make_state(success_context());
        assert_error(
            block_on(state.holding_target(
                &headers(Some("http://127.0.0.1:3102")),
                "other",
                Some("month=2026-11"),
            )),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert_error(
            block_on(state.holding_target(
                &headers(Some("https://evil.test")),
                "acme",
                Some("month=2026-11"),
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        let mut no_host = HeaderMap::new();
        no_host.insert("origin", "http://127.0.0.1:3102".parse().unwrap());
        assert_error(
            block_on(state.holding_target(&no_host, "acme", Some("month=2026-11"))),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        let mut duplicate_host = headers(Some("http://127.0.0.1:3102"));
        duplicate_host.append("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        assert_error(
            block_on(state.holding_target(&duplicate_host, "acme", Some("month=2026-11"))),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn backend_error_and_non_object_context_bytes_are_exact() {
        let (state, fake) = make_failing_state(BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        ));
        assert_error(
            block_on(state.holding_target(
                &headers(Some("http://127.0.0.1:3102")),
                "acme",
                Some("month=2026-11"),
            )),
            StatusCode::UNAUTHORIZED,
            ("UNAUTHENTICATED", "Sign in to continue."),
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:2026-11"]
        );

        let (state, _fake) = make_state(json!("not-an-object"));
        assert_error(
            block_on(state.holding_target(
                &headers(Some("http://127.0.0.1:3102")),
                "acme",
                Some("month=2026-11"),
            )),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_INVALID,
        );
    }

    const ROUTE: &str = "/api/v1/holdings/acme/billing/target?month=2026-11";
    const HOST: &str = "holding.erpxbrowser.test:3102";
    const ORIGIN: &str = "http://127.0.0.1:3102";

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let router = billing_holding_target_router(vec![BillingHoldingTargetHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: ORIGIN.into(),
            backend: fake,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_string();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, head, body)
    }

    fn raw_get(path: &str, host: &str, origin: Option<&str>) -> String {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\r\n")
    }

    #[tokio::test]
    async fn router_serves_exact_bytes_and_rejects_edges() {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            context: success_context(),
            error: None,
        });
        let addr = serve_router(fake.clone()).await;

        let (status, head, text) = http_raw(addr, raw_get(ROUTE, HOST, Some(ORIGIN))).await;
        assert_eq!(status, 200);
        assert_eq!(text, SUCCESS_BODY);
        let head = head.to_ascii_lowercase();
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("content-type: application/json"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");

        let (status, _, text) = http_raw(
            addr,
            raw_get(
                "/api/v1/holdings/acme/billing/target?month=2026-13",
                HOST,
                Some(ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(INVALID_MONTH.0, INVALID_MONTH.1));

        let (status, _, text) = http_raw(
            addr,
            raw_get(
                "/api/v1/holdings/other/billing/target?month=2026-11",
                HOST,
                Some(ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, exact_error(NOT_FOUND.0, NOT_FOUND.1));

        let (status, _, text) =
            http_raw(addr, raw_get(ROUTE, HOST, Some("https://evil.test"))).await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let post = format!(
            "POST {ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let (status, _, text) = http_raw(addr, post).await;
        assert_eq!(status, 405);
        assert_eq!(text, "");

        let (status, _, text) = http_raw(
            addr,
            raw_get("/api/v1/holdings/acme/billing/unknown", HOST, Some(ORIGIN)),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, "");

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:2026-11"]
        );
    }
}

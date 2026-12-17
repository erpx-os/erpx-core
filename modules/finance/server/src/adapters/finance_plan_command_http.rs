//! Owner-local HTTP ingress for the native Finance planning
//! (plans) commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/budget-revisions` (201),
//! `POST finance/budget-revisions/import` (201),
//! `POST finance/forecasts` (201),
//! `POST finance/report-definitions` (201),
//! `POST finance/{budget-revisions|forecasts|report-definitions}/{id}/approve|reject`
//! (200) and `POST finance/report-definitions/{id}/snapshot`
//! (201). Transport facts only, in retained handler order:
//! registered Host/Holding target, exact origin, bounded JSON
//! body, schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, the `finance.write` /
//! `finance.approve` permissions, the purchase decisions
//! (new-work prepares, settle-existing decide/snapshot),
//! Company scope and the serializable owner unit remain
//! composition responsibilities supplied through the backend
//! trait; the router never mints a session, actor, Company
//! scope or permission.
use super::finance_book_workspace_http::FinanceBookWorkspaceOriginPolicy;
use super::finance_plan_command::{
    BudgetCsvImportInput, BudgetEditionInput, DecidedPlanResult, FinancialReportInput,
    ForecastEditionInput, PlanDecisionInput, PreparedPlanResult, ReportSnapshotInput,
    SnapshotResult, validate_budget_input, validate_csv_import_input, validate_decision_input,
    validate_forecast_input, validate_report_input, validate_snapshot_input,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

/// Schema-maximum CSV import bodies: the route accepts a
/// `csv` string up to 5,000,000 UTF-16 units, whose JSON
/// encoding is at most 3 bytes per unit (15,000,000 bytes), so
/// 16 MiB admits every schema-valid import while still
/// bounding transport (REPORT D-body).
const BODY_LIMIT: usize = 16 * 1024 * 1024;

pub type FinancePlanCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinancePlanCommandResponse<T> {
    pub data: T,
}

pub struct FinancePlanBudgetPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: BudgetEditionInput,
}

pub struct FinancePlanBudgetImportRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: BudgetCsvImportInput,
}

pub struct FinancePlanForecastPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: ForecastEditionInput,
}

pub struct FinancePlanReportPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: FinancialReportInput,
}

pub struct FinancePlanDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    /// Path family literal: `budget-revisions`, `forecasts`
    /// or `report-definitions`.
    pub family: &'static str,
    pub edition_id: &'a str,
    /// Validated literal: `approve` or `reject`.
    pub action: &'static str,
    pub input: PlanDecisionInput,
}

pub struct FinancePlanSnapshotRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub definition_id: &'a str,
    pub input: ReportSnapshotInput,
}

/// Composition-owned session, authority and owner-unit adapter.
pub trait FinancePlanCommandHttpBackend: Send + Sync {
    fn prepare_budget<'a>(
        &'a self,
        request: FinancePlanBudgetPrepareRequest<'a>,
    ) -> FinancePlanCommandHttpFuture<'a, PreparedPlanResult>;
    fn import_budget_csv<'a>(
        &'a self,
        request: FinancePlanBudgetImportRequest<'a>,
    ) -> FinancePlanCommandHttpFuture<'a, PreparedPlanResult>;
    fn prepare_forecast<'a>(
        &'a self,
        request: FinancePlanForecastPrepareRequest<'a>,
    ) -> FinancePlanCommandHttpFuture<'a, PreparedPlanResult>;
    fn prepare_report<'a>(
        &'a self,
        request: FinancePlanReportPrepareRequest<'a>,
    ) -> FinancePlanCommandHttpFuture<'a, PreparedPlanResult>;
    fn decide_plan<'a>(
        &'a self,
        request: FinancePlanDecideRequest<'a>,
    ) -> FinancePlanCommandHttpFuture<'a, DecidedPlanResult>;
    fn snapshot_report<'a>(
        &'a self,
        request: FinancePlanSnapshotRequest<'a>,
    ) -> FinancePlanCommandHttpFuture<'a, SnapshotResult>;
}

pub struct FinancePlanCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinancePlanCommandHttpBackend>,
}

pub struct FinancePlanCommandHttpState {
    targets: BTreeMap<(String, String), FinancePlanCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinancePlanCommandHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Finance resource not found.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON.")
}

fn invalid_budget() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the budget edition details.")
}

fn invalid_import() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the budget import details.")
}

fn invalid_forecast() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the forecast edition details.")
}

fn invalid_report() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the financial report details.")
}

fn invalid_decision() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the finance plan decision.",
    )
}

fn invalid_snapshot() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the report snapshot dates.",
    )
}

fn key_required() -> BusinessError {
    BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn key_invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| BusinessError::invalid("VALIDATION_FAILED", "Use a valid header."))
        })
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: FinanceBookWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceBookWorkspaceOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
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
    // Retained TS answers 413 BODY_TOO_LARGE; no FailureKind maps
    // to 413, so this exact code pins the status (collection parity).
    let status = if error.code == "BODY_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        status_code(error.kind)
    };
    (
        status,
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded<T: Serialize>(body: &FinancePlanCommandResponse<T>, status: StatusCode) -> Response {
    let mut response = (status, Json(body)).into_response();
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

fn require_fields(
    object: &serde_json::Map<String, serde_json::Value>,
    fields: &[&str],
    error: BusinessError,
) -> Result<(), BusinessError> {
    if fields.iter().all(|key| object.contains_key(*key)) {
        Ok(())
    } else {
        Err(error)
    }
}

impl FinancePlanCommandHttpState {
    pub fn new(
        targets: Vec<FinancePlanCommandHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceBookWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinancePlanCommandHttpTarget>,
        policy: FinanceBookWorkspaceOriginPolicy,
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
                    "FINANCE_PLAN_COMMAND_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self { targets: configured })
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
        if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    fn command_key(&self, headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        // Present-but-malformed keys keep the retained commit error.
        CommandKey::new(key).map_err(|_| key_invalid())
    }

    async fn read_value(&self, request: Request) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller finance plan request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact budget-prepare handler (Router + owner tests).
    pub async fn prepare_budget(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_budget)?;
            require_fields(object, &["chartId", "name", "year", "lines"], invalid_budget())?;
            let input: BudgetEditionInput =
                serde_json::from_value(value).map_err(|_| invalid_budget())?;
            validate_budget_input(&input).map_err(|_| invalid_budget())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_budget(FinancePlanBudgetPrepareRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinancePlanCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact CSV-import handler (Router + owner tests).
    pub async fn import_budget_csv(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_import)?;
            require_fields(object, &["chartId", "name", "year", "csv"], invalid_import())?;
            let input: BudgetCsvImportInput =
                serde_json::from_value(value).map_err(|_| invalid_import())?;
            validate_csv_import_input(&input).map_err(|_| invalid_import())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .import_budget_csv(FinancePlanBudgetImportRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinancePlanCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact forecast-prepare handler (Router + owner tests).
    pub async fn prepare_forecast(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_forecast)?;
            require_fields(
                object,
                &["chartId", "name", "startMonth", "assumptions", "lines"],
                invalid_forecast(),
            )?;
            let input: ForecastEditionInput =
                serde_json::from_value(value).map_err(|_| invalid_forecast())?;
            validate_forecast_input(&input).map_err(|_| invalid_forecast())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_forecast(FinancePlanForecastPrepareRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinancePlanCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact report-prepare handler (Router + owner tests).
    pub async fn prepare_report(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_report)?;
            require_fields(object, &["chartId", "name", "rows"], invalid_report())?;
            let input: FinancialReportInput =
                serde_json::from_value(value).map_err(|_| invalid_report())?;
            validate_report_input(&input).map_err(|_| invalid_report())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_report(FinancePlanReportPrepareRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinancePlanCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact plan-decide handler (Router + owner tests). The
    /// body is read before the action check, mirroring the
    /// landed billing-correction decide handler.
    pub async fn decide_plan(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        family: &'static str,
        edition_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let action = match action {
                "approve" => "approve",
                "reject" => "reject",
                _ => return Err(action_not_found()),
            };
            let object = value.as_object().ok_or_else(invalid_decision)?;
            require_fields(object, &["expectedVersion", "reason"], invalid_decision())?;
            let input: PlanDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            validate_decision_input(&input).map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_plan(FinancePlanDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    family,
                    edition_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinancePlanCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact snapshot handler (Router + owner tests).
    pub async fn snapshot_report(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        definition_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_snapshot)?;
            require_fields(object, &["startDate", "endDate"], invalid_snapshot())?;
            let input: ReportSnapshotInput =
                serde_json::from_value(value).map_err(|_| invalid_snapshot())?;
            validate_snapshot_input(&input).map_err(|_| invalid_snapshot())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .snapshot_report(FinancePlanSnapshotRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    definition_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinancePlanCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }
}

async fn prepare_budget_handler(
    State(state): State<Arc<FinancePlanCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare_budget(&headers, &slug, request).await
}

async fn import_budget_csv_handler(
    State(state): State<Arc<FinancePlanCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.import_budget_csv(&headers, &slug, request).await
}

async fn prepare_forecast_handler(
    State(state): State<Arc<FinancePlanCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare_forecast(&headers, &slug, request).await
}

async fn prepare_report_handler(
    State(state): State<Arc<FinancePlanCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare_report(&headers, &slug, request).await
}

async fn decide_budget_handler(
    State(state): State<Arc<FinancePlanCommandHttpState>>,
    Path((slug, edition_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_plan(&headers, &slug, "budget-revisions", &edition_id, &action, request)
        .await
}

async fn decide_forecast_handler(
    State(state): State<Arc<FinancePlanCommandHttpState>>,
    Path((slug, edition_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_plan(&headers, &slug, "forecasts", &edition_id, &action, request)
        .await
}

async fn decide_report_handler(
    State(state): State<Arc<FinancePlanCommandHttpState>>,
    Path((slug, edition_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_plan(&headers, &slug, "report-definitions", &edition_id, &action, request)
        .await
}

async fn snapshot_report_handler(
    State(state): State<Arc<FinancePlanCommandHttpState>>,
    Path((slug, definition_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.snapshot_report(&headers, &slug, &definition_id, request).await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_plan_command_http_router(
    targets: Vec<FinancePlanCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_plan_command_http_router_with_origin_policy(
        targets,
        FinanceBookWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_plan_command_http_router_with_origin_policy(
    targets: Vec<FinancePlanCommandHttpTarget>,
    policy: FinanceBookWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinancePlanCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/budget-revisions",
            post(prepare_budget_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/budget-revisions/import",
            post(import_budget_csv_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/budget-revisions/{edition_id}/{action}",
            post(decide_budget_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/forecasts",
            post(prepare_forecast_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/forecasts/{edition_id}/{action}",
            post(decide_forecast_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/report-definitions",
            post(prepare_report_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/report-definitions/{definition_id}/snapshot",
            post(snapshot_report_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/report-definitions/{edition_id}/{action}",
            post(decide_report_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "plan-command-1";
    const BUDGET_ROUTE: &str = "/api/v1/holdings/acme/finance/budget-revisions";
    const IMPORT_ROUTE: &str = "/api/v1/holdings/acme/finance/budget-revisions/import";
    const FORECAST_ROUTE: &str = "/api/v1/holdings/acme/finance/forecasts";
    const REPORT_ROUTE: &str = "/api/v1/holdings/acme/finance/report-definitions";
    const DECIDE_ROUTE: &str = "/api/v1/holdings/acme/finance/budget-revisions/plan-1/approve";
    const SNAPSHOT_ROUTE: &str =
        "/api/v1/holdings/acme/finance/report-definitions/plan-1/snapshot";
    const VALID_BUDGET: &[u8] = br#"{"chartId":"chart-1","name":"Budget 2026","year":2026,"lines":[{"accountId":"acc-1","month":"2026-01","amount":"10.00"}]}"#;
    const VALID_IMPORT: &[u8] = br#"{"chartId":"chart-1","name":"Budget 2026","year":2026,"csv":"account,month,amount\nACC-1,2026-01,10.00\n"}"#;
    const VALID_FORECAST: &[u8] = br#"{"chartId":"chart-1","name":"Forecast","startMonth":"2026-01","assumptions":"Steady growth case","lines":[{"accountId":"acc-1","monthlyAmount":"10.00"}]}"#;
    const VALID_REPORT: &[u8] = br#"{"chartId":"chart-1","name":"Balance sheet","rows":[{"key":"cash","label":"Cash","kind":"accounts","accountIds":["acc-1"]}]}"#;
    const VALID_DECIDE: &[u8] = br#"{"expectedVersion":1,"reason":"Independent review done"}"#;
    const VALID_SNAPSHOT: &[u8] = br#"{"startDate":"2026-01-01","endDate":"2026-01-31"}"#;
    const PREPARED: &str =
        r#"{"data":{"id":"plan-1","version":1,"status":"draft","edition":1,"contentHash":"hash-1"}}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    fn prepared() -> PreparedPlanResult {
        PreparedPlanResult {
            id: "plan-1".to_owned(),
            version: 1,
            status: "draft".to_owned(),
            edition: 1,
            content_hash: "hash-1".to_owned(),
        }
    }

    impl FinancePlanCommandHttpBackend for Fake {
        fn prepare_budget<'a>(
            &'a self,
            request: FinancePlanBudgetPrepareRequest<'a>,
        ) -> FinancePlanCommandHttpFuture<'a, PreparedPlanResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "budget|{}|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.input.chart_id,
                    request.input.year,
                ));
                Ok(prepared())
            })
        }

        fn import_budget_csv<'a>(
            &'a self,
            request: FinancePlanBudgetImportRequest<'a>,
        ) -> FinancePlanCommandHttpFuture<'a, PreparedPlanResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "import|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.input.year,
                ));
                Ok(prepared())
            })
        }

        fn prepare_forecast<'a>(
            &'a self,
            request: FinancePlanForecastPrepareRequest<'a>,
        ) -> FinancePlanCommandHttpFuture<'a, PreparedPlanResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "forecast|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.input.start_month,
                ));
                Ok(prepared())
            })
        }

        fn prepare_report<'a>(
            &'a self,
            request: FinancePlanReportPrepareRequest<'a>,
        ) -> FinancePlanCommandHttpFuture<'a, PreparedPlanResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "report|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.input.rows.len(),
                ));
                Ok(prepared())
            })
        }

        fn decide_plan<'a>(
            &'a self,
            request: FinancePlanDecideRequest<'a>,
        ) -> FinancePlanCommandHttpFuture<'a, DecidedPlanResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.family,
                    request.edition_id,
                    request.action,
                    request.input.expected_version,
                ));
                Ok(DecidedPlanResult {
                    id: request.edition_id.to_owned(),
                    status: if request.action == "approve" {
                        "approved".to_owned()
                    } else {
                        "rejected".to_owned()
                    },
                    version: (request.input.expected_version + 1) as i64,
                })
            })
        }

        fn snapshot_report<'a>(
            &'a self,
            request: FinancePlanSnapshotRequest<'a>,
        ) -> FinancePlanCommandHttpFuture<'a, SnapshotResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "snapshot|{}|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.definition_id,
                    request.input.start_date,
                ));
                Ok(SnapshotResult {
                    id: "snapshot-1".to_owned(),
                    definition_id: request.definition_id.to_owned(),
                    edition: 3,
                    chart_id: "chart-1".to_owned(),
                    start_date: request.input.start_date.to_owned(),
                    end_date: request.input.end_date.to_owned(),
                    source_hash: "hash-s".to_owned(),
                    rows: vec![super::super::finance_plan_command::ReportValueRow {
                        key: "cash".to_owned(),
                        label: "Cash".to_owned(),
                        value: Some("10.00".to_owned()),
                        minor: Some(1000),
                        unit: "money".to_owned(),
                        journal_ids: vec!["j-1".to_owned()],
                    }],
                    cash_flow: None,
                })
            })
        }
    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_plan_command_http_router(vec![FinancePlanCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: fake,
        }])
        .unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: &[u8]) -> (u16, String, Vec<u8>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw).await.unwrap();
        let mut bytes = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            match stream.read(&mut buf).await {
                Ok(0) => break,
                Ok(count) => bytes.extend_from_slice(&buf[..count]),
                Err(_) => break,
            }
        }
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
        let body = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map_or_else(Vec::new, |at| bytes[at + 4..].to_vec());
        (status, head, body)
    }

    fn assert_secured(head: &str) {
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
    }

    fn request(
        route: &str,
        host: Option<&str>,
        origin: Option<&str>,
        key: Option<&str>,
        body: &[u8],
    ) -> Vec<u8> {
        let host = host.map_or_else(String::new, |value| format!("Host: {value}\r\n"));
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        let mut raw = format!(
            "POST {route} HTTP/1.1\r\n{host}{origin}{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[test]
    fn router_constructs_and_rejects_bad_targets() {
        fn target() -> FinancePlanCommandHttpTarget {
            FinancePlanCommandHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(Fake::default()),
            }
        }
        assert!(finance_plan_command_http_router(vec![target()]).is_ok());
        let duplicate = match finance_plan_command_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_PLAN_COMMAND_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn plan_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        for (route, body) in [
            (BUDGET_ROUTE, VALID_BUDGET),
            (IMPORT_ROUTE, VALID_IMPORT),
            (FORECAST_ROUTE, VALID_FORECAST),
            (REPORT_ROUTE, VALID_REPORT),
        ] {
            let (status, head, bytes) = http_raw(
                addr,
                &request(route, Some(HOST), Some(ORIGIN), Some(KEY), body),
            )
            .await;
            assert_eq!(status, 201, "{route}");
            assert!(head.contains("content-type: application/json"), "{head}");
            assert_secured(&head);
            assert_eq!(bytes, PREPARED.as_bytes(), "{route}");
        }
        let (status, head, bytes) = http_raw(
            addr,
            &request(DECIDE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        assert_secured(&head);
        assert_eq!(
            bytes,
            br#"{"data":{"id":"plan-1","status":"approved","version":2}}"#.as_slice()
        );
        let (status, _head, bytes) = http_raw(
            addr,
            &request(
                SNAPSHOT_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_SNAPSHOT,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            bytes,
            br#"{"data":{"id":"snapshot-1","definitionId":"plan-1","edition":3,"chartId":"chart-1","startDate":"2026-01-01","endDate":"2026-01-31","sourceHash":"hash-s","rows":[{"key":"cash","label":"Cash","value":"10.00","minor":1000,"unit":"money","journalIds":["j-1"]}],"cashFlow":null}}"#.as_slice()
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "budget|acme.example.com|plan-command-1|chart-1|2026",
                "import|acme.example.com|plan-command-1|2026",
                "forecast|acme.example.com|plan-command-1|2026-01",
                "report|acme.example.com|plan-command-1|1",
                "decide|acme.example.com|plan-command-1|budget-revisions|plan-1|approve|1",
                "snapshot|acme.example.com|plan-command-1|plan-1|2026-01-01",
            ]
        );
    }

    #[tokio::test]
    async fn plan_router_transport_errors_pin_bytes_codes_and_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let not_found = exact_error("NOT_FOUND", "Not found.");
        let action_not_found = exact_error("NOT_FOUND", "Finance resource not found.");
        let origin_forbidden = exact_error("ORIGIN_FORBIDDEN", "Use the application origin.");
        let key_required = exact_error("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.");
        let key_invalid = exact_error(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        );
        let invalid_budget =
            exact_error("VALIDATION_FAILED", "Review the budget edition details.");
        let invalid_snapshot =
            exact_error("VALIDATION_FAILED", "Review the report snapshot dates.");
        let bogus_decide = "/api/v1/holdings/acme/finance/forecasts/plan-1/bogus";
        let cases: Vec<(Vec<u8>, u16, String)> = vec![
            (
                request(BUDGET_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_BUDGET),
                422,
                key_required.clone(),
            ),
            (
                request(
                    BUDGET_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some("bad key!"),
                    VALID_BUDGET,
                ),
                422,
                key_invalid.clone(),
            ),
            (
                request(
                    BUDGET_ROUTE,
                    Some(HOST),
                    Some("https://evil.example.com"),
                    Some(KEY),
                    VALID_BUDGET,
                ),
                403,
                origin_forbidden.clone(),
            ),
            (
                request(
                    BUDGET_ROUTE,
                    Some("unknown.example.com"),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_BUDGET,
                ),
                404,
                not_found.clone(),
            ),
            (
                request(
                    BUDGET_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"chartId":"chart-1"}"#,
                ),
                422,
                invalid_budget.clone(),
            ),
            (
                request(
                    bogus_decide,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_DECIDE,
                ),
                404,
                action_not_found.clone(),
            ),
            // The static `snapshot` literal reaches the snapshot
            // handler, not plan-decide (matchit precedence).
            (
                request(
                    SNAPSHOT_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_DECIDE,
                ),
                422,
                invalid_snapshot.clone(),
            ),
        ];
        for (raw, status, expected) in cases {
            let (got_status, _head, body) = http_raw(addr, &raw).await;
            assert_eq!(got_status, status);
            assert_eq!(body, expected.as_bytes());
        }
        assert!(fake.seen.lock().unwrap().is_empty());
    }
}

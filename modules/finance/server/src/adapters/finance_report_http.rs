//! Owner-local HTTP ingress for the native Finance trial-balance and
//! statements reads.
//!
//! Transport facts only: registered Host/Holding target, exact origin and
//! bounded exact query parsing (`periodId`, `chartId`, `startDate`,
//! `endDate`, as the TS trial-balance/statements route forwards). The
//! Account session, `finance.read` permission, Company scope and the
//! serializable owner unit (including `lock_finance_report_sources` and
//! `read_financial_report` in `finance_reports`) remain composition
//! responsibilities supplied through the backend trait; the router never
//! mints a session, actor, Company scope or permission. The backend
//! returns the authorized read context built from that same work
//! context (authenticated Company and viewer, effective role and held
//! permissions); the router validates it fail-closed against the
//! selected Company target, including `finance.read`, and never grants
//! a permission itself. The trial-balance `data` is the report's bare
//! `trialBalance` array; the statements `data` is the full report
//! object, as the TS route returns them.
use crate::adapters::finance_reports::{
    BalanceSheet, FinancialReport, FinancialReportAccountLines, ProfitAndLoss,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FinancialReportQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_year_close: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<i64>,
}

pub type FinanceReportHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceReportHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: FinancialReportQuery,
}

pub struct FinanceReportHttpResponse {
    pub data: FinancialReport,
    pub context: Value,
}

pub struct FinanceReportAccountLinesHttpResponse {
    pub data: FinancialReportAccountLines,
    pub context: Value,
}

/// Composition-owned session, authority and owner-unit adapter. The backend
/// resolves the full selected WorkContext (including `finance.read` and the
/// Company scope), locks the report sources, and runs
/// `read_financial_report` on that unit.
pub trait FinanceReportHttpBackend: Send + Sync {
    fn financial_report<'a>(
        &'a self,
        request: FinanceReportHttpRequest<'a>,
    ) -> FinanceReportHttpFuture<'a, FinanceReportHttpResponse>;

    fn account_lines<'a>(
        &'a self,
        _request: FinanceReportHttpRequest<'a>,
    ) -> FinanceReportHttpFuture<'a, FinanceReportAccountLinesHttpResponse> {
        Box::pin(async { Err(query_invalid()) })
    }
}

pub struct FinanceReportHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceReportHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceReportOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceReportHttpState {
    targets: BTreeMap<(String, String, String), FinanceReportHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceReportHttpTarget,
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
        "FINANCE_REPORT_QUERY_INVALID",
        "Use the financial report period, ledger and date range filters.",
    )
}

fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_REPORT_CONTEXT_INVALID",
        "The financial report context is unavailable.",
    )
}

fn company_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_REPORT_COMPANY_REQUIRED",
        "Use a current Company Finance assignment for financial reports.",
    )
}

fn authorized_context(context: &Value, company_id: &str) -> Result<(), BusinessError> {
    let context = context.as_object().ok_or_else(context_invalid)?;
    let permissions = context
        .get("permissions")
        .and_then(Value::as_array)
        .ok_or_else(context_invalid)?;
    if permissions
        .iter()
        .any(|permission| permission.as_str().is_none_or(|value| value.is_empty()))
    {
        return Err(context_invalid());
    }
    if !permissions
        .iter()
        .any(|permission| permission.as_str() == Some("finance.read"))
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    if context.get("companyId").and_then(Value::as_str) != Some(company_id) {
        return Err(context_invalid());
    }
    let scope_kind = context
        .get("assignmentScopeKind")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(context_invalid)?;
    if scope_kind != "holding" {
        return Err(company_required());
    }
    for key in ["branchId", "departmentId", "branchSlug", "departmentSlug"] {
        match context.get(key) {
            Some(Value::Null) => {}
            Some(Value::String(value)) if !value.is_empty() => return Err(company_required()),
            _ => return Err(context_invalid()),
        }
    }
    for key in ["role", "userId"] {
        if context
            .get(key)
            .and_then(Value::as_str)
            .is_none_or(|value| value.is_empty())
        {
            return Err(context_invalid());
        }
    }
    Ok(())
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

fn valid_origin(origin: &str, host: &str, policy: FinanceReportOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceReportOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn parse_query(raw: Option<&str>) -> Result<FinancialReportQuery, BusinessError> {
    parse_strict_query(raw, false)
}

fn parse_account_query(raw: Option<&str>) -> Result<FinancialReportQuery, BusinessError> {
    parse_strict_query(raw, true)
}

fn parse_strict_query(
    raw: Option<&str>,
    drilldown: bool,
) -> Result<FinancialReportQuery, BusinessError> {
    let mut query = FinancialReportQuery::default();
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return if drilldown {
            Err(query_invalid())
        } else {
            Ok(query)
        };
    };
    let mut seen = BTreeSet::new();
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(query_invalid)?;
        let key = percent_decode(key).ok_or_else(query_invalid)?;
        let value = percent_decode(value).ok_or_else(query_invalid)?;
        if value.chars().count() > 2000
            || value.chars().any(char::is_control)
            || key.chars().any(char::is_control)
            || !seen.insert(key.clone())
        {
            return Err(query_invalid());
        }
        match key.as_str() {
            "periodId" if !value.is_empty() => query.period_id = Some(value),
            "chartId" | "chart" if !value.is_empty() => {
                if query.chart_id.as_deref().is_some_and(|seen| seen != value) {
                    return Err(query_invalid());
                }
                query.chart_id = Some(value);
            }
            "startDate" if !value.is_empty() => query.start_date = Some(value),
            "endDate" if !value.is_empty() => query.end_date = Some(value),
            "accountId" if drilldown && !value.is_empty() => query.account_id = Some(value),
            "excludeYearClose" if drilldown => match value.as_str() {
                "1" => query.exclude_year_close = Some(true),
                "0" => query.exclude_year_close = Some(false),
                _ => return Err(query_invalid()),
            },
            "page" if drilldown => {
                let page = value.parse::<i64>().map_err(|_| query_invalid())?;
                if page < 1 {
                    return Err(query_invalid());
                }
                query.page = Some(page);
            }
            "periodId" | "chartId" | "chart" | "startDate" | "endDate" => {}
            _ => return Err(query_invalid()),
        }
    }
    if drilldown && query.account_id.is_none() {
        return Err(query_invalid());
    }
    Ok(query)
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => decoded.push(b' '),
            b'%' => {
                let hex = bytes.get(index + 1..index + 3)?;
                let digit = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                decoded.push((digit(hex[0])? << 4) | digit(hex[1])?);
                index += 2;
            }
            byte => decoded.push(byte),
        }
        index += 1;
    }
    String::from_utf8(decoded).ok()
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

/// The trial-balance route's `data`: only the report's trial-balance rows.
fn trial_data(report: FinancialReport) -> Vec<Value> {
    report.trial_balance
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatementsDates<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    start_date: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    end_date: Option<&'a str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatementsData<'a> {
    dates: StatementsDates<'a>,
    balance_sheet: &'a BalanceSheet,
    profit_and_loss: &'a ProfitAndLoss,
    trial_balance: &'a [Value],
}

/// The statements route's `data`: the full report, with absent dates
/// omitted as the retained TS `dates` object (zod-optional keys) instead
/// of serialized as nulls.
fn statements_data(report: &FinancialReport) -> StatementsData<'_> {
    StatementsData {
        dates: StatementsDates {
            start_date: report.dates.start_date.as_deref(),
            end_date: report.dates.end_date.as_deref(),
        },
        balance_sheet: &report.balance_sheet,
        profit_and_loss: &report.profit_and_loss,
        trial_balance: &report.trial_balance,
    }
}

impl FinanceReportHttpState {
    pub fn new(targets: Vec<FinanceReportHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceReportOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceReportHttpTarget>,
        policy: FinanceReportOriginPolicy,
    ) -> Result<Self, BusinessError> {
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
                || target.host.contains('/')
                || target.host.contains(':')
                || !valid_origin(&target.origin, &target.host, policy)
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
                    "FINANCE_REPORT_HTTP_CONFIGURATION_INVALID",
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
                if candidates.next().is_some() {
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
                target
            }
        };
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn trial_balance(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.report_inner(headers, holding_slug, query_raw).await {
            Ok(response) => bounded(
                serde_json::json!({"data": trial_data(response.data), "context": response.context}),
            ),
            Err(error) => error_response(error),
        }
    }

    pub async fn account_lines(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.account_lines_inner(headers, holding_slug, query_raw).await {
            Ok(response) => bounded(
                serde_json::json!({"data": response.data, "context": response.context}),
            ),
            Err(error) => error_response(error),
        }
    }

    async fn account_lines_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceReportAccountLinesHttpResponse, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let query = parse_account_query(query_raw)?;
        let response = target
            .target
            .backend
            .account_lines(FinanceReportHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                query,
            })
            .await?;
        authorized_context(&response.context, &target.target.company_id)?;
        Ok(response)
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn statements(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.report_inner(headers, holding_slug, query_raw).await {
            Ok(response) => bounded(
                serde_json::json!({"data": statements_data(&response.data), "context": response.context}),
            ),
            Err(error) => error_response(error),
        }
    }

    async fn report_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceReportHttpResponse, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let query = parse_query(query_raw)?;
        let response = target
            .target
            .backend
            .financial_report(FinanceReportHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                query,
            })
            .await?;
        authorized_context(&response.context, &target.target.company_id)?;
        Ok(response)
    }
}

async fn trial_balance_handler(
    State(state): State<Arc<FinanceReportHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .trial_balance(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn account_lines_handler(
    State(state): State<Arc<FinanceReportHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .account_lines(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn statements_handler(
    State(state): State<Arc<FinanceReportHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .statements(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_report_http_router(
    targets: Vec<FinanceReportHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_report_http_router_with_origin_policy(targets, FinanceReportOriginPolicy::Production)
}

pub fn finance_report_http_router_with_origin_policy(
    targets: Vec<FinanceReportHttpTarget>,
    policy: FinanceReportOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceReportHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/trial-balance",
            get(trial_balance_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/statements",
            get(statements_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/reports/account-lines",
            get(account_lines_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::finance_reports::{BalanceSheet, ProfitAndLoss, ReportDates};

    fn sample_report() -> FinancialReport {
        FinancialReport {
            dates: ReportDates {
                start_date: Some("2026-01-01".to_owned()),
                end_date: Some("2026-01-31".to_owned()),
            },
            balance_sheet: BalanceSheet {
                assets: "10.00".to_owned(),
                liabilities: "0.00".to_owned(),
                equity: "10.00".to_owned(),
                recorded_equity: "10.00".to_owned(),
                unclosed_profit: "0.00".to_owned(),
            },
            profit_and_loss: ProfitAndLoss {
                revenue: "0.00".to_owned(),
                expenses: "0.00".to_owned(),
                other_income: "0.00".to_owned(),
                other_expenses: "0.00".to_owned(),
                net_profit: "0.00".to_owned(),
            },
            trial_balance: vec![serde_json::json!({"id": "acct-cash", "code": "1000", "name": "Cash", "category": "asset", "debit": "1000", "credit": "0", "balance": "1000"})],
        }
    }

    fn sample_account_lines(query: &FinancialReportQuery) -> FinancialReportAccountLines {
        FinancialReportAccountLines {
            account_id: query.account_id.clone().unwrap_or_default(),
            chart_id: query.chart_id.clone().unwrap_or_default(),
            category: "asset".to_owned(),
            dates: ReportDates {
                start_date: Some("2026-01-01".to_owned()),
                end_date: Some("2026-01-31".to_owned()),
            },
            exclude_year_close: query.exclude_year_close.unwrap_or(false),
            page: query.page.unwrap_or(1),
            has_next: false,
            lines: vec![serde_json::json!({"id": "line-1"})],
        }
    }

    fn valid_context() -> Value {
        serde_json::json!({"assignmentScopeKind": "holding", "branchId": null, "branchSlug": null, "companyId": "acme-co", "departmentId": null, "departmentSlug": null, "permissions": ["finance.read"], "role": "accountant", "userId": "user-1"})
    }

    #[test]
    fn parse_query_defaults_to_no_selector() {
        let query = parse_query(None).unwrap();
        assert!(query.period_id.is_none() && query.chart_id.is_none());
        assert!(query.start_date.is_none() && query.end_date.is_none());
        let query = parse_query(Some("periodId=&chartId=&startDate=&endDate=")).unwrap();
        assert!(query.period_id.is_none() && query.chart_id.is_none());
        assert!(query.start_date.is_none() && query.end_date.is_none());
    }

    #[test]
    fn parse_query_passes_filters_to_adapter() {
        let query = parse_query(Some(
            "periodId=period-1&chartId=chart-1&startDate=2026-01-01&endDate=2026-01-31",
        ))
        .unwrap();
        assert_eq!(query.period_id.as_deref(), Some("period-1"));
        assert_eq!(query.chart_id.as_deref(), Some("chart-1"));
        assert_eq!(query.start_date.as_deref(), Some("2026-01-01"));
        assert_eq!(query.end_date.as_deref(), Some("2026-01-31"));
    }

    #[test]
    fn parse_query_accepts_chart_alias_and_rejects_conflicting_chart() {
        let query = parse_query(Some("chart=chart-1")).unwrap();
        assert_eq!(query.chart_id.as_deref(), Some("chart-1"));
        let query = parse_query(Some("chart=chart-1&chartId=chart-1")).unwrap();
        assert_eq!(query.chart_id.as_deref(), Some("chart-1"));
        for raw in ["chart=a&chartId=b", "chartId=a&chart=b"] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(error.code, "FINANCE_REPORT_QUERY_INVALID", "{raw}");
        }
    }

    #[test]
    fn parse_query_rejects_duplicates_unknowns_and_controls() {
        for raw in [
            "chartId=a&chartId=b",
            "bogus=1",
            "chartId=%ZZ",
            "chartId=a%01b",
            "chartId",
        ] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(error.code, "FINANCE_REPORT_QUERY_INVALID", "{raw}");
        }
    }

    #[test]
    fn trial_data_projects_only_the_trial_balance_rows() {
        let rows = trial_data(sample_report());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("code").and_then(Value::as_str), Some("1000"));
        let value = serde_json::to_value(sample_report()).unwrap();
        assert!(value.get("trialBalance").is_some());
        assert!(value.get("balanceSheet").is_some());
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinanceReportHttpBackend for Backend {
            fn financial_report<'a>(
                &'a self,
                _request: FinanceReportHttpRequest<'a>,
            ) -> FinanceReportHttpFuture<'a, FinanceReportHttpResponse> {
                Box::pin(async {
                    Ok(FinanceReportHttpResponse {
                        data: sample_report(),
                        context: valid_context(),
                    })
                })
            }
        }
        let target = || FinanceReportHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "acme-co".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(FinanceReportHttpState::new(vec![target()]).is_ok());
        let mut beacon = target();
        beacon.company_id = "beacon-co".to_owned();
        assert!(FinanceReportHttpState::new(vec![target(), beacon]).is_ok());
        let duplicate = match FinanceReportHttpState::new(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(duplicate.code, "FINANCE_REPORT_HTTP_CONFIGURATION_INVALID");
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceReportHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(error.code, "FINANCE_REPORT_HTTP_CONFIGURATION_INVALID");
    }

    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        error: Option<BusinessError>,
        dateless: bool,
        context: Value,
    }

    impl FinanceReportHttpBackend for Fake {
        fn account_lines<'a>(
            &'a self,
            request: FinanceReportHttpRequest<'a>,
        ) -> FinanceReportHttpFuture<'a, FinanceReportAccountLinesHttpResponse> {
            let query = &request.query;
            self.seen.lock().unwrap().push(format!(
                "lines:{}:{}:{}:{}:{}:{}:{}",
                query.account_id.as_deref().unwrap_or("-"),
                query.chart_id.as_deref().unwrap_or("-"),
                query.period_id.as_deref().unwrap_or("-"),
                query.start_date.as_deref().unwrap_or("-"),
                query.end_date.as_deref().unwrap_or("-"),
                query.page.map(|page| page.to_string()).unwrap_or_else(|| "-".to_owned()),
                query.exclude_year_close.map(|value| value.to_string()).unwrap_or_else(|| "-".to_owned()),
            ));
            if let Some(error) = &self.error {
                let error = error.clone();
                return Box::pin(async move { Err(error) });
            }
            let data = sample_account_lines(query);
            let context = self.context.clone();
            Box::pin(async move {
                Ok(FinanceReportAccountLinesHttpResponse { data, context })
            })
        }

        fn financial_report<'a>(
            &'a self,
            request: FinanceReportHttpRequest<'a>,
        ) -> FinanceReportHttpFuture<'a, FinanceReportHttpResponse> {
            let query = &request.query;
            self.seen.lock().unwrap().push(format!(
                "{}:{}:{}:{}:{}:{}",
                request.host,
                request.holding_slug,
                query.period_id.as_deref().unwrap_or("-"),
                query.chart_id.as_deref().unwrap_or("-"),
                query.start_date.as_deref().unwrap_or("-"),
                query.end_date.as_deref().unwrap_or("-"),
            ));
            if let Some(error) = &self.error {
                let error = error.clone();
                return Box::pin(async move { Err(error) });
            }
            let dateless = self.dateless;
            let context = self.context.clone();
            Box::pin(async move {
                let mut report = sample_report();
                if dateless {
                    report.dates = ReportDates {
                        start_date: None,
                        end_date: None,
                    };
                }
                Ok(FinanceReportHttpResponse {
                    data: report,
                    context,
                })
            })
        }
    }

    const HOST: &str = "acme.jesadakorn.com";
    const ORIGIN: &str = "https://acme.jesadakorn.com";
    const QUERY: &str = "periodId=period-1&chartId=chart-1&startDate=2026-01-01&endDate=2026-01-31";
    const SEEN: &str = "acme.jesadakorn.com:acme:period-1:chart-1:2026-01-01:2026-01-31";
    const TRIAL_BODY: &str = r#"{"context":{"assignmentScopeKind":"holding","branchId":null,"branchSlug":null,"companyId":"acme-co","departmentId":null,"departmentSlug":null,"permissions":["finance.read"],"role":"accountant","userId":"user-1"},"data":[{"balance":"1000","category":"asset","code":"1000","credit":"0","debit":"1000","id":"acct-cash","name":"Cash"}]}"#;
    const STATEMENTS_BODY: &str = r#"{"context":{"assignmentScopeKind":"holding","branchId":null,"branchSlug":null,"companyId":"acme-co","departmentId":null,"departmentSlug":null,"permissions":["finance.read"],"role":"accountant","userId":"user-1"},"data":{"balanceSheet":{"assets":"10.00","equity":"10.00","liabilities":"0.00","recordedEquity":"10.00","unclosedProfit":"0.00"},"dates":{"endDate":"2026-01-31","startDate":"2026-01-01"},"profitAndLoss":{"expenses":"0.00","netProfit":"0.00","otherExpenses":"0.00","otherIncome":"0.00","revenue":"0.00"},"trialBalance":[{"balance":"1000","category":"asset","code":"1000","credit":"0","debit":"1000","id":"acct-cash","name":"Cash"}]}}"#;
    const STATELESS_BODY: &str = r#"{"context":{"assignmentScopeKind":"holding","branchId":null,"branchSlug":null,"companyId":"acme-co","departmentId":null,"departmentSlug":null,"permissions":["finance.read"],"role":"accountant","userId":"user-1"},"data":{"balanceSheet":{"assets":"10.00","equity":"10.00","liabilities":"0.00","recordedEquity":"10.00","unclosedProfit":"0.00"},"dates":{},"profitAndLoss":{"expenses":"0.00","netProfit":"0.00","otherExpenses":"0.00","otherIncome":"0.00","revenue":"0.00"},"trialBalance":[{"balance":"1000","category":"asset","code":"1000","credit":"0","debit":"1000","id":"acct-cash","name":"Cash"}]}}"#;
    const ACCOUNT_QUERY: &str = "accountId=acct-cash&chartId=chart-1&periodId=period-1&startDate=2026-01-01&endDate=2026-01-31&page=2&excludeYearClose=1";
    const ACCOUNT_SEEN: &str = "lines:acct-cash:chart-1:period-1:2026-01-01:2026-01-31:2:true";
    const ACCOUNT_BODY: &str = r#"{"context":{"assignmentScopeKind":"holding","branchId":null,"branchSlug":null,"companyId":"acme-co","departmentId":null,"departmentSlug":null,"permissions":["finance.read"],"role":"accountant","userId":"user-1"},"data":{"accountId":"acct-cash","category":"asset","chartId":"chart-1","dates":{"endDate":"2026-01-31","startDate":"2026-01-01"},"excludeYearClose":true,"hasNext":false,"lines":[{"id":"line-1"}],"page":2}}"#;
    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    const QUERY_INVALID: (&str, &str) = (
        "FINANCE_REPORT_QUERY_INVALID",
        "Use the financial report period, ledger and date range filters.",
    );

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    fn headers(origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", HOST.parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        headers
    }

    fn make_state(
        error: Option<BusinessError>,
        dateless: bool,
    ) -> (FinanceReportHttpState, Arc<Fake>) {
        make_state_context(error, dateless, valid_context())
    }

    fn make_state_context(
        error: Option<BusinessError>,
        dateless: bool,
        context: Value,
    ) -> (FinanceReportHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            error,
            dateless,
            context,
        });
        let state = FinanceReportHttpState::new(vec![FinanceReportHttpTarget {
            host: HOST.to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "acme-co".to_owned(),
            origin: ORIGIN.to_owned(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    async fn body_text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            64 * 1024,
        )
        .await
        .unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_secured(response: &Response) {
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    async fn assert_success(response: Response, body: &str) {
        assert_secured(&response);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text, body);
    }

    async fn assert_error(response: Response, status: StatusCode, error: (&str, &str)) {
        assert_eq!(response.headers()["content-type"], "application/json");
        let (actual, text) = body_text(response).await;
        assert_eq!(actual, status);
        assert_eq!(text, exact_error(error.0, error.1));
    }

    #[test]
    fn parse_account_query_is_strict() {
        let query = parse_account_query(Some(ACCOUNT_QUERY)).unwrap();
        assert_eq!(query.account_id.as_deref(), Some("acct-cash"));
        assert_eq!(query.chart_id.as_deref(), Some("chart-1"));
        assert_eq!(query.period_id.as_deref(), Some("period-1"));
        assert_eq!(query.page, Some(2));
        assert_eq!(query.exclude_year_close, Some(true));
        let query = parse_account_query(Some("accountId=acct-cash&chart=chart-1&excludeYearClose=0")).unwrap();
        assert_eq!(query.chart_id.as_deref(), Some("chart-1"));
        assert_eq!(query.exclude_year_close, Some(false));
        assert_eq!(query.page, None);
        for raw in [
            None,
            Some(""),
            Some("page=2"),
            Some("excludeYearClose=1"),
            Some("accountId="),
            Some("accountId=acct-cash&accountId=other"),
            Some("accountId=acct-cash&page=0"),
            Some("accountId=acct-cash&page=-1"),
            Some("accountId=acct-cash&page=abc"),
            Some("accountId=acct-cash&page="),
            Some("accountId=acct-cash&excludeYearClose=yes"),
            Some("accountId=acct-cash&excludeYearClose="),
            Some("accountId=acct-cash&statementId=stmt-1"),
            Some("accountId=acct-cash&statementId="),
            Some("accountId=acct-cash&bogus=1"),
        ] {
            let error = parse_account_query(raw).unwrap_err();
            assert_eq!(error.code, "FINANCE_REPORT_QUERY_INVALID", "{raw:?}");
        }
        for raw in [
            "accountId=acct-cash",
            "page=2",
            "excludeYearClose=1",
            "statementId=stmt-1",
        ] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(error.code, "FINANCE_REPORT_QUERY_INVALID", "{raw}");
        }
    }

    #[tokio::test]
    async fn account_lines_success_and_query_errors_are_exact() {
        let (state, fake) = make_state(None, false);
        assert_success(
            state
                .account_lines(&headers(Some(ORIGIN)), "acme", Some(ACCOUNT_QUERY))
                .await,
            ACCOUNT_BODY,
        )
        .await;
        assert_eq!(fake.seen.lock().unwrap().as_slice(), [ACCOUNT_SEEN]);
        for query in [
            Some("page=2"),
            Some("accountId=acct-cash&page=0"),
            Some("accountId=acct-cash&excludeYearClose=yes"),
            Some("accountId=acct-cash&statementId=stmt-1"),
            Some("accountId=acct-cash&bogus=1"),
        ] {
            assert_error(
                state
                    .account_lines(&headers(Some(ORIGIN)), "acme", query)
                    .await,
                StatusCode::UNPROCESSABLE_ENTITY,
                QUERY_INVALID,
            )
            .await;
        }
        assert_eq!(fake.seen.lock().unwrap().as_slice(), [ACCOUNT_SEEN]);
    }

    #[tokio::test]
    async fn success_bytes_headers_and_forwarding_are_exact() {
        let (state, fake) = make_state(None, false);
        assert_success(
            state
                .trial_balance(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            TRIAL_BODY,
        )
        .await;
        assert_success(
            state
                .statements(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            STATEMENTS_BODY,
        )
        .await;
        assert_eq!(fake.seen.lock().unwrap().as_slice(), [SEEN, SEEN]);
        // An absent Origin is served; a present Origin must be exact.
        assert_success(
            state
                .trial_balance(&headers(None), "acme", Some(QUERY))
                .await,
            TRIAL_BODY,
        )
        .await;
    }

    #[tokio::test]
    async fn statements_omits_absent_dates_like_the_ts_object() {
        let (state, _fake) = make_state(None, true);
        assert_success(
            state
                .statements(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            STATELESS_BODY,
        )
        .await;
    }

    #[tokio::test]
    async fn query_errors_are_exact_and_never_reach_the_backend() {
        let (state, fake) = make_state(None, false);
        for query in [
            Some("chartId=a&chartId=b"),
            Some("bogus=1"),
            Some("chartId=%ZZ"),
            Some("chartId=a%01b"),
            Some("chartId"),
        ] {
            assert_error(
                state
                    .trial_balance(&headers(Some(ORIGIN)), "acme", query)
                    .await,
                StatusCode::UNPROCESSABLE_ENTITY,
                QUERY_INVALID,
            )
            .await;
        }
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn missing_target_and_origin_errors_are_exact() {
        let (state, fake) = make_state(None, false);
        assert_error(
            state
                .trial_balance(&headers(Some(ORIGIN)), "other", Some(QUERY))
                .await,
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        )
        .await;
        assert_error(
            state
                .trial_balance(&headers(Some("https://evil.test")), "acme", Some(QUERY))
                .await,
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        )
        .await;
        let mut no_host = HeaderMap::new();
        no_host.insert("origin", ORIGIN.parse().unwrap());
        assert_error(
            state.trial_balance(&no_host, "acme", Some(QUERY)).await,
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        )
        .await;
        let mut duplicate_host = headers(Some(ORIGIN));
        duplicate_host.append("host", HOST.parse().unwrap());
        assert_error(
            state.statements(&duplicate_host, "acme", Some(QUERY)).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            QUERY_INVALID,
        )
        .await;
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn routes_by_context_company_and_rejects_closed() {
        fn fake() -> Arc<Fake> {
            fake_company("acme-co")
        }
        fn fake_company(company_id: &str) -> Arc<Fake> {
            let mut context = valid_context();
            context["companyId"] = serde_json::json!(company_id);
            Arc::new(Fake {
                seen: Mutex::new(Vec::new()),
                error: None,
                dateless: false,
                context,
            })
        }
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers = headers(Some(ORIGIN));
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        let alpha = fake();
        let beta = fake_company("beacon-co");
        let state = FinanceReportHttpState::new(vec![
            FinanceReportHttpTarget {
                host: HOST.to_owned(),
                holding_slug: "acme".to_owned(),
                company_id: "acme-co".to_owned(),
                origin: ORIGIN.to_owned(),
                backend: alpha.clone(),
            },
            FinanceReportHttpTarget {
                host: HOST.to_owned(),
                holding_slug: "acme".to_owned(),
                company_id: "beacon-co".to_owned(),
                origin: ORIGIN.to_owned(),
                backend: beta.clone(),
            },
        ])
        .unwrap();
        assert_success(
            state
                .trial_balance(&company_headers(Some("beacon-co")), "acme", Some(QUERY))
                .await,
            &TRIAL_BODY.replace("acme-co", "beacon-co"),
        )
        .await;
        assert_eq!(beta.seen.lock().unwrap().as_slice(), [SEEN]);
        assert!(alpha.seen.lock().unwrap().is_empty());
        assert_success(
            state
                .trial_balance(&company_headers(Some("acme-co")), "acme", Some(QUERY))
                .await,
            TRIAL_BODY,
        )
        .await;
        assert_eq!(alpha.seen.lock().unwrap().as_slice(), [SEEN]);
        assert_error(
            state
                .trial_balance(&company_headers(Some("other-co")), "acme", Some(QUERY))
                .await,
            StatusCode::CONFLICT,
            (
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            ),
        )
        .await;
        assert_error(
            state
                .trial_balance(&company_headers(None), "acme", Some(QUERY))
                .await,
            StatusCode::CONFLICT,
            (
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            ),
        )
        .await;
        assert_eq!(alpha.seen.lock().unwrap().len(), 1);
        assert_eq!(beta.seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn backend_error_bytes_are_exact() {
        let (state, fake) = make_state(
            Some(BusinessError::new(
                FailureKind::Unauthenticated,
                "UNAUTHENTICATED",
                "Sign in to continue.",
            )),
            false,
        );
        assert_error(
            state
                .statements(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            StatusCode::UNAUTHORIZED,
            ("UNAUTHENTICATED", "Sign in to continue."),
        )
        .await;
        assert_eq!(fake.seen.lock().unwrap().as_slice(), [SEEN]);
    }

    #[tokio::test]
    async fn context_company_and_permission_errors_are_exact() {
        let mut wrong_company = valid_context();
        wrong_company["companyId"] = serde_json::json!("other-co");
        let (state, _fake) = make_state_context(None, false, wrong_company);
        assert_error(
            state
                .statements(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            StatusCode::SERVICE_UNAVAILABLE,
            (
                "FINANCE_REPORT_CONTEXT_INVALID",
                "The financial report context is unavailable.",
            ),
        )
        .await;
        let mut denied = valid_context();
        denied["permissions"] = serde_json::json!(["finance.write"]);
        let (state, _fake) = make_state_context(None, false, denied);
        assert_error(
            state
                .trial_balance(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            StatusCode::FORBIDDEN,
            (
                "FINANCE_PERMISSION_REQUIRED",
                "Finance read permission is required.",
            ),
        )
        .await;
        let query = parse_query(Some("chart=chart-1&startDate=2026-01-01&endDate=2026-01-31")).unwrap();
        assert_eq!(query.chart_id.as_deref(), Some("chart-1"));
        assert_eq!(query.start_date.as_deref(), Some("2026-01-01"));
    }

    #[tokio::test]
    async fn scoped_or_unstamped_contexts_never_reach_company_reports() {
        const COMPANY_REQUIRED: (&str, &str) = (
            "FINANCE_REPORT_COMPANY_REQUIRED",
            "Use a current Company Finance assignment for financial reports.",
        );
        const CONTEXT_INVALID: (&str, &str) = (
            "FINANCE_REPORT_CONTEXT_INVALID",
            "The financial report context is unavailable.",
        );
        let mut branch = valid_context();
        branch["assignmentScopeKind"] = serde_json::json!("branch");
        branch["branchId"] = serde_json::json!("branch-1");
        let (state, _fake) = make_state_context(None, false, branch);
        assert_error(
            state
                .statements(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            StatusCode::FORBIDDEN,
            COMPANY_REQUIRED,
        )
        .await;
        let mut department = valid_context();
        department["assignmentScopeKind"] = serde_json::json!("department");
        department["departmentId"] = serde_json::json!("dept-1");
        let (state, _fake) = make_state_context(None, false, department);
        assert_error(
            state
                .trial_balance(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            StatusCode::FORBIDDEN,
            COMPANY_REQUIRED,
        )
        .await;
        let mut mismatched = valid_context();
        mismatched["branchId"] = serde_json::json!("branch-1");
        let (state, _fake) = make_state_context(None, false, mismatched);
        assert_error(
            state
                .trial_balance(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            StatusCode::FORBIDDEN,
            COMPANY_REQUIRED,
        )
        .await;
        let mut slugged = valid_context();
        slugged["departmentSlug"] = serde_json::json!("ops");
        let (state, _fake) = make_state_context(None, false, slugged);
        assert_error(
            state
                .account_lines(&headers(Some(ORIGIN)), "acme", Some(ACCOUNT_QUERY))
                .await,
            StatusCode::FORBIDDEN,
            COMPANY_REQUIRED,
        )
        .await;
        let mut unstamped = valid_context();
        unstamped
            .as_object_mut()
            .unwrap()
            .remove("assignmentScopeKind");
        let (state, _fake) = make_state_context(None, false, unstamped);
        assert_error(
            state
                .statements(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            StatusCode::SERVICE_UNAVAILABLE,
            CONTEXT_INVALID,
        )
        .await;
        let mut missing_branch = valid_context();
        missing_branch.as_object_mut().unwrap().remove("branchId");
        let (state, _fake) = make_state_context(None, false, missing_branch);
        assert_error(
            state
                .trial_balance(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            StatusCode::SERVICE_UNAVAILABLE,
            CONTEXT_INVALID,
        )
        .await;
        for value in [serde_json::json!(""), serde_json::json!(42)] {
            let mut malformed = valid_context();
            malformed["branchId"] = value;
            let (state, _fake) = make_state_context(None, false, malformed);
            assert_error(
                state
                    .trial_balance(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                    .await,
                StatusCode::SERVICE_UNAVAILABLE,
                CONTEXT_INVALID,
            )
            .await;
        }
        let mut miscased = valid_context();
        miscased["assignmentScopeKind"] = serde_json::json!("Branch");
        let (state, _fake) = make_state_context(None, false, miscased);
        assert_error(
            state
                .trial_balance(&headers(Some(ORIGIN)), "acme", Some(QUERY))
                .await,
            StatusCode::FORBIDDEN,
            COMPANY_REQUIRED,
        )
        .await;
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let router = finance_report_http_router(vec![FinanceReportHttpTarget {
            host: HOST.to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "acme-co".to_owned(),
            origin: ORIGIN.to_owned(),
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

    fn raw_get(path: &str, origin: Option<&str>) -> String {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        format!("GET {path} HTTP/1.1\r\nHost: {HOST}\r\n{origin}Connection: close\r\n\r\n")
    }

    #[tokio::test]
    async fn router_serves_exact_bytes_and_rejects_edges() {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            error: None,
            dateless: false,
            context: valid_context(),
        });
        let addr = serve_router(fake.clone()).await;

        let (status, head, text) = http_raw(
            addr,
            raw_get(
                &format!("/api/v1/holdings/acme/finance/trial-balance?{QUERY}"),
                Some(ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(text, TRIAL_BODY);
        let head = head.to_ascii_lowercase();
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("content-type: application/json"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");

        let (status, _, text) = http_raw(
            addr,
            raw_get(
                &format!("/api/v1/holdings/acme/finance/statements?{QUERY}"),
                Some(ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(text, STATEMENTS_BODY);

        let (status, _, text) = http_raw(
            addr,
            raw_get(
                "/api/v1/holdings/acme/finance/trial-balance?bogus=1",
                Some(ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(QUERY_INVALID.0, QUERY_INVALID.1));

        let (status, _, text) = http_raw(
            addr,
            raw_get(
                &format!("/api/v1/holdings/other/finance/trial-balance?{QUERY}"),
                Some(ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, exact_error(NOT_FOUND.0, NOT_FOUND.1));

        let (status, _, text) = http_raw(
            addr,
            raw_get(
                "/api/v1/holdings/acme/finance/trial-balance",
                Some("https://evil.test"),
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let post = format!(
            "POST /api/v1/holdings/acme/finance/trial-balance?{QUERY} HTTP/1.1\r\nHost: {HOST}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let (status, _, text) = http_raw(addr, post).await;
        assert_eq!(status, 405);
        assert_eq!(text, "");

        let (status, _, text) = http_raw(
            addr,
            raw_get("/api/v1/holdings/acme/finance/unknown", Some(ORIGIN)),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, "");

        assert_eq!(fake.seen.lock().unwrap().as_slice(), [SEEN, SEEN]);
    }

    #[tokio::test]
    async fn router_serves_account_lines_and_rejects_statement_id() {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            error: None,
            dateless: false,
            context: valid_context(),
        });
        let addr = serve_router(fake.clone()).await;
        let (status, _, text) = http_raw(
            addr,
            raw_get(
                &format!("/api/v1/holdings/acme/finance/reports/account-lines?{ACCOUNT_QUERY}"),
                Some(ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(text, ACCOUNT_BODY);
        let (status, _, text) = http_raw(
            addr,
            raw_get(
                "/api/v1/holdings/acme/finance/reports/account-lines?accountId=acct-cash&statementId=stmt-1",
                Some(ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(QUERY_INVALID.0, QUERY_INVALID.1));
        assert_eq!(fake.seen.lock().unwrap().as_slice(), [ACCOUNT_SEEN]);
    }
}

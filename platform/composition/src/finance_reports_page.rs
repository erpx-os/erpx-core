use crate::private_development_api::{
    LocalWebBundleFormsState, local_web_bundle_registered_host_entry, local_web_bundle_serve,
};
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Json, Response},
    routing::get,
};
use erpx_finance_server::public::finance_report_http::{
    FinanceReportHttpBackend, FinanceReportHttpRequest, FinancialReportQuery,
};
use crate::native_work_roles::{self, WorkRoleAction};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    account_sso::SsoReturnPath,
    work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, path::PathBuf, pin::Pin, sync::Arc};

pub type FinanceReportsPageFuture<'a> =
    Pin<Box<dyn Future<Output = Result<String, BusinessError>> + Send + 'a>>;

pub trait FinanceReportsPageAuthority: Send + Sync {
    fn authorize<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> FinanceReportsPageFuture<'a>;
}

pub type FinanceReportsPageSelectionFuture<'a> =
    Pin<Box<dyn Future<Output = Result<String, BusinessError>> + Send + 'a>>;

pub trait FinanceReportsPageSelection: Send + Sync {
    fn persisted_company<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> FinanceReportsPageSelectionFuture<'a>;
}

pub struct FinanceReportsSelectionTarget<C> {
    pub control: DatabasePool,
    pub host: String,
    pub holding_slug: String,
    pub inspector: Arc<HoldingWorkContextInspector>,
    pub policy: Arc<AccountPolicy>,
    pub registry: Arc<ConfiguredHoldingRegistry>,
    pub clock: Arc<C>,
}

pub struct PersistedFinanceReportsSelection<C> {
    targets: BTreeMap<(String, String), FinanceReportsSelectionTarget<C>>,
}

fn selection_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn selection_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_ROLE_REQUIRED",
        "Select a Company before reading this Holding workspace.",
    )
}

fn selection_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_REPORT_CONTEXT_INVALID",
            "The financial report context is unavailable.",
        ),
    }
}

impl<C> PersistedFinanceReportsSelection<C> {
    pub fn new(
        targets: Vec<FinanceReportsSelectionTarget<C>>,
    ) -> Result<Self, &'static str> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
            {
                return Err("PRIVATE_API_FINANCE_REPORTS_PAGE_INVALID");
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

impl<C: Clock + Send + Sync + 'static> FinanceReportsPageSelection
    for PersistedFinanceReportsSelection<C>
{
    fn persisted_company<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> FinanceReportsPageSelectionFuture<'a> {
        Box::pin(async move {
            let Some(target) = self
                .targets
                .get(&(host.to_owned(), holding_slug.to_owned()))
            else {
                return Err(selection_not_found());
            };
            let inbound = parse_inbound_account_request(&target.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(selection_not_found());
            }
            let proof = inbound.into_proof();
            let preferences =
                crate::native_account_preferences::NativeAccountPreferenceService {
                    control: target.control.clone(),
                    inspector: target.inspector.clone(),
                    policy: target.policy.clone(),
                    registry: target.registry.clone(),
                    clock: target.clock.clone(),
                }
                .read(host.to_owned(), proof.clone())
                .await
                .map_err(selection_business)?;
            let Some(company) = preferences.company else {
                return Err(selection_required());
            };
            let company_id = company.company_id;
            let state = native_work_roles::execute(
                &target.inspector,
                host,
                proof,
                HoldingWorkspaceRequest {
                    company_id: CompanyId::new(company_id.clone())?,
                    branch_slug: None,
                    department_slug: None,
                    expected: None,
                    mutation: false,
                },
                target.clock.clone(),
                WorkRoleAction::Inspect,
            )
            .await
            .map_err(selection_business)?;
            let selected = state.selection.as_ref().is_some_and(|selection| {
                state.options.iter().any(|option| {
                    Some(option.id.as_str()) == selection.assignment_id.as_deref()
                        && selection.assignment_version == Some(option.version)
                        && option.company_id == company_id
                        && option.scope_kind == "holding"
                })
            });
            if state.valid
                && state.branch_slug.is_none()
                && state.department_slug.is_none()
                && selected
            {
                Ok(company_id)
            } else {
                Err(selection_required())
            }
        })
    }
}

pub struct FinanceReportPageAuthority {
    pub backend: Arc<dyn FinanceReportHttpBackend>,
    pub company_id: String,
}

fn page_context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_REPORT_CONTEXT_INVALID",
        "The financial report context is unavailable.",
    )
}

fn page_company_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_REPORT_COMPANY_REQUIRED",
        "Use a current Company Finance assignment for financial reports.",
    )
}

fn page_authorized_context(context: &Value, company_id: &str) -> Result<String, BusinessError> {
    let context = context.as_object().ok_or_else(page_context_invalid)?;
    let permissions = context
        .get("permissions")
        .and_then(Value::as_array)
        .ok_or_else(page_context_invalid)?;
    if permissions
        .iter()
        .any(|permission| permission.as_str().is_none_or(|value| value.is_empty()))
    {
        return Err(page_context_invalid());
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
        return Err(page_context_invalid());
    }
    let scope_kind = context
        .get("assignmentScopeKind")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(page_context_invalid)?;
    if scope_kind != "holding" {
        return Err(page_company_required());
    }
    for key in ["branchId", "departmentId", "branchSlug", "departmentSlug"] {
        match context.get(key) {
            Some(Value::Null) => {}
            Some(Value::String(value)) if !value.is_empty() => {
                return Err(page_company_required())
            }
            _ => return Err(page_context_invalid()),
        }
    }
    let authorized_company = company_id.to_owned();
    for key in ["role", "userId"] {
        if context
            .get(key)
            .and_then(Value::as_str)
            .is_none_or(|value| value.is_empty())
        {
            return Err(page_context_invalid());
        }
    }
    Ok(authorized_company)
}

impl FinanceReportsPageAuthority for FinanceReportPageAuthority {
    fn authorize<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> FinanceReportsPageFuture<'a> {
        Box::pin(async move {
            let response = self
                .backend
                .financial_report(FinanceReportHttpRequest {
                    host,
                    holding_slug,
                    headers,
                    query: FinancialReportQuery::default(),
                })
                .await?;
            page_authorized_context(&response.context, &self.company_id)
        })
    }
}

pub struct FinanceReportsPageTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    pub authority: Arc<dyn FinanceReportsPageAuthority>,
}

struct FinanceReportsPageState {
    targets: BTreeMap<(String, String, String), Arc<dyn FinanceReportsPageAuthority>>,
    selection: Option<Arc<dyn FinanceReportsPageSelection>>,
    bundle: LocalWebBundleFormsState,
}

fn page_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PageScope {
    branch: Option<String>,
    department: Option<String>,
}

fn page_scope(path: &str) -> Option<(String, PageScope)> {
    let segments: Vec<&str> = path.split('/').collect();
    let (slug, branch, department) = match segments.as_slice() {
        ["", "holdings", slug, "finance", "reports", "company"] => (*slug, None, None),
        ["", "holdings", slug, "branches", branch, "finance", "reports", "company"] => {
            (*slug, Some(*branch), None)
        }
        ["", "holdings", slug, "departments", department, "finance", "reports", "company"] => {
            (*slug, None, Some(*department))
        }
        [
            "",
            "holdings",
            slug,
            "branches",
            branch,
            "departments",
            department,
            "finance",
            "reports",
            "company",
        ] => (*slug, Some(*branch), Some(*department)),
        _ => return None,
    };
    if !page_valid_slug(slug)
        || branch.is_some_and(|value| !page_valid_slug(value))
        || department.is_some_and(|value| !page_valid_slug(value))
    {
        return None;
    }
    Some((
        slug.to_owned(),
        PageScope {
            branch: branch.map(str::to_owned),
            department: department.map(str::to_owned),
        },
    ))
}

fn page_scoped_headers(headers: &HeaderMap, scope: &PageScope) -> HeaderMap {
    let mut scoped = headers.clone();
    for (name, value) in [
        ("x-erpx-workspace-branch", &scope.branch),
        ("x-erpx-workspace-department", &scope.department),
    ] {
        match value {
            Some(slug) => {
                if let Ok(value) = HeaderValue::from_str(slug) {
                    scoped.insert(header::HeaderName::from_static(name), value);
                }
            }
            None => {
                scoped.remove(header::HeaderName::from_static(name));
            }
        }
    }
    scoped
}

enum PageAuthority {
    Selected(String, String, Arc<dyn FinanceReportsPageAuthority>),
    Deferred(String, BusinessError),
}

fn page_authority(
    state: &FinanceReportsPageState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<Option<PageAuthority>, BusinessError> {
    if !page_valid_slug(slug)
        || !local_web_bundle_registered_host_entry(&state.bundle.hosts, headers, slug)
    {
        return Ok(None);
    }
    let mut hosts = headers.get_all(header::HOST).iter();
    let Some(host) = hosts.next() else {
        return Ok(None);
    };
    if hosts.next().is_some() {
        return Ok(None);
    }
    let Some(presented) = host.to_str().ok() else {
        return Ok(None);
    };
    let requested = unique_request_header(headers, "x-erpx-context-company")?;
    if let Some(company) = requested {
        let key = (presented.to_owned(), slug.to_owned(), company.to_owned());
        if let Some(authority) = state.targets.get(&key) {
            return Ok(Some(PageAuthority::Selected(
                presented.to_owned(),
                company.to_owned(),
                authority.clone(),
            )));
        }
    }
    let candidates: Vec<(String, Arc<dyn FinanceReportsPageAuthority>)> = state
        .targets
        .iter()
        .filter(|((h, s, _), _)| h.as_str() == presented && s.as_str() == slug)
        .map(|((_, _, company), authority)| (company.clone(), authority.clone()))
        .collect();
    if candidates.is_empty() {
        return Ok(None);
    }
    if requested.is_some() {
        return Ok(Some(PageAuthority::Deferred(
            presented.to_owned(),
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            ),
        )));
    }
    if candidates.len() > 1 {
        return Ok(Some(PageAuthority::Deferred(
            presented.to_owned(),
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            ),
        )));
    }
    let (company, authority) = candidates.into_iter().next().unwrap();
    Ok(Some(PageAuthority::Selected(
        presented.to_owned(),
        company,
        authority,
    )))
}

fn page_headers(response: &mut Response) {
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

fn page_not_found() -> Response {
    (StatusCode::NOT_FOUND, "Not Found").into_response()
}

fn page_status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn page_return_path(uri: &Uri) -> String {
    let original = uri
        .path_and_query()
        .map(|value| value.as_str())
        .unwrap_or_else(|| uri.path());
    SsoReturnPath::sanitize(Some(original)).as_str().to_owned()
}

fn page_encoded_return(uri: &Uri) -> String {
    let next = page_return_path(uri);
    url::form_urlencoded::byte_serialize(next.as_bytes()).collect::<String>()
}

fn page_sso_redirect(uri: &Uri) -> Response {
    let location = format!("/sso/start?next={}", page_encoded_return(uri));
    let value = HeaderValue::from_str(&location)
        .unwrap_or_else(|_| HeaderValue::from_static("/sso/start?next=%2F"));
    let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, value)]).into_response();
    page_headers(&mut response);
    response
}

fn page_picker_redirect(uri: &Uri) -> Response {
    let location = format!("/work-role?from={}", page_encoded_return(uri));
    let value = HeaderValue::from_str(&location)
        .unwrap_or_else(|_| HeaderValue::from_static("/work-role?from=%2F"));
    let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, value)]).into_response();
    page_headers(&mut response);
    response
}

fn page_error(error: BusinessError) -> Response {
    let mut response = (
        page_status(error.kind),
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response();
    page_headers(&mut response);
    response
}

async fn finance_reports_company_page(
    State(state): State<Arc<FinanceReportsPageState>>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let Some((slug, scope)) = page_scope(uri.path()) else {
        return page_not_found();
    };
    if scope.branch.is_some() || scope.department.is_some() {
        return page_not_found();
    }
    let scoped_headers = page_scoped_headers(&headers, &scope);
    let authority = match page_authority(&state, &headers, &slug) {
        Ok(Some(authority)) => authority,
        Ok(None) => return page_not_found(),
        Err(error) => return page_error(error),
    };
    match authority {
        PageAuthority::Selected(host, company, authority) => {
            match authority.authorize(&host, &slug, &scoped_headers).await {
                Ok(returned) if returned == company => {
                    local_web_bundle_serve(&state.bundle.dir, "").await
                }
                Ok(_) => page_error(page_context_invalid()),
                Err(error) if error.kind == FailureKind::Unauthenticated => {
                    page_sso_redirect(&uri)
                }
                Err(error) => page_error(error),
            }
        }
        PageAuthority::Deferred(_, selection)
            if selection.code == "WORK_CONTEXT_CHANGED" =>
        {
            page_error(selection)
        }
        PageAuthority::Deferred(host, _) => {
            let Some(selection) = state.selection.clone() else {
                return page_picker_redirect(&uri);
            };
            match selection.persisted_company(&host, &slug, &headers).await {
                Ok(company) => {
                    let key = (host.clone(), slug.clone(), company.clone());
                    let Some(authority) = state.targets.get(&key).cloned() else {
                        return page_picker_redirect(&uri);
                    };
                    match authority.authorize(&host, &slug, &scoped_headers).await {
                        Ok(returned) if returned == company => {
                            local_web_bundle_serve(&state.bundle.dir, "").await
                        }
                        Ok(_) => page_error(page_context_invalid()),
                        Err(error) if error.kind == FailureKind::Unauthenticated => {
                            page_sso_redirect(&uri)
                        }
                        Err(error) => page_error(error),
                    }
                }
                Err(error) if error.kind == FailureKind::Unauthenticated => {
                    page_sso_redirect(&uri)
                }
                Err(error) if error.code == "WORK_ROLE_REQUIRED" => {
                    page_picker_redirect(&uri)
                }
                Err(error) => page_error(error),
            }
        }
    }
}

pub fn finance_reports_page_router(
    targets: Vec<FinanceReportsPageTarget>,
    dir: PathBuf,
) -> Result<Router, &'static str> {
    finance_reports_page_router_with_selection(targets, dir, None)
}

pub fn finance_reports_page_router_with_selection(
    targets: Vec<FinanceReportsPageTarget>,
    dir: PathBuf,
    selection: Option<Arc<dyn FinanceReportsPageSelection>>,
) -> Result<Router, &'static str> {
    let hosts: Vec<(String, String)> = targets
        .iter()
        .map(|target| (target.host.clone(), target.holding_slug.clone()))
        .collect();
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.company_id.is_empty()
            || !page_valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host, target.holding_slug, target.company_id),
                    target.authority,
                )
                .is_some()
        {
            return Err("PRIVATE_API_FINANCE_REPORTS_PAGE_INVALID");
        }
    }
    if configured.is_empty() {
        return Err("PRIVATE_API_FINANCE_REPORTS_PAGE_INVALID");
    }
    Ok(Router::new()
        .route(
            "/holdings/{holding_slug}/finance/reports/company",
            get(finance_reports_company_page).head(finance_reports_company_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/finance/reports/company",
            get(finance_reports_company_page).head(finance_reports_company_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/finance/reports/company",
            get(finance_reports_company_page).head(finance_reports_company_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/finance/reports/company",
            get(finance_reports_company_page).head(finance_reports_company_page),
        )
        .with_state(Arc::new(FinanceReportsPageState {
            targets: configured,
            selection,
            bundle: LocalWebBundleFormsState { dir, hosts },
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    use erpx_finance_server::public::finance_report_http::{
        FinanceReportHttpFuture, FinanceReportHttpResponse,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Clone, Copy)]
    enum PageResult {
        Authorized,
        Unauthenticated,
        Forbidden,
    }

    struct StubAuthority {
        result: PageResult,
        company: String,
        calls: Arc<AtomicUsize>,
    }

    impl FinanceReportsPageAuthority for StubAuthority {
        fn authorize<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> FinanceReportsPageFuture<'a> {
            let result = self.result;
            let company = self.company.clone();
            let calls = self.calls.clone();
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                match result {
                    PageResult::Authorized => Ok(company),
                    PageResult::Unauthenticated => Err(BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in required.",
                    )),
                    PageResult::Forbidden => Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "FINANCE_READ_REQUIRED",
                        "The finance.read permission is required.",
                    )),
                }
            })
        }
    }

    struct FixedBackend {
        company: String,
        forbidden: bool,
        calls: Arc<AtomicUsize>,
    }

    impl FinanceReportHttpBackend for FixedBackend {
        fn financial_report<'a>(
            &'a self,
            _request: FinanceReportHttpRequest<'a>,
        ) -> FinanceReportHttpFuture<'a, FinanceReportHttpResponse> {
            let company = self.company.clone();
            let forbidden = self.forbidden;
            let calls = self.calls.clone();
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                if forbidden {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "FINANCE_READ_REQUIRED",
                        "The finance.read permission is required.",
                    ));
                }
                Ok(FinanceReportHttpResponse {
                    data: erpx_finance_server::public::finance_reports::FinancialReport {
                        dates: erpx_finance_server::public::finance_reports::ReportDates {
                            start_date: None,
                            end_date: None,
                        },
                        balance_sheet:
                            erpx_finance_server::public::finance_reports::BalanceSheet {
                                assets: String::new(),
                                liabilities: String::new(),
                                equity: String::new(),
                                recorded_equity: String::new(),
                                unclosed_profit: String::new(),
                            },
                        profit_and_loss:
                            erpx_finance_server::public::finance_reports::ProfitAndLoss {
                                revenue: String::new(),
                                expenses: String::new(),
                                other_income: String::new(),
                                other_expenses: String::new(),
                                net_profit: String::new(),
                            },
                        trial_balance: Vec::new(),
                    },
                    context: serde_json::json!({
                        "companyId": company,
                        "permissions": ["finance.read"],
                        "role": "finance",
                        "userId": "user-1",
                        "branchId": null,
                        "departmentId": null,
                        "branchSlug": null,
                        "departmentSlug": null,
                        "assignmentScopeKind": "holding",
                    }),
                })
            })
        }
    }

    struct ScopedBackend {
        company: String,
        scope_kind: &'static str,
        seen: Arc<std::sync::Mutex<Option<(Option<String>, Option<String>)>>>,
        calls: Arc<AtomicUsize>,
    }

    impl FinanceReportHttpBackend for ScopedBackend {
        fn financial_report<'a>(
            &'a self,
            request: FinanceReportHttpRequest<'a>,
        ) -> FinanceReportHttpFuture<'a, FinanceReportHttpResponse> {
            let branch = request
                .headers
                .get("x-erpx-workspace-branch")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let department = request
                .headers
                .get("x-erpx-workspace-department")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            *self.seen.lock().unwrap() = Some((branch.clone(), department.clone()));
            self.calls.fetch_add(1, Ordering::SeqCst);
            let company = self.company.clone();
            let scope_kind = self.scope_kind;
            Box::pin(async move {
                Ok(FinanceReportHttpResponse {
                    data: erpx_finance_server::public::finance_reports::FinancialReport {
                        dates: erpx_finance_server::public::finance_reports::ReportDates {
                            start_date: None,
                            end_date: None,
                        },
                        balance_sheet:
                            erpx_finance_server::public::finance_reports::BalanceSheet {
                                assets: String::new(),
                                liabilities: String::new(),
                                equity: String::new(),
                                recorded_equity: String::new(),
                                unclosed_profit: String::new(),
                            },
                        profit_and_loss:
                            erpx_finance_server::public::finance_reports::ProfitAndLoss {
                                revenue: String::new(),
                                expenses: String::new(),
                                other_income: String::new(),
                                other_expenses: String::new(),
                                net_profit: String::new(),
                            },
                        trial_balance: Vec::new(),
                    },
                    context: serde_json::json!({
                        "companyId": company,
                        "permissions": ["finance.read"],
                        "role": "finance",
                        "userId": "user-1",
                        "branchId": null,
                        "departmentId": null,
                        "branchSlug": branch,
                        "departmentSlug": department,
                        "assignmentScopeKind": scope_kind,
                    }),
                })
            })
        }
    }

    #[derive(Clone, Copy)]
    enum SelectionResult {
        Company(&'static str),
        Required,
        Unauthenticated,
    }

    struct StubSelection {
        result: SelectionResult,
        calls: Arc<AtomicUsize>,
    }

    impl FinanceReportsPageSelection for StubSelection {
        fn persisted_company<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> FinanceReportsPageSelectionFuture<'a> {
            let result = self.result;
            let calls = self.calls.clone();
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                match result {
                    SelectionResult::Company(company) => Ok(company.to_owned()),
                    SelectionResult::Required => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "WORK_ROLE_REQUIRED",
                        "Select a work role.",
                    )),
                    SelectionResult::Unauthenticated => Err(BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in required.",
                    )),
                }
            })
        }
    }

    fn target_with(host: &str, slug: &str, result: PageResult) -> FinanceReportsPageTarget {
        target_for(host, slug, "acme-co", result)
    }

    fn target_for(
        host: &str,
        slug: &str,
        company_id: &str,
        result: PageResult,
    ) -> FinanceReportsPageTarget {
        target_for_counted(host, slug, company_id, result).0
    }

    fn target_for_counted(
        host: &str,
        slug: &str,
        company_id: &str,
        result: PageResult,
    ) -> (FinanceReportsPageTarget, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (
            FinanceReportsPageTarget {
                host: host.into(),
                holding_slug: slug.into(),
                company_id: company_id.into(),
                authority: Arc::new(StubAuthority {
                    result,
                    company: company_id.into(),
                    calls: calls.clone(),
                }),
            },
            calls,
        )
    }

    fn scoped_target(backend: Arc<ScopedBackend>) -> FinanceReportsPageTarget {
        let company_id = backend.company.clone();
        FinanceReportsPageTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            company_id: company_id.clone(),
            authority: Arc::new(FinanceReportPageAuthority {
                backend,
                company_id,
            }),
        }
    }

    fn real_target(backend: Arc<FixedBackend>) -> FinanceReportsPageTarget {
        let company_id = backend.company.clone();
        FinanceReportsPageTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            company_id: company_id.clone(),
            authority: Arc::new(FinanceReportPageAuthority {
                backend,
                company_id,
            }),
        }
    }

    fn test_dir() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "erpx-finance-reports-page-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dom")).unwrap();
        std::fs::write(root.join("dom").join("index.html"), "dom index").unwrap();
        root.join("dom")
    }

    async fn request_page(
        router: &Router,
        method: &str,
        uri: &str,
        hosts: &[&str],
    ) -> (StatusCode, String, String) {
        request_page_selected(router, method, uri, hosts, &[]).await
    }

    async fn request_page_selected(
        router: &Router,
        method: &str,
        uri: &str,
        hosts: &[&str],
        companies: &[&str],
    ) -> (StatusCode, String, String) {
        let mut builder = Request::builder().method(method).uri(uri);
        for host in hosts {
            builder = builder.header("host", *host);
        }
        for company in companies {
            builder = builder.header("x-erpx-context-company", *company);
        }
        let response = router
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            content_type,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    async fn request_page_selected_full(
        router: &Router,
        method: &str,
        uri: &str,
        hosts: &[&str],
        companies: &[&str],
    ) -> (StatusCode, HeaderMap, String) {
        let mut builder = Request::builder().method(method).uri(uri);
        for host in hosts {
            builder = builder.header("host", *host);
        }
        for company in companies {
            builder = builder.header("x-erpx-context-company", *company);
        }
        let response = router
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    async fn request_page_full(
        router: &Router,
        method: &str,
        uri: &str,
        hosts: &[&str],
    ) -> (StatusCode, HeaderMap, String) {
        let mut builder = Request::builder().method(method).uri(uri);
        for host in hosts {
            builder = builder.header("host", *host);
        }
        let response = router
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    async fn request_page_extra(
        router: &Router,
        uri: &str,
        extra: &[(&str, &str)],
    ) -> (StatusCode, String) {
        let mut builder = Request::builder().method("GET").uri(uri).header("host", "acme.example.test");
        for (name, value) in extra {
            builder = builder.header(*name, *value);
        }
        let response = router
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    fn location(headers: &HeaderMap) -> Option<&str> {
        headers
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok())
    }

    fn router_with(result: PageResult, dir: &std::path::Path) -> Router {
        finance_reports_page_router(
            vec![target_with(
                "acme.example.test",
                "acme",
                result,
            )],
            dir.to_path_buf(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn finance_reports_company_page_serves_shell_only_for_authorized_exact_tenant() {
        let dir = test_dir();
        let router = router_with(PageResult::Authorized, &dir);
        for uri in [
            "/holdings/acme/finance/reports/company",
            "/holdings/acme/finance/reports/company?chart=chart-1&periodId=period-1",
            "/holdings/acme/finance/reports/company?company=acme-co",
        ] {
            let (status, content_type, body) =
                request_page(&router, "GET", uri, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let (status, _, _) = request_page(
            &router,
            "HEAD",
            "/holdings/acme/finance/reports/company",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        for uri in [
            "/holdings/acme/branches/bkk/finance/reports/company",
            "/holdings/acme/branches/bkk/departments/ops/finance/reports/company",
            "/holdings/acme/departments/ops/finance/reports/company",
        ] {
            let (status, _, _) = request_page(&router, "HEAD", uri, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        }
        let record = "/holdings/acme/finance/reports/company";
        for (uri, present) in [
            (record.to_owned(), vec![]),
            (record.to_owned(), vec!["northstar.example.test"]),
            (record.to_owned(), vec!["ACME.example.test"]),
            (record.to_owned(), vec!["acme.example.test:443"]),
            (
                record.to_owned(),
                vec!["acme.example.test", "acme.example.test"],
            ),
            (
                "/holdings/northstar/finance/reports/company".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/other/finance/reports/company".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/Acme/finance/reports/company".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/finance/reports/company/".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/finance/reports/company/extra".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/finance/reports/group".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/branches/bkk/finance/reports/company".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/branches/bkk/departments/ops/finance/reports/company".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/departments/ops/finance/reports/company".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/branches/bkk/finance/reports/company".to_owned(),
                vec!["northstar.example.test"],
            ),
            (
                "/holdings/acme/branches/BKK/finance/reports/company".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/branches/bkk/@record/finance/reports/company".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/departments/ops/branches/bkk/finance/reports/company".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/branches/bkk/departments/ops/finance/reports/company/".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/branches/%2e%2e/finance/reports/company".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/branches/bkk/finance/reports/company/extra".to_owned(),
                vec!["acme.example.test"],
            ),
        ] {
            let (status, _, _) = request_page(&router, "GET", &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            let (status, _, _) =
                request_page(&router, method, record, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn finance_reports_company_page_requires_selected_company_when_holding_has_multiple() {
        let dir = test_dir();
        let record = "/holdings/acme/finance/reports/company";
        let router = finance_reports_page_router(
            vec![
                target_for(
                    "acme.example.test",
                    "acme",
                    "acme-co",
                    PageResult::Authorized,
                ),
                target_for(
                    "acme.example.test",
                    "acme",
                    "north-co",
                    PageResult::Forbidden,
                ),
            ],
            dir.clone(),
        )
        .unwrap();
        let (status, _, body) = request_page_selected(
            &router,
            "GET",
            record,
            &["acme.example.test"],
            &["acme-co"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let (status, _, body) = request_page_selected(
            &router,
            "GET",
            record,
            &["acme.example.test"],
            &["north-co"],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("FINANCE_READ_REQUIRED"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        for (method, uri, expected) in [
            (
                "GET",
                record.to_owned(),
                "/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany",
            ),
            (
                "HEAD",
                record.to_owned(),
                "/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany",
            ),
            (
                "GET",
                format!("{record}?chart=chart-1&periodId=period-1"),
                "/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany%3Fchart%3Dchart-1%26periodId%3Dperiod-1",
            ),
        ] {
            let (status, headers, body) = request_page_selected_full(
                &router,
                method,
                &uri,
                &["acme.example.test"],
                &[],
            )
            .await;
            assert_eq!(status, StatusCode::SEE_OTHER, "{method} {uri}");
            assert_eq!(location(&headers), Some(expected), "{method} {uri}");
            assert_eq!(
                headers
                    .get(header::CACHE_CONTROL)
                    .and_then(|value| value.to_str().ok()),
                Some("private, no-store"),
                "{method} {uri}"
            );
            assert!(body.is_empty(), "{method} {uri} {body}");
            assert!(!body.contains("dom index"), "{method} {uri} {body}");
        }
        let overlong = format!("{record}?chart={}", "a".repeat(4096));
        let (status, headers, _) = request_page_selected_full(
            &router,
            "GET",
            &overlong,
            &["acme.example.test"],
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(location(&headers), Some("/work-role?from=%2F"));
        let (status, _, body) = request_page_selected(
            &router,
            "GET",
            record,
            &["acme.example.test"],
            &["unknown-co"],
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(body.contains("WORK_CONTEXT_CHANGED"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        let (status, _, body) = request_page_selected(
            &router,
            "GET",
            record,
            &["acme.example.test"],
            &["acme-co", "north-co"],
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("AMBIGUOUS_REQUEST_AUTHORITY"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        let (status, _, _) = request_page_selected(
            &router,
            "HEAD",
            record,
            &["acme.example.test"],
            &["acme-co"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn finance_reports_company_page_headerless_multi_company_without_selection_fails_closed()
    {
        let dir = test_dir();
        let record = "/holdings/acme/finance/reports/company";
        let (acme_target, acme_calls) = target_for_counted(
            "acme.example.test",
            "acme",
            "acme-co",
            PageResult::Unauthenticated,
        );
        let (north_target, north_calls) = target_for_counted(
            "acme.example.test",
            "acme",
            "north-co",
            PageResult::Unauthenticated,
        );
        let unauthenticated =
            finance_reports_page_router(vec![acme_target, north_target], dir.clone()).unwrap();
        for (method, uri, companies, expected) in [
            (
                "GET",
                record.to_owned(),
                vec![],
                "/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany",
            ),
            (
                "HEAD",
                record.to_owned(),
                vec![],
                "/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany",
            ),
            (
                "GET",
                format!("{record}?chart=chart-1&periodId=period-1"),
                vec![],
                "/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany%3Fchart%3Dchart-1%26periodId%3Dperiod-1",
            ),
        ] {
            let (status, headers, body) = request_page_selected_full(
                &unauthenticated,
                method,
                &uri,
                &["acme.example.test"],
                &companies,
            )
            .await;
            assert_eq!(status, StatusCode::SEE_OTHER, "{method} {uri} {companies:?}");
            assert_eq!(
                location(&headers),
                Some(expected),
                "{method} {uri} {companies:?}"
            );
            assert!(body.is_empty(), "{method} {uri} {body}");
            assert!(!body.contains("dom index"), "{method} {uri} {body}");
            assert!(!body.contains("WORK_COMPANY_REQUIRED"), "{body}");
        }
        assert_eq!(acme_calls.load(Ordering::SeqCst), 0);
        assert_eq!(north_calls.load(Ordering::SeqCst), 0);
        let (status, headers, body) = request_page_selected_full(
            &unauthenticated,
            "GET",
            &format!("{record}?next=//evil.example.test"),
            &["acme.example.test"],
            &["unknown-co"],
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(location(&headers), None);
        assert!(body.contains("WORK_CONTEXT_CHANGED"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        assert_eq!(acme_calls.load(Ordering::SeqCst), 0);
        assert_eq!(north_calls.load(Ordering::SeqCst), 0);
        let multi_forbidden = finance_reports_page_router(
            vec![
                target_for(
                    "acme.example.test",
                    "acme",
                    "acme-co",
                    PageResult::Forbidden,
                ),
                target_for(
                    "acme.example.test",
                    "acme",
                    "north-co",
                    PageResult::Authorized,
                ),
            ],
            dir.clone(),
        )
        .unwrap();
        let (status, headers, body) = request_page_selected_full(
            &multi_forbidden,
            "GET",
            record,
            &["acme.example.test"],
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            location(&headers),
            Some("/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany")
        );
        assert!(!body.contains("dom index"), "{body}");
        assert!(!body.contains("FINANCE_READ_REQUIRED"), "{body}");
        let both_forbidden = finance_reports_page_router(
            vec![
                target_for(
                    "acme.example.test",
                    "acme",
                    "acme-co",
                    PageResult::Forbidden,
                ),
                target_for(
                    "acme.example.test",
                    "acme",
                    "north-co",
                    PageResult::Forbidden,
                ),
            ],
            dir.clone(),
        )
        .unwrap();
        let (status, headers, body) = request_page_selected_full(
            &both_forbidden,
            "GET",
            record,
            &["acme.example.test"],
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            location(&headers),
            Some("/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany")
        );
        assert!(!body.contains("FINANCE_READ_REQUIRED"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn finance_reports_company_page_headerless_round_trip_uses_persisted_company() {
        let dir = test_dir();
        let record = "/holdings/acme/finance/reports/company";
        let unselected = finance_reports_page_router(
            vec![
                target_for(
                    "acme.example.test",
                    "acme",
                    "acme-co",
                    PageResult::Authorized,
                ),
                target_for(
                    "acme.example.test",
                    "acme",
                    "north-co",
                    PageResult::Authorized,
                ),
            ],
            dir.clone(),
        )
        .unwrap();
        let (status, headers, body) = request_page_selected_full(
            &unselected,
            "GET",
            record,
            &["acme.example.test"],
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            location(&headers),
            Some("/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany")
        );
        assert!(!body.contains("dom index"), "{body}");
        let acme_calls = Arc::new(AtomicUsize::new(0));
        let north_calls = Arc::new(AtomicUsize::new(0));
        let selection_calls = Arc::new(AtomicUsize::new(0));
        let persisted = finance_reports_page_router_with_selection(
            vec![
                real_target(Arc::new(FixedBackend {
                    company: "acme-co".into(),
                    forbidden: false,
                    calls: acme_calls.clone(),
                })),
                real_target(Arc::new(FixedBackend {
                    company: "north-co".into(),
                    forbidden: false,
                    calls: north_calls.clone(),
                })),
            ],
            dir.clone(),
            Some(Arc::new(StubSelection {
                result: SelectionResult::Company("north-co"),
                calls: selection_calls.clone(),
            })),
        )
        .unwrap();
        for uri in [
            record.to_owned(),
            format!("{record}?chart=chart-1&periodId=period-1"),
        ] {
            let (status, _, body) = request_page_selected_full(
                &persisted,
                "GET",
                &uri,
                &["acme.example.test"],
                &[],
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        assert_eq!(selection_calls.load(Ordering::SeqCst), 2);
        assert_eq!(acme_calls.load(Ordering::SeqCst), 0);
        assert_eq!(north_calls.load(Ordering::SeqCst), 2);
        let (status, _, body) = request_page_selected(
            &persisted,
            "GET",
            record,
            &["acme.example.test"],
            &["acme-co"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        assert_eq!(selection_calls.load(Ordering::SeqCst), 2);
        assert_eq!(acme_calls.load(Ordering::SeqCst), 1);
        assert_eq!(north_calls.load(Ordering::SeqCst), 2);
        let other_acme_calls = Arc::new(AtomicUsize::new(0));
        let other_north_calls = Arc::new(AtomicUsize::new(0));
        let unregistered = finance_reports_page_router_with_selection(
            vec![
                real_target(Arc::new(FixedBackend {
                    company: "acme-co".into(),
                    forbidden: false,
                    calls: other_acme_calls.clone(),
                })),
                real_target(Arc::new(FixedBackend {
                    company: "north-co".into(),
                    forbidden: false,
                    calls: other_north_calls.clone(),
                })),
            ],
            dir.clone(),
            Some(Arc::new(StubSelection {
                result: SelectionResult::Company("other-co"),
                calls: Arc::new(AtomicUsize::new(0)),
            })),
        )
        .unwrap();
        let (status, headers, body) = request_page_selected_full(
            &unregistered,
            "GET",
            record,
            &["acme.example.test"],
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            location(&headers),
            Some("/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany")
        );
        assert!(!body.contains("dom index"), "{body}");
        assert_eq!(other_acme_calls.load(Ordering::SeqCst), 0);
        assert_eq!(other_north_calls.load(Ordering::SeqCst), 0);
        let persisted_forbidden = finance_reports_page_router_with_selection(
            vec![
                real_target(Arc::new(FixedBackend {
                    company: "acme-co".into(),
                    forbidden: false,
                    calls: Arc::new(AtomicUsize::new(0)),
                })),
                real_target(Arc::new(FixedBackend {
                    company: "north-co".into(),
                    forbidden: true,
                    calls: Arc::new(AtomicUsize::new(0)),
                })),
            ],
            dir.clone(),
            Some(Arc::new(StubSelection {
                result: SelectionResult::Company("north-co"),
                calls: Arc::new(AtomicUsize::new(0)),
            })),
        )
        .unwrap();
        let (status, headers, body) = request_page_selected_full(
            &persisted_forbidden,
            "GET",
            record,
            &["acme.example.test"],
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(location(&headers), None);
        assert!(body.contains("FINANCE_READ_REQUIRED"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        for (result, expected) in [
            (
                SelectionResult::Required,
                "/work-role?from=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany",
            ),
            (
                SelectionResult::Unauthenticated,
                "/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany",
            ),
        ] {
            let required = finance_reports_page_router_with_selection(
                vec![
                    real_target(Arc::new(FixedBackend {
                        company: "acme-co".into(),
                        forbidden: false,
                        calls: Arc::new(AtomicUsize::new(0)),
                    })),
                    real_target(Arc::new(FixedBackend {
                        company: "north-co".into(),
                        forbidden: false,
                        calls: Arc::new(AtomicUsize::new(0)),
                    })),
                ],
                dir.clone(),
                Some(Arc::new(StubSelection {
                    result,
                    calls: Arc::new(AtomicUsize::new(0)),
                })),
            )
            .unwrap();
            let (status, headers, body) = request_page_selected_full(
                &required,
                "GET",
                record,
                &["acme.example.test"],
                &[],
            )
            .await;
            assert_eq!(status, StatusCode::SEE_OTHER);
            assert_eq!(location(&headers), Some(expected));
            assert!(!body.contains("dom index"), "{body}");
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn finance_reports_company_page_fails_closed_without_authority() {
        let dir = test_dir();
        let unauthenticated = router_with(PageResult::Unauthenticated, &dir);
        let record = "/holdings/acme/finance/reports/company";
        for (method, uri, expected) in [
            (
                "GET",
                record.to_owned(),
                "/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany",
            ),
            (
                "HEAD",
                record.to_owned(),
                "/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany",
            ),
            (
                "GET",
                format!("{record}?chart=chart-1&periodId=period-1"),
                "/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany%3Fchart%3Dchart-1%26periodId%3Dperiod-1",
            ),
            (
                "HEAD",
                format!("{record}?chart=chart-1&periodId=period-1"),
                "/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany%3Fchart%3Dchart-1%26periodId%3Dperiod-1",
            ),
        ] {
            let (status, headers, body) =
                request_page_full(&unauthenticated, method, &uri, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::SEE_OTHER, "{method} {uri}");
            assert_eq!(location(&headers), Some(expected), "{method} {uri}");
            assert_eq!(
                headers
                    .get(header::CACHE_CONTROL)
                    .and_then(|value| value.to_str().ok()),
                Some("private, no-store"),
                "{method} {uri}"
            );
            assert!(body.is_empty(), "{method} {uri} {body}");
            assert!(!body.contains("dom index"), "{method} {uri} {body}");
        }
        let (status, headers, body) = request_page_full(
            &unauthenticated,
            "GET",
            &format!("{record}?next=//evil.example.test"),
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        let forwarded = location(&headers).unwrap_or_default();
        assert!(forwarded.starts_with("/sso/start?next="), "{forwarded}");
        assert!(!forwarded.contains("next=//"), "{forwarded}");
        assert!(!forwarded.contains("://"), "{forwarded}");
        assert!(!body.contains("dom index"), "{body}");
        let overlong = format!("{record}?chart={}", "a".repeat(4096));
        let (status, headers, _) =
            request_page_full(&unauthenticated, "GET", &overlong, &["acme.example.test"]).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(location(&headers), Some("/sso/start?next=%2F"));
        for (method, uri, hosts) in [
            ("GET", record, vec!["northstar.example.test"]),
            (
                "GET",
                record,
                vec!["acme.example.test", "acme.example.test"],
            ),
            (
                "GET",
                "/holdings/Acme/finance/reports/company",
                vec!["acme.example.test"],
            ),
        ] {
            let (status, headers, body) =
                request_page_full(&unauthenticated, method, uri, &hosts).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri} {hosts:?}");
            assert_eq!(location(&headers), None, "{method} {uri} {hosts:?}");
            assert!(!body.contains("dom index"), "{body}");
        }
        let (status, headers, _) = request_page_full(
            &unauthenticated,
            "POST",
            record,
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(location(&headers), None);
        let forbidden = router_with(PageResult::Forbidden, &dir);
        let (status, headers, body) = request_page_full(
            &forbidden,
            "GET",
            record,
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(location(&headers), None);
        assert!(body.contains("FINANCE_READ_REQUIRED"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn finance_reports_page_scope_parser_is_exact() {
        assert_eq!(
            page_scope("/holdings/acme/finance/reports/company"),
            Some((
                "acme".to_owned(),
                PageScope { branch: None, department: None },
            ))
        );
        assert_eq!(
            page_scope("/holdings/acme/branches/bkk/finance/reports/company"),
            Some((
                "acme".to_owned(),
                PageScope { branch: Some("bkk".to_owned()), department: None },
            ))
        );
        assert_eq!(
            page_scope("/holdings/acme/departments/ops/finance/reports/company"),
            Some((
                "acme".to_owned(),
                PageScope { branch: None, department: Some("ops".to_owned()) },
            ))
        );
        assert_eq!(
            page_scope("/holdings/acme/branches/bkk/departments/ops/finance/reports/company"),
            Some((
                "acme".to_owned(),
                PageScope {
                    branch: Some("bkk".to_owned()),
                    department: Some("ops".to_owned()),
                },
            ))
        );
        for path in [
            "/holdings/Acme/finance/reports/company",
            "/holdings/acme/branches/BKK/finance/reports/company",
            "/holdings/acme/branches/bkk/@record/finance/reports/company",
            "/holdings/acme/departments/ops/branches/bkk/finance/reports/company",
            "/holdings/acme/branches/bkk/departments/ops/finance/reports/company/",
            "/holdings/acme/branches/bkk/departments/ops/finance/reports/company/extra",
            "/holdings/acme/branches/%2e%2e/finance/reports/company",
            "/holdings/%61cme/finance/reports/company",
            "/holdings/acme/finance/reports/group",
            "/holdings/acme/finance/reports/company%2f",
        ] {
            assert_eq!(page_scope(path), None, "{path}");
        }
    }

    #[tokio::test]
    async fn finance_reports_company_page_is_company_only_and_scoped_paths_fail_before_service() {
        let dir = test_dir();
        let branch_seen = Arc::new(std::sync::Mutex::new(None));
        let branch_calls = Arc::new(AtomicUsize::new(0));
        let branch_router = finance_reports_page_router(
            vec![scoped_target(Arc::new(ScopedBackend {
                company: "acme-co".into(),
                scope_kind: "branch",
                seen: branch_seen.clone(),
                calls: branch_calls.clone(),
            }))],
            dir.clone(),
        )
        .unwrap();
        for uri in [
            "/holdings/acme/branches/bkk/finance/reports/company",
            "/holdings/acme/branches/bkk/departments/ops/finance/reports/company",
            "/holdings/acme/departments/ops/finance/reports/company",
        ] {
            let (status, _, body) =
                request_page(&branch_router, "GET", uri, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {body}");
            assert!(!body.contains("dom index"), "{uri} {body}");
        }
        assert_eq!(branch_calls.load(Ordering::SeqCst), 0);
        assert_eq!(*branch_seen.lock().unwrap(), None);
        let (status, _, body) = request_page(
            &branch_router,
            "GET",
            "/holdings/acme/finance/reports/company",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert!(body.contains("FINANCE_REPORT_COMPANY_REQUIRED"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        assert_eq!(branch_calls.load(Ordering::SeqCst), 1);
        let (status, body) = request_page_extra(
            &branch_router,
            "/holdings/acme/finance/reports/company",
            &[
                ("x-erpx-workspace-branch", "wrong-branch"),
                ("x-erpx-workspace-department", "wrong-dept"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert!(body.contains("FINANCE_REPORT_COMPANY_REQUIRED"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        assert_eq!(*branch_seen.lock().unwrap(), Some((None, None)));
        let department_seen = Arc::new(std::sync::Mutex::new(None));
        let department_calls = Arc::new(AtomicUsize::new(0));
        let department_router = finance_reports_page_router(
            vec![scoped_target(Arc::new(ScopedBackend {
                company: "acme-co".into(),
                scope_kind: "department",
                seen: department_seen.clone(),
                calls: department_calls.clone(),
            }))],
            dir.clone(),
        )
        .unwrap();
        for uri in [
            "/holdings/acme/branches/bkk/departments/ops/finance/reports/company",
            "/holdings/acme/departments/ops/finance/reports/company",
            "/holdings/acme/branches/bkk/finance/reports/company",
        ] {
            let (status, _, body) =
                request_page(&department_router, "GET", uri, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {body}");
            assert!(!body.contains("dom index"), "{uri} {body}");
        }
        assert_eq!(department_calls.load(Ordering::SeqCst), 0);
        assert_eq!(*department_seen.lock().unwrap(), None);
        let (status, _, body) = request_page(
            &department_router,
            "GET",
            "/holdings/acme/finance/reports/company",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert!(body.contains("FINANCE_REPORT_COMPANY_REQUIRED"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        assert_eq!(department_calls.load(Ordering::SeqCst), 1);
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let legacy_router = finance_reports_page_router(
            vec![real_target(Arc::new(FixedBackend {
                company: "acme-co".into(),
                forbidden: false,
                calls: legacy_calls.clone(),
            }))],
            dir.clone(),
        )
        .unwrap();
        let (status, _, body) = request_page(
            &legacy_router,
            "GET",
            "/holdings/acme/branches/bkk/finance/reports/company",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert!(!body.contains("dom index"), "{body}");
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        let (status, _, body) = request_page(
            &legacy_router,
            "GET",
            "/holdings/acme/finance/reports/company",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body.contains("dom index"), "{body}");
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
        let holding_seen = Arc::new(std::sync::Mutex::new(None));
        let holding_router = finance_reports_page_router(
            vec![scoped_target(Arc::new(ScopedBackend {
                company: "acme-co".into(),
                scope_kind: "holding",
                seen: holding_seen.clone(),
                calls: Arc::new(AtomicUsize::new(0)),
            }))],
            dir.clone(),
        )
        .unwrap();
        let (status, body) = request_page_extra(
            &holding_router,
            "/holdings/acme/finance/reports/company",
            &[
                ("x-erpx-workspace-branch", "wrong-branch"),
                ("x-erpx-workspace-department", "wrong-dept"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body.contains("dom index"), "{body}");
        assert_eq!(*holding_seen.lock().unwrap(), Some((None, None)));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn finance_reports_company_page_scoped_paths_fail_closed_without_redirect_or_selection() {
        let dir = test_dir();
        let record = "/holdings/acme/branches/bkk/departments/ops/finance/reports/company";
        let (acme_target, acme_calls) = target_for_counted(
            "acme.example.test",
            "acme",
            "acme-co",
            PageResult::Authorized,
        );
        let (north_target, north_calls) = target_for_counted(
            "acme.example.test",
            "acme",
            "north-co",
            PageResult::Authorized,
        );
        let multi = finance_reports_page_router(
            vec![acme_target, north_target],
            dir.clone(),
        )
        .unwrap();
        let (status, headers, body) = request_page_selected_full(
            &multi,
            "GET",
            &format!("{record}?chart=chart-1&periodId=period-1"),
            &["acme.example.test"],
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert_eq!(location(&headers), None);
        assert!(!body.contains("dom index"), "{body}");
        let (status, _, body) = request_page_selected(
            &multi,
            "GET",
            record,
            &["acme.example.test"],
            &["unknown-co"],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert!(!body.contains("dom index"), "{body}");
        assert!(!body.contains("WORK_CONTEXT_CHANGED"), "{body}");
        assert_eq!(acme_calls.load(Ordering::SeqCst), 0);
        assert_eq!(north_calls.load(Ordering::SeqCst), 0);
        let (acme_target, acme_calls) = target_for_counted(
            "acme.example.test",
            "acme",
            "acme-co",
            PageResult::Authorized,
        );
        let (north_target, north_calls) = target_for_counted(
            "acme.example.test",
            "acme",
            "north-co",
            PageResult::Authorized,
        );
        let selection_calls = Arc::new(AtomicUsize::new(0));
        let persisted = finance_reports_page_router_with_selection(
            vec![acme_target, north_target],
            dir.clone(),
            Some(Arc::new(StubSelection {
                result: SelectionResult::Company("north-co"),
                calls: selection_calls.clone(),
            })),
        )
        .unwrap();
        for uri in [
            "/holdings/acme/branches/bkk/finance/reports/company",
            "/holdings/acme/departments/ops/finance/reports/company",
            "/holdings/acme/branches/bkk/departments/ops/finance/reports/company",
        ] {
            let (status, headers, body) = request_page_selected_full(
                &persisted,
                "GET",
                uri,
                &["acme.example.test"],
                &[],
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {body}");
            assert_eq!(location(&headers), None, "{uri}");
            assert!(!body.contains("dom index"), "{uri} {body}");
        }
        assert_eq!(selection_calls.load(Ordering::SeqCst), 0);
        assert_eq!(acme_calls.load(Ordering::SeqCst), 0);
        assert_eq!(north_calls.load(Ordering::SeqCst), 0);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn finance_reports_page_router_rejects_invalid_targets() {
        let dir = test_dir();
        assert_eq!(
            finance_reports_page_router(vec![], dir.clone()).err(),
            Some("PRIVATE_API_FINANCE_REPORTS_PAGE_INVALID")
        );
        assert_eq!(
            finance_reports_page_router(
                vec![target_with("", "acme", PageResult::Authorized)],
                dir.clone(),
            )
            .err(),
            Some("PRIVATE_API_FINANCE_REPORTS_PAGE_INVALID")
        );
        assert_eq!(
            finance_reports_page_router(
                vec![target_with("acme.example.test", "Acme", PageResult::Authorized)],
                dir.clone(),
            )
            .err(),
            Some("PRIVATE_API_FINANCE_REPORTS_PAGE_INVALID")
        );
        assert_eq!(
            finance_reports_page_router(
                vec![
                    target_with("acme.example.test", "acme", PageResult::Authorized),
                    target_with("acme.example.test", "acme", PageResult::Authorized),
                ],
                dir.clone(),
            )
            .err(),
            Some("PRIVATE_API_FINANCE_REPORTS_PAGE_INVALID")
        );
        assert_eq!(
            finance_reports_page_router(
                vec![target_for(
                    "acme.example.test",
                    "acme",
                    "",
                    PageResult::Authorized
                )],
                dir.clone(),
            )
            .err(),
            Some("PRIVATE_API_FINANCE_REPORTS_PAGE_INVALID")
        );
        assert!(
            finance_reports_page_router(
                vec![
                    target_for(
                        "acme.example.test",
                        "acme",
                        "acme-co",
                        PageResult::Authorized
                    ),
                    target_for(
                        "acme.example.test",
                        "acme",
                        "north-co",
                        PageResult::Authorized
                    ),
                ],
                dir.clone(),
            )
            .is_ok()
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

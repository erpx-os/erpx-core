//! Unmounted detail HTTP; one retained read returns owner data + render context.
use crate::{
    finance_journal_detail::{
        DecideSupplierBatchArgs, FinanceChartAccountsResponse, FinanceJournalDetailService,
        FinanceSalesDefaultsResultResponse, FinanceSalesDefaultsWorkspaceResponse,
        FinanceSetupWorkspaceResponse,
    },
    http_scope::BusinessScopeSlugs,
};
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Path, Query, RawQuery, Request, State, rejection::QueryRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, RecordId,
};
use std::{collections::BTreeMap, sync::Arc};
/// Explicit requested workspace path selectors only. Organization/IAM checks
/// their actual current lineage after the retained Account proof.
pub struct FinanceJournalReadScopeHeaders;
impl BusinessScopeSlugs for FinanceJournalReadScopeHeaders {
    fn slugs(
        &self,
        headers: &HeaderMap,
    ) -> Result<(Option<String>, Option<String>), BusinessError> {
        let slug = |key| -> Result<Option<String>, BusinessError> {
            unique_request_header(headers, key)?
                .map(|v| {
                    if v.is_empty()
                        || v.len() > 128
                        || !v.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
                        })
                    {
                        return Err(BusinessError::invalid(
                            "INVALID_WORKSPACE_SELECTOR",
                            "Use an exact workspace slug.",
                        ));
                    }
                    Ok(v.to_owned())
                })
                .transpose()
        };
        Ok((
            slug("x-erpx-workspace-branch")?,
            slug("x-erpx-workspace-department")?,
        ))
    }
}
pub struct FinanceJournalReadTarget<C> {
    pub host: String,
    pub holding_slug: String,
    pub service: Arc<FinanceJournalDetailService<C>>,
}
pub type FinanceJournalReadFallback<C> = Arc<
    dyn Fn(&str, &str, CompanyId) -> Result<FinanceJournalReadTarget<C>, BusinessError>
        + Send
        + Sync,
>;
struct ReadState<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: BTreeMap<(String, String, String), FinanceJournalReadTarget<C>>,
    fallback: Option<FinanceJournalReadFallback<C>>,
}
pub fn finance_journal_read_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<FinanceJournalReadTarget<C>>,
) -> Result<Router, BusinessError> {
    finance_journal_read_router_with_unregistered_fallback(policy, registry, scopes, targets, None)
}
pub fn finance_journal_read_router_with_unregistered_fallback<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<FinanceJournalReadTarget<C>>,
    fallback: Option<FinanceJournalReadFallback<C>>,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let mut configured = BTreeMap::new();
    for target in targets {
        let valid = policy
            .audience(&target.host)
            .and_then(|a| registry.expected_for_audience(&a).ok())
            .is_some_and(|h| h.slug == target.holding_slug);
        if !valid
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.service.company_id().as_str().to_owned(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(BusinessError::invalid(
                "FINANCE_READ_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    let field_work_routes = Router::new();
    #[cfg(feature = "finance-field-write")]
    let field_work_routes = field_work_routes.route(
        "/api/v1/holdings/{holding_slug}/finance/field-work",
        get(financial_work::<C>),
    );
    Ok(Router::new()
        .merge(field_work_routes)
        .route(
            "/api/v1/holdings/{holding_slug}/finance/journals",
            get(list::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/sales/invoices",
            get(sales_invoice_list::<C>).post(create_sales_invoice::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/sales/invoices/{id}/post",
            post(post_receivable_invoice::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/payables",
            post(create_supplier_bill::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/payables/{id}",
            get(supplier_bill_detail::<C>).post(edit_supplier_bill::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/payables/{id}/post",
            post(post_supplier_bill::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/payables/{id}/void",
            post(void_supplier_bill::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/supplier-batches",
            post(create_supplier_batch::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/supplier-batches/{id}/approve",
            post(approve_supplier_batch::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/supplier-batches/{id}/cancel",
            post(cancel_supplier_batch::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/supplier-batches/{id}/export",
            get(recover_supplier_batch_export::<C>).post(export_supplier_batch::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/supplier-instructions/{id}/result",
            post(supplier_instruction_result::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/supplier-instructions/{id}/confirm",
            post(confirm_supplier_instruction::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/periods/{id}/workspace",
            get(period_close_workspace::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/periods/{id}/begin-close",
            post(begin_period_close::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/periods/{id}/cancel-close",
            post(cancel_period_close::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/periods/{id}/close",
            post(close_period::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/periods/{id}/reopen",
            post(reopen_period::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/sales/defaults",
            get(sales_defaults_workspace::<C>).post(prepare_sales_defaults::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/sales/defaults/{id}/decide",
            post(decide_sales_defaults::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}",
            get(sales_receipt::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}/source-entry",
            get(sales_receipt_source_entry::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}/export",
            get(export_sales_receipt::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/sales/receipts/{id}/issue",
            post(issue_sales_receipt::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/reports",
            get(finance_report::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/opening-balances/preview",
            post(opening_balance_preview::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/opening-balances/import",
            post(import_opening_balance::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/charts/{id}/accounts",
            get(finance_chart_accounts::<C>).post(create_account::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/charts",
            post(create_chart::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/charts/import",
            post(import_accounts::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/charts/{id}/accounts/{account_id}/status",
            post(change_account_status::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/periods",
            post(create_period::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/invoices",
            get(finance_invoices_page::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/invoices/aging",
            get(finance_invoice_aging::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/invoices/{id}",
            get(invoice_detail::<C>).post(edit_sales_invoice::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/invoices/{id}/void",
            post(void_sales_invoice::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/journals/{id}",
            get(detail::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/journals/{id}/workspace",
            get(workspace::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/journals/{id}/field-history",
            get(field_history::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/journals/{id}/field-history/workspace",
            get(field_history_workspace::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/invoices/{id}/workspace",
            get(invoice_workspace::<C>),
        )
        .with_state(Arc::new(ReadState {
            policy,
            scopes,
            targets: configured,
            fallback,
        })))
}
enum Pick {
    Exact(String),
    Synth(String),
    Legacy,
}
fn pick(requested: Option<String>, exact: bool, paired: bool, has_factory: bool) -> Pick {
    match requested {
        Some(stamp) if exact => Pick::Exact(stamp),
        Some(stamp) if has_factory && paired => Pick::Synth(stamp),
        _ => Pick::Legacy,
    }
}
fn clone_target<C>(target: &FinanceJournalReadTarget<C>) -> FinanceJournalReadTarget<C> {
    FinanceJournalReadTarget {
        host: target.host.clone(),
        holding_slug: target.holding_slug.clone(),
        service: target.service.clone(),
    }
}
fn tile_target<C: Clock + Send + Sync + 'static>(
    state: &ReadState<C>,
    host: &str,
    slug: &str,
    headers: &HeaderMap,
) -> Result<FinanceJournalReadTarget<C>, BusinessError> {
    let requested =
        unique_request_header(headers, "x-erpx-context-company")?.map(str::to_owned);
    let exact = requested.as_deref().is_some_and(|company| {
        state
            .targets
            .contains_key(&(host.to_owned(), slug.to_owned(), company.to_owned()))
    });
    let paired = state
        .targets
        .keys()
        .any(|(h, s, _)| h == host && s == slug);
    match pick(requested, exact, paired, state.fallback.is_some()) {
        Pick::Exact(stamp) => {
            let target = state
                .targets
                .get(&(host.to_owned(), slug.to_owned(), stamp))
                .ok_or_else(missing)?;
            Ok(clone_target(target))
        }
        Pick::Synth(stamp) => {
            let company = CompanyId::new(stamp)?;
            let made = match &state.fallback {
                Some(factory) => factory(host, slug, company.clone())?,
                None => {
                    let target = crate::http_scope::selected_company_target(
                        &state.targets,
                        host,
                        slug,
                        headers,
                    )?;
                    return Ok(clone_target(target));
                }
            };
            if made.service.company_id() == &company {
                Ok(made)
            } else {
                let target = crate::http_scope::selected_company_target(
                    &state.targets,
                    host,
                    slug,
                    headers,
                )?;
                Ok(clone_target(target))
            }
        }
        Pick::Legacy => {
            let target =
                crate::http_scope::selected_company_target(&state.targets, host, slug, headers)?;
            Ok(clone_target(target))
        }
    }
}
#[cfg(feature = "finance-field-write")]
async fn financial_work<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let result = async {
        if query.is_some() {
            return Err(BusinessError::invalid(
                "VALIDATION_FAILED",
                "This Work query accepts only the captured workspace context.",
            )
            .into());
        }
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target =
            crate::http_scope::selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|v| v != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        target
            .service
            .read_field_work(host, inbound.into_proof(), move || {
                scope?;
                captured.resolve_read(company)
            })
            .await
    }
    .await;
    let mut response=match result{
        Ok(reply)=>Json(reply).into_response(),
        Err(PgTransactionError::Business(e))=>{let status=match e.kind{FailureKind::InvalidInput=>StatusCode::UNPROCESSABLE_ENTITY,FailureKind::Unauthenticated=>StatusCode::UNAUTHORIZED,FailureKind::Forbidden=>StatusCode::FORBIDDEN,FailureKind::NotFound=>StatusCode::NOT_FOUND,FailureKind::Conflict=>StatusCode::CONFLICT,FailureKind::Unavailable=>StatusCode::SERVICE_UNAVAILABLE};(status,Json(serde_json::json!({"error":{"code":e.code,"message":e.message}}))).into_response()},
        Err(PgTransactionError::Persistence(_))=>(StatusCode::INTERNAL_SERVER_ERROR,Json(serde_json::json!({"error":{"code":"FINANCE_WORK_UNAVAILABLE","message":"The financial Work contribution could not be read."}}))).into_response(),
    };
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
async fn invoice_workspace<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target =
            crate::http_scope::selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|v| v != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        if id.is_empty() || id.len() > 2 * 1024 * 1024 || id.chars().any(char::is_control) {
            return Err(missing().into());
        }
        let payment_evidence = match query.as_deref() {
            None => false,
            Some(raw) => {
                let values = url::form_urlencoded::parse(raw.as_bytes()).collect::<Vec<_>>();
                if values.len() != 1
                    || values[0].0 != "purpose"
                    || values[0].1 != "payment-evidence"
                {
                    return Err(BusinessError::invalid(
                        "VALIDATION_FAILED",
                        "Invalid invoice read purpose.",
                    )
                    .into());
                }
                true
            }
        };
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        target
            .service
            .read_service_invoice(
                host,
                inbound.into_proof(),
                move || {
                    scope?;
                    captured.resolve_read(company)
                },
                id,
                payment_evidence,
            )
            .await
    }
    .await;
    let mut response=match result{Ok(data)=>Json(data).into_response(),Err(PgTransactionError::Business(e))=>{let status=match e.kind{FailureKind::InvalidInput=>StatusCode::UNPROCESSABLE_ENTITY,FailureKind::Unauthenticated=>StatusCode::UNAUTHORIZED,FailureKind::Forbidden=>StatusCode::FORBIDDEN,FailureKind::NotFound=>StatusCode::NOT_FOUND,FailureKind::Conflict=>StatusCode::CONFLICT,FailureKind::Unavailable=>StatusCode::SERVICE_UNAVAILABLE};(status,Json(serde_json::json!({"error":{"code":e.code,"message":e.message}}))).into_response()},Err(PgTransactionError::Persistence(_))=>(StatusCode::INTERNAL_SERVER_ERROR,Json(serde_json::json!({"error":{"code":"FINANCE_READ_UNAVAILABLE","message":"The invoice could not be read."}}))).into_response()};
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
async fn detail<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    read(state, slug, id, headers, false, false).await
}
async fn workspace<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    read(state, slug, id, headers, true, false).await
}
async fn field_history<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    read(state, slug, id, headers, false, true).await
}
async fn field_history_workspace<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    read(state, slug, id, headers, true, true).await
}
async fn finance_invoices_page<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target = tile_target(&state, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let mut q = String::new();
        let mut kind = String::new();
        let mut status = String::new();
        let mut queue = String::new();
        let mut chart_id = None;
        let mut cursor = None;
        let mut seen = std::collections::BTreeSet::new();
        for (key, value) in url::form_urlencoded::parse(raw.as_deref().unwrap_or("").as_bytes()) {
            if value.len() > 2000
                || value.chars().any(char::is_control)
                || !seen.insert(key.to_string())
            {
                return Err(BusinessError::invalid(
                    "FINANCE_INVOICE_QUERY_INVALID",
                    "Use the invoice list filters.",
                )
                .into());
            }
            match key.as_ref() {
                "q" => q = value.into_owned(),
                "kind" if !value.is_empty() => kind = value.into_owned(),
                "status" if !value.is_empty() => status = value.into_owned(),
                "queue" if !value.is_empty() => queue = value.into_owned(),
                "chartId" if !value.is_empty() => chart_id = Some(value.into_owned()),
                "cursor" if !value.is_empty() => cursor = Some(value.into_owned()),
                _ => {
                    return Err(BusinessError::invalid(
                        "FINANCE_INVOICE_QUERY_INVALID",
                        "Use the invoice list filters.",
                    )
                    .into());
                }
            }
        }
        let query = erpx_finance_server::public::finance_invoice_read::InvoicePageQuery {
            q,
            kind,
            status,
            queue,
            chart_id,
            cursor,
        };
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        target
            .service
            .finance_invoices_page(host, proof, input, query)
            .await
    }
    .await;
    read_json_response(result)
}

async fn invoice_detail<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target =
            crate::http_scope::selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        target
            .service
            .finance_invoice_detail(host, proof, input, id)
            .await
    }
    .await;
    read_json_response(result)
}

async fn finance_invoice_aging<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target =
            crate::http_scope::selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let mut kind = String::new();
        let mut as_of = String::new();
        let mut chart_id = None;
        let mut seen = std::collections::BTreeSet::new();
        for (key, value) in url::form_urlencoded::parse(raw.as_deref().unwrap_or("").as_bytes()) {
            if value.len() > 2000
                || value.chars().any(char::is_control)
                || !seen.insert(key.to_string())
            {
                return Err(BusinessError::invalid(
                    "FINANCE_INVOICE_AGING_QUERY_INVALID",
                    "Use a valid aging kind, cutoff date and ledger.",
                )
                .into());
            }
            match key.as_ref() {
                "kind" if !value.is_empty() => kind = value.into_owned(),
                "asOf" if !value.is_empty() => as_of = value.into_owned(),
                "chartId" if !value.is_empty() => chart_id = Some(value.into_owned()),
                _ => {
                    return Err(BusinessError::invalid(
                        "FINANCE_INVOICE_AGING_QUERY_INVALID",
                        "Use a valid aging kind, cutoff date and ledger.",
                    )
                    .into());
                }
            }
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        target
            .service
            .finance_invoice_aging(host, proof, input, kind, as_of, chart_id)
            .await
    }
    .await;
    read_json_response(result)
}

fn read_json_response<T: serde::Serialize>(
    result: Result<T, PgTransactionError<BusinessError>>,
) -> Response {
    let mut response = match result {
        Ok(reply) => Json(reply).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

fn setup_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    let key = unique_request_header(headers, "idempotency-key")?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
        })?;
    CommandKey::new(key.to_owned())
}

async fn setup_body<T: serde::de::DeserializeOwned>(request: Request) -> Result<T, BusinessError> {
    let body = to_bytes(request.into_body(), 256 * 1024)
        .await
        .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
    serde_json::from_slice(&body)
        .map_err(|_| BusinessError::invalid("INVALID_SETUP_REQUEST", "Use a valid setup request."))
}

fn setup_target<'a, C>(
    state: &'a Arc<ReadState<C>>,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(String, &'a FinanceJournalReadTarget<C>), BusinessError> {
    let host = unique_request_header(headers, "host")?
        .ok_or_else(missing)?
        .to_owned();
    let target = crate::http_scope::selected_company_target(&state.targets, &host, slug, headers)?;
    Ok((host, target))
}

async fn opening_balance_preview<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let (host, target) = setup_target(&state, request.headers(), &slug)?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body: erpx_finance_server::public::finance_opening::OpeningInput =
            setup_body(request).await?;
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        target
            .service
            .opening_balance_preview(&host, proof, input, body)
            .await
    }
    .await;
    write_json_response(result, StatusCode::OK)
}

async fn import_opening_balance<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let (host, target) = setup_target(&state, request.headers(), &slug)?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let command = setup_key(request.headers())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body: erpx_finance_server::public::finance_opening::OpeningImportInput =
            setup_body(request).await?;
        let proof = inbound.into_proof();
        target
            .service
            .import_opening_balance(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                body,
            )
            .await
    }
    .await;
    write_json_response(result, StatusCode::CREATED)
}

async fn finance_report<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target =
            crate::http_scope::selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let mut chart_id = None;
        let mut period_id = None;
        let mut start_date = None;
        let mut end_date = None;
        let mut seen = std::collections::BTreeSet::new();
        for (key, value) in url::form_urlencoded::parse(raw.as_deref().unwrap_or("").as_bytes()) {
            if value.len() > 2000
                || value.chars().any(char::is_control)
                || !seen.insert(key.to_string())
            {
                return Err(BusinessError::invalid(
                    "FINANCE_REPORT_QUERY_INVALID",
                    "Use a valid ledger, period and date range.",
                )
                .into());
            }
            match key.as_ref() {
                "chart" if !value.is_empty() => chart_id = Some(value.into_owned()),
                "periodId" if !value.is_empty() => period_id = Some(value.into_owned()),
                "startDate" if !value.is_empty() => start_date = Some(value.into_owned()),
                "endDate" if !value.is_empty() => end_date = Some(value.into_owned()),
                _ => {
                    return Err(BusinessError::invalid(
                        "FINANCE_REPORT_QUERY_INVALID",
                        "Use a valid ledger, period and date range.",
                    )
                    .into());
                }
            }
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        target
            .service
            .finance_report(
                host, proof, input, chart_id, period_id, start_date, end_date,
            )
            .await
    }
    .await;
    read_json_response(result)
}

async fn finance_chart_accounts<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, chart_id)): Path<(String, String)>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Response {
    let setup_view = raw.as_deref() == Some("view=setup");
    let result = async {
        let (host, target) = setup_target(&state, &headers, &slug)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        if setup_view {
            return target
                .service
                .finance_setup_workspace(&host, proof, input)
                .await
                .map(SetupReadReply::Workspace);
        }
        target
            .service
            .finance_chart_accounts(&host, proof, input, chart_id)
            .await
            .map(SetupReadReply::ChartAccounts)
    }
    .await;
    read_json_response(result)
}

#[derive(serde::Serialize)]
#[serde(untagged)]
enum SetupReadReply {
    Workspace(FinanceSetupWorkspaceResponse),
    ChartAccounts(FinanceChartAccountsResponse),
}

async fn create_chart<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let (host, target) = setup_target(&state, request.headers(), &slug)?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let command = setup_key(request.headers())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body: erpx_finance_server::public::finance_setup::CreateChartInput =
            setup_body(request).await?;
        let proof = inbound.into_proof();
        target
            .service
            .create_chart(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                body,
            )
            .await
    }
    .await;
    write_json_response(result, StatusCode::CREATED)
}

async fn import_accounts<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let (host, target) = setup_target(&state, request.headers(), &slug)?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let command = setup_key(request.headers())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body: erpx_finance_server::public::finance_setup::ImportAccountsInput =
            setup_body(request).await?;
        let proof = inbound.into_proof();
        target
            .service
            .import_accounts(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                body,
            )
            .await
    }
    .await;
    write_json_response(result, StatusCode::CREATED)
}

async fn create_account<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, chart_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let (host, target) = setup_target(&state, request.headers(), &slug)?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let command = setup_key(request.headers())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body: erpx_finance_server::public::finance_setup::CreateAccountInput =
            setup_body(request).await?;
        let proof = inbound.into_proof();
        target
            .service
            .create_account(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                chart_id,
                body,
            )
            .await
    }
    .await;
    write_json_response(result, StatusCode::CREATED)
}

async fn change_account_status<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, chart_id, account_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let (host, target) = setup_target(&state, request.headers(), &slug)?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let command = setup_key(request.headers())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body: erpx_finance_server::public::finance_setup::ChangeAccountStatusInput =
            setup_body(request).await?;
        let proof = inbound.into_proof();
        target
            .service
            .change_account_status(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                chart_id,
                account_id,
                body,
            )
            .await
    }
    .await;
    write_json_response(result, StatusCode::OK)
}

async fn create_period<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let (host, target) = setup_target(&state, request.headers(), &slug)?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let command = setup_key(request.headers())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body: erpx_finance_server::public::finance_setup::CreatePeriodInput =
            setup_body(request).await?;
        let proof = inbound.into_proof();
        target
            .service
            .create_period(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                body,
            )
            .await
    }
    .await;
    write_json_response(result, StatusCode::CREATED)
}

fn write_json_response<T: serde::Serialize>(
    result: Result<T, PgTransactionError<BusinessError>>,
    status: StatusCode,
) -> Response {
    let mut response = match result {
        Ok(reply) => (status, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

fn not_owned() -> Response {
    business_error(BusinessError::new(
        FailureKind::NotFound,
        "NATIVE_INVOICE_NOT_OWNED",
        "This invoice belongs to another Finance workflow.",
    ))
}

async fn edit_sales_invoice<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 128 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::sales_invoice_edit::SalesInvoiceEditInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_SALES_INVOICE",
                    "Use a valid sales invoice request.",
                )
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .edit_sales_invoice(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(Some(reply)) => (StatusCode::OK, Json(reply)).into_response(),
        Ok(None) => not_owned(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn void_sales_invoice<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 128 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::sales_invoice_edit::SalesInvoiceVoidInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_SALES_INVOICE",
                    "Use a valid sales invoice request.",
                )
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .void_sales_invoice(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(Some(reply)) => (StatusCode::OK, Json(reply)).into_response(),
        Ok(None) => not_owned(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SalesReceiptSourceEntryQuery {
    company_id: String,
    assignment_id: String,
    assignment_version: i64,
}

async fn sales_receipt_source_entry<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    query: Result<Query<SalesReceiptSourceEntryQuery>, QueryRejection>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let invalid = || {
            BusinessError::invalid(
                "SALES_RECEIPT_SOURCE_ENTRY_INVALID",
                "Use an exact Company and candidate assignment.",
            )
        };
        let Query(query) = query.map_err(|_| invalid())?;
        if !(1..=9_007_199_254_740_991).contains(&query.assignment_version) {
            return Err(invalid().into());
        }
        let company = CompanyId::new(query.company_id)?;
        let assignment = AssignmentId::new(query.assignment_id)?;
        let receipt = RecordId::new(id)?;
        let target = state
            .targets
            .get(&(host.to_owned(), slug, company.as_str().to_owned()))
            .ok_or_else(missing)?;
        let (branch_slug, department_slug) = state.scopes.slugs(&headers)?;
        let workspace = HoldingWorkspaceRequest {
            company_id: company,
            branch_slug,
            department_slug,
            expected: None,
            mutation: false,
        };
        target.service.sales_receipt_source_entry(
            host,
            inbound.into_proof(),
            workspace,
            receipt,
            assignment,
            query.assignment_version,
        ).await
    }
    .await;
    let mut response = match result {
        Ok(eligible) => Json(serde_json::json!({"data": {"eligible": eligible}})).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn sales_receipt<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target =
            crate::http_scope::selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        target.service.sales_receipt(host, proof, input, id).await
    }
    .await;
    match result {
        Ok(Some(reply)) => {
            let mut response = Json(reply).into_response();
            no_store(&mut response);
            response
        }
        Ok(None) => {
            let mut response = business_error(BusinessError::new(
                FailureKind::NotFound,
                "RECEIPT_NOT_FOUND",
                "Receipt not found in this workspace.",
            ));
            no_store(&mut response);
            response
        }
        Err(PgTransactionError::Business(error)) => {
            let mut response = business_error(error);
            no_store(&mut response);
            response
        }
        Err(_) => {
            let mut response = StatusCode::SERVICE_UNAVAILABLE.into_response();
            no_store(&mut response);
            response
        }
    }
}

async fn export_sales_receipt<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target =
            crate::http_scope::selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        target
            .service
            .export_sales_receipt(host, proof, input, id)
            .await
    }
    .await;
    match result {
        Ok(Some(reply)) => {
            let mut response = Response::new(reply.data.content.into());
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            response.headers_mut().insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
            );
            if let Ok(value) = HeaderValue::from_str(&reply.data.sha256) {
                response.headers_mut().insert("x-document-sha256", value);
            }
            no_store(&mut response);
            response
        }
        Ok(None) => {
            let mut response = business_error(BusinessError::new(
                FailureKind::NotFound,
                "RECEIPT_NOT_FOUND",
                "Receipt not found in this workspace.",
            ));
            no_store(&mut response);
            response
        }
        Err(PgTransactionError::Business(error)) => {
            let mut response = business_error(error);
            no_store(&mut response);
            response
        }
        Err(_) => {
            let mut response = StatusCode::SERVICE_UNAVAILABLE.into_response();
            no_store(&mut response);
            response
        }
    }
}

async fn issue_sales_receipt<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target =
            crate::http_scope::selected_company_target(&state.targets, &host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(&headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let proof = inbound.into_proof();
        target
            .service
            .issue_sales_receipt(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::CREATED, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn sales_defaults_workspace<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target =
            crate::http_scope::selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        target
            .service
            .sales_defaults_workspace(host, proof, input)
            .await
    }
    .await;
    read_response(result)
}

async fn prepare_sales_defaults<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 128 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::sales_defaults::SalesDefaultsPrepareInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid("SALES_DEFAULTS_INVALID", "Use valid sales defaults.")
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .prepare_sales_defaults(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                input,
            )
            .await
    }
    .await;
    write_response(result, StatusCode::CREATED)
}

async fn decide_sales_defaults<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 128 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::sales_defaults::SalesDefaultsDecisionInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "SALES_DEFAULTS_DECISION_INVALID",
                    "Review the sales defaults.",
                )
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .decide_sales_defaults(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
                input,
            )
            .await
    }
    .await;
    write_response(result, StatusCode::OK)
}

fn read_response(
    result: Result<FinanceSalesDefaultsWorkspaceResponse, PgTransactionError<BusinessError>>,
) -> Response {
    let mut response = match result {
        Ok(reply) => Json(reply).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

fn write_response(
    result: Result<FinanceSalesDefaultsResultResponse, PgTransactionError<BusinessError>>,
    status: StatusCode,
) -> Response {
    let mut response = match result {
        Ok(reply) => (status, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

fn business_error(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    (
        status,
        Json(serde_json::json!({
            "error": {"code": error.code, "message": error.message}
        })),
    )
        .into_response()
}

fn no_store(response: &mut Response) {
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

async fn create_sales_invoice<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 128 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::sales_invoice_create::SalesInvoiceCreateInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_SALES_INVOICE",
                    "Use a valid sales invoice request.",
                )
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .create_sales_invoice(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::CREATED, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => {
            let status = match error.kind {
                FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                FailureKind::NotFound => StatusCode::NOT_FOUND,
                FailureKind::Conflict => StatusCode::CONFLICT,
                FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            };
            let body = Json(serde_json::json!({
                "error": {"code": error.code, "message": error.message}
            }))
            .into_response();
            let mut response = Response::new(body.into_body());
            *response.status_mut() = status;
            response
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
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

async fn create_supplier_bill<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 128 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::supplier_bill::SupplierBillCreateInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_SUPPLIER_BILL",
                    "Use a valid supplier bill request.",
                )
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .create_supplier_bill(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::CREATED, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

struct SupplierBatchIngress {
    proof: DeviceProof,
    command: CommandKey,
    scope: Result<(Option<String>, Option<String>), BusinessError>,
    captured: CapturedHoldingMutation,
}

fn supplier_batch_ingress<C: Clock + Send + Sync + 'static>(
    state: &ReadState<C>,
    headers: &HeaderMap,
) -> Result<SupplierBatchIngress, PgTransactionError<BusinessError>> {
    let inbound = parse_inbound_account_request(&state.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(missing().into());
    }
    if unique_request_header(headers, "origin")?
        .is_some_and(|value| value != inbound.expected_origin())
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )
        .into());
    }
    let key = unique_request_header(headers, "idempotency-key")?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
        })?;
    let command = CommandKey::new(key.to_owned())?;
    let scope = state.scopes.slugs(headers);
    let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
    let captured = CapturedHoldingMutation::capture(headers, branch, department);
    Ok(SupplierBatchIngress {
        proof: inbound.into_proof(),
        command,
        scope,
        captured,
    })
}

fn supplier_batch_parts(
    ingress: SupplierBatchIngress,
) -> (
    DeviceProof,
    CommandKey,
    impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
) {
    let SupplierBatchIngress {
        proof,
        command,
        scope,
        captured,
    } = ingress;
    (proof, command, move || {
        scope?;
        captured.resolve()
    })
}

async fn supplier_batch_body(
    request: Request,
) -> Result<axum::body::Bytes, PgTransactionError<BusinessError>> {
    to_bytes(request.into_body(), 128 * 1024)
        .await
        .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request.").into())
}

fn supplier_batch_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVALID_SUPPLIER_BATCH",
        "Use a valid supplier batch request.",
    )
}

async fn create_supplier_batch<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let ingress = supplier_batch_ingress(&state, request.headers())?;
        let body = supplier_batch_body(request).await?;
        let input: erpx_finance_server::public::supplier_batch::SupplierBatchCreateInput =
            serde_json::from_slice(&body).map_err(|_| supplier_batch_invalid())?;
        let (proof, command, run) = supplier_batch_parts(ingress);
        target
            .service
            .create_supplier_batch(&host, proof, run, command, input)
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::CREATED, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn decide_supplier_batch<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
    decision: &'static str,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let ingress = supplier_batch_ingress(&state, request.headers())?;
        let body = supplier_batch_body(request).await?;
        let input: erpx_finance_server::public::supplier_batch::SupplierBatchDecisionInput =
            serde_json::from_slice(&body).map_err(|_| supplier_batch_invalid())?;
        let (proof, command, run) = supplier_batch_parts(ingress);
        target
            .service
            .decide_supplier_batch(
                &host,
                proof,
                run,
                DecideSupplierBatchArgs {
                    command,
                    id,
                    decision,
                    body: input,
                },
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn approve_supplier_batch<C: Clock + Send + Sync + 'static>(
    state: State<Arc<ReadState<C>>>,
    path: Path<(String, String)>,
    request: Request,
) -> Response {
    decide_supplier_batch(state, path, request, "approve").await
}

async fn cancel_supplier_batch<C: Clock + Send + Sync + 'static>(
    state: State<Arc<ReadState<C>>>,
    path: Path<(String, String)>,
    request: Request,
) -> Response {
    decide_supplier_batch(state, path, request, "cancel").await
}

async fn export_supplier_batch<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let ingress = supplier_batch_ingress(&state, request.headers())?;
        let body = supplier_batch_body(request).await?;
        let input: erpx_finance_server::public::supplier_batch::SupplierBatchExportInput =
            serde_json::from_slice(&body).map_err(|_| supplier_batch_invalid())?;
        let (proof, command, run) = supplier_batch_parts(ingress);
        target
            .service
            .export_supplier_batch(&host, proof, run, command, id, input)
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn recover_supplier_batch_export<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target =
            crate::http_scope::selected_company_target(&state.targets, &host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let run = move || -> Result<HoldingWorkspaceRequest, BusinessError> {
            scope?;
            captured.resolve()
        };
        target
            .service
            .recover_supplier_batch_export(&host, inbound.into_proof(), run, id)
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn supplier_instruction_result<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let ingress = supplier_batch_ingress(&state, request.headers())?;
        let body = supplier_batch_body(request).await?;
        let input: erpx_finance_server::public::supplier_batch::SupplierInstructionResultInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_SUPPLIER_RESULT",
                    "Use a valid supplier bank result.",
                )
            })?;
        let (proof, command, run) = supplier_batch_parts(ingress);
        target
            .service
            .record_supplier_instruction_result(&host, proof, run, command, id, input)
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn confirm_supplier_instruction<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let ingress = supplier_batch_ingress(&state, request.headers())?;
        let body = supplier_batch_body(request).await?;
        let input: erpx_finance_server::public::supplier_batch::SupplierInstructionConfirmInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_SUPPLIER_CONFIRMATION",
                    "Use a valid supplier bank confirmation.",
                )
            })?;
        let (proof, command, run) = supplier_batch_parts(ingress);
        target
            .service
            .confirm_supplier_instruction(&host, proof, run, command, id, input)
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn edit_supplier_bill<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 128 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::supplier_bill::SupplierBillEditInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_SUPPLIER_BILL",
                    "Use a valid supplier bill request.",
                )
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .edit_supplier_bill(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(Some(reply)) => (StatusCode::OK, Json(reply)).into_response(),
        Ok(None) => not_owned(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn post_supplier_bill<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 128 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::supplier_bill::SupplierBillPostInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_SUPPLIER_BILL_POST",
                    "Use a valid supplier bill posting request.",
                )
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .post_supplier_bill(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn post_receivable_invoice<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 128 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::receivable_post::ReceivablePostInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_RECEIVABLE_POST",
                    "Use a valid receivable posting request.",
                )
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .post_receivable_invoice(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn void_supplier_bill<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 16 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::supplier_bill::SupplierBillVoidInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_SUPPLIER_BILL",
                    "Use a valid supplier bill void request.",
                )
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .void_supplier_bill(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn supplier_bill_detail<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target =
            crate::http_scope::selected_company_target(&state.targets, &host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let proof = inbound.into_proof();
        target
            .service
            .supplier_bill_detail(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                id,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => Json(reply).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn period_close_workspace<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target =
            crate::http_scope::selected_company_target(&state.targets, &host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let proof = inbound.into_proof();
        target
            .service
            .period_close_workspace(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                id,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => Json(reply).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn begin_period_close<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        if !body.is_empty() {
            return Err(BusinessError::invalid(
                "INVALID_PERIOD_CLOSE",
                "Use an empty begin-close request.",
            )
            .into());
        }
        let proof = inbound.into_proof();
        target
            .service
            .begin_period_close(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn cancel_period_close<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 16 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::period_close::PeriodCloseCancelInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_PERIOD_CLOSE",
                    "Use a valid close cancellation request.",
                )
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .cancel_period_close(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn close_period<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 64 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::period_close::PeriodCloseProofInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid("INVALID_PERIOD_CLOSE", "Use valid close evidence.")
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .close_period(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn reopen_period<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?
            .ok_or_else(missing)?
            .to_owned();
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            &host,
            &slug,
            request.headers(),
        )?;
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(request.headers(), "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = unique_request_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })?;
        let command = CommandKey::new(key.to_owned())?;
        let scope = state.scopes.slugs(request.headers());
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(request.headers(), branch, department);
        let body = to_bytes(request.into_body(), 64 * 1024)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))?;
        let input: erpx_finance_server::public::period_close::PeriodCloseProofInput =
            serde_json::from_slice(&body).map_err(|_| {
                BusinessError::invalid("INVALID_PERIOD_CLOSE", "Use valid reopen evidence.")
            })?;
        let proof = inbound.into_proof();
        target
            .service
            .reopen_period(
                &host,
                proof,
                move || {
                    scope?;
                    captured.resolve()
                },
                command,
                id,
                input,
            )
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => (StatusCode::OK, Json(reply)).into_response(),
        Err(PgTransactionError::Business(error)) => business_error(error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    no_store(&mut response);
    response
}

async fn sales_invoice_list<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target =
            crate::http_scope::selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let mut tab = "invoices".to_owned();
        let mut q = String::new();
        let mut status = String::new();
        let mut start_date = None;
        let mut end_date = None;
        let mut currency = None;
        let mut queue = None;
        let mut cursor = None;
        let mut seen = std::collections::BTreeSet::new();
        for (key, value) in url::form_urlencoded::parse(raw.as_deref().unwrap_or("").as_bytes()) {
            if value.len() > 2000
                || value.chars().any(char::is_control)
                || !seen.insert(key.to_string())
            {
                return Err(BusinessError::invalid(
                    "FINANCE_SALES_QUERY_INVALID",
                    "Use the sales invoice list filters.",
                )
                .into());
            }
            match key.as_ref() {
                "tab" if !value.is_empty() => tab = value.into_owned(),
                "q" => q = value.into_owned(),
                "status" => status = value.into_owned(),
                "startDate" if !value.is_empty() => start_date = Some(value.into_owned()),
                "endDate" if !value.is_empty() => end_date = Some(value.into_owned()),
                "currency" if !value.is_empty() => currency = Some(value.into_owned()),
                "queue" if !value.is_empty() => queue = Some(value.into_owned()),
                "cursor" if !value.is_empty() => cursor = Some(value.into_owned()),
                _ => {
                    return Err(BusinessError::invalid(
                        "FINANCE_SALES_QUERY_INVALID",
                        "Use the sales invoice list filters.",
                    )
                    .into());
                }
            }
        }
        let query = erpx_finance_server::public::sales_invoice_list::SalesInvoiceListQuery {
            tab,
            q,
            status,
            start_date,
            end_date,
            cursor,
            currency,
            queue,
        };
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        target
            .service
            .sales_invoice_list(host, proof, input, query)
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => Json(reply).into_response(),
        Err(PgTransactionError::Business(error)) => {
            let status = match error.kind {
                FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                FailureKind::NotFound => StatusCode::NOT_FOUND,
                FailureKind::Conflict => StatusCode::CONFLICT,
                FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            };
            let body = Json(serde_json::json!({
                "error": {"code": error.code, "message": error.message}
            }))
            .into_response();
            let mut response = Response::new(body.into_body());
            *response.status_mut() = status;
            response
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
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

async fn list<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<ReadState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target = tile_target(&state, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let mut chart = None;
        let mut status = "all".to_owned();
        let mut cursor = None;
        for (key, value) in url::form_urlencoded::parse(raw.as_deref().unwrap_or("").as_bytes()) {
            if value.len() > 400 || value.chars().any(char::is_control) {
                return Err(BusinessError::invalid(
                    "FINANCE_JOURNAL_QUERY_INVALID",
                    "Use the journal list filters.",
                )
                .into());
            }
            match key.as_ref() {
                "chart" if chart.is_none() && !value.is_empty() => chart = Some(value.into_owned()),
                "status" if !value.is_empty() => status = value.into_owned(),
                "cursor" if cursor.is_none() && !value.is_empty() => {
                    cursor = Some(value.into_owned())
                }
                _ => {
                    return Err(BusinessError::invalid(
                        "FINANCE_JOURNAL_QUERY_INVALID",
                        "Use the journal list filters.",
                    )
                    .into());
                }
            }
        }
        if status.len() > 40 {
            return Err(BusinessError::invalid(
                "FINANCE_JOURNAL_QUERY_INVALID",
                "Use the journal list filters.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        target
            .service
            .list(host, proof, input, chart, status, cursor)
            .await
    }
    .await;
    let mut response = match result {
        Ok(reply) => Json(reply).into_response(),
        Err(PgTransactionError::Business(error)) => {
            let status = match error.kind {
                FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                FailureKind::NotFound => StatusCode::NOT_FOUND,
                FailureKind::Conflict => StatusCode::CONFLICT,
                FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            };
            let body = Json(serde_json::json!({
                "error": {"code": error.code, "message": error.message}
            }))
            .into_response();
            let mut response = Response::new(body.into_body());
            *response.status_mut() = status;
            response
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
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

async fn read<C: Clock + Send + Sync + 'static>(
    state: Arc<ReadState<C>>,
    slug: String,
    id: String,
    headers: HeaderMap,
    workspace: bool,
    field_history: bool,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target =
            crate::http_scope::selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|v| v != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let scope = state.scopes.slugs(&headers);
        let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let id = RecordId::new(id).map_err(|_| missing())?;
        let proof = inbound.into_proof();
        let input = move || {
            scope?;
            captured.resolve_read(company)
        };
        if field_history {
            if workspace {
                target
                    .service
                    .read_field_history_workspace(host, proof, input, id)
                    .await
                    .and_then(|reply| serde_json::to_value(reply).map_err(|_| serialization()))
            } else {
                target
                    .service
                    .read_field_history(host, proof, input, id)
                    .await
                    .and_then(|reply| serde_json::to_value(reply).map_err(|_| serialization()))
            }
        } else if workspace {
            target
                .service
                .read_workspace(host, proof, input, id)
                .await
                .and_then(|reply| serde_json::to_value(reply).map_err(|_| serialization()))
        } else {
            target
                .service
                .read(host, proof, input, id)
                .await
                .and_then(|reply| serde_json::to_value(reply).map_err(|_| serialization()))
        }
    }
    .await;
    let mut response=match result{Ok(data)=>Json(data).into_response(),Err(PgTransactionError::Business(e))=>{let status=match e.kind{FailureKind::InvalidInput=>StatusCode::UNPROCESSABLE_ENTITY,FailureKind::Unauthenticated=>StatusCode::UNAUTHORIZED,FailureKind::Forbidden=>StatusCode::FORBIDDEN,FailureKind::NotFound=>StatusCode::NOT_FOUND,FailureKind::Conflict=>StatusCode::CONFLICT,FailureKind::Unavailable=>StatusCode::SERVICE_UNAVAILABLE};(status,Json(serde_json::json!({"error":{"code":e.code,"message":e.message}}))).into_response()},Err(PgTransactionError::Persistence(_))=>(StatusCode::INTERNAL_SERVER_ERROR,Json(serde_json::json!({"error":{"code":"FINANCE_READ_UNAVAILABLE","message":"The journal could not be read."}}))).into_response()};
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
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn serialization() -> PgTransactionError<BusinessError> {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_READ_UNAVAILABLE",
        "The journal could not be encoded.",
    )
    .into()
}

fn revrec_proof(
    policy: &AccountPolicy,
    scopes: &dyn BusinessScopeSlugs,
    headers: &HeaderMap,
) -> Result<(DeviceProof, Option<String>, Option<String>), BusinessError> {
    let inbound = parse_inbound_account_request(policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(missing());
    }
    let (branch, department) = scopes.slugs(headers)?;
    Ok((inbound.into_proof(), branch, department))
}

/// Composition backend for the native revenue-obligation recognition command.
pub struct RevenueRecognitionBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<FinanceJournalDetailService<C>>,
}

impl<C: Clock + Send + Sync + 'static> RevenueRecognitionBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<FinanceJournalDetailService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => BusinessError::new(
                FailureKind::Unavailable,
                "FINANCE_REVENUE_UNAVAILABLE",
                "The Finance revenue recognition service is unavailable.",
            ),
        }
    }
}

impl<C: Clock + Send + Sync + 'static>
    erpx_finance_server::public::revenue_recognition::RevenueRecognitionHttpBackend
    for RevenueRecognitionBackend<C>
{
    fn command<'a>(
        &'a self,
        request: erpx_finance_server::public::revenue_recognition::RevenueRecognitionHttpCommandRequest<'a>,
    ) -> erpx_finance_server::public::revenue_recognition::RevenueRecognitionHttpFuture<
        'a,
        erpx_finance_server::public::revenue_recognition::RevenueRecognitionResponse,
    > {
        Box::pin(async move {
            let (proof, branch, department) =
                revrec_proof(&self.policy, &*self.scopes, request.headers)?;
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let data = self
                .service
                .recognize_revenue(
                    request.host,
                    proof,
                    move || captured.resolve(),
                    request.key.clone(),
                    request.obligation_id.to_owned(),
                    request.input,
                )
                .await
                .map_err(Self::business)?;
            Ok(
                erpx_finance_server::public::revenue_recognition::RevenueRecognitionResponse {
                    data,
                },
            )
        })
    }
}

pub struct FinanceReportBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<FinanceJournalDetailService<C>>,
}

impl<C: Clock + Send + Sync + 'static> FinanceReportBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<FinanceJournalDetailService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => BusinessError::new(
                FailureKind::Unavailable,
                "FINANCE_REPORT_UNAVAILABLE",
                "The Finance report service is unavailable.",
            ),
        }
    }
}

fn require_report_company_context(
    context: &crate::finance_journal_detail::FinanceRenderedWorkContext,
    company: &CompanyId,
) -> Result<(), BusinessError> {
    if context.company_id != company.as_str() {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_REPORT_CONTEXT_INVALID",
            "The financial report context is unavailable.",
        ));
    }
    if context.assignment_scope_kind != "holding"
        || context.branch_id.is_some()
        || context.department_id.is_some()
        || context.branch_slug.is_some()
        || context.department_slug.is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_SCOPE_REQUIRED",
            "Use a Company Finance assignment for the company financial report.",
        ));
    }
    Ok(())
}

fn finance_report_context(
    context: crate::finance_journal_detail::FinanceRenderedWorkContext,
) -> Result<serde_json::Value, BusinessError> {
    serde_json::to_value(context).map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_REPORT_CONTEXT_INVALID",
            "The financial report context is unavailable.",
        )
    })
}

impl<C: Clock + Send + Sync + 'static> erpx_finance_server::public::finance_report_http::FinanceReportHttpBackend
    for FinanceReportBackend<C>
{
    fn financial_report<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_report_http::FinanceReportHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_report_http::FinanceReportHttpFuture<
        'a,
        erpx_finance_server::public::finance_report_http::FinanceReportHttpResponse,
    > {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(missing());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let company = self.service.company_id().clone();
            let query = request.query.clone();
            let response = self
                .service
                .finance_report(
                    request.host,
                    inbound.into_proof(),
                    move || captured.resolve_read(company),
                    query.chart_id.clone(),
                    query.period_id.clone(),
                    query.start_date.clone(),
                    query.end_date.clone(),
                )
                .await
                .map_err(Self::business)?;
            require_report_company_context(&response.context, self.service.company_id())?;
            Ok(
                erpx_finance_server::public::finance_report_http::FinanceReportHttpResponse {
                    data: response.data,
                    context: finance_report_context(response.context)?,
                },
            )
        })
    }

    fn account_lines<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_report_http::FinanceReportHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_report_http::FinanceReportHttpFuture<
        'a,
        erpx_finance_server::public::finance_report_http::FinanceReportAccountLinesHttpResponse,
    > {
        Box::pin(async move {
            let account_id = request.query.account_id.clone().ok_or_else(|| {
                BusinessError::invalid(
                    "FINANCE_REPORT_QUERY_INVALID",
                    "Use a valid ledger, period and date range.",
                )
            })?;
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(missing());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let company = self.service.company_id().clone();
            let query = request.query.clone();
            let response = self
                .service
                .finance_report_account_lines(
                    request.host,
                    inbound.into_proof(),
                    move || captured.resolve_read(company),
                    account_id,
                    query.chart_id.clone(),
                    query.period_id.clone(),
                    query.start_date.clone(),
                    query.end_date.clone(),
                    query.exclude_year_close,
                    query.page.unwrap_or(1),
                )
                .await
                .map_err(Self::business)?;
            require_report_company_context(&response.context, self.service.company_id())?;
            Ok(erpx_finance_server::public::finance_report_http::FinanceReportAccountLinesHttpResponse {
                data: response.data,
                context: finance_report_context(response.context)?,
            })
        })
    }
}

fn reject_stale_selection(
    expected: Option<&ExpectedWorkSelection>,
    revision: i64,
    assignment_id: &AssignmentId,
    assignment_version: i64,
) -> Result<(), BusinessError> {
    if expected.is_some_and(|expected| {
        expected.revision != revision
            || &expected.assignment_id != assignment_id
            || expected.assignment_version != assignment_version
    }) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before submitting.",
        ));
    }
    Ok(())
}

fn money_proof(
    policy: &AccountPolicy,
    scopes: &dyn BusinessScopeSlugs,
    request: &erpx_finance_server::public::finance_money_http::FinanceMoneyHttpRequest<'_>,
) -> Result<(DeviceProof, Option<String>, Option<String>), BusinessError> {
    let inbound = parse_inbound_account_request(policy, request.headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(missing());
    }
    let (branch, department) = scopes.slugs(request.headers)?;
    Ok((inbound.into_proof(), branch, department))
}

pub struct FinanceMoneyBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<FinanceJournalDetailService<C>>,
}

impl<C: Clock + Send + Sync + 'static> FinanceMoneyBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<FinanceJournalDetailService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => BusinessError::new(
                FailureKind::Unavailable,
                "FINANCE_MONEY_UNAVAILABLE",
                "The Finance money service is unavailable.",
            ),
        }
    }

    fn selection(
        &self,
        request: &erpx_finance_server::public::finance_money_http::FinanceMoneyHttpRequest<'_>,
    ) -> Result<(DeviceProof, CapturedHoldingMutation), BusinessError> {
        let (proof, branch, department) =
            money_proof(&self.policy, &*self.scopes, request)?;
        Ok((
            proof,
            CapturedHoldingMutation::capture(request.headers, branch, department),
        ))
    }

    fn captured(
        &self,
        request: &erpx_finance_server::public::finance_money_http::FinanceMoneyHttpRequest<'_>,
    ) -> Result<(DeviceProof, CapturedHoldingMutation), BusinessError> {
        let (proof, branch, department) =
            money_proof(&self.policy, &*self.scopes, request)?;
        Ok((
            proof,
            CapturedHoldingMutation::capture(request.headers, branch, department),
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> erpx_finance_server::public::finance_money_http::FinanceMoneyHttpBackend
    for FinanceMoneyBackend<C>
{
    fn resolve_actor<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_money_http::FinanceMoneyHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_money_http::FinanceMoneyHttpFuture<
        'a,
        erpx_finance_server::public::finance_money_http::ResolvedFinanceMoneyActor,
    > {
        Box::pin(async move {
            let (proof, branch, department) =
                money_proof(&self.policy, &*self.scopes, &request)?;
            let captured = CapturedHoldingMutation::capture(
                request.headers,
                branch.clone(),
                department.clone(),
            );
            let company = self.service.company_id().clone();
            let inspector = self.service.receipt_entry_inspector().ok_or_else(missing)?;
            let current = inspector
                .inspect(
                    request.host,
                    proof,
                    HoldingWorkspaceRequest {
                        company_id: company.clone(),
                        branch_slug: branch,
                        department_slug: department,
                        expected: None,
                        mutation: false,
                    },
                )
                .await
                .map_err(Self::business)?;
            let selection = captured.resolve_read(company)?;
            reject_stale_selection(
                selection.expected.as_ref(),
                current.revision(),
                &current.assignment().id,
                current.assignment().version,
            )?;
            if current.workspace().company_id != *self.service.company_id() {
                return Err(missing());
            }
            Ok(
                erpx_finance_server::public::finance_money_http::ResolvedFinanceMoneyActor {
                    company_id: self.service.company_id().as_str().to_owned(),
                },
            )
        })
    }

    fn money_context<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_money_http::FinanceMoneyHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_money_http::FinanceMoneyHttpFuture<
        'a,
        erpx_finance_server::public::company_money::MoneyContext,
    > {
        Box::pin(async move {
            let (proof, captured) = self.selection(&request)?;
            let company = self.service.company_id().clone();
            self.service
                .money_context(request.host, proof, move || {
                    captured.resolve_read(company)
                })
                .await
                .map_err(Self::business)
        })
    }

    fn quote_conversion<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_money_http::FinanceMoneyHttpRequest<'a>,
        input: erpx_finance_server::public::company_money::ConversionInput,
    ) -> erpx_finance_server::public::finance_money_http::FinanceMoneyHttpFuture<
        'a,
        erpx_finance_server::public::company_money::ConversionQuote,
    > {
        Box::pin(async move {
            let (proof, captured) = self.selection(&request)?;
            let company = self.service.company_id().clone();
            self.service
                .money_quote(
                    request.host,
                    proof,
                    move || captured.resolve_read(company),
                    input,
                )
                .await
                .map_err(Self::business)
        })
    }

    fn save_preference<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_money_http::FinanceMoneyHttpRequest<'a>,
        input: erpx_finance_server::public::company_money::PreferenceInput,
        key: String,
    ) -> erpx_finance_server::public::finance_money_http::FinanceMoneyHttpFuture<
        'a,
        erpx_finance_server::public::company_money::PreferenceResult,
    > {
        Box::pin(async move {
            let (proof, captured) = self.captured(&request)?;
            let command = CommandKey::new(key)?;
            self.service
                .money_preference(request.host, proof, move || captured.resolve(), command, input)
                .await
                .map_err(Self::business)
        })
    }

    fn confirm_rate<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_money_http::FinanceMoneyHttpRequest<'a>,
        input: erpx_finance_server::public::company_money::ManualRateInput,
        key: String,
    ) -> erpx_finance_server::public::finance_money_http::FinanceMoneyHttpFuture<
        'a,
        erpx_finance_server::public::ManualRate,
    > {
        Box::pin(async move {
            let (proof, captured) = self.captured(&request)?;
            let command = CommandKey::new(key)?;
            self.service
                .money_rate(request.host, proof, move || captured.resolve(), command, input)
                .await
                .map_err(Self::business)
        })
    }

    fn configure_scale<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_money_http::FinanceMoneyHttpRequest<'a>,
        input: erpx_finance_server::public::company_money::CurrencyScaleInput,
        key: String,
    ) -> erpx_finance_server::public::finance_money_http::FinanceMoneyHttpFuture<
        'a,
        erpx_finance_server::public::company_money::ScaleResult,
    > {
        Box::pin(async move {
            let (proof, captured) = self.captured(&request)?;
            let command = CommandKey::new(key)?;
            self.service
                .money_scale(request.host, proof, move || captured.resolve(), command, input)
                .await
                .map_err(Self::business)
        })
    }
}

/// Composition backend for the native Finance sales workspace root read.
pub struct FinanceSalesWorkspaceBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<FinanceJournalDetailService<C>>,
}

impl<C: Clock + Send + Sync + 'static> FinanceSalesWorkspaceBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<FinanceJournalDetailService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => BusinessError::new(
                FailureKind::Unavailable,
                "FINANCE_SALES_WORKSPACE_UNAVAILABLE",
                "The Finance sales workspace service is unavailable.",
            ),
        }
    }
}

fn sales_workspace_context(
    context: crate::finance_journal_detail::FinanceRenderedWorkContext,
) -> Result<serde_json::Value, BusinessError> {
    serde_json::to_value(context).map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_SALES_WORKSPACE_CONTEXT_INVALID",
            "The Finance sales workspace context is unavailable.",
        )
    })
}

impl<C: Clock + Send + Sync + 'static>
    erpx_finance_server::public::sales_workspace_http::FinanceSalesWorkspaceHttpBackend
    for FinanceSalesWorkspaceBackend<C>
{
    fn sales_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::sales_workspace_http::FinanceSalesWorkspaceHttpRequest<'a>,
    ) -> erpx_finance_server::public::sales_workspace_http::FinanceSalesWorkspaceHttpFuture<
        'a,
        erpx_finance_server::public::sales_workspace_http::FinanceSalesWorkspaceHttpResponse,
    > {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(missing());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let company = self.service.company_id().clone();
            let query = request.query.clone();
            let reply = self
                .service
                .sales_workspace(
                    request.host,
                    inbound.into_proof(),
                    move || captured.resolve_read(company),
                    query,
                )
                .await
                .map_err(Self::business)?;
            Ok(
                erpx_finance_server::public::sales_workspace_http::FinanceSalesWorkspaceHttpResponse {
                    data: reply.data,
                    context: sales_workspace_context(reply.context)?,
                },
            )
        })
    }
}
#[cfg(test)]
mod tests {
    use super::{Pick, pick};

    #[test]
    fn exact_stamp_picks_exact_even_with_factory() {
        assert!(matches!(
            pick(Some("acme-co".to_owned()), true, true, true),
            Pick::Exact(stamp) if stamp == "acme-co"
        ));
    }

    #[test]
    fn missed_stamp_with_factory_and_pair_synthesizes_stamp_company() {
        assert!(matches!(
            pick(Some("beacon-co".to_owned()), false, true, true),
            Pick::Synth(stamp) if stamp == "beacon-co"
        ));
    }

    #[test]
    fn missed_stamp_without_factory_is_legacy() {
        assert!(matches!(
            pick(Some("beacon-co".to_owned()), false, true, false),
            Pick::Legacy
        ));
    }

    #[test]
    fn missed_stamp_without_pair_is_legacy() {
        assert!(matches!(
            pick(Some("beacon-co".to_owned()), false, false, true),
            Pick::Legacy
        ));
    }

    #[test]
    fn no_stamp_is_legacy_even_with_factory() {
        assert!(matches!(pick(None, false, true, true), Pick::Legacy));
    }

    use super::{FinanceJournalReadScopeHeaders, money_proof, revrec_proof};
    use axum::http::{HeaderMap, HeaderValue};
    use erpx_identity_access_server::public::{AccountPolicy, HoldingOrigin};
    use erpx_platform_shared_server::public::{CompanyId, FailureKind};

    fn money_policy() -> AccountPolicy {
        AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: false,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: vec![],
        }
    }

    fn money_headers(stamps: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("acme.example.test"));
        for (name, value) in stamps {
            headers.insert(*name, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    fn money_captured(headers: &HeaderMap) -> super::CapturedHoldingMutation {
        let request =
            erpx_finance_server::public::finance_money_http::FinanceMoneyHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers,
            };
        let (_, branch, department) =
            money_proof(&money_policy(), &FinanceJournalReadScopeHeaders, &request).unwrap();
        super::CapturedHoldingMutation::capture(headers, branch, department)
    }

    #[test]
    fn money_mutation_selection_carries_stamped_expected() {
        let headers = money_headers(&[
            ("x-erpx-context-company", "acme-co"),
            ("x-erpx-context-revision", "1"),
            (
                "x-erpx-context-assignment",
                "dev_usr_jesadakorn_acme-co_holding_owner",
            ),
            ("x-erpx-context-assignment-version", "2"),
        ]);
        let resolved = money_captured(&headers).resolve().unwrap();
        assert!(resolved.mutation);
        assert_eq!(resolved.company_id.as_str(), "acme-co");
        let expected = resolved.expected.unwrap();
        assert_eq!(expected.revision, 1);
        assert_eq!(
            expected.assignment_id.as_str(),
            "dev_usr_jesadakorn_acme-co_holding_owner"
        );
        assert_eq!(expected.assignment_version, 2);
    }

    #[test]
    fn money_mutation_without_complete_stamps_is_context_changed() {
        for stamps in [
            &[][..],
            &[("x-erpx-context-company", "acme-co")][..],
            &[
                ("x-erpx-context-company", "acme-co"),
                ("x-erpx-context-revision", "1"),
                ("x-erpx-context-assignment", "grant"),
            ][..],
        ] {
            let headers = money_headers(stamps);
            let error = money_captured(&headers).resolve().unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    fn revrec_captured(headers: &HeaderMap) -> super::CapturedHoldingMutation {
        let (_, branch, department) =
            revrec_proof(&money_policy(), &FinanceJournalReadScopeHeaders, headers).unwrap();
        super::CapturedHoldingMutation::capture(headers, branch, department)
    }

    #[test]
    fn revrec_mutation_selection_carries_stamped_expected() {
        let headers = money_headers(&[
            ("x-erpx-context-company", "acme-co"),
            ("x-erpx-context-revision", "1"),
            (
                "x-erpx-context-assignment",
                "dev_usr_jesadakorn_acme-co_holding_owner",
            ),
            ("x-erpx-context-assignment-version", "2"),
        ]);
        let resolved = revrec_captured(&headers).resolve().unwrap();
        assert!(resolved.mutation);
        assert_eq!(resolved.company_id.as_str(), "acme-co");
        let expected = resolved.expected.unwrap();
        assert_eq!(expected.revision, 1);
        assert_eq!(
            expected.assignment_id.as_str(),
            "dev_usr_jesadakorn_acme-co_holding_owner"
        );
        assert_eq!(expected.assignment_version, 2);
    }

    #[test]
    fn revrec_mutation_without_complete_stamps_is_context_changed() {
        for stamps in [
            &[][..],
            &[("x-erpx-context-company", "acme-co")][..],
            &[
                ("x-erpx-context-company", "acme-co"),
                ("x-erpx-context-revision", "1"),
                ("x-erpx-context-assignment", "grant"),
            ][..],
        ] {
            let headers = money_headers(stamps);
            let error = revrec_captured(&headers).resolve().unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    fn read_resolved(
        headers: &HeaderMap,
    ) -> Result<super::HoldingWorkspaceRequest, super::BusinessError> {
        money_captured(headers).resolve_read(CompanyId::new("acme-co").unwrap())
    }

    #[test]
    fn read_selection_without_stamps_uses_server_company() {
        let resolved = read_resolved(&money_headers(&[])).unwrap();
        assert!(!resolved.mutation);
        assert_eq!(resolved.company_id.as_str(), "acme-co");
        assert!(resolved.expected.is_none());
    }

    #[test]
    fn read_selection_carries_matching_complete_stamps() {
        let headers = money_headers(&[
            ("x-erpx-context-company", "acme-co"),
            ("x-erpx-context-revision", "1"),
            (
                "x-erpx-context-assignment",
                "dev_usr_jesadakorn_acme-co_holding_owner",
            ),
            ("x-erpx-context-assignment-version", "2"),
        ]);
        let resolved = read_resolved(&headers).unwrap();
        assert!(!resolved.mutation);
        assert_eq!(resolved.company_id.as_str(), "acme-co");
        let expected = resolved.expected.unwrap();
        assert_eq!(expected.revision, 1);
        assert_eq!(
            expected.assignment_id.as_str(),
            "dev_usr_jesadakorn_acme-co_holding_owner"
        );
        assert_eq!(expected.assignment_version, 2);
    }

    #[test]
    fn read_selection_rejects_foreign_company_stamp() {
        let headers = money_headers(&[
            ("x-erpx-context-company", "beacon-co"),
            ("x-erpx-context-revision", "1"),
            (
                "x-erpx-context-assignment",
                "dev_usr_jesadakorn_beacon-co_holding_owner",
            ),
            ("x-erpx-context-assignment-version", "2"),
        ]);
        let error = read_resolved(&headers).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn read_selection_rejects_incomplete_stamps() {
        let headers = money_headers(&[("x-erpx-context-company", "acme-co")]);
        let error = read_resolved(&headers).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn sales_workspace_context_keeps_authoritative_permissions_top_level() {
        use erpx_finance_server::public::journal_detail::FinanceReadInteger;
        let rendered = crate::finance_journal_detail::FinanceRenderedWorkContext {
            user_id: "user-9".into(),
            holding_id: "h001".into(),
            company_id: "acme-co".into(),
            branch_id: None,
            department_id: None,
            branch_slug: None,
            department_slug: None,
            assignment_id: "grant-1".into(),
            assignment_version: FinanceReadInteger::new(2).unwrap(),
            revision: FinanceReadInteger::new(1).unwrap(),
            role: "accountant".into(),
            assignment_scope_kind: "holding".into(),
            modules: vec!["finance".into()],
            permissions: vec!["finance.read".into(), "finance.write".into()],
            expires_at: FinanceReadInteger::new(9_999).unwrap(),
        };
        let value = super::sales_workspace_context(rendered).unwrap();
        assert_eq!(value["companyId"], "acme-co");
        assert_eq!(value["userId"], "user-9");
        assert_eq!(value["role"], "accountant");
        assert_eq!(
            value["permissions"],
            serde_json::json!(["finance.read", "finance.write"])
        );
        assert!(value.get("data").is_none());
        assert!(value.get("context").is_none());
    }

    #[test]
    fn finance_report_context_keeps_authoritative_permissions_top_level() {
        use erpx_finance_server::public::journal_detail::FinanceReadInteger;
        let rendered = crate::finance_journal_detail::FinanceRenderedWorkContext {
            user_id: "user-9".into(),
            holding_id: "h001".into(),
            company_id: "acme-co".into(),
            branch_id: None,
            department_id: None,
            branch_slug: None,
            department_slug: None,
            assignment_id: "grant-1".into(),
            assignment_version: FinanceReadInteger::new(2).unwrap(),
            revision: FinanceReadInteger::new(1).unwrap(),
            role: "accountant".into(),
            assignment_scope_kind: "holding".into(),
            modules: vec!["finance".into()],
            permissions: vec!["finance.read".into(), "finance.write".into()],
            expires_at: FinanceReadInteger::new(9_999).unwrap(),
        };
        let value = super::finance_report_context(rendered).unwrap();
        assert_eq!(value["companyId"], "acme-co");
        assert_eq!(value["userId"], "user-9");
        assert_eq!(value["role"], "accountant");
        assert_eq!(
            value["permissions"],
            serde_json::json!(["finance.read", "finance.write"])
        );
        assert!(value.get("data").is_none());
        assert!(value.get("context").is_none());
    }

    #[test]
    fn report_company_context_requires_stamped_company_scope() {
        fn context() -> crate::finance_journal_detail::FinanceRenderedWorkContext {
            use erpx_finance_server::public::journal_detail::FinanceReadInteger;
            crate::finance_journal_detail::FinanceRenderedWorkContext {
                user_id: "user-9".into(),
                holding_id: "h001".into(),
                company_id: "acme-co".into(),
                branch_id: None,
                department_id: None,
                branch_slug: None,
                department_slug: None,
                assignment_id: "grant-1".into(),
                assignment_version: FinanceReadInteger::new(2).unwrap(),
                revision: FinanceReadInteger::new(1).unwrap(),
                role: "accountant".into(),
                assignment_scope_kind: "holding".into(),
                modules: vec!["finance".into()],
                permissions: vec!["finance.read".into()],
                expires_at: FinanceReadInteger::new(9_999).unwrap(),
            }
        }
        let company = CompanyId::new("acme-co").unwrap();
        assert!(super::require_report_company_context(&context(), &company).is_ok());
        let mut foreign = context();
        foreign.company_id = "beacon-co".into();
        let error = super::require_report_company_context(&foreign, &company).unwrap_err();
        assert_eq!(error.code, "FINANCE_REPORT_CONTEXT_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
        for narrow in [
            {
                let mut scoped = context();
                scoped.branch_id = Some("branch-1".into());
                scoped
            },
            {
                let mut scoped = context();
                scoped.department_id = Some("department-1".into());
                scoped
            },
            {
                let mut scoped = context();
                scoped.branch_slug = Some("main".into());
                scoped
            },
            {
                let mut scoped = context();
                scoped.department_slug = Some("ops".into());
                scoped
            },
            {
                let mut scoped = context();
                scoped.assignment_scope_kind = "branch".into();
                scoped
            },
            {
                let mut scoped = context();
                scoped.assignment_scope_kind = "department".into();
                scoped
            },
        ] {
            let error =
                super::require_report_company_context(&narrow, &company).unwrap_err();
            assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[test]
    fn actor_selection_without_stamps_accepts_current_selection() {
        let assignment = super::AssignmentId::new("grant").unwrap();
        assert!(
            super::reject_stale_selection(None, 9, &assignment, 4).is_ok()
        );
    }

    #[test]
    fn actor_selection_accepts_matching_stamps() {
        let expected = super::ExpectedWorkSelection {
            revision: 9,
            assignment_id: super::AssignmentId::new("grant").unwrap(),
            assignment_version: 4,
        };
        let assignment = super::AssignmentId::new("grant").unwrap();
        assert!(
            super::reject_stale_selection(Some(&expected), 9, &assignment, 4).is_ok()
        );
    }

    #[test]
    fn actor_selection_rejects_stale_stamps() {
        let assignment = super::AssignmentId::new("grant").unwrap();
        for expected in [
            super::ExpectedWorkSelection {
                revision: 8,
                assignment_id: super::AssignmentId::new("grant").unwrap(),
                assignment_version: 4,
            },
            super::ExpectedWorkSelection {
                revision: 9,
                assignment_id: super::AssignmentId::new("other").unwrap(),
                assignment_version: 4,
            },
            super::ExpectedWorkSelection {
                revision: 9,
                assignment_id: super::AssignmentId::new("grant").unwrap(),
                assignment_version: 3,
            },
        ] {
            let error =
                super::reject_stale_selection(Some(&expected), 9, &assignment, 4).unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }
}

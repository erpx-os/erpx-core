//! Draft (r19-finance-f3b, NOT merged): composition backend for
//! `charts_list_http` (`GET finance/charts`, router fn
//! `finance_charts_list_http_router_with_origin_policy`, policy
//! `FinanceChartsOriginPolicy`).
//!
//! Adaptation: the owner read is pool-bound, not `&mut PgConnection`:
//! `PgChartListRead` (native_lane_6) opens its own unit per call and
//! has no `lock_*_sources` fn, and the TS arm
//! (`financeChartListNative`) has no purchased-read gate. So instead
//! of the `finance_workspace_reads` authorizer-unit macro, this
//! backend resolves the context through
//! `HoldingWorkContextInspector` (the `FinanceMoneyBackend`
//! precedent in `finance_journal_detail_http.rs`), rechecks
//! Holding/Company/`finance.read`, then runs
//! `ChartListRead::chart_list` (bare rows; `native_lane_6::handle`
//! would re-wrap them in the internal `{data}` wire shape).
use crate::http_scope::BusinessScopeSlugs;
use erpx_finance_server::public::native_lane_6::ChartListRead;
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use serde_json::Value;
use std::sync::Arc;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_CHARTS_LIST_UNAVAILABLE",
            "The Finance charts list is unavailable.",
        ),
    }
}

pub struct FinanceChartsListBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub inspector: Arc<HoldingWorkContextInspector>,
    pub holding: HoldingId,
    pub reader: Arc<dyn ChartListRead>,
}

impl erpx_finance_server::public::charts_list_http::FinanceChartsListHttpBackend
    for FinanceChartsListBackend
{
    fn charts_list<'a>(
        &'a self,
        request: erpx_finance_server::public::charts_list_http::FinanceChartsListHttpRequest<'a>,
    ) -> erpx_finance_server::public::charts_list_http::FinanceChartsListHttpFuture<'a, Vec<Value>>
    {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let company = unique_request_header(request.headers, "x-erpx-context-company")?
                .filter(|value| !value.is_empty() && value.len() <= 200)
                .ok_or_else(scope)?;
            let company = CompanyId::new(company)?;
            let selection = HoldingWorkspaceRequest {
                company_id: company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let current = self
                .inspector
                .inspect(request.host, inbound.into_proof(), selection)
                .await
                .map_err(business)?;
            if current.workspace().company_id != company {
                return Err(scope());
            }
            self.reader.chart_list(company.as_str()).await
        })
    }
}

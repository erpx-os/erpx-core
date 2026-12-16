//! Draft (r19-finance-f3b, NOT merged): composition backend for
//! `periods_list_http` (`GET finance/periods`).
//!
//! Owner read `read_periods_list(c, company) -> Vec<Value>` takes no
//! facts and the TS arm (`listPeriods`, route.ts:224/460) has no
//! purchased-read gate, so this backend checks `finance.read` and the
//! Company scope only (no purchase inspection). Destination
//! `finance/periods`.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::lock_commercial_authority_sources;
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use serde_json::Value;
use sqlx::PgConnection;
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
            "FINANCE_PERIODS_LIST_UNAVAILABLE",
            "The periods list is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct PeriodsListSources;

impl HoldingWorkSourcePreparation for PeriodsListSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::periods_list::lock_periods_list_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

pub struct FinancePeriodsListBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
}

impl erpx_finance_server::public::periods_list_http::FinancePeriodsListHttpBackend
    for FinancePeriodsListBackend
{
    fn periods_list<'a>(
        &'a self,
        request: erpx_finance_server::public::periods_list_http::FinancePeriodsListHttpRequest<'a>,
    ) -> erpx_finance_server::public::periods_list_http::FinancePeriodsListHttpFuture<'a, Vec<Value>>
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
            let headers = request.headers.clone();
            let input_company = company.clone();
            let input_branch = branch.clone();
            let input_department = department.clone();
            let holding = self.holding.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    inbound.into_proof(),
                    move || {
                        if unique_request_header(&headers, "x-erpx-context-company")?
                            .is_some_and(|value| value != input_company.as_str())
                        {
                            return Err(scope());
                        }
                        Ok(HoldingWorkspaceRequest {
                            company_id: input_company.clone(),
                            branch_slug: input_branch.clone(),
                            department_slug: input_department.clone(),
                            expected: None,
                            mutation: false,
                        })
                    },
                    WorkAuthorizationRequest {
                        permission: "finance.read".into(),
                        module: Some("finance".into()),
                        destination: "finance/periods".into(),
                        api: true,
                    },
                    PeriodsListSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            erpx_finance_server::public::periods_list::lock_periods_list_sources(c)
                                .await?;
                            let rows =
                                erpx_finance_server::public::periods_list::read_periods_list(
                                    c,
                                    company.as_str(),
                                )
                                .await?;
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

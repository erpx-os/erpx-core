use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::lock_commercial_authority_sources;
use erpx_finance_server::public::finance_today_http::{
    FinanceToday, FinanceTodayRead,
};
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
            "FINANCE_TODAY_UNAVAILABLE",
            "The Finance today view is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct TodaySources;

impl HoldingWorkSourcePreparation for TodaySources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_commercial_authority_sources(c).await })
    }
}

pub struct FinanceTodayBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub reader: Arc<dyn FinanceTodayRead>,
}

impl erpx_finance_server::public::finance_today_http::FinanceTodayHttpBackend
    for FinanceTodayBackend
{
    fn today<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_today_http::FinanceTodayHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_today_http::FinanceTodayHttpFuture<
        'a,
        FinanceToday,
    > {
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
            let reader = self.reader.clone();
            let as_of = request.query.as_of.clone();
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
                        destination: "finance/today".into(),
                        api: true,
                    },
                    TodaySources,
                    move |_c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let reader = reader.clone();
                        let as_of = as_of.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            let can_write = current.has_permission("finance.write");
                            let can_approve = current.has_permission("finance.approve");
                            let can_pay = current.has_permission("finance.pay");
                            reader
                                .today(
                                    company.as_str(),
                                    as_of.as_deref(),
                                    can_write,
                                    can_approve,
                                    can_pay,
                                )
                                .await
                                .map_err(|error| PgTransactionError::Business(error))
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

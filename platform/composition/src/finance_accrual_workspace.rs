use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::downstream_reads::ReadFacts;
use erpx_finance_server::public::finance_accrual_workspace_http::{
    FinanceAccrualWorkspaceHttpResponse,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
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

fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ACCRUAL_WORKSPACE_CONTEXT_INVALID",
        "The Finance accrual workspace context is unavailable.",
    )
}

fn context(current: &AuthorizedWorkContext) -> Result<Value, BusinessError> {
    serde_json::to_value(crate::finance_journal_detail::rendered(current)?)
        .map_err(|_| context_invalid())
}

fn response(data: Value, context: Value) -> FinanceAccrualWorkspaceHttpResponse {
    FinanceAccrualWorkspaceHttpResponse { data, context }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_ACCRUAL_WORKSPACE_UNAVAILABLE",
            "The Finance accrual workspace is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct AccrualWorkspaceSources;

impl HoldingWorkSourcePreparation for AccrualWorkspaceSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::finance_accrual_workspace::lock_finance_accrual_workspace_sources(
                c,
            )
            .await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

pub struct FinanceAccrualWorkspaceBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_accrual_workspace_http::FinanceAccrualWorkspaceHttpBackend
    for FinanceAccrualWorkspaceBackend
{
    fn accrual_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_accrual_workspace_http::FinanceAccrualWorkspaceHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_accrual_workspace_http::FinanceAccrualWorkspaceHttpFuture<
        'a,
        FinanceAccrualWorkspaceHttpResponse,
    >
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
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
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
                        destination: "finance/accrual-schedules".into(),
                        api: true,
                    },
                    AccrualWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            let (facts, witness) = if mode == PackageEnforcementMode::Disabled {
                                (
                                    ReadFacts {
                                        has_permission: current.has_permission("finance.read"),
                                        purchased: false,
                                        enforcement_disabled: true,
                                    },
                                    None,
                                )
                            } else {
                                let inspection = PgCompanyPurchaseReader::new(
                                    holding.clone(),
                                    company.clone(),
                                    &mut *c,
                                    &catalogue,
                                )
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: vec!["finance.accounting".into()],
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.require_allowed()?.clone();
                                let purchased =
                                    inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = ReadFacts {
                                    has_permission: current.has_permission("finance.read"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            erpx_finance_server::public::finance_accrual_workspace::lock_finance_accrual_workspace_sources(c)
                                .await?;
                            let rows =
                                erpx_finance_server::public::finance_accrual_workspace::read_finance_accrual_workspace(c, company.as_str(), &facts)
                                    .await?;
                            if let Some(witness) = &witness {
                                PgCompanyPurchaseReader::new(
                                    holding.clone(),
                                    company.clone(),
                                    &mut *c,
                                    &catalogue,
                                )
                                .revalidate(witness, clock.now())
                                .await?
                                .require_allowed()?;
                            }
                            Ok(response(rows, context(current)?))
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_keeps_context_out_of_data() {
        let out = response(
            serde_json::json!({"schedules": [], "runs": [], "accounts": []}),
            serde_json::json!({
                "userId": "user-9",
                "companyId": "co-1",
                "role": "accountant",
                "permissions": ["finance.read", "finance.write"]
            }),
        );
        assert!(out.data.get("schedules").is_some());
        assert!(out.data.get("context").is_none());
        assert_eq!(out.context["userId"], "user-9");
        assert_eq!(out.context["companyId"], "co-1");
        assert_eq!(out.context["permissions"][1], "finance.write");
    }
}

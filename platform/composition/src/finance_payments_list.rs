//! Native Finance payments list composition backend.
//!
//! The Account session, Holding audience, selected work revision, current
//! IAM (`finance.read`), the Commercial `finance.banking` purchase and the
//! serializable downstream lock are all rechecked inside the retained
//! Holding unit before `read_payments_list` runs on that unit. The Company
//! is the untrusted selected-workspace selector from the gateway context
//! headers; Identity still validates it against the actor's assignments in
//! the same transaction.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::downstream_reads::{
    PaymentsListQuery, ReadFacts, lock_downstream_read_sources, read_payments_list,
};
use erpx_finance_server::public::payments_list_http::{
    FinancePaymentsListHttpBackend, FinancePaymentsListHttpFuture, FinancePaymentsListHttpRequest,
    FinancePaymentsListHttpResponse,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, HoldingId};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

#[derive(Clone, Copy)]
struct PaymentsListSources;

impl HoldingWorkSourcePreparation for PaymentsListSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_downstream_read_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment for payments.",
    )
}

fn company_wide(branch: bool, department: bool, kind: WorkScopeKind) -> bool {
    !branch && !department && kind == WorkScopeKind::Holding
}

fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_PAYMENTS_LIST_CONTEXT_INVALID",
        "The payments list context is unavailable.",
    )
}

fn context(current: &AuthorizedWorkContext) -> Result<Value, BusinessError> {
    serde_json::to_value(crate::finance_journal_detail::rendered(current)?)
        .map_err(|_| context_invalid())
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_PAYMENTS_LIST_UNAVAILABLE",
        "The payments list is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct FinancePaymentsListBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl FinancePaymentsListHttpBackend for FinancePaymentsListBackend {
    fn payments_list<'a>(
        &'a self,
        request: FinancePaymentsListHttpRequest<'a>,
    ) -> FinancePaymentsListHttpFuture<'a, FinancePaymentsListHttpResponse> {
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
                        destination: "finance/payments".into(),
                        api: true,
                    },
                    PaymentsListSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        Box::pin(async move {
                            let workspace = current.selection().workspace();
                            if current.holding_id() != &holding
                                || workspace.company_id != company
                                || !company_wide(
                                    workspace.branch_id.is_some(),
                                    workspace.department_id.is_some(),
                                    current.selection().assignment().scope_kind,
                                )
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            current.require_permission("module.finance.read")?;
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
                                    c,
                                    &catalogue,
                                )
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: vec!["finance.banking".into()],
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                inspection.require_allowed()?;
                                let purchased =
                                    inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = ReadFacts {
                                    has_permission: current.has_permission("finance.read"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(inspection.witness))
                            };
                            lock_downstream_read_sources(c).await?;
                            let rows = read_payments_list(
                                c,
                                company.as_str(),
                                &facts,
                                &PaymentsListQuery::default(),
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                PgCompanyPurchaseReader::new(
                                    holding.clone(),
                                    company.clone(),
                                    c,
                                    &catalogue,
                                )
                                .revalidate(witness, clock.now())
                                .await?
                                .require_allowed()?;
                            }
                            Ok(FinancePaymentsListHttpResponse {
                                data: rows,
                                context: context(current)?,
                            })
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
    fn company_wide_rejects_branch_and_department_scopes() {
        assert!(company_wide(false, false, WorkScopeKind::Holding));
        assert!(!company_wide(true, false, WorkScopeKind::Holding));
        assert!(!company_wide(false, true, WorkScopeKind::Holding));
        assert!(!company_wide(false, false, WorkScopeKind::Branch));
        assert!(!company_wide(false, false, WorkScopeKind::Department));
    }
}

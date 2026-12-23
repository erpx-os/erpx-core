//! DRAFT (r19-finance-f3a, lead run r19) — NOT merged code.
//!
//! Composition backend for `FinanceOpsWorkspaceHttpBackend`
//! (`finance_ops_workspace_http`, bank-match/collection/forecast/
//! consolidation GETs): session + Holding audience, Company
//! header, `finance.read`, per-method purchase gate (`finance.banking`
//! bank-match + forecast, `finance.receivables` collections,
//! `finance.advanced` consolidation), Holding scope + enforced
//! fact + write/approve echoes for consolidation, then owner
//! lock + read + purchase revalidate. Lead integrates into
//! `platform/composition/src/finance_workspace_reads.rs` (helpers
//! dedup there); PDA binds in `pda_snippets.rs`.

use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::downstream_reads::ReadFacts;
use erpx_finance_server::public::finance_ops_workspace::FinanceOpsReadFacts;
use erpx_finance_server::public::finance_ops_workspace_http::FinanceOpsWorkspaceHttpResponse;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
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

fn business(
    unavailable_code: &'static str,
    error: PgTransactionError<BusinessError>,
) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            unavailable_code,
            "The Finance workspace read is unavailable.",
        ),
    }
}

fn context(current: &AuthorizedWorkContext) -> Result<Value, BusinessError> {
    serde_json::to_value(crate::finance_journal_detail::rendered(current)?).map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_OPS_WORKSPACE_CONTEXT_INVALID",
            "The Finance operations workspace context is unavailable.",
        )
    })
}

fn holding_scope(current: &AuthorizedWorkContext) -> bool {
    let workspace = current.selection().workspace();
    workspace.branch_id.is_none()
        && workspace.department_id.is_none()
        && matches!(
            current.selection().assignment().scope_kind,
            WorkScopeKind::Holding
        )
}

#[derive(Clone, Copy)]
struct OpsWorkspaceSources;

impl HoldingWorkSourcePreparation for OpsWorkspaceSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::finance_ops_workspace::lock_finance_ops_workspace_sources(
                c,
            )
            .await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

pub struct FinanceOpsWorkspaceBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_ops_workspace_http::FinanceOpsWorkspaceHttpBackend
    for FinanceOpsWorkspaceBackend
{
    fn finance_bank_match_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_ops_workspace_http::FinanceOpsWorkspaceHttpRequest<'a>,
        query: erpx_finance_server::public::finance_ops_workspace_http::BankMatchWorkspaceQuery,
    ) -> erpx_finance_server::public::finance_ops_workspace_http::FinanceOpsWorkspaceHttpFuture<
        'a,
        FinanceOpsWorkspaceHttpResponse,
    > {
        Box::pin(async move {
            let erpx_finance_server::public::finance_ops_workspace_http::BankMatchWorkspaceQuery {
                bank_cursor,
                cash_cursor,
                group_cursor,
                chart,
                q,
                cash_query,
            } = query;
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
                        destination: "finance/bank-match-groups".into(),
                        api: true,
                    },
                    OpsWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let bank_cursor = bank_cursor.clone();
                        let cash_cursor = cash_cursor.clone();
                        let group_cursor = group_cursor.clone();
                        let chart = chart.clone();
                        let q = q.clone();
                        let cash_query = cash_query.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            let (read_facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    ReadFacts {
                                        has_permission: current
                                            .has_permission("finance.read"),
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
                                        capabilities: vec!["finance.banking".into()],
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
                            let facts = FinanceOpsReadFacts {
                                read: read_facts,
                                holding_scoped: holding_scope(current),
                                can_write: current.has_permission("finance.write"),
                                can_approve: current.has_permission("finance.approve"),
                                enforced: mode == PackageEnforcementMode::Enforced,
                            };
                            erpx_finance_server::public::finance_ops_workspace::lock_finance_ops_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_ops_workspace::read_finance_bank_match_workspace(
                                c,
                                company.as_str(),
                                bank_cursor.as_deref(),
                                cash_cursor.as_deref(),
                                group_cursor.as_deref(),
                                &chart,
                                &q,
                                &cash_query,
                                &facts,
                            )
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
                            Ok(FinanceOpsWorkspaceHttpResponse {
                                data: rows,
                                context: context(current)?,
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_OPS_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_collection_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_ops_workspace_http::FinanceOpsWorkspaceHttpRequest<'a>,
        as_of: Option<String>,
        today: String,
        invoice_cursor: Option<String>,
        case_cursor: Option<String>,
        q: Option<String>,
    ) -> erpx_finance_server::public::finance_ops_workspace_http::FinanceOpsWorkspaceHttpFuture<
        'a,
        FinanceOpsWorkspaceHttpResponse,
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
                        destination: "finance/collection-cases".into(),
                        api: true,
                    },
                    OpsWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let as_of = as_of.clone();
                        let today = today.clone();
                        let invoice_cursor = invoice_cursor.clone();
                        let case_cursor = case_cursor.clone();
                        let q = q.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            let (read_facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    ReadFacts {
                                        has_permission: current
                                            .has_permission("finance.read"),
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
                                        capabilities: vec!["finance.receivables".into()],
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
                            let facts = FinanceOpsReadFacts {
                                read: read_facts,
                                holding_scoped: holding_scope(current),
                                can_write: current.has_permission("finance.write"),
                                can_approve: current.has_permission("finance.approve"),
                                enforced: mode == PackageEnforcementMode::Enforced,
                            };
                            erpx_finance_server::public::finance_ops_workspace::lock_finance_ops_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_ops_workspace::read_finance_collection_workspace(
                                c,
                                company.as_str(),
                                as_of.as_deref(),
                                &today,
                                invoice_cursor.as_deref(),
                                case_cursor.as_deref(),
                                q.as_deref(),
                                &facts,
                            )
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
                            Ok(FinanceOpsWorkspaceHttpResponse {
                                data: rows,
                                context: context(current)?,
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_OPS_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_cash_forecast<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_ops_workspace_http::FinanceOpsWorkspaceHttpRequest<'a>,
        chart_id: String,
        as_of: Option<String>,
        today: String,
    ) -> erpx_finance_server::public::finance_ops_workspace_http::FinanceOpsWorkspaceHttpFuture<
        'a,
        FinanceOpsWorkspaceHttpResponse,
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
                        destination: "finance/cash-forecast".into(),
                        api: true,
                    },
                    OpsWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let chart_id = chart_id.clone();
                        let as_of = as_of.clone();
                        let today = today.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            let (read_facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    ReadFacts {
                                        has_permission: current
                                            .has_permission("finance.read"),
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
                                        capabilities: vec!["finance.banking".into()],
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
                            let facts = FinanceOpsReadFacts {
                                read: read_facts,
                                holding_scoped: holding_scope(current),
                                can_write: current.has_permission("finance.write"),
                                can_approve: current.has_permission("finance.approve"),
                                enforced: mode == PackageEnforcementMode::Enforced,
                            };
                            erpx_finance_server::public::finance_ops_workspace::lock_finance_ops_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_ops_workspace::read_finance_cash_forecast(
                                c,
                                company.as_str(),
                                &chart_id,
                                as_of.as_deref(),
                                &today,
                                &facts,
                            )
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
                            Ok(FinanceOpsWorkspaceHttpResponse {
                                data: rows,
                                context: context(current)?,
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_OPS_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_consolidation_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_ops_workspace_http::FinanceOpsWorkspaceHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_ops_workspace_http::FinanceOpsWorkspaceHttpFuture<
        'a,
        FinanceOpsWorkspaceHttpResponse,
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
                        destination: "finance/consolidation-runs".into(),
                        api: true,
                    },
                    OpsWorkspaceSources,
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
                            let (read_facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    ReadFacts {
                                        has_permission: current
                                            .has_permission("finance.read"),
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
                                        capabilities: vec!["finance.advanced".into()],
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
                            let facts = FinanceOpsReadFacts {
                                read: read_facts,
                                holding_scoped: holding_scope(current),
                                can_write: current.has_permission("finance.write"),
                                can_approve: current.has_permission("finance.approve"),
                                enforced: mode == PackageEnforcementMode::Enforced,
                            };
                            erpx_finance_server::public::finance_ops_workspace::lock_finance_ops_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_ops_workspace::read_finance_consolidation_workspace(
                                c,
                                holding.as_str(),
                                &facts,
                            )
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
                            Ok(FinanceOpsWorkspaceHttpResponse {
                                data: rows,
                                context: context(current)?,
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_OPS_WORKSPACE_UNAVAILABLE", e))
        })
    }
}

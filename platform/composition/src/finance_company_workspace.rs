//! DRAFT (r19-finance-f3a, lead run r19) — NOT merged code.
//!
//! Composition backend for `FinanceCompanyWorkspaceHttpBackend`
//! (`finance_company_workspace_http`, planning/budget/reporting/
//! statement-detail/asset GETs): session + Holding audience,
//! Company header, `finance.read`, `finance.accounting` purchase
//! gate (asset methods: any of accounting / asset-recognition /
//! asset-disposal), Company scope for reporting/statement-detail,
//! then owner lock + read + purchase revalidate (token-only for
//! the any-of asset inspections). Planning passes `None` for the
//! Company Money configured scale — see REPORT adaptation.
//! Lead integrates into `platform/composition/src/finance_workspace_reads.rs`
//! (helpers dedup there); PDA binds in `pda_snippets.rs`.

use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::downstream_reads::ReadFacts;
use erpx_finance_server::public::finance_company_workspace::FinanceCompanyReadFacts;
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

fn company_scope(current: &AuthorizedWorkContext) -> bool {
    let workspace = current.selection().workspace();
    workspace.branch_id.is_none() && workspace.department_id.is_none()
}

#[derive(Clone, Copy)]
struct CompanyWorkspaceSources;

impl HoldingWorkSourcePreparation for CompanyWorkspaceSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::finance_company_workspace::lock_finance_company_workspace_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

pub struct FinanceCompanyWorkspaceBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpBackend
    for FinanceCompanyWorkspaceBackend
{
    fn finance_planning_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpRequest<'a>,
        chart_id: String,
    ) -> erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpFuture<'a, Value>{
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
                        destination: "finance/planning".into(),
                        api: true,
                    },
                    CompanyWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let chart_id = chart_id.clone();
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
                            let asset_purchased = read_facts.purchased;
                            let facts = FinanceCompanyReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(&current),
                                asset_purchased: asset_purchased,
                            };
                            erpx_finance_server::public::finance_company_workspace::lock_finance_company_workspace_sources(c).await?;
                            // The planning reader takes the Company Money
                            // transport scale for the book currency; no
                            // currency-specific composition source exists
                            // yet, so None selects the fixed ISO scale.
                            let rows = erpx_finance_server::public::finance_company_workspace::read_finance_planning_workspace(
                                c,
                                company.as_str(),
                                &chart_id,
                                None,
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
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_COMPANY_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_budget_actuals<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpRequest<'a>,
        id: String,
    ) -> erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpFuture<'a, Value>{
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
                        destination: "finance/budget-revisions".into(),
                        api: true,
                    },
                    CompanyWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let id = id.clone();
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
                            let asset_purchased = read_facts.purchased;
                            let facts = FinanceCompanyReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(&current),
                                asset_purchased: asset_purchased,
                            };
                            erpx_finance_server::public::finance_company_workspace::lock_finance_company_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_company_workspace::read_finance_budget_actuals(
                                c,
                                company.as_str(),
                                &id,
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
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_COMPANY_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_reporting_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpRequest<'a>,
        chart_id: String,
    ) -> erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpFuture<'a, Value>{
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
                        destination: "finance/statement-packages".into(),
                        api: true,
                    },
                    CompanyWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let chart_id = chart_id.clone();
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
                            let asset_purchased = read_facts.purchased;
                            let facts = FinanceCompanyReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(&current),
                                asset_purchased: asset_purchased,
                            };
                            erpx_finance_server::public::finance_company_workspace::lock_finance_company_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_company_workspace::read_finance_reporting_workspace(
                                c,
                                company.as_str(),
                                &chart_id,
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
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_COMPANY_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_statement_package_detail<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpRequest<'a>,
        id: String,
    ) -> erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpFuture<'a, Value>{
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
                        destination: "finance/statement-packages".into(),
                        api: true,
                    },
                    CompanyWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let id = id.clone();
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
                            let asset_purchased = read_facts.purchased;
                            let facts = FinanceCompanyReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(&current),
                                asset_purchased: asset_purchased,
                            };
                            erpx_finance_server::public::finance_company_workspace::lock_finance_company_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_company_workspace::read_finance_statement_package_detail(
                                c,
                                company.as_str(),
                                &id,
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
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_COMPANY_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_asset_page<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpFuture<'a, Value>{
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
                        destination: "finance/assets".into(),
                        api: true,
                    },
                    CompanyWorkspaceSources,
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
                            let (read_facts, any_purchased, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    ReadFacts {
                                        has_permission: current
                                            .has_permission("finance.read"),
                                        purchased: false,
                                        enforcement_disabled: true,
                                    },
                                    false,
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
                                        capabilities: vec!["finance.accounting".into(), "finance.asset-recognition".into(), "finance.asset-disposal".into()],
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.witness.clone();
                                let any_purchased =
                                    inspection.access.iter().any(|a| a.allowed_by_mode);
                                let first_purchased = inspection
                                    .access
                                    .first()
                                    .is_some_and(|a| a.allowed_by_mode);
                                (
                                    ReadFacts {
                                        has_permission: current
                                            .has_permission("finance.read"),
                                        purchased: first_purchased,
                                        enforcement_disabled: false,
                                    },
                                    any_purchased,
                                    Some(witness),
                                )
                            };
                            let facts = FinanceCompanyReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(&current),
                                asset_purchased: any_purchased,
                            };
                            erpx_finance_server::public::finance_company_workspace::lock_finance_company_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_company_workspace::read_finance_asset_page(
                                c,
                                company.as_str(),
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
                                .await?;
                            }
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_COMPANY_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_asset_detail<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpRequest<'a>,
        id: String,
    ) -> erpx_finance_server::public::finance_company_workspace_http::FinanceCompanyWorkspaceHttpFuture<'a, Value>{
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
                        destination: "finance/assets".into(),
                        api: true,
                    },
                    CompanyWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let id = id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            let (read_facts, any_purchased, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    ReadFacts {
                                        has_permission: current
                                            .has_permission("finance.read"),
                                        purchased: false,
                                        enforcement_disabled: true,
                                    },
                                    false,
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
                                        capabilities: vec!["finance.accounting".into(), "finance.asset-recognition".into(), "finance.asset-disposal".into()],
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.witness.clone();
                                let any_purchased =
                                    inspection.access.iter().any(|a| a.allowed_by_mode);
                                let first_purchased = inspection
                                    .access
                                    .first()
                                    .is_some_and(|a| a.allowed_by_mode);
                                (
                                    ReadFacts {
                                        has_permission: current
                                            .has_permission("finance.read"),
                                        purchased: first_purchased,
                                        enforcement_disabled: false,
                                    },
                                    any_purchased,
                                    Some(witness),
                                )
                            };
                            let facts = FinanceCompanyReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(&current),
                                asset_purchased: any_purchased,
                            };
                            erpx_finance_server::public::finance_company_workspace::lock_finance_company_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_company_workspace::read_finance_asset_detail(
                                c,
                                company.as_str(),
                                &id,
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
                                .await?;
                            }
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_COMPANY_WORKSPACE_UNAVAILABLE", e))
        })
    }
}

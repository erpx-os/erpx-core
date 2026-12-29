//! Native Finance workspace-read composition backends (U30 batch A).
//!
//! Five GET workspace readers (due-drafts, instruments, asset-policies,
//! book-adjustments, business-contracts) sharing the payments-list shape:
//! Account session + Holding audience, Company from the gateway context
//! header, `finance.read` plus the purchased-read gate rechecked inside
//! the Holding unit, then the owner lock + read on that unit.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::downstream_reads::ReadFacts;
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

fn holding_scope(current: &AuthorizedWorkContext) -> bool {
    let workspace = current.selection().workspace();
    workspace.branch_id.is_none()
        && workspace.department_id.is_none()
        && matches!(
            current.selection().assignment().scope_kind,
            WorkScopeKind::Holding
        )
}

fn asset_context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    serde_json::json!({
        "companyId": selected.workspace().company_id.as_str(),
        "userId": current.user_id().as_str(),
        "role": selected.assignment().role,
        "permissions": current.command_iam_metadata().permissions,
    })
}

macro_rules! workspace_sources {
    ($name:ident, $lock:path) => {
        #[derive(Clone, Copy)]
        struct $name;
        impl HoldingWorkSourcePreparation for $name {
            fn prepare<'c>(
                &'c self,
                c: &'c mut PgConnection,
            ) -> PgWorkFuture<'c, (), BusinessError> {
                Box::pin(async move {
                    $lock(c).await?;
                    lock_commercial_authority_sources(c).await
                })
            }
        }
    };
}

workspace_sources!(
    DueWorkspaceSources,
    erpx_finance_server::public::finance_due_workspace::lock_finance_due_workspace_sources
);
workspace_sources!(
    InstrumentWorkspaceSources,
    erpx_finance_server::public::finance_instrument_workspace::lock_finance_instrument_workspace_sources
);
workspace_sources!(
    AssetPolicyWorkspaceSources,
    erpx_finance_server::public::finance_asset_policy_workspace::lock_finance_asset_policy_workspace_sources
);
workspace_sources!(
    BookAdjustmentWorkspaceSources,
    erpx_finance_server::public::finance_book_adjustment_workspace::lock_finance_book_adjustment_workspace_sources
);
workspace_sources!(
    BusinessContractWorkspaceSources,
    erpx_finance_server::public::finance_business_contract_workspace::lock_finance_business_contract_workspace_sources
);

macro_rules! workspace_backend {
    (
        $backend:ident, $sources:ident, $trait:path, $request:ty, $future:ty,
        $method:ident, $destination:literal, $capability:literal,
        $lock:path, $read:path, $ret:ty, $unavailable:literal
    ) => {
        pub struct $backend {
            pub policy: Arc<AccountPolicy>,
            pub scopes: Arc<dyn BusinessScopeSlugs>,
            pub authorizer: Arc<HoldingWorkAuthorizer>,
            pub holding: HoldingId,
            pub catalogue: Arc<CommercialCatalogue>,
            pub clock: Arc<dyn Clock + Send + Sync>,
            pub purchase_mode: PackageEnforcementMode,
        }

        impl $trait for $backend {
            fn $method<'a>(&'a self, request: $request) -> $future {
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
                                destination: $destination.into(),
                                api: true,
                            },
                            $sources,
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
                                    let (facts, witness) = if mode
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
                                                capabilities: vec![$capability.into()],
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
                                    $lock(c).await?;
                                    let rows = $read(c, company.as_str(), &facts).await?;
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
                        .map_err(|e| business($unavailable, e))
                })
            }
        }
    };
}

workspace_backend!(
    FinanceInstrumentWorkspaceBackend,
    InstrumentWorkspaceSources,
    erpx_finance_server::public::finance_instrument_workspace_http::FinanceInstrumentWorkspaceHttpBackend,
    erpx_finance_server::public::finance_instrument_workspace_http::FinanceInstrumentWorkspaceHttpRequest<'a>,
    erpx_finance_server::public::finance_instrument_workspace_http::FinanceInstrumentWorkspaceHttpFuture<'a, Value>,
    instrument_workspace,
    "finance/instruments",
    "finance.advanced",
    erpx_finance_server::public::finance_instrument_workspace::lock_finance_instrument_workspace_sources,
    erpx_finance_server::public::finance_instrument_workspace::read_finance_instrument_workspace,
    Value,
    "FINANCE_INSTRUMENT_WORKSPACE_UNAVAILABLE"
);

pub struct FinanceAssetPolicyWorkspaceBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_asset_policy_workspace_http::FinanceAssetPolicyWorkspaceHttpBackend
    for FinanceAssetPolicyWorkspaceBackend
{
    fn asset_policy_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_asset_policy_workspace_http::FinanceAssetPolicyWorkspaceHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_policy_workspace_http::FinanceAssetPolicyWorkspaceHttpFuture<
        'a,
        erpx_finance_server::public::finance_asset_policy_workspace_http::FinanceAssetPolicyWorkspaceHttpResponse,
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
                        destination: "finance/asset-policies".into(),
                        api: true,
                    },
                    AssetPolicyWorkspaceSources,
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
                            erpx_finance_server::public::finance_asset_policy_workspace::lock_finance_asset_policy_workspace_sources(c)
                                .await?;
                            let rows = erpx_finance_server::public::finance_asset_policy_workspace::read_finance_asset_policy_workspace(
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
                                .await?
                                .require_allowed()?;
                            }
                            Ok(erpx_finance_server::public::finance_asset_policy_workspace_http::FinanceAssetPolicyWorkspaceHttpResponse {
                                data: rows,
                                context: asset_context(current),
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_ASSET_POLICY_WORKSPACE_UNAVAILABLE", e))
        })
    }
}

workspace_backend!(
    FinanceBookAdjustmentWorkspaceBackend,
    BookAdjustmentWorkspaceSources,
    erpx_finance_server::public::finance_book_adjustment_workspace_http::FinanceBookAdjustmentWorkspaceHttpBackend,
    erpx_finance_server::public::finance_book_adjustment_workspace_http::FinanceBookAdjustmentWorkspaceHttpRequest<'a>,
    erpx_finance_server::public::finance_book_adjustment_workspace_http::FinanceBookAdjustmentWorkspaceHttpFuture<'a, Vec<Value>>,
    book_adjustment_workspace,
    "finance/book-adjustments",
    "finance.advanced",
    erpx_finance_server::public::finance_book_adjustment_workspace::lock_finance_book_adjustment_workspace_sources,
    erpx_finance_server::public::finance_book_adjustment_workspace::read_finance_book_adjustment_workspace,
    Vec<Value>,
    "FINANCE_BOOK_ADJUSTMENT_WORKSPACE_UNAVAILABLE"
);

pub struct FinanceBusinessContractWorkspaceBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_business_contract_workspace_http::FinanceBusinessContractWorkspaceHttpBackend
    for FinanceBusinessContractWorkspaceBackend
{
    fn business_contract_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_business_contract_workspace_http::FinanceBusinessContractWorkspaceHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_business_contract_workspace_http::FinanceBusinessContractWorkspaceHttpFuture<
        'a,
        erpx_finance_server::public::finance_business_contract_workspace_http::FinanceBusinessContractWorkspaceHttpResponse,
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
                        destination: "finance/business-contracts".into(),
                        api: true,
                    },
                    BusinessContractWorkspaceSources,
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
                            erpx_finance_server::public::finance_business_contract_workspace::lock_finance_business_contract_workspace_sources(c)
                                .await?;
                            let rows = erpx_finance_server::public::finance_business_contract_workspace::read_finance_business_contract_workspace(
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
                                .await?
                                .require_allowed()?;
                            }
                            Ok(erpx_finance_server::public::finance_business_contract_workspace_http::FinanceBusinessContractWorkspaceHttpResponse {
                                data: rows,
                                context: asset_context(current),
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_BUSINESS_CONTRACT_WORKSPACE_UNAVAILABLE", e))
        })
    }
}

pub struct FinanceDueWorkspaceBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_due_workspace_http::FinanceDueWorkspaceHttpBackend
    for FinanceDueWorkspaceBackend
{
    fn finance_due_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_due_workspace_http::FinanceDueWorkspaceHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_due_workspace_http::FinanceDueWorkspaceHttpFuture<
        'a,
        Vec<Value>,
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
                        destination: "finance/due-drafts".into(),
                        api: true,
                    },
                    DueWorkspaceSources,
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
                            let due_holding_scope = holding_scope(current);
                            let enforced = mode == PackageEnforcementMode::Enforced;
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
                            erpx_finance_server::public::finance_due_workspace::lock_finance_due_workspace_sources(c)
                                .await?;
                            let rows =
                                erpx_finance_server::public::finance_due_workspace::read_finance_due_workspace(
                                    c,
                                    company.as_str(),
                                    &facts,
                                    due_holding_scope,
                                    enforced,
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
                .map_err(|e| business("FINANCE_DUE_WORKSPACE_UNAVAILABLE", e))
        })
    }
}

workspace_sources!(
    CompanyToolsListSources,
    erpx_finance_server::public::company_tools_list::lock_company_tools_list_sources
);
workspace_sources!(
    BookWorkspaceSources,
    erpx_finance_server::public::finance_book_workspace::lock_finance_book_workspace_sources
);
workspace_sources!(
    AccountingProfilesListSources,
    erpx_finance_server::public::accounting_profiles_list::lock_accounting_profiles_list_sources
);
workspace_sources!(
    FinancialEventsSources,
    erpx_finance_server::public::accounting_profiles_list::lock_financial_events_sources
);
workspace_sources!(
    EngineWorkspaceSources,
    erpx_finance_server::public::finance_engine_workspace::lock_finance_engine_workspace_sources
);

workspace_backend!(
    FinanceCompanyToolsListBackend,
    CompanyToolsListSources,
    erpx_finance_server::public::company_tools_list_http::FinanceCompanyToolsListHttpBackend,
    erpx_finance_server::public::company_tools_list_http::FinanceCompanyToolsListHttpRequest<'a>,
    erpx_finance_server::public::company_tools_list_http::FinanceCompanyToolsListHttpFuture<
        'a,
        Vec<Value>,
    >,
    company_tools_list,
    "finance/company-tools",
    "finance.accounting",
    erpx_finance_server::public::company_tools_list::lock_company_tools_list_sources,
    erpx_finance_server::public::company_tools_list::read_company_tools_list,
    Vec<Value>,
    "FINANCE_COMPANY_TOOLS_LIST_UNAVAILABLE"
);

workspace_backend!(
    FinanceBookWorkspaceBackend,
    BookWorkspaceSources,
    erpx_finance_server::public::finance_book_workspace_http::FinanceBookWorkspaceHttpBackend,
    erpx_finance_server::public::finance_book_workspace_http::FinanceBookWorkspaceHttpRequest<'a>,
    erpx_finance_server::public::finance_book_workspace_http::FinanceBookWorkspaceHttpFuture<
        'a,
        Value,
    >,
    finance_book_workspace,
    "finance/book-mappings",
    "finance.accounting",
    erpx_finance_server::public::finance_book_workspace::lock_finance_book_workspace_sources,
    erpx_finance_server::public::finance_book_workspace::read_finance_book_workspace,
    Value,
    "FINANCE_BOOK_WORKSPACE_UNAVAILABLE"
);

workspace_backend!(
    FinanceAccountingProfilesListBackend,
    AccountingProfilesListSources,
    erpx_finance_server::public::accounting_profiles_list_http::FinanceAccountingProfilesListHttpBackend,
    erpx_finance_server::public::accounting_profiles_list_http::FinanceAccountingProfilesListHttpRequest<'a>,
    erpx_finance_server::public::accounting_profiles_list_http::FinanceAccountingProfilesListHttpFuture<'a, Vec<Value>>,
    accounting_profiles_list,
    "finance/accounting-profiles",
    "finance.accounting",
    erpx_finance_server::public::accounting_profiles_list::lock_accounting_profiles_list_sources,
    erpx_finance_server::public::accounting_profiles_list::read_accounting_profiles_list,
    Vec<Value>,
    "FINANCE_ACCOUNTING_PROFILES_LIST_UNAVAILABLE"
);

workspace_backend!(
    FinanceEngineWorkspaceBackend,
    EngineWorkspaceSources,
    erpx_finance_server::public::finance_engine_workspace_http::FinanceEngineWorkspaceHttpBackend,
    erpx_finance_server::public::finance_engine_workspace_http::FinanceEngineWorkspaceHttpRequest<
        'a,
    >,
    erpx_finance_server::public::finance_engine_workspace_http::FinanceEngineWorkspaceHttpFuture<
        'a,
        Value,
    >,
    finance_engine_workspace,
    "finance/engines",
    "finance.advanced",
    erpx_finance_server::public::finance_engine_workspace::lock_finance_engine_workspace_sources,
    erpx_finance_server::public::finance_engine_workspace::read_finance_engine_workspace,
    Value,
    "FINANCE_ENGINE_WORKSPACE_UNAVAILABLE"
);

pub struct FinanceFinancialEventsBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::financial_events_http::FinanceFinancialEventsHttpBackend
    for FinanceFinancialEventsBackend
{
    fn financial_events<'a>(
        &'a self,
        request: erpx_finance_server::public::financial_events_http::FinanceFinancialEventsHttpRequest<'a>,
    ) -> erpx_finance_server::public::financial_events_http::FinanceFinancialEventsHttpFuture<
        'a,
        Vec<Value>,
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
            let chart_id = request.chart_id.to_owned();
            let start_date = request.start_date.map(str::to_owned);
            let end_date = request.end_date.map(str::to_owned);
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
                        destination: "finance/financial-events".into(),
                        api: true,
                    },
                    FinancialEventsSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let chart_id = chart_id.clone();
                        let start_date = start_date.clone();
                        let end_date = end_date.clone();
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
                            erpx_finance_server::public::accounting_profiles_list::lock_financial_events_sources(c)
                                .await?;
                            let rows =
                                erpx_finance_server::public::accounting_profiles_list::read_financial_events(
                                    c,
                                    company.as_str(),
                                    &chart_id,
                                    start_date.as_deref(),
                                    end_date.as_deref(),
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
                .map_err(|e| business("FINANCE_FINANCIAL_EVENTS_UNAVAILABLE", e))
        })
    }
}

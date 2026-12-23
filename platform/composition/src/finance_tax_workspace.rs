//! DRAFT (r19-finance-f3a, lead run r19) — NOT merged code.
//!
//! Composition backend for `FinanceTaxWorkspaceHttpBackend`
//! (`finance_tax_workspace_http`, tax-identity/withholding/Thai/
//! register/entry/VAT GETs): session + Holding audience, Company
//! header, `finance.read`, `finance.tax` purchase gate (tax
//! identities: shared-configuration reference read, any Finance
//! reference capability), Company tax authority for identity/
//! withholding/Thai-detail, Files signature workspace via the
//! injected `TaxSignatureRead` port, then owner lock + read +
//! purchase revalidate (token-only for the reference inspection).
//! Lead integrates into `platform/composition/src/finance_workspace_reads.rs`
//! (helpers dedup there); PDA binds in `pda_snippets.rs`.

use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::downstream_reads::ReadFacts;
use erpx_finance_server::public::finance_tax_workspace::FinanceTaxReadFacts;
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

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "companyId": workspace.company_id.as_str(),
        "userId": current.user_id().as_str(),
        "role": assignment.role,
        "permissions": current.command_iam_metadata().permissions,
    })
}

fn signature_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_TAX_WORKSPACE_UNAVAILABLE",
        "The Finance tax workspace is unavailable.",
    )
}

/// Retained TypeScript `financeReferenceCapabilities()` (purchase-boundary):
/// accounting first, then every `finance.*` capability included by any
/// catalogue definition, in catalogue order, deduplicated. Copied from
/// `finance_journal_detail.rs`; dedup at integration.
fn finance_reference_capabilities(catalogue: &CommercialCatalogue) -> Vec<String> {
    let mut capabilities = vec!["finance.accounting".to_owned()];
    for definition in catalogue.definitions() {
        for capability in &definition.included_capabilities {
            if capability.starts_with("finance.") && !capabilities.contains(capability) {
                capabilities.push(capability.clone());
            }
        }
    }
    capabilities
}

#[derive(Clone, Copy)]
struct TaxWorkspaceSources;

impl HoldingWorkSourcePreparation for TaxWorkspaceSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::finance_tax_workspace::lock_finance_tax_workspace_sources(
                c,
            )
            .await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

pub struct FinanceTaxWorkspaceBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
    pub signatures: Arc<dyn erpx_files_server::public::native_lane_21::TaxSignatureRead>,
}

impl erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpBackend
    for FinanceTaxWorkspaceBackend
{
    fn finance_tax_identity_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpFuture<
        'a,
        erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse,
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
            let signatures_port = self.signatures.clone();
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
                        destination: "finance/tax-identities".into(),
                        api: true,
                    },
                    TaxWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let signatures_port = signatures_port.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            let (read_facts, _any_purchased, witness) = if mode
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
                                        capabilities: finance_reference_capabilities(&catalogue),
                                        purpose: CapabilityPurpose::History,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.witness.clone();
                                let any_purchased =
                                    inspection.access.iter().any(|a| a.allowed_by_mode);
                                let _first_purchased = inspection
                                    .access
                                    .first()
                                    .is_some_and(|a| a.allowed_by_mode);
                                (
                                    ReadFacts {
                                        has_permission: current
                                            .has_permission("finance.read"),
                                        purchased: any_purchased,
                                        enforcement_disabled: false,
                                    },
                                    any_purchased,
                                    Some(witness),
                                )
                            };
                            let facts = FinanceTaxReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(current),
                            };
                            erpx_finance_server::public::finance_tax_workspace::lock_finance_tax_workspace_sources(c).await?;
                            let signature_request =
                                erpx_files_server::public::native_lane_21::TaxSignatureRequest {
                                    kind: "workspace".to_owned(),
                                    id: None,
                                    link_id: None,
                                };
                            let signatures = match signatures_port
                                .read(
                                    company.as_str(),
                                    erpx_files_server::public::native_lane_21::TaxSignatureReadKind::Workspace,
                                    &signature_request,
                                )
                                .await
                                .map_err(PgTransactionError::Business)?
                            {
                                erpx_files_server::public::native_lane_21::TaxSignatureFacts::Workspace { rows } => serde_json::to_value(rows)
                                    .map_err(|_| PgTransactionError::Business(signature_unavailable()))?,
                                _ => return Err(signature_unavailable().into()),
                            };
                            let rows = erpx_finance_server::public::finance_tax_workspace::read_finance_tax_identity_workspace(
                                c,
                                company.as_str(),
                                &facts,
                                signatures,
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
                            Ok(erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse {
                                data: rows,
                                context: context(current),
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_TAX_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_withholding_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpRequest<'a>,
        payment_id: Option<String>,
    ) -> erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpFuture<
        'a,
        erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse,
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
                        destination: "finance/withholding".into(),
                        api: true,
                    },
                    TaxWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let payment_id = payment_id.clone();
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
                                        capabilities: vec!["finance.tax".into()],
                                        purpose: CapabilityPurpose::History,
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
                            let facts = FinanceTaxReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(current),
                            };
                            erpx_finance_server::public::finance_tax_workspace::lock_finance_tax_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_tax_workspace::read_finance_withholding_workspace(
                                c,
                                company.as_str(),
                                payment_id.as_deref(),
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
                            Ok(erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse {
                                data: rows,
                                context: context(current),
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_TAX_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_thai_document_detail<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpRequest<'a>,
        id: String,
    ) -> erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpFuture<
        'a,
        erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse,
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
                        destination: "finance/thai-documents".into(),
                        api: true,
                    },
                    TaxWorkspaceSources,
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
                                        capabilities: vec!["finance.tax".into()],
                                        purpose: CapabilityPurpose::History,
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
                            let facts = FinanceTaxReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(current),
                            };
                            erpx_finance_server::public::finance_tax_workspace::lock_finance_tax_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_tax_workspace::read_finance_thai_document_detail(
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
                            Ok(erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse {
                                data: rows,
                                context: context(current),
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_TAX_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_tax_register_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpRequest<'a>,
        chart_id: Option<String>,
        filing_month: Option<String>,
        current_month: String,
    ) -> erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpFuture<
        'a,
        erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse,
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
                        destination: "finance/tax-register".into(),
                        api: true,
                    },
                    TaxWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let chart_id = chart_id.clone();
                        let filing_month = filing_month.clone();
                        let current_month = current_month.clone();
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
                                        capabilities: vec!["finance.tax".into()],
                                        purpose: CapabilityPurpose::History,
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
                            let facts = FinanceTaxReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(current),
                            };
                            erpx_finance_server::public::finance_tax_workspace::lock_finance_tax_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_tax_workspace::read_finance_tax_register_workspace(
                                c,
                                company.as_str(),
                                chart_id.as_deref(),
                                filing_month.as_deref(),
                                &current_month,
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
                            Ok(erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse {
                                data: rows,
                                context: context(current),
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_TAX_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_tax_entry_detail<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpRequest<'a>,
        id: String,
    ) -> erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpFuture<
        'a,
        erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse,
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
                        destination: "finance/tax-entries".into(),
                        api: true,
                    },
                    TaxWorkspaceSources,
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
                                        capabilities: vec!["finance.tax".into()],
                                        purpose: CapabilityPurpose::History,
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
                            let facts = FinanceTaxReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(current),
                            };
                            erpx_finance_server::public::finance_tax_workspace::lock_finance_tax_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_tax_workspace::read_finance_tax_entry_detail(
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
                            Ok(erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse {
                                data: rows,
                                context: context(current),
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_TAX_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_vat_correction_detail<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpRequest<'a>,
        id: String,
    ) -> erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpFuture<
        'a,
        erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse,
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
                        destination: "finance/vat-corrections".into(),
                        api: true,
                    },
                    TaxWorkspaceSources,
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
                                        capabilities: vec!["finance.tax".into()],
                                        purpose: CapabilityPurpose::History,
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
                            let facts = FinanceTaxReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(current),
                            };
                            erpx_finance_server::public::finance_tax_workspace::lock_finance_tax_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_tax_workspace::read_finance_vat_correction_detail(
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
                            Ok(erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse {
                                data: rows,
                                context: context(current),
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_TAX_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_vat_package_detail<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpRequest<'a>,
        id: String,
    ) -> erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpFuture<
        'a,
        erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse,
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
                        destination: "finance/vat-packages".into(),
                        api: true,
                    },
                    TaxWorkspaceSources,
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
                                        capabilities: vec!["finance.tax".into()],
                                        purpose: CapabilityPurpose::History,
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
                            let facts = FinanceTaxReadFacts {
                                read: read_facts,
                                company_scoped: company_scope(current),
                            };
                            erpx_finance_server::public::finance_tax_workspace::lock_finance_tax_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_tax_workspace::read_finance_vat_package_detail(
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
                            Ok(erpx_finance_server::public::finance_tax_workspace_http::FinanceTaxWorkspaceHttpResponse {
                                data: rows,
                                context: context(current),
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_TAX_WORKSPACE_UNAVAILABLE", e))
        })
    }
}

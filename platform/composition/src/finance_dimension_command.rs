//! Native Finance dimension-create composition backend.
//!
//! Payments-shaped backend for `POST .../finance/dimensions`,
//! mirroring `FinanceBookWorkspaceBackend` in
//! `finance_workspace_reads.rs` for session/audience/Company/unit
//! handling, with the shared-configuration purchase gate from
//! `finance_journal_detail.rs` (`require_configuration_purchase`):
//! the TS command runs under `withFinanceConfigurationCommand`,
//! so any granted Finance reference capability (accounting first,
//! then every included `finance.*` capability in catalogue order)
//! at new-work purpose authorizes the create, else the first
//! history-granted capability is selected and its new-work denial
//! surfaces. Disabled/Shadow modes never deny.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::dimension_create::{
    FinanceDimensionCreateActor, FinanceDimensionCreateFacts, create_dimension,
    lock_dimension_create_sources,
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
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, HoldingId};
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

fn business_dimension(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_DIMENSION_CREATE_UNAVAILABLE",
            "The dimension create is unavailable.",
        ),
    }
}

/// Retained TypeScript `financeReferenceCapabilities()`
/// (purchase-boundary): accounting first, then every `finance.*`
/// capability included by any catalogue definition, in catalogue
/// order, deduplicated. Order decides which capability's denial
/// surfaces, so it is load-bearing (copied from
/// `finance_journal_detail.rs`).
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
struct DimensionCreateSources;

impl HoldingWorkSourcePreparation for DimensionCreateSources {
    fn prepare<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_dimension_create_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

/// Organization-id actor for the owner fingerprint. The TS
/// authority/iam facts stay unset: no synchronous composition
/// accessor exposes the TS WorkContext projections, so Rust-written
/// receipts are self-consistent while a TS-minted key replayed here
/// fails closed as an idempotency conflict (lead probe decides
/// whether byte parity is required before pinning).
fn dimension_actor(current: &AuthorizedWorkContext) -> FinanceDimensionCreateActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    FinanceDimensionCreateActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        authority: None,
        iam: None,
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace.branch_id.as_ref().map(|id| id.as_str().to_owned()),
        department_id: workspace.department_id.as_ref().map(|id| id.as_str().to_owned()),
    }
}

pub struct FinanceDimensionCreateBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::dimension_create_http::FinanceDimensionCreateHttpBackend
    for FinanceDimensionCreateBackend
{
    fn create_dimension<'a>(
        &'a self,
        request: erpx_finance_server::public::dimension_create_http::FinanceDimensionCreateHttpRequest<'a>,
    ) -> erpx_finance_server::public::dimension_create_http::FinanceDimensionCreateHttpFuture<
        'a,
        erpx_finance_server::public::dimension_create::DimensionCreateResult,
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
            let command_key = request.key.clone();
            let input = request.input.clone();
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
                            mutation: true,
                        })
                    },
                    WorkAuthorizationRequest {
                        permission: "finance.write".into(),
                        module: Some("finance".into()),
                        destination: "finance/dimensions".into(),
                        api: true,
                    },
                    DimensionCreateSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.write")?;
                            // Shared-configuration gate (mirrors
                            // `finance_journal_detail.rs`): only
                            // Enforced denies. The selected
                            // capability is the first reference
                            // capability GRANTED at new-work, else
                            // the first GRANTED for history, else
                            // accounting; its new-work denial
                            // surfaces with the commercial code.
                            let (facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceDimensionCreateFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        purchased: false,
                                        enforcement_disabled: true,
                                    },
                                    None,
                                )
                            } else if mode != PackageEnforcementMode::Enforced {
                                (
                                    FinanceDimensionCreateFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        purchased: true,
                                        enforcement_disabled: false,
                                    },
                                    None,
                                )
                            } else {
                                let candidates = finance_reference_capabilities(&catalogue);
                                let mut selected: Option<String> = None;
                                for check_purpose in [
                                    CapabilityPurpose::NewWork,
                                    CapabilityPurpose::History,
                                ] {
                                    for capability in &candidates {
                                        let inspection = PgCompanyPurchaseReader::new(
                                            holding.clone(),
                                            company.clone(),
                                            &mut *c,
                                            &catalogue,
                                        )
                                        .inspect(
                                            &PurchaseRequest {
                                                capabilities: vec![capability.clone()],
                                                purpose: check_purpose,
                                                mode: PackageEnforcementMode::Enforced,
                                            },
                                            clock.now(),
                                        )
                                        .await?;
                                        if inspection
                                            .access
                                            .iter()
                                            .any(|access| access.decision.allowed)
                                        {
                                            selected = Some(capability.clone());
                                            break;
                                        }
                                    }
                                    if selected.is_some()
                                        || check_purpose == CapabilityPurpose::History
                                    {
                                        break;
                                    }
                                }
                                let capability = selected
                                    .unwrap_or_else(|| "finance.accounting".to_owned());
                                let inspection = PgCompanyPurchaseReader::new(
                                    holding.clone(),
                                    company.clone(),
                                    &mut *c,
                                    &catalogue,
                                )
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: vec![capability],
                                        purpose: CapabilityPurpose::NewWork,
                                        mode: PackageEnforcementMode::Enforced,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                inspection.require_allowed()?;
                                let purchased = inspection
                                    .access
                                    .iter()
                                    .all(|a| a.allowed_by_mode);
                                let facts = FinanceDimensionCreateFacts {
                                    has_write_permission: current
                                        .has_permission("finance.write"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(inspection.witness))
                            };
                            lock_dimension_create_sources(c).await?;
                            let actor = dimension_actor(&current);
                            let result = create_dimension(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &input,
                                clock.now().get(),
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
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_dimension)
        })
    }
}

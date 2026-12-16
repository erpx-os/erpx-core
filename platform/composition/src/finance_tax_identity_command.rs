//! DRAFT r19 (not merged): composition backend for `finance_tax_identity_command_http`.
//!
//! Lead integration: copy to `platform/composition/src/finance_tax_identity_command.rs`, declare
//! the module, and wire PDA per `PDA_SNIPPETS.md` in this lane.
//! Shape mirrors the surviving command backends
//! (`finance_instrument_command.rs` / `finance_book_rule_command.rs`,
//! with the `finance_due_draft_schedule_command.rs` fresh-actor check
//! and the `finance_workspace_reads.rs` purchase-witness pattern):
//! Account session + Holding audience from the inbound request
//! headers (the trait requests carry no token field; `headers` is the
//! token carrier, parsed by `parse_inbound_account_request` into a
//! proof), Company from the `x-erpx-context-company` gateway header,
//! permission + fresh-actor recheck + purchase witness
//! (`inspect(...).require_allowed()?.clone()`, revalidated after the
//! owner command) inside the serializable Holding unit, owner lock
//! sources prepared before the unit and re-acquired inside it, then
//! the owner command on that unit.
//!
//! Idempotency-Key: the owner router already validated the unique
//! `idempotency-key` header into `request.key: &CommandKey`
//! (`CommandKey::new`, 8..=180 chars) before calling this trait; the
//! backend clones the validated key and never re-reads the header.
//! Replay/fingerprint handling stays in the owner command.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, PurchaseWitness, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_tax_identity_command::{
    TaxIdentityCommandActor, TaxIdentityCommandFacts, TaxSignaturePort, decide_tax_identity,
    lock_finance_tax_identity_command_sources, prepare_tax_identity,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    selected_command_authority::require_selected_actor_current,
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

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

fn business_tax_identity(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_TAX_IDENTITY_COMMAND_UNAVAILABLE",
            "The tax identity command is unavailable.",
        ),
    }
}

/// Retained TypeScript `financeReferenceCapabilities()`
/// (purchase-boundary): accounting first, then every `finance.*`
/// capability included by any catalogue definition, in catalogue
/// order, deduplicated. Copied from
/// `finance_dimension_command.rs`.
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
struct TaxIdentityCommandSources;

impl HoldingWorkSourcePreparation for TaxIdentityCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_tax_identity_command_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

/// Organization-id actor for the owner fingerprint. The TS
/// authority/iam facts stay unset: no synchronous composition
/// accessor exposes the TS WorkContext projections, so Rust-written
/// receipts are self-consistent while a TS-minted key replayed here
/// fails closed as an idempotency conflict (instrument precedent;
/// lead probe decides whether byte parity is required before
/// pinning). Linked person user ids come from the command IAM
/// metadata where the owner actor carries them.
fn tax_identity_actor(current: &AuthorizedWorkContext) -> TaxIdentityCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    TaxIdentityCommandActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        authority: None,
        iam: None,
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
    }
}

async fn inspect_allowed(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    capability: &str,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok((false, None));
    }
    let inspection =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), &mut *c, catalogue)
            .inspect(
                &PurchaseRequest {
                    capabilities: vec![capability.to_owned()],
                    purpose,
                    mode,
                },
                now,
            )
            .await?;
    let witness = inspection.require_allowed()?.clone();
    let purchased = inspection.access.iter().all(|a| a.allowed_by_mode);
    Ok((purchased, Some(witness)))
}

async fn revalidate_allowed(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    witness: &PurchaseWitness,
    now: TimestampMillis,
) -> Result<(), Error> {
    PgCompanyPurchaseReader::new(holding.clone(), company.clone(), &mut *c, catalogue)
        .revalidate(witness, now)
        .await?
        .require_allowed()?;
    Ok(())
}

async fn revalidate_witnesses(
    c: &mut PgConnection,
    holding: &HoldingId,
    witnesses: &[(CompanyId, PurchaseWitness)],
    catalogue: &CommercialCatalogue,
    now: TimestampMillis,
) -> Result<(), Error> {
    for (company, witness) in witnesses {
        revalidate_allowed(c, holding, company, catalogue, witness, now).await?;
    }
    Ok(())
}

/// Shared-configuration / alternative-capability selection,
/// generalized from `finance_dimension_command.rs`: in Enforced
/// mode the selected capability is the first candidate GRANTED at
/// `purpose`, else the first GRANTED for history, else the first
/// candidate; its denial at `purpose` then surfaces. Disabled
/// returns no purchase; other modes report purchased with no
/// witness (dimension precedent for Shadow).
async fn inspect_candidates(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    candidates: &[String],
    purpose: CapabilityPurpose,
    now: TimestampMillis,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok((false, None));
    }
    if mode != PackageEnforcementMode::Enforced {
        return Ok((true, None));
    }
    let mut selected: Option<String> = None;
    for check_purpose in [purpose, CapabilityPurpose::History] {
        for capability in candidates {
            let inspection =
                PgCompanyPurchaseReader::new(holding.clone(), company.clone(), &mut *c, catalogue)
                    .inspect(
                        &PurchaseRequest {
                            capabilities: vec![capability.clone()],
                            purpose: check_purpose,
                            mode: PackageEnforcementMode::Enforced,
                        },
                        now,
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
        if selected.is_some() || check_purpose == CapabilityPurpose::History {
            break;
        }
    }
    let capability = selected.unwrap_or_else(|| candidates[0].clone());
    let inspection =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), &mut *c, catalogue)
            .inspect(
                &PurchaseRequest {
                    capabilities: vec![capability],
                    purpose,
                    mode: PackageEnforcementMode::Enforced,
                },
                now,
            )
            .await?;
    let witness = inspection.require_allowed()?.clone();
    let purchased = inspection.access.iter().all(|a| a.allowed_by_mode);
    Ok((purchased, Some(witness)))
}

async fn inspect_reference(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    let candidates = finance_reference_capabilities(catalogue);
    inspect_candidates(
        c,
        holding,
        company,
        catalogue,
        mode,
        &candidates,
        purpose,
        now,
    )
    .await
}

pub struct FinanceTaxIdentityCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,

    /// Files-owner scanned-signature port. `None` is fail-closed
    /// for any decision carrying a signature link (owner returns
    /// its unavailable error); no composition implementation
    /// exists yet.
    pub signature: Option<Arc<dyn TaxSignaturePort>>,
}

impl FinanceTaxIdentityCommandBackend {
    fn session(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, Option<String>, Option<String>, CompanyId), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let company = unique_request_header(headers, "x-erpx-context-company")?
            .filter(|value| !value.is_empty() && value.len() <= 200)
            .ok_or_else(scope)?;
        Ok((
            inbound.into_proof(),
            branch,
            department,
            CompanyId::new(company)?,
        ))
    }
}

impl erpx_finance_server::public::finance_tax_identity_command_http::FinanceTaxIdentityCommandHttpBackend for FinanceTaxIdentityCommandBackend {
    fn prepare<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_tax_identity_command_http::FinanceTaxIdentityPrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_tax_identity_command_http::FinanceTaxIdentityCommandHttpFuture<'a, erpx_finance_server::public::finance_tax_identity_command::TaxIdentityPrepareResult> {
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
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
            let existing_id = request.existing_id.map(str::to_owned);
            let purpose = if existing_id.is_some() {
                CapabilityPurpose::SettleExisting
            } else {
                CapabilityPurpose::NewWork
            };
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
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
                        permission: ("finance.write").into(),
                        module: Some("finance".into()),
                        destination: "finance/tax-identities".into(),
                        api: true,
                    },
                    TaxIdentityCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let existing_id = existing_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, &current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_reference(c, &holding, &company, &catalogue, mode, purpose, clock.now()).await?;
                            lock_finance_tax_identity_command_sources(c).await?;
                            let actor = tax_identity_actor(&current);
                            let facts = TaxIdentityCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = prepare_tax_identity(c, &actor, &facts, &command_key, existing_id.as_deref(), &input, clock.now().get()).await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(c, &holding, &company, &catalogue, witness, clock.now()).await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_tax_identity)
        })
    }

    fn decide<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_tax_identity_command_http::FinanceTaxIdentityDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_tax_identity_command_http::FinanceTaxIdentityCommandHttpFuture<'a, erpx_finance_server::public::finance_tax_identity_command::TaxIdentityDecisionResult> {
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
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
            let identity_id = request.identity_id.to_owned();
            let signature = self.signature.clone();
            let permission = if input.action == "approve" {
                "finance.approve"
            } else {
                "finance.write"
            };
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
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
                        permission: (permission).into(),
                        module: Some("finance".into()),
                        destination: "finance/tax-identities".into(),
                        api: true,
                    },
                    TaxIdentityCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let identity_id = identity_id.clone();
                        let signature = signature.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, &current, clock.now().get()).await?;
                            current.require_permission(permission)?;
                            let (purchased, witness) = inspect_reference(c, &holding, &company, &catalogue, mode, CapabilityPurpose::SettleExisting, clock.now()).await?;
                            lock_finance_tax_identity_command_sources(c).await?;
                            let actor = tax_identity_actor(&current);
                            let facts = TaxIdentityCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = decide_tax_identity(c, &actor, &facts, signature.as_deref(), &command_key, &identity_id, &input, clock.now().get()).await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(c, &holding, &company, &catalogue, witness, clock.now()).await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_tax_identity)
        })
    }
}

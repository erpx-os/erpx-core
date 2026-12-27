//! DRAFT r19 (not merged): composition backend for `finance_asset_command_http`.
//!
//! Lead integration: copy to `platform/composition/src/finance_asset_command.rs`, declare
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
use erpx_finance_server::public::asset_accounting::{
    AssetAccountingActor, AssetAccountingPorts, DisposalAction as AssetAccountingDisposalAction,
};
use erpx_finance_server::public::finance_asset_command::{
    AssetCommandFacts, activate_financial_asset, cancel_financial_asset, create_financial_asset,
    decide_financial_asset_disposal, depreciate_financial_asset, edit_financial_asset,
    prepare_financial_asset_disposal,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    selected_command_authority::require_selected_actor_current,
    work_context::HoldingWorkspaceRequest,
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

fn business_asset(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_ASSET_COMMAND_UNAVAILABLE",
            "The asset command is unavailable.",
        ),
    }
}

// No `lock_*_sources` fn exists in the asset owner: the
// serializable unit is opened by `PgAssetAccountingPorts::transaction`
// on its own pool connection. ADAPTATION (lead): the purchase
// witness above is inspected on the authorizer unit while the
// owner command re-enters through the ports unit; confirm this
// split is acceptable, or move the inspection inside a
// ports-transaction seam, before pinning.
#[derive(Clone, Copy)]
struct AssetCommandSources;

impl HoldingWorkSourcePreparation for AssetCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_commercial_authority_sources(c).await })
    }
}

/// `AssetAccountingPorts` actor: only user/company ids plus
/// linked person ids; the authority port revalidates the
/// assignment and permission on the ports unit.
fn asset_actor(current: &AuthorizedWorkContext, company: &CompanyId) -> AssetAccountingActor {
    AssetAccountingActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: company.as_str().to_owned(),
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        permissions: current.command_iam_metadata().permissions.clone(),
    }
}

struct PurchaseScope<'a> {
    holding: &'a HoldingId,
    company: &'a CompanyId,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
}

async fn inspect_allowed(
    c: &mut PgConnection,
    scope: &PurchaseScope<'_>,
    capability: &str,
    purpose: CapabilityPurpose,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    let PurchaseScope {
        holding,
        company,
        catalogue,
        mode,
        now,
    } = *scope;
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

/// Shared-configuration / alternative-capability selection,
/// generalized from `finance_dimension_command.rs`: in Enforced
/// mode the selected capability is the first candidate GRANTED at
/// `purpose`, else the first GRANTED for history, else the first
/// candidate; its denial at `purpose` then surfaces. Disabled
/// returns no purchase; other modes report purchased with no
/// witness (dimension precedent for Shadow).
async fn inspect_candidates(
    c: &mut PgConnection,
    scope: &PurchaseScope<'_>,
    candidates: &[String],
    purpose: CapabilityPurpose,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    let PurchaseScope {
        holding,
        company,
        catalogue,
        mode,
        now,
    } = *scope;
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

pub struct FinanceAssetCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,

    /// Asset-accounting ports for the registered Holding pool
    /// (`PgAssetAccountingPorts` over the composition
    /// `FinancialAssetPorts`, as in the Assets-app PDA wiring).
    /// The catch-all router keys targets by `(host, holding_slug)`
    /// only, so one ports value must serve every Company in the
    /// Holding; see the unit-split ADAPTATION note above.
    pub ports: Arc<dyn AssetAccountingPorts>,
}

impl FinanceAssetCommandBackend {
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

impl erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpBackend
    for FinanceAssetCommandBackend
{
    fn create<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetCreateRequest<
            'a,
        >,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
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
            let ports = self.ports.clone();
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
                        destination: "finance/assets".into(),
                        api: true,
                    },
                    AssetCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let ports = ports.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_candidates(
                                c,
                                &PurchaseScope {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    now: clock.now(),
                                },
                                &[
                                    "finance.accounting".to_owned(),
                                    "finance.asset-recognition".to_owned(),
                                ],
                                CapabilityPurpose::NewWork,
                            )
                            .await?;
                            let actor = asset_actor(current, &company);
                            let facts = AssetCommandFacts {
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = create_financial_asset(
                                &ports,
                                &actor,
                                &facts,
                                command_key.as_str(),
                                input,
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_asset)
        })
    }
    fn edit<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetEditRequest<
            'a,
        >,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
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
            let ports = self.ports.clone();
            let asset_id = request.asset_id.to_owned();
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
                        destination: "finance/assets".into(),
                        api: true,
                    },
                    AssetCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let ports = ports.clone();
                        let asset_id = asset_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_candidates(
                                c,
                                &PurchaseScope {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    now: clock.now(),
                                },
                                &[
                                    "finance.accounting".to_owned(),
                                    "finance.asset-recognition".to_owned(),
                                ],
                                CapabilityPurpose::NewWork,
                            )
                            .await?;
                            let actor = asset_actor(current, &company);
                            let facts = AssetCommandFacts {
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = edit_financial_asset(
                                &ports,
                                &actor,
                                &facts,
                                &asset_id,
                                command_key.as_str(),
                                input,
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_asset)
        })
    }
    fn cancel<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetDecisionRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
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
            let ports = self.ports.clone();
            let asset_id = request.asset_id.to_owned();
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
                        destination: "finance/assets".into(),
                        api: true,
                    },
                    AssetCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let ports = ports.clone();
                        let asset_id = asset_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_candidates(
                                c,
                                &PurchaseScope {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    now: clock.now(),
                                },
                                &[
                                    "finance.accounting".to_owned(),
                                    "finance.asset-recognition".to_owned(),
                                ],
                                CapabilityPurpose::SettleExisting,
                            )
                            .await?;
                            let actor = asset_actor(current, &company);
                            let facts = AssetCommandFacts {
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = cancel_financial_asset(
                                &ports,
                                &actor,
                                &facts,
                                &asset_id,
                                command_key.as_str(),
                                input,
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_asset)
        })
    }
    fn activate<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetActivateRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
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
            let ports = self.ports.clone();
            let asset_id = request.asset_id.to_owned();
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
                        permission: ("finance.approve").into(),
                        module: Some("finance".into()),
                        destination: "finance/assets".into(),
                        api: true,
                    },
                    AssetCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let ports = ports.clone();
                        let asset_id = asset_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.approve")?;
                            let (purchased, witness) = inspect_candidates(
                                c,
                                &PurchaseScope {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    now: clock.now(),
                                },
                                &[
                                    "finance.accounting".to_owned(),
                                    "finance.asset-recognition".to_owned(),
                                ],
                                CapabilityPurpose::SettleExisting,
                            )
                            .await?;
                            let actor = asset_actor(current, &company);
                            let facts = AssetCommandFacts {
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = activate_financial_asset(
                                &ports,
                                &actor,
                                &facts,
                                &asset_id,
                                command_key.as_str(),
                                input,
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_asset)
        })
    }
    fn depreciate<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetDepreciateRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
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
            let ports = self.ports.clone();
            let asset_id = request.asset_id.to_owned();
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
                        destination: "finance/assets".into(),
                        api: true,
                    },
                    AssetCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let ports = ports.clone();
                        let asset_id = asset_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                &PurchaseScope {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    now: clock.now(),
                                },
                                "finance.accounting",
                                CapabilityPurpose::SettleExisting,
                            )
                            .await?;
                            let actor = asset_actor(current, &company);
                            let facts = AssetCommandFacts {
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = depreciate_financial_asset(
                                &ports,
                                &actor,
                                &facts,
                                &asset_id,
                                command_key.as_str(),
                                input,
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_asset)
        })
    }
    fn prepare_disposal<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetPrepareDisposalRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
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
            let ports = self.ports.clone();
            let asset_id = request.asset_id.to_owned();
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
                        destination: "finance/assets".into(),
                        api: true,
                    },
                    AssetCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let ports = ports.clone();
                        let asset_id = asset_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_candidates(
                                c,
                                &PurchaseScope {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    now: clock.now(),
                                },
                                &[
                                    "finance.accounting".to_owned(),
                                    "finance.asset-disposal".to_owned(),
                                ],
                                CapabilityPurpose::SettleExisting,
                            )
                            .await?;
                            let actor = asset_actor(current, &company);
                            let facts = AssetCommandFacts {
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = prepare_financial_asset_disposal(
                                &ports,
                                &actor,
                                &facts,
                                &asset_id,
                                command_key.as_str(),
                                input,
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_asset)
        })
    }
    fn decide_disposal<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetDecideDisposalRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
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
            let ports = self.ports.clone();
            let disposal_id = request.disposal_id.to_owned();
            let action = request.action;
            let permission = if action == "post" {
                "finance.approve"
            } else {
                "finance.write"
            };
            // The router validated the literal (`post`|`cancel`).
            let disposal_action = if action == "post" {
                AssetAccountingDisposalAction::Post
            } else {
                AssetAccountingDisposalAction::Cancel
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
                        destination: "finance/asset-disposals".into(),
                        api: true,
                    },
                    AssetCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let ports = ports.clone();
                        let disposal_id = disposal_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission(permission)?;
                            let (purchased, witness) = inspect_candidates(
                                c,
                                &PurchaseScope {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    now: clock.now(),
                                },
                                &[
                                    "finance.accounting".to_owned(),
                                    "finance.asset-disposal".to_owned(),
                                ],
                                CapabilityPurpose::SettleExisting,
                            )
                            .await?;
                            let actor = asset_actor(current, &company);
                            let facts = AssetCommandFacts {
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = decide_financial_asset_disposal(
                                &ports,
                                &actor,
                                &facts,
                                &disposal_id,
                                disposal_action,
                                command_key.as_str(),
                                input,
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_asset)
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn finance_asset_actor_threads_command_permissions() {
        let source = include_str!("finance_asset_command.rs");
        let threading = concat!("current.command_iam_metadata().perm", "issions.clone()");
        assert_eq!(source.matches(threading).count(), 1);
    }
}

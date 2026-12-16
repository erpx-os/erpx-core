//! Native Finance period-end FX revaluation composition
//! backend.
//!
//! Payments-shaped backend for
//! `POST .../finance/fx-revaluations` and
//! `POST .../finance/fx-revaluations/{id}/approve|reject`,
//! mirroring `FinanceBillingCorrectionCommandBackend` in
//! `finance_billing_correction_command.rs`: Account session +
//! Holding audience, Company from the gateway context header,
//! the write/approve permissions and the purchase gate
//! rechecked inside the Holding unit, then the owner lock +
//! command on that unit. The permission differs per method
//! (prepare: `finance.write`; decide: `finance.approve`, with
//! the owner also rechecking `finance.read` per the TS
//! `requireFinanceRole` approver rule); both inspect
//! settle-existing on the explicit `finance.close` capability
//! the TS `withFinancePurchasedCommand` wrappers pass
//! (`adapters/finance.ts:142-143`), so this backend is a
//! custom impl like `FinanceBillingCorrectionCommandBackend`.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_fx_revaluation_command::{
    FinanceFxRevaluationCommandActor, FinanceFxRevaluationCommandFacts, approve_fx_revaluation,
    lock_finance_fx_revaluation_command_sources, prepare_fx_revaluation, reject_fx_revaluation,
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

fn fx_revaluation(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_FX_REVALUATION_COMMAND_UNAVAILABLE",
            "The fx revaluation command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct FxRevaluationCommandSources;

impl HoldingWorkSourcePreparation for FxRevaluationCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_fx_revaluation_command_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. The TS authority/iam facts stay
/// unset (landed C2/C3 shape); linked person user ids are wired.
fn fx_revaluation_actor(current: &AuthorizedWorkContext) -> FinanceFxRevaluationCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    FinanceFxRevaluationCommandActor {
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
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
    }
}

pub struct FinanceFxRevaluationCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_fx_revaluation_command_http::FinanceFxRevaluationCommandHttpBackend
    for FinanceFxRevaluationCommandBackend
{
    fn prepare_fx<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_fx_revaluation_command_http::FinanceFxRevaluationPrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_fx_revaluation_command_http::FinanceFxRevaluationCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_fx_revaluation_command::PreparedFxRevaluationResult,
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
                        destination: "finance/fx-revaluations".into(),
                        api: true,
                    },
                    FxRevaluationCommandSources,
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
                            let (facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceFxRevaluationCommandFacts {
                                        has_read_permission: current.has_permission("finance.read"),
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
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
                                        capabilities: vec!["finance.close".into()],
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.require_allowed()?.clone();
                                let purchased =
                                    inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = FinanceFxRevaluationCommandFacts {
                                    has_read_permission: current.has_permission("finance.read"),
                                        has_write_permission: current
                                        .has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_fx_revaluation_command_sources(c).await?;
                            let actor = fx_revaluation_actor(&current);
                            let result = prepare_fx_revaluation(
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
                .map_err(fx_revaluation)
        })
    }

    fn decide_fx<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_fx_revaluation_command_http::FinanceFxRevaluationDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_fx_revaluation_command_http::FinanceFxRevaluationCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_fx_revaluation_command_http::FinanceFxRevaluationDecideResult,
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
            let run_id = request.run_id.to_owned();
            let action = request.action;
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
                        permission: "finance.approve".into(),
                        module: Some("finance".into()),
                        destination: "finance/fx-revaluations".into(),
                        api: true,
                    },
                    FxRevaluationCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let run_id = run_id.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.approve")?;
                            let (facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceFxRevaluationCommandFacts {
                                        has_read_permission: current.has_permission("finance.read"),
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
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
                                        capabilities: vec!["finance.close".into()],
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.require_allowed()?.clone();
                                let purchased =
                                    inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = FinanceFxRevaluationCommandFacts {
                                    has_read_permission: current.has_permission("finance.read"),
                                        has_write_permission: current
                                        .has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_fx_revaluation_command_sources(c).await?;
                            let actor = fx_revaluation_actor(&current);
                            let now = clock.now().get();
                            let result = if action == "approve" {
                                erpx_finance_server::public::finance_fx_revaluation_command_http::FinanceFxRevaluationDecideResult::Posted(
                                    approve_fx_revaluation(
                                        c,
                                        &actor,
                                        &facts,
                                        &command_key,
                                        &run_id,
                                        &input,
                                        now,
                                    )
                                    .await?,
                                )
                            } else {
                                erpx_finance_server::public::finance_fx_revaluation_command_http::FinanceFxRevaluationDecideResult::Rejected(
                                    reject_fx_revaluation(
                                        c,
                                        &actor,
                                        &facts,
                                        &command_key,
                                        &run_id,
                                        &input,
                                        now,
                                    )
                                    .await?,
                                )
                            };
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
                .map_err(fx_revaluation)
        })
    }
}

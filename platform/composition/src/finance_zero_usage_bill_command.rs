//! Native Finance zero-usage-bill composition backend.
//!
//! Payments-shaped backend for
//! `POST .../finance/zero-usage-bills/{id}/approve|reject`,
//! mirroring `FinanceBillingCorrectionCommandBackend` in
//! `finance_billing_correction_command.rs`: Account session +
//! Holding audience, Company from the gateway context header,
//! the approve permission and the purchase gate rechecked inside
//! the Holding unit, then the owner lock + command on that unit.
//! The single operation inspects settle-existing on
//! `finance.accounting` per the TS `withFinancePurchasedCommand`
//! wrapper (`decideNoChargeBilling`), which passes no capability
//! so the purchase-boundary default applies; this backend is a
//! custom impl like `FinanceBillingCorrectionCommandBackend`.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_zero_usage_bill_command::{
    DecideZeroUsageBill, FinanceZeroUsageBillCommandActor, FinanceZeroUsageBillCommandFacts,
    decide_zero_usage_bill, lock_finance_zero_usage_bill_command_sources,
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

fn business_zero_usage_bill(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_ZERO_USAGE_BILL_COMMAND_UNAVAILABLE",
            "The zero-usage bill command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct ZeroUsageBillCommandSources;

impl HoldingWorkSourcePreparation for ZeroUsageBillCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_zero_usage_bill_command_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. The TS authority/iam facts stay
/// unset (landed C2/C3/C5c shape); linked person user ids are wired.
fn zero_usage_bill_actor(current: &AuthorizedWorkContext) -> FinanceZeroUsageBillCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    FinanceZeroUsageBillCommandActor {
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

pub struct FinanceZeroUsageBillCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_zero_usage_bill_command_http::FinanceZeroUsageBillCommandHttpBackend
    for FinanceZeroUsageBillCommandBackend
{
    fn decide_zero_bill<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_zero_usage_bill_command_http::FinanceZeroUsageBillDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_zero_usage_bill_command_http::FinanceZeroUsageBillCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_zero_usage_bill_command::DecidedZeroUsageBillResult,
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
            let bill_id = request.bill_id.to_owned();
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
                        destination: "finance/zero-usage-bills".into(),
                        api: true,
                    },
                    ZeroUsageBillCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let bill_id = bill_id.clone();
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
                                    FinanceZeroUsageBillCommandFacts {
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
                                let facts = FinanceZeroUsageBillCommandFacts {
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_zero_usage_bill_command_sources(c).await?;
                            let actor = zero_usage_bill_actor(current);
                            let result = decide_zero_usage_bill(
                                c,
                                DecideZeroUsageBill {
                                    actor: &actor,
                                    facts: &facts,
                                    command: &command_key,
                                    bill_id: &bill_id,
                                    action,
                                    input: &input,
                                    now: clock.now().get(),
                                },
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
                .map_err(business_zero_usage_bill)
        })
    }
}

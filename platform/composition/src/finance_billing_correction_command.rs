//! Native Finance billing-correction composition backend.
//!
//! Payments-shaped backend for
//! `POST .../finance/business-bills/{id}/corrections`,
//! `POST .../finance/billing-corrections/{id}/post|reject` and
//! `POST .../finance/business-bills/{id}/revisions`, mirroring
//! `FinanceBookRuleCommandBackend` in
//! `finance_book_rule_command.rs`: Account session + Holding
//! audience, Company from the gateway context header, the
//! write/approve permissions and the purchase gate rechecked
//! inside the Holding unit, then the owner lock + command on
//! that unit. The permission differs per method (prepare and
//! revision: `finance.write`; decide: `finance.approve`); all
//! three inspect settle-existing on `finance.accounting` per the
//! TS `withFinancePurchasedCommand` wrappers, which pass no
//! capability (purchase-boundary default), so this backend is a
//! custom impl like `FinanceBookRuleCommandBackend`.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_billing_correction_command::{
    FinanceBillingCorrectionCommandActor, FinanceBillingCorrectionCommandFacts,
    lock_finance_billing_correction_command_sources, post_billing_correction,
    prepare_billing_correction, prepare_business_billing_revision, reject_billing_correction,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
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

fn mutation_workspace(
    captured: CapturedHoldingMutation,
    company: &CompanyId,
) -> Result<HoldingWorkspaceRequest, BusinessError> {
    let request = captured.resolve()?;
    if request.company_id != *company {
        return Err(scope());
    }
    Ok(request)
}

fn business_billing_correction(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_BILLING_CORRECTION_COMMAND_UNAVAILABLE",
            "The billing correction command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct BillingCorrectionCommandSources;

impl HoldingWorkSourcePreparation for BillingCorrectionCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_billing_correction_command_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. The TS authority/iam facts stay
/// unset (landed C2/C3 shape); linked person user ids are wired.
fn billing_correction_actor(
    current: &AuthorizedWorkContext,
) -> FinanceBillingCorrectionCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    FinanceBillingCorrectionCommandActor {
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

pub struct FinanceBillingCorrectionCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_billing_correction_command_http::FinanceBillingCorrectionCommandHttpBackend
    for FinanceBillingCorrectionCommandBackend
{
    fn prepare_correction<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_billing_correction_command_http::FinanceBillingCorrectionPrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_billing_correction_command_http::FinanceBillingCorrectionCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_billing_correction_command::PreparedBillingCorrectionResult,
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
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let input_company = company.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let bill_id = request.bill_id.to_owned();
            let input = request.input.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    inbound.into_proof(),
                    move || mutation_workspace(captured, &input_company),
                    WorkAuthorizationRequest {
                        permission: "finance.write".into(),
                        module: Some("finance".into()),
                        destination: "finance/business-bills".into(),
                        api: true,
                    },
                    BillingCorrectionCommandSources,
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
                            current.require_permission("finance.write")?;
                            let (facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceBillingCorrectionCommandFacts {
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
                                let facts = FinanceBillingCorrectionCommandFacts {
                                    has_write_permission: current
                                        .has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_billing_correction_command_sources(c).await?;
                            let actor = billing_correction_actor(current);
                            let result = prepare_billing_correction(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &bill_id,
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
                .map_err(business_billing_correction)
        })
    }

    fn decide_correction<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_billing_correction_command_http::FinanceBillingCorrectionDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_billing_correction_command_http::FinanceBillingCorrectionCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_billing_correction_command_http::FinanceBillingCorrectionDecideResult,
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
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let input_company = company.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let correction_id = request.correction_id.to_owned();
            let action = request.action;
            let input = request.input.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    inbound.into_proof(),
                    move || mutation_workspace(captured, &input_company),
                    WorkAuthorizationRequest {
                        permission: "finance.approve".into(),
                        module: Some("finance".into()),
                        destination: "finance/billing-corrections".into(),
                        api: true,
                    },
                    BillingCorrectionCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let correction_id = correction_id.clone();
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
                                    FinanceBillingCorrectionCommandFacts {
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
                                let facts = FinanceBillingCorrectionCommandFacts {
                                    has_write_permission: current
                                        .has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_billing_correction_command_sources(c).await?;
                            let actor = billing_correction_actor(current);
                            let now = clock.now().get();
                            let result = if action == "post" {
                                erpx_finance_server::public::finance_billing_correction_command_http::FinanceBillingCorrectionDecideResult::Posted(
                                    post_billing_correction(
                                        c,
                                        &actor,
                                        &facts,
                                        &command_key,
                                        &correction_id,
                                        &input,
                                        now,
                                    )
                                    .await?,
                                )
                            } else {
                                erpx_finance_server::public::finance_billing_correction_command_http::FinanceBillingCorrectionDecideResult::Rejected(
                                    reject_billing_correction(
                                        c,
                                        &actor,
                                        &facts,
                                        &command_key,
                                        &correction_id,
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
                .map_err(business_billing_correction)
        })
    }

    fn prepare_revision<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_billing_correction_command_http::FinanceBillingRevisionPrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_billing_correction_command_http::FinanceBillingCorrectionCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_billing_correction_command::PreparedBusinessBillRevisionResult,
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
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let input_company = company.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let bill_id = request.bill_id.to_owned();
            let input = request.input.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    inbound.into_proof(),
                    move || mutation_workspace(captured, &input_company),
                    WorkAuthorizationRequest {
                        permission: "finance.write".into(),
                        module: Some("finance".into()),
                        destination: "finance/business-bills".into(),
                        api: true,
                    },
                    BillingCorrectionCommandSources,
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
                            current.require_permission("finance.write")?;
                            let (facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceBillingCorrectionCommandFacts {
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
                                let facts = FinanceBillingCorrectionCommandFacts {
                                    has_write_permission: current
                                        .has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_billing_correction_command_sources(c).await?;
                            let actor = billing_correction_actor(current);
                            let result = prepare_business_billing_revision(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &bill_id,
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
                .map_err(business_billing_correction)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{CapturedHoldingMutation, mutation_workspace};
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderValue};
    use erpx_platform_shared_server::public::{CompanyId, FailureKind};

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(*name, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    fn complete() -> HeaderMap {
        headers(&[
            ("x-erpx-context-company", "co-a"),
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-assignment-version", "3"),
        ])
    }

    fn resolve(
        headers: &HeaderMap,
    ) -> Result<super::HoldingWorkspaceRequest, super::BusinessError> {
        mutation_workspace(
            CapturedHoldingMutation::capture(headers, None, None),
            &CompanyId::new("co-a").unwrap(),
        )
    }

    #[test]
    fn mutation_resolves_valid_active_expected_selection() {
        let request = resolve(&complete()).unwrap();
        assert!(request.mutation);
        assert_eq!(request.company_id.as_str(), "co-a");
        let expected = request.expected.unwrap();
        assert_eq!(expected.revision, 7);
        assert_eq!(expected.assignment_id.as_str(), "grant-1");
        assert_eq!(expected.assignment_version, 3);
    }

    #[test]
    fn mutation_absent_expected_selection_fails_closed() {
        for headers in [
            headers(&[("x-erpx-context-company", "co-a")]),
            HeaderMap::new(),
        ] {
            let error = resolve(&headers).unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        }
    }

    #[test]
    fn mutation_stale_or_partial_expected_selection_fails_closed() {
        for headers in [
            headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-assignment-version", "3"),
                ("x-erpx-context-assignment", "grant-1"),
            ]),
            headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-revision", "07"),
                ("x-erpx-context-assignment", "grant-1"),
                ("x-erpx-context-assignment-version", "3"),
            ]),
            headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-revision", "seven"),
                ("x-erpx-context-assignment", "grant-1"),
                ("x-erpx-context-assignment-version", "3"),
            ]),
            headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-revision", "7"),
                ("x-erpx-context-assignment", "grant-1"),
                ("x-erpx-context-assignment-version", "0"),
            ]),
        ] {
            let error = resolve(&headers).unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        }
    }

    #[test]
    fn mutation_rejects_other_company() {
        let headers = headers(&[
            ("x-erpx-context-company", "co-b"),
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-assignment-version", "3"),
        ]);
        let error = resolve(&headers).unwrap_err();
        assert_eq!(error.code, "COMPANY_FINANCE_REQUIRED");
    }
}

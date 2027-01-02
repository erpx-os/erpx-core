//! Draft (r19-finance-f3b, NOT merged): composition backend for
//! `finance_statement_package_http`
//! (`POST finance/statement-packages` 201 and
//! `POST finance/statement-packages/{id}/issue|reject|cancel` 200).
//!
//! WT PDA has NO statement-package backend or merge (the HEAD inline
//! PDA backend was deleted with the WT WIP; owner router
//! `finance_statement_package_http` + commands
//! `prepare_statement_package` / `decide_statement_package` survive).
//! This draft recreates it in the current WT command shape
//! (`finance_calculation_run_command.rs` precedent): mutation unit,
//! per-method permission (`prepare`/`cancel`: `finance.write`;
//! `issue`/`reject`: `finance.approve`), `finance.accounting`
//! settle-existing purchase witness, owner lock + command, witness
//! revalidation. The router's origin policy type is
//! `FinanceAccountingProfilesOriginPolicy` (re-exported from
//! `finance_statement_package_http`).
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_statement_package::{
    DecideStatementPackageParams, DecidedStatementResult, FinanceStatementPackageActor,
    FinanceStatementPackageFacts, PreparedStatementResult, decide_statement_package,
    lock_finance_statement_package_command_sources, prepare_statement_package,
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
        "Use a current Company Finance assignment for statements and fiscal closing.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_STATEMENT_PACKAGE_UNAVAILABLE",
            "The statement package command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct StatementPackageSources;

impl HoldingWorkSourcePreparation for StatementPackageSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_statement_package_command_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

/// Organization-id actor for the owner fingerprint and the
/// independent-reviewer rule. The TS authority/iam facts stay unset
/// (landed C2/C3 shape, `finance_calculation_run_command` precedent);
/// linked person user ids are carried from `command_iam_metadata()`.
/// Lead verify point: the owner fingerprint binds authority/iam, so
/// replay parity across the TS/Rust cutover depends on this choice.
fn statement_actor(current: &AuthorizedWorkContext) -> FinanceStatementPackageActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    FinanceStatementPackageActor {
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

pub struct FinanceStatementPackageBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_statement_package_http::FinanceStatementPackageHttpBackend
    for FinanceStatementPackageBackend
{
    fn prepare<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_statement_package_http::FinanceStatementPackagePrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_statement_package_http::FinanceStatementPackageHttpFuture<'a, PreparedStatementResult>
{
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
            let input = request.input.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    inbound.into_proof(),
                    move || {
                        let workspace = captured.resolve()?;
                        if workspace.company_id != input_company {
                            return Err(scope());
                        }
                        Ok(workspace)
                    },
                    WorkAuthorizationRequest {
                        permission: "finance.write".into(),
                        module: Some("finance".into()),
                        destination: "finance/statement-packages".into(),
                        api: true,
                    },
                    StatementPackageSources,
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
                            let (facts, witness) = if mode == PackageEnforcementMode::Disabled {
                                (
                                    FinanceStatementPackageFacts {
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
                                let purchased = inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = FinanceStatementPackageFacts {
                                    has_write_permission: current.has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_statement_package_command_sources(c).await?;
                            let actor = statement_actor(current);
                            let result = prepare_statement_package(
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
                .map_err(business)
        })
    }

    fn decide<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_statement_package_http::FinanceStatementPackageDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_statement_package_http::FinanceStatementPackageHttpFuture<'a, DecidedStatementResult>
{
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
            let package_id = request.package_id.to_owned();
            let action = request.action;
            let permission_text = if action == "cancel" {
                "finance.write"
            } else {
                "finance.approve"
            };
            let input = request.input.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    inbound.into_proof(),
                    move || {
                        let workspace = captured.resolve()?;
                        if workspace.company_id != input_company {
                            return Err(scope());
                        }
                        Ok(workspace)
                    },
                    WorkAuthorizationRequest {
                        permission: permission_text.into(),
                        module: Some("finance".into()),
                        destination: "finance/statement-packages".into(),
                        api: true,
                    },
                    StatementPackageSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let package_id = package_id.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission(permission_text)?;
                            let (facts, witness) = if mode == PackageEnforcementMode::Disabled {
                                (
                                    FinanceStatementPackageFacts {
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
                                let purchased = inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = FinanceStatementPackageFacts {
                                    has_write_permission: current.has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_statement_package_command_sources(c).await?;
                            let actor = statement_actor(current);
                            let result = decide_statement_package(DecideStatementPackageParams {
                                c,
                                actor: &actor,
                                facts: &facts,
                                command: &command_key,
                                package_id: &package_id,
                                action,
                                input: &input,
                                now: clock.now().get(),
                            })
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
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, HeaderValue};

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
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

    #[test]
    fn mutation_resolves_complete_expected_selection() {
        let request = CapturedHoldingMutation::capture(&complete(), None, None)
            .resolve()
            .unwrap();
        assert!(request.mutation);
        assert_eq!(request.company_id.as_str(), "co-a");
        let expected = request.expected.unwrap();
        assert_eq!(expected.revision, 7);
        assert_eq!(expected.assignment_id.as_str(), "grant-1");
        assert_eq!(expected.assignment_version, 3);
    }

    #[test]
    fn mutation_without_stamps_fails_closed() {
        let bare = headers(&[("x-erpx-context-company", "co-a")]);
        let error = CapturedHoldingMutation::capture(&bare, None, None)
            .resolve()
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn mutation_with_partial_stamps_fails_closed() {
        let partial = headers(&[
            ("x-erpx-context-company", "co-a"),
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment", "grant-1"),
        ]);
        let error = CapturedHoldingMutation::capture(&partial, None, None)
            .resolve()
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }
}

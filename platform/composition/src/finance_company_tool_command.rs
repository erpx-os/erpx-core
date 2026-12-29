//! Native Finance company-tool set composition backend.
//!
//! Payments-shaped backend for `POST .../finance/company-tools`,
//! mirroring `FinanceCompanyToolsListBackend` in
//! `finance_workspace_reads.rs`: Account session + Holding
//! audience, Company from the gateway context header, the write
//! permission and the purchase gate rechecked inside the Holding
//! unit, then the owner lock + command on that unit. Unlike the
//! fixed-literal read macro, the purchase capability and purpose
//! derive from the validated input (TS adapter: advanced tools
//! settle under `finance.advanced`; enabling is new work,
//! disabling settles existing), so this backend is a custom impl
//! like `FinanceDueWorkspaceBackend`.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::company_tool_set::{
    FinanceCompanyToolSetActor, FinanceCompanyToolSetFacts, company_tool_capability,
    lock_company_tool_set_sources, set_company_tool,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use sqlx::PgConnection;
use std::sync::Arc;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn expected(headers: &HeaderMap) -> Result<ExpectedWorkSelection, BusinessError> {
    let revision = unique_request_header(headers, "x-erpx-context-revision")?
        .ok_or_else(not_found)?
        .parse()
        .map_err(|_| {
            BusinessError::invalid("VALIDATION_FAILED", "Use the current work revision.")
        })?;
    let assignment_version = unique_request_header(headers, "x-erpx-context-assignment-version")?
        .ok_or_else(not_found)?
        .parse()
        .map_err(|_| {
            BusinessError::invalid("VALIDATION_FAILED", "Use the current assignment version.")
        })?;
    let assignment_id = AssignmentId::new(
        unique_request_header(headers, "x-erpx-context-assignment")?.ok_or_else(not_found)?,
    )?;
    Ok(ExpectedWorkSelection {
        revision,
        assignment_id,
        assignment_version,
    })
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment.",
    )
}

fn business_set(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_COMPANY_TOOL_SET_UNAVAILABLE",
            "The company tool set is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct CompanyToolSetSources;

impl HoldingWorkSourcePreparation for CompanyToolSetSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_company_tool_set_sources(c).await?;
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
fn company_tool_set_actor(current: &AuthorizedWorkContext) -> FinanceCompanyToolSetActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    FinanceCompanyToolSetActor {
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

pub struct FinanceCompanyToolSetBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::company_tool_set_http::FinanceCompanyToolSetHttpBackend
    for FinanceCompanyToolSetBackend
{
    fn set_company_tool<'a>(
        &'a self,
        request: erpx_finance_server::public::company_tool_set_http::FinanceCompanyToolSetHttpRequest<'a>,
    ) -> erpx_finance_server::public::company_tool_set_http::FinanceCompanyToolSetHttpFuture<
        'a,
        erpx_finance_server::public::company_tool_set::SetCompanyToolResult,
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
            let expected_selection = expected(request.headers)?;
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
                            expected: Some(expected_selection),
                            mutation: true,
                        })
                    },
                    WorkAuthorizationRequest {
                        permission: "finance.write".into(),
                        module: Some("finance".into()),
                        destination: "finance/company-tools".into(),
                        api: true,
                    },
                    CompanyToolSetSources,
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
                            let capability = company_tool_capability(&input.tool);
                            let purpose = if input.enabled {
                                CapabilityPurpose::NewWork
                            } else {
                                CapabilityPurpose::SettleExisting
                            };
                            let (facts, witness) = if mode == PackageEnforcementMode::Disabled {
                                (
                                    FinanceCompanyToolSetFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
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
                                        capabilities: vec![capability.into()],
                                        purpose,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.require_allowed()?.clone();
                                let purchased = inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = FinanceCompanyToolSetFacts {
                                    has_write_permission: current.has_permission("finance.write"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_company_tool_set_sources(c).await?;
                            let actor = company_tool_set_actor(current);
                            let result = set_company_tool(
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
                .map_err(business_set)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::expected;
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderValue};

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(*name, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    fn stamped() -> HeaderMap {
        headers(&[
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-assignment", "assignment-1"),
        ])
    }

    #[test]
    fn expected_reads_current_stamps() {
        let selected = expected(&stamped()).unwrap();
        assert_eq!(selected.revision, 7);
        assert_eq!(selected.assignment_version, 3);
        assert_eq!(selected.assignment_id.as_str(), "assignment-1");
    }

    #[test]
    fn expected_rejects_missing_revision() {
        let error = expected(&headers(&[
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]))
        .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
    }

    #[test]
    fn expected_rejects_non_numeric_revision() {
        let error = expected(&headers(&[
            ("x-erpx-context-revision", "seven"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]))
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
    }

    #[test]
    fn expected_rejects_missing_assignment() {
        let error = expected(&headers(&[
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment-version", "3"),
        ]))
        .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
    }

    #[test]
    fn expected_rejects_missing_assignment_version() {
        let error = expected(&headers(&[
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]))
        .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
    }
}

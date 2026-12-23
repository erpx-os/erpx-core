//! DRAFT (r19-finance-f3a, lead run r19) — NOT merged code.
//!
//! Composition backend for `FinanceRefundWorkspaceHttpBackend`
//! (`finance_refund_workspace_http`, refunds list + workspace GETs):
//! session + Holding audience, Company header, `finance.read`,
//! actor facts (user/branch/department/person aliases, pay/approve
//! permissions). List uses the `finance.banking` purchase gate;
//! workspace uses the injected `FinanceRefundWorkspaceFactsPort`
//! LEAD WIRING SEAM (document-history + bank-evidence scope; no
//! Rust port exists yet — see REPORT). Owner lock + read on the
//! Holding unit. Lead integrates into
//! `platform/composition/src/finance_workspace_reads.rs` (helpers
//! dedup there); PDA binds in `pda_snippets.rs`.

use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::downstream_reads::ReadFacts;
use erpx_finance_server::public::finance_refund_workspace::{
    FinanceRefundReadFacts, FinanceRefundWorkspaceFacts,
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

fn refund_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "REFUND_NOT_FOUND",
        "Refund obligation not found.",
    )
}

fn refund_in_scope(
    record_company: Option<&str>,
    record_branch: Option<&str>,
    record_department: Option<&str>,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> bool {
    record_company == Some(company)
        && branch.is_none_or(|active| record_branch == Some(active))
        && department.is_none_or(|active| record_department == Some(active))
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

fn refund_facts(current: &AuthorizedWorkContext, read: ReadFacts) -> FinanceRefundReadFacts {
    let workspace = current.selection().workspace();
    FinanceRefundReadFacts {
        read,
        user_id: current.user_id().as_str().to_owned(),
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
        has_pay: current.has_permission("finance.pay"),
        has_approve: current.has_permission("finance.approve"),
    }
}

/// Result of the refund document-history purchase check plus the
/// TS bank-evidence workspace facts for one obligation.
pub struct FinanceRefundWorkspacePurchase {
    pub purchased: bool,
    pub facts: FinanceRefundWorkspaceFacts,
}

/// LEAD WIRING SEAM: no Rust composition port exists yet for the TS
/// `withRefundBankEvidenceWorkspace` + `refundSourcePurchase` +
/// `requireFinanceDocumentHistory("refund", id)` chain. Implement on
/// the caller's connection over
/// `document_history::require_finance_document_history` (Refund kind,
/// History purpose) and the bank-evidence read scope (per-instruction
/// importable flags, functional currencies, marked-row candidate
/// filter). `purchased` is false under disabled enforcement.
pub trait FinanceRefundWorkspaceFactsPort: Send + Sync {
    fn refund_workspace_facts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        holding: &HoldingId,
        company: &CompanyId,
        id: &'a str,
        mode: PackageEnforcementMode,
    ) -> PgWorkFuture<'a, FinanceRefundWorkspacePurchase, BusinessError>;
}

#[derive(Clone, Copy)]
struct RefundWorkspaceSources;

impl HoldingWorkSourcePreparation for RefundWorkspaceSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::finance_refund_workspace::lock_finance_refund_workspace_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

pub struct FinanceRefundWorkspaceBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
    pub workspace_facts: Arc<dyn FinanceRefundWorkspaceFactsPort>,
}

impl erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpBackend
    for FinanceRefundWorkspaceBackend
{
    fn finance_refund_list<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpRequest<'a>,
    ) -> erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpFuture<'a, Value>{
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
                        destination: "finance/refunds".into(),
                        api: true,
                    },
                    RefundWorkspaceSources,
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
                                        capabilities: vec!["finance.banking".into()],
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
                            let facts = refund_facts(current, read_facts);
                            erpx_finance_server::public::finance_refund_workspace::lock_finance_refund_workspace_sources(c).await?;
                            let rows = erpx_finance_server::public::finance_refund_workspace::read_finance_refund_list(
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
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_REFUND_WORKSPACE_UNAVAILABLE", e))
        })
    }
    fn finance_refund_workspace<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpRequest<'a>,
        id: String,
    ) -> erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpFuture<'a, Value>{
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
            let workspace_port = self.workspace_facts.clone();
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
                        destination: "finance/refunds".into(),
                        api: true,
                    },
                    RefundWorkspaceSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let _catalogue = catalogue.clone();
                        let _clock = clock.clone();
                        let workspace_port = workspace_port.clone();
                        let id = id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            erpx_finance_server::public::finance_refund_workspace::lock_finance_refund_workspace_sources(c).await?;
                            let purchase = workspace_port
                                .refund_workspace_facts(
                                    &mut *c,
                                    current,
                                    &holding,
                                    &company,
                                    &id,
                                    mode,
                                )
                                .await?;
                            let record: Option<(Option<String>, Option<String>, Option<String>)> =
                                sqlx::query_as(
                                    "SELECT company_id,branch_id,department_id FROM finance_refund_obligations WHERE id=$1",
                                )
                                .bind(&id)
                                .fetch_optional(&mut *c)
                                .await?;
                            let workspace = current.selection().workspace();
                            let permitted = record.as_ref().is_some_and(
                                |(record_company, record_branch, record_department)| {
                                    refund_in_scope(
                                        record_company.as_deref(),
                                        record_branch.as_deref(),
                                        record_department.as_deref(),
                                        company.as_str(),
                                        workspace.branch_id.as_ref().map(|value| value.as_str()),
                                        workspace
                                            .department_id
                                            .as_ref()
                                            .map(|value| value.as_str()),
                                    )
                                },
                            );
                            if !permitted {
                                return Err(refund_missing().into());
                            }
                            let read_facts = ReadFacts {
                                has_permission: current.has_permission("finance.read"),
                                purchased: purchase.purchased,
                                enforcement_disabled: mode
                                    == PackageEnforcementMode::Disabled,
                            };
                            let facts = refund_facts(current, read_facts);
                            let rows = erpx_finance_server::public::finance_refund_workspace::read_finance_refund_workspace(
                                c,
                                company.as_str(),
                                &id,
                                &facts,
                                &purchase.facts,
                            )
                            .await?;

                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_REFUND_WORKSPACE_UNAVAILABLE", e))
        })
    }
}

/// Fail-closed refund workspace facts port (waiver W-REFUND-SEAM):
/// real bind implements document-history + bank-evidence scope over
/// the caller's connection.
pub struct FailClosedRefundWorkspaceFacts;

impl FinanceRefundWorkspaceFactsPort for FailClosedRefundWorkspaceFacts {
    fn refund_workspace_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _holding: &HoldingId,
        _company: &CompanyId,
        _id: &'a str,
        _mode: PackageEnforcementMode,
    ) -> PgWorkFuture<'a, FinanceRefundWorkspacePurchase, BusinessError> {
        Box::pin(async move {
            Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::Unavailable,
                "FINANCE_REFUND_WORKSPACE_UNAVAILABLE",
                "The Finance refund workspace is unavailable.",
            )))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::refund_in_scope;

    #[test]
    fn refund_detail_requires_record_company_and_active_scope() {
        assert!(refund_in_scope(
            Some("company-1"),
            Some("branch-1"),
            Some("department-1"),
            "company-1",
            None,
            None
        ));
        assert!(refund_in_scope(
            Some("company-1"),
            Some("branch-1"),
            Some("department-1"),
            "company-1",
            Some("branch-1"),
            Some("department-1")
        ));
        assert!(!refund_in_scope(
            Some("company-2"),
            Some("branch-1"),
            Some("department-1"),
            "company-1",
            None,
            None
        ));
        assert!(!refund_in_scope(
            Some("company-1"),
            Some("branch-2"),
            Some("department-1"),
            "company-1",
            Some("branch-1"),
            None
        ));
        assert!(!refund_in_scope(
            Some("company-1"),
            Some("branch-1"),
            Some("department-2"),
            "company-1",
            None,
            Some("department-1")
        ));
        assert!(!refund_in_scope(
            Some("company-1"),
            None,
            None,
            "company-1",
            Some("branch-1"),
            None
        ));
        assert!(!refund_in_scope(
            None,
            Some("branch-1"),
            Some("department-1"),
            "company-1",
            None,
            None
        ));
    }
}

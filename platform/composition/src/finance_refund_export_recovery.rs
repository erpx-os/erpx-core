//! DRAFT (r19-finance-f3a, lead run r19) — NOT merged code.
//!
//! Composition backend for `FinanceRefundExportRecoveryHttpBackend`
//! (`finance_refund_export_recovery_http`, refund instruction
//! export-recovery GET): session + Holding audience, Company
//! header, `finance.read`, actor facts (user/branch/department/
//! person aliases, pay/approve permissions), and the witnessed
//! refund document-history purchase fact via the injected
//! `FinanceRefundExportHistoryPort` LEAD WIRING SEAM (sibling
//! expansion + document history; no Rust port exists yet — see
//! REPORT). Owner lock + read on the Holding unit. Lead
//! integrates into `platform/composition/src/finance_workspace_reads.rs`
//! (helpers dedup there); PDA binds in `pda_snippets.rs`.

use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::downstream_reads::ReadFacts;
use erpx_finance_server::public::finance_refund_workspace::FinanceRefundReadFacts;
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

/// LEAD WIRING SEAM: no Rust composition port exists yet for the TS
/// `withRefundPurchasedRead(..., recoverExport = true)` chain
/// (sibling-instruction expansion, then
/// `requireFinanceDocumentHistory("refund", obligation)` per sibling
/// obligation). Implement on the caller's connection over
/// `document_history::require_finance_document_history` (Refund kind,
/// History purpose), returning the witnessed history-purchase fact
/// (false under disabled enforcement).
pub trait FinanceRefundExportHistoryPort: Send + Sync {
    fn refund_export_history<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        company: &CompanyId,
        id: &'a str,
        mode: PackageEnforcementMode,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
}

#[derive(Clone, Copy)]
struct RefundExportRecoverySources;

impl HoldingWorkSourcePreparation for RefundExportRecoverySources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::finance_refund_export_recovery::lock_finance_refund_export_recovery_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

pub struct FinanceRefundExportRecoveryBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
    pub export_history: Arc<dyn FinanceRefundExportHistoryPort>,
}

impl erpx_finance_server::public::finance_refund_export_recovery_http::FinanceRefundExportRecoveryHttpBackend for FinanceRefundExportRecoveryBackend {
    fn finance_refund_export_recovery<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_refund_export_recovery_http::FinanceRefundExportRecoveryHttpRequest<'a>,
        id: String,
    ) -> erpx_finance_server::public::finance_refund_export_recovery_http::FinanceRefundExportRecoveryHttpFuture<'a, Value> {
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
            let export_history_port = self.export_history.clone();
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
                        destination: "finance/refund-instructions".into(),
                        api: true,
                    },
                    RefundExportRecoverySources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let export_history_port = export_history_port.clone();
                        let id = id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;


                            erpx_finance_server::public::finance_refund_export_recovery::lock_finance_refund_export_recovery_sources(c).await?;
                            let purchased = export_history_port
                                .refund_export_history(
                                    &mut *c,
                                    &current,
                                    &company,
                                    &id,
                                    mode,
                                )
                                .await
                                ?;
                            let read_facts = ReadFacts {
                                has_permission: current.has_permission("finance.read"),
                                purchased,
                                enforcement_disabled: mode
                                    == PackageEnforcementMode::Disabled,
                            };
                            let facts = refund_facts(&current, read_facts);
                            let rows = erpx_finance_server::public::finance_refund_export_recovery::read_finance_refund_export_recovery(
                                c,
                                company.as_str(),
                                &id,
                                &facts,
                            )
                            .await?;

                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_REFUND_EXPORT_RECOVERY_UNAVAILABLE", e))
        })
    }
}

/// Fail-closed refund export history port (waiver W-REFUND-SEAM).
pub struct FailClosedRefundExportHistory;

impl FinanceRefundExportHistoryPort for FailClosedRefundExportHistory {
    fn refund_export_history<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _company: &CompanyId,
        _id: &'a str,
        _mode: PackageEnforcementMode,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::Unavailable,
                "FINANCE_REFUND_EXPORT_HISTORY_UNAVAILABLE",
                "The Finance refund export history is unavailable.",
            )))
        })
    }
}

//! Composition backend for `FinanceRefundWorkspaceHttpBackend`
//! (`finance_refund_workspace_http`, refunds list + workspace GETs):
//! session + Holding audience, Company header, `finance.read`,
//! actor facts (user/branch/department/person aliases, pay/approve
//! permissions). List uses the `finance.banking` purchase gate;

use crate::finance_refund_command::{holding_scope, refund_actor};
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::document_history::{
    FINANCE_DOCUMENT_FOUNDATIONS, FinanceCapabilityPurpose, FinanceDocumentHistoryActor,
    FinanceDocumentHistoryPorts, FinanceDocumentKind, FinanceEnforcementMode, FinancePurchaseCodes,
    FinancePurchasedAccess, require_finance_document_history,
};
use erpx_finance_server::public::downstream_reads::ReadFacts;
use erpx_finance_server::public::finance_refund_workspace::{
    FinanceRefundReadFacts, FinanceRefundWorkspaceFacts, RefundBankScopeInput,
    refund_bank_scope_facts,
};
use erpx_finance_server::public::native_r3_posting_prereq::{
    PostingPrereqPurchasePort, PurchaseVerdict,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    selected_command_authority::require_selected_actor_current,
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use erpx_pms_server::public::feature_availability::assert_production_module_enabled_pg;
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeMap;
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

fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_REFUND_WORKSPACE_CONTEXT_INVALID",
        "The Finance refund workspace context is unavailable.",
    )
}

fn context(current: &AuthorizedWorkContext, company: &CompanyId) -> Result<Value, BusinessError> {
    let value = serde_json::to_value(crate::finance_journal_detail::rendered(current)?)
        .map_err(|_| context_invalid())?;
    let authorized = value.get("companyId").and_then(Value::as_str) == Some(company.as_str())
        && value.get("userId").and_then(Value::as_str) == Some(current.user_id().as_str())
        && value
            .get("permissions")
            .and_then(Value::as_array)
            .is_some_and(|permissions| {
                permissions
                    .iter()
                    .any(|permission| permission.as_str() == Some("finance.read"))
            });
    if !authorized {
        return Err(context_invalid());
    }
    Ok(value)
}

/// Result of the refund document-history purchase check plus the
/// TS bank-evidence workspace facts for one obligation.
pub struct FinanceRefundWorkspacePurchase {
    pub purchased: bool,
    pub facts: FinanceRefundWorkspaceFacts,
}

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
    ) -> erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpFuture<'a, erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpResponse>{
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
                            Ok(erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpResponse {
                                data: rows,
                                context: context(current, &company)?,
                            })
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
    ) -> erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpFuture<'a, erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpResponse>{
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

                            Ok(erpx_finance_server::public::finance_refund_workspace_http::FinanceRefundWorkspaceHttpResponse {
                                data: rows,
                                context: context(current, &company)?,
                            })
                        })
                    },
                )
                .await
                .map_err(|e| business("FINANCE_REFUND_WORKSPACE_UNAVAILABLE", e))
        })
    }
}

fn history_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_REFUND_WORKSPACE_UNAVAILABLE",
        "The Finance refund workspace is unavailable.",
    )
}

fn finance_mode(mode: PackageEnforcementMode) -> FinanceEnforcementMode {
    match mode {
        PackageEnforcementMode::Disabled => FinanceEnforcementMode::Disabled,
        PackageEnforcementMode::Shadow => FinanceEnforcementMode::Shadow,
        PackageEnforcementMode::Enforced => FinanceEnforcementMode::Enforced,
    }
}

fn history_actor(
    current: &AuthorizedWorkContext,
    company: &CompanyId,
) -> FinanceDocumentHistoryActor {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    FinanceDocumentHistoryActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: company.as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        permissions: if current.has_permission("finance.read") {
            vec!["finance.read".to_owned()]
        } else {
            Vec::new()
        },
    }
}

fn source_purchase_value(capability: &'static str, access: &FinancePurchasedAccess) -> Value {
    serde_json::json!({
        "capability": capability,
        "settleExisting": access.settle_existing,
        "history": access.history,
        "revision": access.revision,
    })
}

fn static_refund_capability(capability: &str) -> Option<&'static str> {
    if let Some(foundation) = FINANCE_DOCUMENT_FOUNDATIONS
        .iter()
        .find(|foundation| **foundation == capability)
    {
        return Some(foundation);
    }
    match capability {
        "finance.accounting" => Some("finance.accounting"),
        "finance.banking" => Some("finance.banking"),
        "service.orders" => Some("service.orders"),
        "service.parts-assets" => Some("service.parts-assets"),
        "pos.sales" => Some("pos.sales"),
        "inventory.stock-core" => Some("inventory.stock-core"),
        "manufacturing.materials" => Some("manufacturing.materials"),
        "manufacturing.costs" => Some("manufacturing.costs"),
        "sales.orders" => Some("sales.orders"),
        _ => None,
    }
}

fn refund_denial_code(code: &str) -> &'static str {
    match code {
        "PACKAGE_DRAINING" => "PACKAGE_DRAINING",
        "PACKAGE_INACTIVE" => "PACKAGE_INACTIVE",
        "DEPENDENCY_REQUIRED" => "DEPENDENCY_REQUIRED",
        _ => "PACKAGE_REQUIRED",
    }
}

struct RefundHistoryPorts {
    purchases: Arc<dyn PostingPrereqPurchasePort>,
    mode: FinanceEnforcementMode,
    user_id: String,
    company_id: String,
    assignment_id: String,
}

impl FinanceDocumentHistoryPorts for RefundHistoryPorts {
    fn enforcement_mode<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, FinanceEnforcementMode, BusinessError> {
        Box::pin(async move { Ok(self.mode) })
    }

    fn read_purchased_accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        mode: FinanceEnforcementMode,
        company_id: &'a str,
        capabilities: &'a [&'static str],
    ) -> PgWorkFuture<'a, BTreeMap<String, FinancePurchasedAccess>, BusinessError> {
        self.purchases
            .read_purchased_accesses(connection, mode, company_id, capabilities)
    }

    fn check_purchased_capability<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        mode: FinanceEnforcementMode,
        company_id: &'a str,
        capability: &'a str,
        purpose: FinanceCapabilityPurpose,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if mode == FinanceEnforcementMode::Disabled {
                return Ok(());
            }
            let capability = match static_refund_capability(capability) {
                Some(capability) => capability,
                None => return Err(history_unavailable().into()),
            };
            let wanted = [capability];
            let accesses = self
                .purchases
                .read_purchased_accesses(connection, mode, company_id, &wanted)
                .await?;
            let access = accesses
                .get(capability)
                .ok_or_else(|| PgTransactionError::Business(history_unavailable()))?;
            let (allowed, code) = match purpose {
                FinanceCapabilityPurpose::History => {
                    (access.history, access.codes.history.as_str())
                }
                FinanceCapabilityPurpose::NewWork => {
                    (access.new_work, access.codes.new_work.as_str())
                }
                FinanceCapabilityPurpose::SettleExisting => (
                    access.settle_existing,
                    access.codes.settle_existing.as_str(),
                ),
            };
            if mode == FinanceEnforcementMode::Shadow {
                return Ok(());
            }
            PurchaseVerdict::from_access(allowed, refund_denial_code(code))
                .require()
                .map_err(PgTransactionError::Business)
        })
    }

    fn require_current_authority<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        actor: &'a FinanceDocumentHistoryActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if actor.user_id == self.user_id
                && actor.company_id == self.company_id
                && actor.assignment_id == self.assignment_id
            {
                Ok(())
            } else {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "FINANCE_ACCESS_CHANGED",
                    "Choose a current Finance assignment.",
                )
                .into())
            }
        })
    }
}

async fn refund_module(
    c: &mut PgConnection,
    company: &CompanyId,
    capability: Option<&'static str>,
) -> Result<(), PgTransactionError<BusinessError>> {
    assert_production_module_enabled_pg(c, company.as_str(), "finance").await?;
    if capability == Some("finance.sales-posting") {
        assert_production_module_enabled_pg(c, company.as_str(), "sales").await?;
    }
    if capability == Some("finance.inventory-valuation") {
        assert_production_module_enabled_pg(c, company.as_str(), "procurement").await?;
    }
    Ok(())
}

async fn refund_authority(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    now: i64,
    capability: Option<&'static str>,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !current.has_permission("finance.read") || !current.has_permission("finance.pay") {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        )));
    }
    if !holding_scope(current) {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_TREASURY_REQUIRED",
            "Use the current Company Treasury assignment for this exact instruction.",
        )));
    }
    require_selected_actor_current(c, current, now).await?;
    refund_module(c, company, capability).await
}

async fn refund_authority_ok(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    now: i64,
    capability: Option<&'static str>,
    write: bool,
) -> bool {
    if write && !current.has_permission("finance.write") {
        return false;
    }
    refund_authority(c, current, company, now, capability)
        .await
        .is_ok()
}

pub struct LiveRefundWorkspaceFacts {
    pub purchases: Arc<dyn PostingPrereqPurchasePort>,
    pub clock: Arc<dyn Clock + Send + Sync>,
}

impl FinanceRefundWorkspaceFactsPort for LiveRefundWorkspaceFacts {
    fn refund_workspace_facts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        _holding: &HoldingId,
        company: &CompanyId,
        id: &'a str,
        mode: PackageEnforcementMode,
    ) -> PgWorkFuture<'a, FinanceRefundWorkspacePurchase, BusinessError> {
        let company = company.as_str().to_owned();
        Box::pin(async move {
            let company = CompanyId::new(company).map_err(PgTransactionError::Business)?;
            let finance = finance_mode(mode);
            let actor = history_actor(current, &company);
            let ports = RefundHistoryPorts {
                purchases: self.purchases.clone(),
                mode: finance,
                user_id: actor.user_id.clone(),
                company_id: actor.company_id.clone(),
                assignment_id: actor.assignment_id.clone(),
            };
            let (purchased, source_purchase) = if mode == PackageEnforcementMode::Disabled {
                (false, None)
            } else {
                let outcome = require_finance_document_history(
                    connection,
                    &ports,
                    &actor,
                    FinanceDocumentKind::Refund,
                    id,
                    FinanceCapabilityPurpose::History,
                    false,
                )
                .await?;
                let wanted = [outcome.capability];
                let accesses = self
                    .purchases
                    .read_purchased_accesses(connection, finance, company.as_str(), &wanted)
                    .await?;
                let access = accesses
                    .get(outcome.capability)
                    .ok_or_else(|| PgTransactionError::Business(history_unavailable()))?;
                (
                    true,
                    Some(source_purchase_value(outcome.capability, access)),
                )
            };
            let settle_gate = require_finance_document_history(
                connection,
                &ports,
                &actor,
                FinanceDocumentKind::Refund,
                id,
                FinanceCapabilityPurpose::SettleExisting,
                true,
            )
            .await;
            let settle_capability = match settle_gate {
                Ok(outcome) => Some(outcome.capability),
                Err(PgTransactionError::Business(error))
                    if matches!(
                        error.kind,
                        FailureKind::Forbidden | FailureKind::NotFound | FailureKind::Conflict
                    ) =>
                {
                    None
                }
                Err(error) => return Err(error),
            };
            let history_gate = require_finance_document_history(
                connection,
                &ports,
                &actor,
                FinanceDocumentKind::Refund,
                id,
                FinanceCapabilityPurpose::History,
                true,
            )
            .await
            .map(|outcome| outcome.capability);
            let history_capability = history_gate.as_ref().ok().copied();
            let now = self.clock.now().get();
            let import_authority_ok =
                refund_authority_ok(connection, current, &company, now, settle_capability, true)
                    .await;
            let pay_authority = match history_capability {
                Some(capability) => {
                    refund_authority(connection, current, &company, now, Some(capability)).await
                }
                None => Ok(()),
            };
            let command_actor = refund_actor(current);
            let read_facts = refund_facts(
                current,
                ReadFacts {
                    has_permission: current.has_permission("finance.read"),
                    purchased,
                    enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                },
            );
            let bank = refund_bank_scope_facts(
                connection,
                company.as_str(),
                id,
                &read_facts,
                &command_actor,
                &source_purchase,
                RefundBankScopeInput {
                    settle_capability,
                    history_gate,
                    import_authority_ok,
                    pay_authority,
                },
            )
            .await?;
            Ok(FinanceRefundWorkspacePurchase {
                purchased,
                facts: FinanceRefundWorkspaceFacts {
                    source_purchase,
                    bank_importable: bank.bank_importable,
                    bank_functional_currencies: bank.bank_functional_currencies,
                    bank_candidate_ids: bank.bank_candidate_ids,
                },
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FinanceEnforcementMode, FinancePurchaseCodes, FinancePurchasedAccess,
        PackageEnforcementMode, finance_mode, refund_in_scope, source_purchase_value,
    };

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

    #[test]
    fn finance_mode_maps_package_modes() {
        assert_eq!(
            finance_mode(PackageEnforcementMode::Disabled),
            FinanceEnforcementMode::Disabled
        );
        assert_eq!(
            finance_mode(PackageEnforcementMode::Shadow),
            FinanceEnforcementMode::Shadow
        );
        assert_eq!(
            finance_mode(PackageEnforcementMode::Enforced),
            FinanceEnforcementMode::Enforced
        );
    }

    #[test]
    fn source_purchase_value_carries_capability_axes() {
        let access = FinancePurchasedAccess {
            new_work: true,
            settle_existing: false,
            history: true,
            revision: "rev-1".to_owned(),
            codes: FinancePurchaseCodes {
                new_work: "GRANTED".to_owned(),
                settle_existing: "PACKAGE_REQUIRED".to_owned(),
                history: "GRANTED".to_owned(),
            },
        };
        let value = source_purchase_value("finance.banking", &access);
        assert_eq!(value["capability"], "finance.banking");
        assert_eq!(value["settleExisting"], false);
        assert_eq!(value["history"], true);
        assert_eq!(value["revision"], "rev-1");
    }
}

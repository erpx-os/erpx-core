//! DRAFT r19 (not merged): composition backend for `finance_refund_command_http`.
//!
//! Lead integration: copy to `platform/composition/src/finance_refund_command.rs`, declare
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
use erpx_finance_server::public::finance_refund_command::{
    RefundAttachmentPort, RefundBankImportPort, RefundCommandActor, RefundCommandFacts,
    RefundCommandPorts, RefundConfirm, RefundEvidence, approve_refund_obligation,
    confirm_refund_instruction, export_refund_instructions, import_refund_bank_evidence,
    lock_finance_refund_command_sources, prepare_refund_instruction, record_refund_exception,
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

fn business_refund(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_REFUND_COMMAND_UNAVAILABLE",
            "The refund command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct RefundCommandSources;

impl HoldingWorkSourcePreparation for RefundCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_refund_command_sources(c).await?;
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
pub(crate) fn refund_actor(current: &AuthorizedWorkContext) -> RefundCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    RefundCommandActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        authority: None,
        iam: None,
        holding_id: current.holding_id().as_str().to_owned(),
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

pub(crate) fn holding_scope(current: &AuthorizedWorkContext) -> bool {
    let workspace = current.selection().workspace();
    workspace.branch_id.is_none()
        && workspace.department_id.is_none()
        && matches!(
            current.selection().assignment().scope_kind,
            WorkScopeKind::Holding
        )
}

struct Inspect<'a> {
    holding: &'a HoldingId,
    company: &'a CompanyId,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    capability: &'a str,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
}

async fn inspect_allowed(
    c: &mut PgConnection,
    a: Inspect<'_>,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    if a.mode == PackageEnforcementMode::Disabled {
        return Ok((false, None));
    }
    let inspection =
        PgCompanyPurchaseReader::new(a.holding.clone(), a.company.clone(), &mut *c, a.catalogue)
            .inspect(
                &PurchaseRequest {
                    capabilities: vec![a.capability.to_owned()],
                    purpose: a.purpose,
                    mode: a.mode,
                },
                a.now,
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

pub struct FinanceRefundCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,

    /// Files staged attachment-proof binding. `None` fails
    /// closed only when the confirm path supplies attachment
    /// sets (owner `unavailable`); no composition implementation
    /// exists yet.
    pub attachment: Option<Arc<dyn RefundAttachmentPort>>,
    /// Banking scoped bank-import execution (witness-augmented).
    /// `None` fails closed on the bank-evidence path (owner
    /// `unavailable`); no composition implementation exists yet.
    pub bank_import: Option<Arc<dyn RefundBankImportPort>>,
}

impl FinanceRefundCommandBackend {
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

impl erpx_finance_server::public::finance_refund_command_http::FinanceRefundCommandHttpBackend
    for FinanceRefundCommandBackend
{
    fn approve<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_refund_command_http::FinanceRefundApproveRequest<'a>,
    ) -> erpx_finance_server::public::finance_refund_command_http::FinanceRefundCommandHttpFuture<'a, erpx_finance_server::public::finance_refund_command::RefundApproveResult>{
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
            let obligation_id = request.obligation_id.to_owned();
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
                        destination: "finance/refunds".into(),
                        api: true,
                    },
                    RefundCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let obligation_id = obligation_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.approve")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                Inspect {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::SettleExisting,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            let (strict_purchased, strict_witness) = (purchased, None);
                            lock_finance_refund_command_sources(c).await?;
                            let actor = refund_actor(current);
                            let facts = RefundCommandFacts {
                                has_read_permission: current.has_permission("finance.read"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                strict_purchased,
                                // The fresh-actor recheck above just proved currency on
                                // this unit; the owner consumes this only on the marked
                                // confirm / bank-evidence paths.
                                authority_current: true,
                                holding_scoped: holding_scope(current),
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = approve_refund_obligation(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &obligation_id,
                                &input,
                                clock.now().get(),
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
                            if let Some(witness) = &strict_witness {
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
                .map_err(business_refund)
        })
    }
    fn prepare<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_refund_command_http::FinanceRefundPrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_refund_command_http::FinanceRefundCommandHttpFuture<'a, erpx_finance_server::public::finance_refund_command::RefundPrepareResult>{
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
            let obligation_id = request.obligation_id.to_owned();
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
                        permission: ("finance.pay").into(),
                        module: Some("finance".into()),
                        destination: "finance/refunds".into(),
                        api: true,
                    },
                    RefundCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let obligation_id = obligation_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.pay")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                Inspect {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::SettleExisting,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            let (strict_purchased, strict_witness) = (purchased, None);
                            lock_finance_refund_command_sources(c).await?;
                            let actor = refund_actor(current);
                            let facts = RefundCommandFacts {
                                has_read_permission: current.has_permission("finance.read"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                strict_purchased,
                                // The fresh-actor recheck above just proved currency on
                                // this unit; the owner consumes this only on the marked
                                // confirm / bank-evidence paths.
                                authority_current: true,
                                holding_scoped: holding_scope(current),
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = prepare_refund_instruction(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &obligation_id,
                                &input,
                                clock.now().get(),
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
                            if let Some(witness) = &strict_witness {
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
                .map_err(business_refund)
        })
    }
    fn export<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_refund_command_http::FinanceRefundExportRequest<'a>,
    ) -> erpx_finance_server::public::finance_refund_command_http::FinanceRefundCommandHttpFuture<'a, erpx_finance_server::public::finance_refund_command::RefundExportResult>{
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
                        permission: ("finance.pay").into(),
                        module: Some("finance".into()),
                        destination: "finance/refund-instructions".into(),
                        api: true,
                    },
                    RefundCommandSources,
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
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.pay")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                Inspect {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::SettleExisting,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            let (strict_purchased, strict_witness) = (purchased, None);
                            lock_finance_refund_command_sources(c).await?;
                            let actor = refund_actor(current);
                            let facts = RefundCommandFacts {
                                has_read_permission: current.has_permission("finance.read"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                strict_purchased,
                                // The fresh-actor recheck above just proved currency on
                                // this unit; the owner consumes this only on the marked
                                // confirm / bank-evidence paths.
                                authority_current: true,
                                holding_scoped: holding_scope(current),
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = export_refund_instructions(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &input,
                                clock.now().get(),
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
                            if let Some(witness) = &strict_witness {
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
                .map_err(business_refund)
        })
    }
    fn bank_evidence<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_refund_command_http::FinanceRefundBankEvidenceRequest<'a>,
    ) -> erpx_finance_server::public::finance_refund_command_http::FinanceRefundCommandHttpFuture<'a, serde_json::Value>{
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
            let instruction_id = request.instruction_id.to_owned();
            let attachment = self.attachment.clone();
            let bank_import = self.bank_import.clone();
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
                        permission: ("finance.pay").into(),
                        module: Some("finance".into()),
                        destination: "finance/refund-instructions".into(),
                        api: true,
                    },
                    RefundCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let instruction_id = instruction_id.clone();
                        let attachment = attachment.clone();
                        let bank_import = bank_import.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.pay")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                Inspect {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::SettleExisting,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            let (strict_purchased, strict_witness) =
                                if mode == PackageEnforcementMode::Disabled {
                                    (false, None)
                                } else {
                                    inspect_allowed(
                                        c,
                                        Inspect {
                                            holding: &holding,
                                            company: &company,
                                            catalogue: &catalogue,
                                            mode: PackageEnforcementMode::Enforced,
                                            capability: "finance.banking",
                                            purpose: CapabilityPurpose::SettleExisting,
                                            now: clock.now(),
                                        },
                                    )
                                    .await?
                                };
                            lock_finance_refund_command_sources(c).await?;
                            let actor = refund_actor(current);
                            let facts = RefundCommandFacts {
                                has_read_permission: current.has_permission("finance.read"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                strict_purchased,
                                // The fresh-actor recheck above just proved currency on
                                // this unit; the owner consumes this only on the marked
                                // confirm / bank-evidence paths.
                                authority_current: true,
                                holding_scoped: holding_scope(current),
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let ports = RefundCommandPorts {
                                attachment: attachment.as_deref(),
                                bank_import: bank_import.as_deref(),
                            };
                            let result = import_refund_bank_evidence(
                                c,
                                &actor,
                                &facts,
                                &ports,
                                RefundEvidence {
                                    command: &command_key,
                                    instruction_id: &instruction_id,
                                    input: &input,
                                    now: clock.now().get(),
                                },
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
                            if let Some(witness) = &strict_witness {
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
                .map_err(business_refund)
        })
    }
    fn confirm<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_refund_command_http::FinanceRefundConfirmRequest<'a>,
    ) -> erpx_finance_server::public::finance_refund_command_http::FinanceRefundCommandHttpFuture<'a, erpx_finance_server::public::finance_refund_command::RefundConfirmResult>{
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
            let instruction_id = request.instruction_id.to_owned();
            let attachment = self.attachment.clone();
            let bank_import = self.bank_import.clone();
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
                        permission: ("finance.pay").into(),
                        module: Some("finance".into()),
                        destination: "finance/refund-instructions".into(),
                        api: true,
                    },
                    RefundCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let instruction_id = instruction_id.clone();
                        let attachment = attachment.clone();
                        let bank_import = bank_import.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.pay")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                Inspect {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::SettleExisting,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            let (strict_purchased, strict_witness) =
                                if mode == PackageEnforcementMode::Disabled {
                                    (false, None)
                                } else {
                                    inspect_allowed(
                                        c,
                                        Inspect {
                                            holding: &holding,
                                            company: &company,
                                            catalogue: &catalogue,
                                            mode: PackageEnforcementMode::Enforced,
                                            capability: "finance.banking",
                                            purpose: CapabilityPurpose::SettleExisting,
                                            now: clock.now(),
                                        },
                                    )
                                    .await?
                                };
                            lock_finance_refund_command_sources(c).await?;
                            let actor = refund_actor(current);
                            let facts = RefundCommandFacts {
                                has_read_permission: current.has_permission("finance.read"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                strict_purchased,
                                // The fresh-actor recheck above just proved currency on
                                // this unit; the owner consumes this only on the marked
                                // confirm / bank-evidence paths.
                                authority_current: true,
                                holding_scoped: holding_scope(current),
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let ports = RefundCommandPorts {
                                attachment: attachment.as_deref(),
                                bank_import: bank_import.as_deref(),
                            };
                            let result = confirm_refund_instruction(
                                c,
                                &actor,
                                &facts,
                                &ports,
                                RefundConfirm {
                                    command: &command_key,
                                    instruction_id: &instruction_id,
                                    input: &input,
                                    now: clock.now().get(),
                                },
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
                            if let Some(witness) = &strict_witness {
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
                .map_err(business_refund)
        })
    }
    fn exception<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_refund_command_http::FinanceRefundExceptionRequest<'a>,
    ) -> erpx_finance_server::public::finance_refund_command_http::FinanceRefundCommandHttpFuture<'a, erpx_finance_server::public::finance_refund_command::RefundExceptionResult>{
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
            let instruction_id = request.instruction_id.to_owned();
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
                        permission: ("finance.read").into(),
                        module: Some("finance".into()),
                        destination: "finance/refund-instructions".into(),
                        api: true,
                    },
                    RefundCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let instruction_id = instruction_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.read")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                Inspect {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::SettleExisting,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            let (strict_purchased, strict_witness) = (purchased, None);
                            lock_finance_refund_command_sources(c).await?;
                            let actor = refund_actor(current);
                            let facts = RefundCommandFacts {
                                has_read_permission: current.has_permission("finance.read"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                strict_purchased,
                                // The fresh-actor recheck above just proved currency on
                                // this unit; the owner consumes this only on the marked
                                // confirm / bank-evidence paths.
                                authority_current: true,
                                holding_scoped: holding_scope(current),
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = record_refund_exception(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &instruction_id,
                                &input,
                                clock.now().get(),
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
                            if let Some(witness) = &strict_witness {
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
                .map_err(business_refund)
        })
    }
}

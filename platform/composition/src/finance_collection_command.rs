//! DRAFT r19 (not merged): composition backend for `finance_collection_command_http`.
//!
//! Lead integration: copy to `platform/composition/src/finance_collection_command.rs`, declare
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
use erpx_finance_server::public::finance_collection_command::{
    DecideCollection, FinanceCollectionCommandActor, FinanceCollectionCommandFacts,
    decide_collection_case, lock_finance_collection_command_sources, prepare_collection_case,
    revise_collection_case,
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

fn business_collection(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_COLLECTION_COMMAND_UNAVAILABLE",
            "The collection command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct CollectionCommandSources;

impl HoldingWorkSourcePreparation for CollectionCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_collection_command_sources(c).await?;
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
fn collection_actor(current: &AuthorizedWorkContext) -> FinanceCollectionCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    FinanceCollectionCommandActor {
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

struct InspectArgs<'a> {
    c: &'a mut PgConnection,
    holding: &'a HoldingId,
    company: &'a CompanyId,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    capability: &'a str,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
}

async fn inspect_allowed(
    args: InspectArgs<'_>,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    let InspectArgs {
        c,
        holding,
        company,
        catalogue,
        mode,
        capability,
        purpose,
        now,
    } = args;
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

pub struct FinanceCollectionCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl FinanceCollectionCommandBackend {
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

impl erpx_finance_server::public::finance_collection_command_http::FinanceCollectionCommandHttpBackend for FinanceCollectionCommandBackend {
    fn prepare<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_collection_command_http::FinanceCollectionPrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_collection_command_http::FinanceCollectionCommandHttpFuture<'a, erpx_finance_server::public::finance_collection_command::PreparedCollectionResult> {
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
                        permission: ("finance.write").into(),
                        module: Some("finance".into()),
                        destination: "finance/collection-cases".into(),
                        api: true,
                    },
                    CollectionCommandSources,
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
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_allowed(InspectArgs {
                                c: &mut *c,
                                holding: &holding,
                                company: &company,
                                catalogue: &catalogue,
                                mode,
                                capability: "finance.receivables",
                                purpose: CapabilityPurpose::SettleExisting,
                                now: clock.now(),
                            }).await?;
                            lock_finance_collection_command_sources(c).await?;
                            let actor = collection_actor(current);
                            let facts = FinanceCollectionCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = prepare_collection_case(c, &actor, &facts, &command_key, &input, clock.now().get()).await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(c, &holding, &company, &catalogue, witness, clock.now()).await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_collection)
        })
    }

    fn revise<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_collection_command_http::FinanceCollectionReviseRequest<'a>,
    ) -> erpx_finance_server::public::finance_collection_command_http::FinanceCollectionCommandHttpFuture<'a, erpx_finance_server::public::finance_collection_command::RevisedCollectionResult> {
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
            let case_id = request.case_id.to_owned();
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
                        destination: "finance/collection-cases".into(),
                        api: true,
                    },
                    CollectionCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let case_id = case_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_allowed(InspectArgs {
                                c: &mut *c,
                                holding: &holding,
                                company: &company,
                                catalogue: &catalogue,
                                mode,
                                capability: "finance.receivables",
                                purpose: CapabilityPurpose::SettleExisting,
                                now: clock.now(),
                            }).await?;
                            lock_finance_collection_command_sources(c).await?;
                            let actor = collection_actor(current);
                            let facts = FinanceCollectionCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = revise_collection_case(c, &actor, &facts, &command_key, &case_id, &input, clock.now().get()).await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(c, &holding, &company, &catalogue, witness, clock.now()).await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_collection)
        })
    }

    fn decide<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_collection_command_http::FinanceCollectionDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_collection_command_http::FinanceCollectionCommandHttpFuture<'a, erpx_finance_server::public::finance_collection_command::DecidedCollectionResult> {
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
            let case_id = request.case_id.to_owned();
            let action = request.action;
            let permission = if action == "approve" {
                "finance.approve"
            } else {
                "finance.write"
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
                        destination: "finance/collection-cases".into(),
                        api: true,
                    },
                    CollectionCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let case_id = case_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission(permission)?;
                            let (purchased, witness) = inspect_allowed(InspectArgs {
                                c: &mut *c,
                                holding: &holding,
                                company: &company,
                                catalogue: &catalogue,
                                mode,
                                capability: "finance.receivables",
                                purpose: CapabilityPurpose::SettleExisting,
                                now: clock.now(),
                            }).await?;
                            lock_finance_collection_command_sources(c).await?;
                            let actor = collection_actor(current);
                            let facts = FinanceCollectionCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = decide_collection_case(c, DecideCollection {
                                actor: &actor,
                                facts: &facts,
                                command: &command_key,
                                case_id: &case_id,
                                action,
                                input: &input,
                                now: clock.now().get(),
                            }).await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(c, &holding, &company, &catalogue, witness, clock.now()).await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_collection)
        })
    }
}

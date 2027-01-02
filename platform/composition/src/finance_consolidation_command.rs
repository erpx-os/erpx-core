//! DRAFT r19 (not merged): composition backend for `finance_consolidation_command_http`.
//!
//! Lead integration: copy to `platform/composition/src/finance_consolidation_command.rs`, declare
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
use erpx_finance_server::public::finance_consolidation_command::{
    ConsolidationCommandActor, ConsolidationCommandFacts, ConsolidationEliminationDecisionRequest,
    ConsolidationRunDecisionRequest, create_consolidation_elimination, create_consolidation_run,
    decide_consolidation_elimination, decide_consolidation_run,
    lock_finance_consolidation_command_sources,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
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

fn business_consolidation(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_CONSOLIDATION_COMMAND_UNAVAILABLE",
            "The consolidation command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct ConsolidationCommandSources;

impl HoldingWorkSourcePreparation for ConsolidationCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_consolidation_command_sources(c).await?;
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
fn consolidation_actor(current: &AuthorizedWorkContext) -> ConsolidationCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    ConsolidationCommandActor {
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

fn holding_scope(current: &AuthorizedWorkContext) -> bool {
    let workspace = current.selection().workspace();
    workspace.branch_id.is_none()
        && workspace.department_id.is_none()
        && matches!(
            current.selection().assignment().scope_kind,
            WorkScopeKind::Holding
        )
}

struct PurchaseScope<'a> {
    holding: &'a HoldingId,
    company: &'a CompanyId,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
}

async fn inspect_allowed(
    c: &mut PgConnection,
    scope: &PurchaseScope<'_>,
    capability: &str,
    purpose: CapabilityPurpose,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    if scope.mode == PackageEnforcementMode::Disabled {
        return Ok((false, None));
    }
    let inspection = PgCompanyPurchaseReader::new(
        scope.holding.clone(),
        scope.company.clone(),
        &mut *c,
        scope.catalogue,
    )
    .inspect(
        &PurchaseRequest {
            capabilities: vec![capability.to_owned()],
            purpose,
            mode: scope.mode,
        },
        scope.now,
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

async fn revalidate_witnesses(
    c: &mut PgConnection,
    holding: &HoldingId,
    witnesses: &[(CompanyId, PurchaseWitness)],
    catalogue: &CommercialCatalogue,
    now: TimestampMillis,
) -> Result<(), Error> {
    for (company, witness) in witnesses {
        revalidate_allowed(c, holding, company, catalogue, witness, now).await?;
    }
    Ok(())
}

pub struct FinanceConsolidationCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl FinanceConsolidationCommandBackend {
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

fn dedup_companies(companies: &[String]) -> Vec<String> {
    let mut deduped: Vec<String> = Vec::new();
    for company in companies {
        if !company.is_empty() && !deduped.contains(company) {
            deduped.push(company.clone());
        }
    }
    deduped
}

/// Actor-company `finance.advanced` at `purpose` plus each source
/// Company at `finance.accounting` history (the TS
/// `groupCompanyPurchases` scopes), returning each side's purchase
/// fact and the witnesses to revalidate after the owner command.
/// Adapted from `finance_group_edition_command.rs`.
#[allow(clippy::too_many_arguments)]
async fn inspect_group_scopes(
    c: &mut PgConnection,
    holding: &HoldingId,
    actor_company: &CompanyId,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    purpose: CapabilityPurpose,
    source_companies: &[String],
    now: TimestampMillis,
) -> Result<(bool, bool, Vec<(CompanyId, PurchaseWitness)>), Error> {
    let (advanced_purchased, advanced_witness) = inspect_allowed(
        c,
        &PurchaseScope {
            holding,
            company: actor_company,
            catalogue,
            mode,
            now,
        },
        "finance.advanced",
        purpose,
    )
    .await?;
    let mut witnesses = Vec::new();
    if let Some(witness) = advanced_witness {
        witnesses.push((actor_company.clone(), witness));
    }
    let mut history_purchased = true;
    for company in source_companies {
        let company_id = CompanyId::new(company.clone())?;
        let (source_purchased, witness) = inspect_allowed(
            c,
            &PurchaseScope {
                holding,
                company: &company_id,
                catalogue,
                mode,
                now,
            },
            "finance.accounting",
            CapabilityPurpose::History,
        )
        .await?;
        history_purchased = history_purchased && source_purchased;
        if let Some(witness) = witness {
            witnesses.push((company_id, witness));
        }
    }
    Ok((advanced_purchased, history_purchased, witnesses))
}

/// Registered plan `finance_rd_group_entity_active` verbatim
/// (`$1` bind): every active group-entity Company in this Holding
/// (the TS `registeredGroupPurchases` scopes).
async fn registered_group_companies(
    c: &mut PgConnection,
    holding: &HoldingId,
) -> Result<Vec<String>, Error> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT company_id FROM finance_group_entities WHERE holding_id=$1 AND status='active'",
    )
    .bind(holding.as_str())
    .fetch_all(&mut *c)
    .await?;
    Ok(dedup_companies(&rows))
}

impl erpx_finance_server::public::finance_consolidation_command_http::FinanceConsolidationCommandHttpBackend for FinanceConsolidationCommandBackend {
    fn create_run<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_consolidation_command_http::FinanceConsolidationCreateRunRequest<'a>,
    ) -> erpx_finance_server::public::finance_consolidation_command_http::FinanceConsolidationCommandHttpFuture<'a, erpx_finance_server::public::finance_consolidation_command::ConsolidationRunResult> {
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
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
                    proof,
                    move || mutation_workspace(captured, &input_company),
                    WorkAuthorizationRequest {
                        permission: ("finance.write").into(),
                        module: Some("finance".into()),
                        destination: "finance/consolidation-runs".into(),
                        api: true,
                    },
                    ConsolidationCommandSources,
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
                            let history_enforced = mode == PackageEnforcementMode::Enforced;
                            let source_companies = registered_group_companies(c, &holding).await?;
                            let (purchased, history_purchased, witnesses) = inspect_group_scopes(
                                c, &holding, &company, &catalogue, mode,
                                CapabilityPurpose::SettleExisting, &source_companies, clock.now(),
                            ).await?;
                            lock_finance_consolidation_command_sources(c).await?;
                            let actor = consolidation_actor(current);
                            let facts = ConsolidationCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                holding_scoped: holding_scope(current),
                                purchased,
                                history_purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                                history_enforced,
                            };
                            let result = create_consolidation_run(c, &actor, &facts, &command_key, &input, clock.now().get()).await?;
                            revalidate_witnesses(c, &holding, &witnesses, &catalogue, clock.now()).await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_consolidation)
        })
    }
    fn decide_run<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_consolidation_command_http::FinanceConsolidationDecideRunRequest<'a>,
    ) -> erpx_finance_server::public::finance_consolidation_command_http::FinanceConsolidationCommandHttpFuture<'a, erpx_finance_server::public::finance_consolidation_command::ConsolidationRunDecisionResult> {
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let input_company = company.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let input = request.input.clone();
            let run_id = request.run_id.to_owned();
            let action = request.action;
            let permission = if action == "review" {
                "finance.write"
            } else {
                "finance.approve"
            };
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || mutation_workspace(captured, &input_company),
                    WorkAuthorizationRequest {
                        permission: (permission).into(),
                        module: Some("finance".into()),
                        destination: "finance/consolidation-runs".into(),
                        api: true,
                    },
                    ConsolidationCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let run_id = run_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission(permission)?;
                            let history_enforced = mode == PackageEnforcementMode::Enforced;
                            let source_companies = registered_group_companies(c, &holding).await?;
                            let (purchased, history_purchased, witnesses) = inspect_group_scopes(
                                c, &holding, &company, &catalogue, mode,
                                CapabilityPurpose::SettleExisting, &source_companies, clock.now(),
                            ).await?;
                            lock_finance_consolidation_command_sources(c).await?;
                            let actor = consolidation_actor(current);
                            let facts = ConsolidationCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                holding_scoped: holding_scope(current),
                                purchased,
                                history_purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                                history_enforced,
                            };
                            let result = decide_consolidation_run(c, ConsolidationRunDecisionRequest { actor: &actor, facts: &facts, command: &command_key, run_id: &run_id, action, input: &input, now: clock.now().get() }).await?;
                            revalidate_witnesses(c, &holding, &witnesses, &catalogue, clock.now()).await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_consolidation)
        })
    }
    fn create_elimination<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_consolidation_command_http::FinanceConsolidationCreateEliminationRequest<'a>,
    ) -> erpx_finance_server::public::finance_consolidation_command_http::FinanceConsolidationCommandHttpFuture<'a, erpx_finance_server::public::finance_consolidation_command::ConsolidationEliminationResult> {
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let input_company = company.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let input = request.input.clone();
            let run_id = request.run_id.to_owned();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || mutation_workspace(captured, &input_company),
                    WorkAuthorizationRequest {
                        permission: ("finance.write").into(),
                        module: Some("finance".into()),
                        destination: "finance/consolidation-runs".into(),
                        api: true,
                    },
                    ConsolidationCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let run_id = run_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let history_enforced = mode == PackageEnforcementMode::Enforced;
                            let source_companies = registered_group_companies(c, &holding).await?;
                            let (purchased, history_purchased, witnesses) = inspect_group_scopes(
                                c, &holding, &company, &catalogue, mode,
                                CapabilityPurpose::SettleExisting, &source_companies, clock.now(),
                            ).await?;
                            lock_finance_consolidation_command_sources(c).await?;
                            let actor = consolidation_actor(current);
                            let facts = ConsolidationCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                holding_scoped: holding_scope(current),
                                purchased,
                                history_purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                                history_enforced,
                            };
                            let result = create_consolidation_elimination(c, &actor, &facts, &command_key, &run_id, &input, clock.now().get()).await?;
                            revalidate_witnesses(c, &holding, &witnesses, &catalogue, clock.now()).await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_consolidation)
        })
    }
    fn decide_elimination<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_consolidation_command_http::FinanceConsolidationDecideEliminationRequest<'a>,
    ) -> erpx_finance_server::public::finance_consolidation_command_http::FinanceConsolidationCommandHttpFuture<'a, erpx_finance_server::public::finance_consolidation_command::ConsolidationEliminationDecisionResult> {
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let input_company = company.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let input = request.input.clone();
            let elimination_id = request.elimination_id.to_owned();
            let action = request.action;
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || mutation_workspace(captured, &input_company),
                    WorkAuthorizationRequest {
                        permission: ("finance.approve").into(),
                        module: Some("finance".into()),
                        destination: "finance/consolidation-eliminations".into(),
                        api: true,
                    },
                    ConsolidationCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let elimination_id = elimination_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.approve")?;
                            let history_enforced = mode == PackageEnforcementMode::Enforced;
                            let source_companies = registered_group_companies(c, &holding).await?;
                            let (purchased, history_purchased, witnesses) = inspect_group_scopes(
                                c, &holding, &company, &catalogue, mode,
                                CapabilityPurpose::SettleExisting, &source_companies, clock.now(),
                            ).await?;
                            lock_finance_consolidation_command_sources(c).await?;
                            let actor = consolidation_actor(current);
                            let facts = ConsolidationCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                holding_scoped: holding_scope(current),
                                purchased,
                                history_purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                                history_enforced,
                            };
                            let result = decide_consolidation_elimination(c, ConsolidationEliminationDecisionRequest { actor: &actor, facts: &facts, command: &command_key, elimination_id: &elimination_id, action, input: &input, now: clock.now().get() }).await?;
                            revalidate_witnesses(c, &holding, &witnesses, &catalogue, clock.now()).await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_consolidation)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{CapturedHoldingMutation, mutation_workspace};
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderValue};
    use erpx_platform_shared_server::public::CompanyId;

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

    fn resolve(headers: &HeaderMap) -> Result<super::HoldingWorkspaceRequest, super::BusinessError> {
        mutation_workspace(
            CapturedHoldingMutation::capture(headers, None, None),
            &CompanyId::new("co-a").unwrap(),
        )
    }

    #[test]
    fn mutation_resolves_complete_expected_selection() {
        let request = resolve(&complete()).unwrap();
        assert!(request.mutation);
        assert_eq!(request.company_id.as_str(), "co-a");
        let expected = request.expected.unwrap();
        assert_eq!(expected.revision, 7);
        assert_eq!(expected.assignment_id.as_str(), "grant-1");
        assert_eq!(expected.assignment_version, 3);
    }

    #[test]
    fn mutation_rejects_missing_and_partial_stamps() {
        for headers in [
            headers(&[("x-erpx-context-company", "co-a")]),
            headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-assignment-version", "3"),
                ("x-erpx-context-assignment", "grant-1"),
            ]),
            headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-revision", "7"),
                ("x-erpx-context-assignment-version", "3"),
            ]),
            headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-revision", "7"),
                ("x-erpx-context-assignment", "grant-1"),
            ]),
            HeaderMap::new(),
        ] {
            let error = resolve(&headers).unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        }
    }

    #[test]
    fn mutation_rejects_non_canonical_stamps() {
        for (revision, version) in [("seven", "3"), ("07", "3"), ("7", "three"), ("7", "0")] {
            let headers = headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-revision", revision),
                ("x-erpx-context-assignment", "grant-1"),
                ("x-erpx-context-assignment-version", version),
            ]);
            let error = resolve(&headers).unwrap_err();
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

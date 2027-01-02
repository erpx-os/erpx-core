//! Native Finance ownership-edition composition backend.
//!
//! Payments-shaped backend for
//! `POST .../finance/ownership-editions` and
//! `POST .../finance/ownership-editions/{id}/approve|reject`,
//! mirroring `FinanceInstrumentCommandBackend` in
//! `finance_instrument_command.rs`: Account session + Holding
//! audience, Company from the gateway context header, the
//! write/approve permissions, the Holding-scope fact and the
//! purchase gates rechecked inside the Holding unit, then the
//! owner lock + command on that unit. The TS
//! `withFinancePurchasedCommand` wrappers inspect TWO purchase
//! scopes per operation: the actor Company's `finance.advanced`
//! (prepare new-work, decide settle-existing) and, per source
//! Company, `finance.accounting` at history purpose — the
//! input investor/investee Companies on prepare
//! (`groupCompanyPurchases`), the retained record's investor /
//! investee Companies on decide (`groupRecordPurchases` over
//! `finance_rd_group_purchase_ownership_row` +
//! `finance_rd_group_entity_ids`, mirrored with the same SQL
//! below). Every inspection witness is revalidated after the
//! owner command on its own Company reader, exactly like the
//! single-scope landed backends.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, PurchaseWitness, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_ownership_edition_command::{
    FinanceOwnershipEditionCommandActor, FinanceOwnershipEditionCommandFacts,
    OwnershipEditionDecisionRequest, decide_ownership_edition,
    lock_finance_ownership_edition_command_sources, prepare_ownership_edition,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;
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

fn ownership_edition(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(error)
            if error.code == "TRANSACTION_COMMIT_AMBIGUOUS" =>
        {
            BusinessError::new(
                FailureKind::Unavailable,
                "FINANCE_OWNERSHIP_EDITION_OUTCOME_UNKNOWN",
                "The ownership edition outcome is unknown. Retry with the same command key to resolve it.",
            )
        }
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_OWNERSHIP_EDITION_COMMAND_UNAVAILABLE",
            "The ownership edition command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct OwnershipEditionCommandSources;

impl HoldingWorkSourcePreparation for OwnershipEditionCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_ownership_edition_command_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. The TS authority/iam facts stay
/// unset: no synchronous composition accessor exposes the TS
/// WorkContext projections, so Rust-written receipts are
/// self-consistent while a TS-minted key replayed here fails
/// closed as an idempotency conflict (lead probe decides whether
/// byte parity is required before pinning). The linked person
/// user ids are wired from the command IAM metadata, which does
/// expose them synchronously.
fn ownership_edition_actor(current: &AuthorizedWorkContext) -> FinanceOwnershipEditionCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    FinanceOwnershipEditionCommandActor {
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
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
    }
}

/// TS purchase scopes for one ownership operation: the actor
/// Company's `finance.advanced` at the command purpose merged
/// with every distinct source Company's `finance.accounting`
/// at history purpose. Returns the combined purchased fact
/// (owner rechecks it) and one witness per inspected Company,
/// each minted by that Company's reader.
struct OwnershipScopesArgs<'a> {
    c: &'a mut PgConnection,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    mode: PackageEnforcementMode,
    clock: &'a Arc<dyn Clock + Send + Sync>,
    actor_company: CompanyId,
    source_companies: Vec<CompanyId>,
    actor_purpose: CapabilityPurpose,
}

async fn inspect_ownership_scopes(
    args: OwnershipScopesArgs<'_>,
) -> Result<(bool, Vec<(CompanyId, PurchaseWitness)>), PgTransactionError<BusinessError>> {
    let OwnershipScopesArgs {
        c,
        holding,
        catalogue,
        mode,
        clock,
        actor_company,
        source_companies,
        actor_purpose,
    } = args;
    let mut purchased = true;
    let mut witnesses = Vec::new();
    let actor_inspection =
        PgCompanyPurchaseReader::new(holding.clone(), actor_company.clone(), &mut *c, &catalogue)
            .inspect(
                &PurchaseRequest {
                    capabilities: vec!["finance.advanced".into()],
                    purpose: actor_purpose,
                    mode,
                },
                clock.now(),
            )
            .await?;
    actor_inspection.require_allowed()?;
    purchased &= actor_inspection
        .access
        .iter()
        .all(|access| access.allowed_by_mode);
    witnesses.push((actor_company, actor_inspection.witness));
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for source_company in source_companies {
        if !seen.insert(source_company.as_str().to_owned()) {
            continue;
        }
        let inspection = PgCompanyPurchaseReader::new(
            holding.clone(),
            source_company.clone(),
            &mut *c,
            &catalogue,
        )
        .inspect(
            &PurchaseRequest {
                capabilities: vec!["finance.accounting".into()],
                purpose: CapabilityPurpose::History,
                mode,
            },
            clock.now(),
        )
        .await?;
        let _witness = inspection.require_allowed()?.clone();
        purchased &= inspection
            .access
            .iter()
            .all(|access| access.allowed_by_mode);
        witnesses.push((source_company, inspection.witness));
    }
    Ok((purchased, witnesses))
}

/// TS `groupRecordPurchases(..., "ownership", id)` port: the
/// retained record's investor/investee entity ids through
/// `finance_rd_group_purchase_ownership_row`, then their
/// Companies through `finance_rd_group_entity_ids` (same SQL,
/// renumbered). A missing record yields no source scopes; the
/// owner read then surfaces the retained not-found error.
async fn ownership_record_purchase_companies(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    ownership_id: &str,
) -> Result<Vec<CompanyId>, PgTransactionError<BusinessError>> {
    let row = sqlx::query(
        "SELECT investor_entity_id,investee_entity_id FROM finance_ownership_interests WHERE id=$1 AND holding_id=$2 AND company_id=$3",
    )
    .bind(ownership_id)
    .bind(holding.as_str())
    .bind(company.as_str())
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Ok(Vec::new());
    };
    let investor: String = row.try_get("investor_entity_id")?;
    let investee: String = row.try_get("investee_entity_id")?;
    let joined = format!("{investor},{investee}");
    let rows = sqlx::query(
        "SELECT company_id FROM finance_group_entities WHERE holding_id=$1 AND id = ANY(string_to_array($2::text,','))",
    )
    .bind(holding.as_str())
    .bind(joined)
    .fetch_all(&mut *c)
    .await?;
    let mut companies = Vec::new();
    for row in rows {
        let company_id: String = row.try_get("company_id")?;
        companies.push(CompanyId::new(company_id)?);
    }
    Ok(companies)
}

pub struct FinanceOwnershipEditionCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_ownership_edition_command_http::FinanceOwnershipEditionCommandHttpBackend
    for FinanceOwnershipEditionCommandBackend
{

    fn prepare<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_ownership_edition_command_http::FinanceOwnershipEditionPrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_ownership_edition_command_http::FinanceOwnershipEditionCommandHttpFuture<'a, erpx_finance_server::public::finance_ownership_edition_command::PreparedOwnershipEditionResult> {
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
                        permission: "finance.write".into(),
                        module: Some("finance".into()),
                        destination: "finance/ownership-editions".into(),
                        api: true,
                    },
                    OwnershipEditionCommandSources,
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
                            let (facts, witnesses) = if mode == PackageEnforcementMode::Disabled {
                                (
                                    FinanceOwnershipEditionCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
                                        has_holding_scope: current
                                            .selection()
                                            .assignment()
                                            .scope_kind
                                            == WorkScopeKind::Holding,
                                        purchased: false,
                                        enforcement_disabled: true,
                                    },
                                    Vec::new(),
                                )
                            } else {
                                let (purchased, witnesses) = inspect_ownership_scopes(
                                    OwnershipScopesArgs {
                                        c: &mut *c,
                                        holding: holding.clone(),
                                        catalogue: catalogue.clone(),
                                        mode,
                                        clock: &clock,
                                        actor_company: company.clone(),
                                        source_companies: vec![
                                            CompanyId::new(input.investor_company_id.clone())?,
                                            CompanyId::new(input.investee_company_id.clone())?,
                                        ],
                                        actor_purpose: CapabilityPurpose::NewWork,
                                    },
                                )
                                .await?;
                                (
                                    FinanceOwnershipEditionCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
                                        has_holding_scope: current
                                            .selection()
                                            .assignment()
                                            .scope_kind
                                            == WorkScopeKind::Holding,
                                        purchased,
                                        enforcement_disabled: false,
                                    },
                                    witnesses,
                                )
                            };
                            lock_finance_ownership_edition_command_sources(c).await?;
                            let actor = ownership_edition_actor(current);
                            let result = prepare_ownership_edition(c, &actor, &facts, &command_key, &input, clock.now().get()).await?;
                            for (witness_company, witness) in &witnesses {
                                PgCompanyPurchaseReader::new(
                                    holding.clone(),
                                    witness_company.clone(),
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
                .map_err(ownership_edition)
        })
    }

    fn decide<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_ownership_edition_command_http::FinanceOwnershipEditionDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_ownership_edition_command_http::FinanceOwnershipEditionCommandHttpFuture<'a, erpx_finance_server::public::finance_ownership_edition_command::DecidedOwnershipEditionResult> {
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
            let ownership_id = request.ownership_id.to_owned();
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
                        destination: "finance/ownership-editions".into(),
                        api: true,
                    },
                    OwnershipEditionCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                                    let ownership_id = ownership_id.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.approve")?;
                            let (facts, witnesses) = if mode == PackageEnforcementMode::Disabled {
                                (
                                    FinanceOwnershipEditionCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
                                        has_holding_scope: current
                                            .selection()
                                            .assignment()
                                            .scope_kind
                                            == WorkScopeKind::Holding,
                                        purchased: false,
                                        enforcement_disabled: true,
                                    },
                                    Vec::new(),
                                )
                            } else {
                                let companies =
                                    ownership_record_purchase_companies(c, &holding, &company, &ownership_id).await?;
                                let (purchased, witnesses) = inspect_ownership_scopes(
                                    OwnershipScopesArgs {
                                        c: &mut *c,
                                        holding: holding.clone(),
                                        catalogue: catalogue.clone(),
                                        mode,
                                        clock: &clock,
                                        actor_company: company.clone(),
                                        source_companies: companies,
                                        actor_purpose: CapabilityPurpose::SettleExisting,
                                    },
                                )
                                .await?;
                                (
                                    FinanceOwnershipEditionCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
                                        has_holding_scope: current
                                            .selection()
                                            .assignment()
                                            .scope_kind
                                            == WorkScopeKind::Holding,
                                        purchased,
                                        enforcement_disabled: false,
                                    },
                                    witnesses,
                                )
                            };
                            lock_finance_ownership_edition_command_sources(c).await?;
                            let actor = ownership_edition_actor(current);
                            let result = decide_ownership_edition(c, OwnershipEditionDecisionRequest {
                                actor: &actor,
                                facts: &facts,
                                command: &command_key,
                                ownership_id: &ownership_id,
                                action,
                                input: &input,
                                now: clock.now().get(),
                            }).await?;
                            for (witness_company, witness) in &witnesses {
                                PgCompanyPurchaseReader::new(
                                    holding.clone(),
                                    witness_company.clone(),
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
                .map_err(ownership_edition)
        })
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_commit_maps_to_outcome_unknown() {
        let error = ownership_edition(PgTransactionError::Persistence(
            PersistenceError::new("TRANSACTION_COMMIT_AMBIGUOUS"),
        ));
        assert_eq!(error.code, "FINANCE_OWNERSHIP_EDITION_OUTCOME_UNKNOWN");
        assert!(matches!(error.kind, FailureKind::Unavailable));
    }

    #[test]
    fn conclusive_persistence_maps_to_unavailable() {
        let error = ownership_edition(PgTransactionError::Persistence(
            PersistenceError::serialization_failure("TEST_SER"),
        ));
        assert_eq!(error.code, "FINANCE_OWNERSHIP_EDITION_COMMAND_UNAVAILABLE");
        assert!(matches!(error.kind, FailureKind::Unavailable));
    }

    #[test]
    fn business_errors_pass_through() {
        let error = ownership_edition(PgTransactionError::Business(BusinessError::new(
            FailureKind::Conflict,
            "OWNERSHIP_CHANGED",
            "Review the current owned ownership draft.",
        )));
        assert_eq!(error.code, "OWNERSHIP_CHANGED");
        assert!(matches!(error.kind, FailureKind::Conflict));
    }
}

//! Native Finance group-edition composition backend.
//!
//! Payments-shaped backend for
//! `POST .../finance/group-editions` and
//! `POST .../finance/group-editions/{id}/approve|reject`,
//! mirroring `FinanceAssetPolicyCommandBackend` in
//! `finance_asset_policy_command.rs`: Account session + Holding
//! audience, Company from the gateway context header, the
//! write/approve permissions and purchase gates rechecked
//! inside the Holding unit, then the owner lock + command on
//! that unit. Purchase shape follows the TS
//! `withFinancePurchasedCommand` wrappers in
//! `adapters/finance-group-editions.ts`: the actor Company's
//! `finance.advanced` capability at settle-existing purpose,
//! plus each source Company's `finance.accounting` at history
//! purpose (prepare: the input entity Companies; decide: the
//! retained edition's entity Companies via
//! `group_edition_purchase_companies`). Every inspection's
//! witness is revalidated after the owner command, mirroring
//! the TS purchase-boundary prime/run/observe cycle. The
//! retained-content read for decide happens on the locked unit
//! before inspection, exactly like the TS wrapper's
//! `companyPurchases` callback inside its transaction.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, PurchaseWitness, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_group_edition_command::{
    Decision, FinanceGroupEditionCommandActor, FinanceGroupEditionCommandFacts,
    decide_group_edition,
    group_edition_purchase_companies, lock_finance_group_edition_command_sources,
    prepare_group_edition,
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
    work_context::WorkScopeKind,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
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

fn business_group_edition(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_GROUP_EDITION_COMMAND_UNAVAILABLE",
            "The group edition command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct GroupEditionCommandSources;

impl HoldingWorkSourcePreparation for GroupEditionCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_group_edition_command_sources(c).await?;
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
/// expose them synchronously. The Holding scope fact is the
/// assignment `scope_kind` (the TS `actor.scope.kind` gate).
fn group_edition_actor(current: &AuthorizedWorkContext) -> (FinanceGroupEditionCommandActor, bool) {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    (
        FinanceGroupEditionCommandActor {
            holding_id: current.holding_id().as_str().to_owned(),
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
        },
        assignment.scope_kind == WorkScopeKind::Holding,
    )
}

/// TS `groupCompanyPurchases` dedup: non-empty strings,
/// first-seen order.
fn dedup_companies(companies: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for company in companies {
        if !company.is_empty() && !out.iter().any(|known| known == company) {
            out.push(company.clone());
        }
    }
    out
}

/// Inspect the actor Company's advanced scope and every source
/// Company's history scope, returning the purchased facts and
/// the witnesses to revalidate after the owner command.
async fn inspect_group_scopes(
    c: &mut PgConnection,
    holding: &HoldingId,
    actor_company: &CompanyId,
    source_companies: &[String],
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<(bool, bool, Vec<(CompanyId, PurchaseWitness)>), BusinessError> {
    let mut witnesses: Vec<(CompanyId, PurchaseWitness)> = Vec::new();
    let advanced =
        PgCompanyPurchaseReader::new(holding.clone(), actor_company.clone(), &mut *c, catalogue)
            .inspect(
                &PurchaseRequest {
                    capabilities: vec!["finance.advanced".into()],
                    purpose: CapabilityPurpose::SettleExisting,
                    mode,
                },
                now,
            )
            .await
            .map_err(business_group_edition)?;
    advanced.require_allowed()?;
    let advanced_purchased = advanced.access.iter().all(|a| a.allowed_by_mode);
    witnesses.push((actor_company.clone(), advanced.witness));
    let mut source_purchased = true;
    for company in source_companies {
        let company_id = CompanyId::new(company.clone())?;
        let inspection =
            PgCompanyPurchaseReader::new(holding.clone(), company_id.clone(), &mut *c, catalogue)
                .inspect(
                    &PurchaseRequest {
                        capabilities: vec!["finance.accounting".into()],
                        purpose: CapabilityPurpose::History,
                        mode,
                    },
                    now,
                )
                .await
                .map_err(business_group_edition)?;
        let _witness = inspection.require_allowed()?.clone();
        source_purchased &= inspection.access.iter().all(|a| a.allowed_by_mode);
        witnesses.push((company_id, inspection.witness));
    }
    Ok((advanced_purchased, source_purchased, witnesses))
}

async fn revalidate_witnesses(
    c: &mut PgConnection,
    holding: &HoldingId,
    witnesses: &[(CompanyId, PurchaseWitness)],
    catalogue: &CommercialCatalogue,
    now: TimestampMillis,
) -> Result<(), BusinessError> {
    for (company, witness) in witnesses {
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), &mut *c, catalogue)
            .revalidate(witness, now)
            .await
            .map_err(business_group_edition)?
            .require_allowed()?;
    }
    Ok(())
}

pub struct FinanceGroupEditionCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_group_edition_command_http::FinanceGroupEditionCommandHttpBackend
    for FinanceGroupEditionCommandBackend
{
    fn prepare<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_group_edition_command_http::FinanceGroupEditionPrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_group_edition_command_http::FinanceGroupEditionCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_group_edition_command::PreparedGroupEditionResult,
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
            let headers = request.headers.clone();
            let input_company = company.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let captured =
                CapturedHoldingMutation::capture(request.headers, branch, department);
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
                        let resolved = captured.resolve()?;
                        if resolved.company_id != input_company {
                            return Err(scope());
                        }
                        Ok(resolved)
                    },
                    WorkAuthorizationRequest {
                        permission: "finance.write".into(),
                        module: Some("finance".into()),
                        destination: "finance/group-editions".into(),
                        api: true,
                    },
                    GroupEditionCommandSources,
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
                            let source_companies = dedup_companies(
                                &input
                                    .entities
                                    .iter()
                                    .map(|entity| entity.company_id.clone())
                                    .collect::<Vec<_>>(),
                            );
                            let (facts, witnesses) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceGroupEditionCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
                                        holding_scoped: current
                                            .selection()
                                            .assignment()
                                            .scope_kind
                                            == WorkScopeKind::Holding,
                                        advanced_purchased: false,
                                        source_purchased: false,
                                        history_companies: source_companies.clone(),
                                        enforcement_disabled: true,
                                    },
                                    Vec::new(),
                                )
                            } else {
                                let (advanced_purchased, source_purchased, witnesses) =
                                    inspect_group_scopes(
                                        c,
                                        &holding,
                                        &company,
                                        &source_companies,
                                        &catalogue,
                                        mode,
                                        clock.now(),
                                    )
                                    .await?;
                                (
                                    FinanceGroupEditionCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
                                        holding_scoped: current
                                            .selection()
                                            .assignment()
                                            .scope_kind
                                            == WorkScopeKind::Holding,
                                        advanced_purchased,
                                        source_purchased,
                                        history_companies: source_companies.clone(),
                                        enforcement_disabled: false,
                                    },
                                    witnesses,
                                )
                            };
                            lock_finance_group_edition_command_sources(c).await?;
                            let (actor, _) = group_edition_actor(current);
                            let result = prepare_group_edition(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &input,
                                clock.now().get(),
                            )
                            .await?;
                            revalidate_witnesses(
                                c,
                                &holding,
                                &witnesses,
                                &catalogue,
                                clock.now(),
                            )
                            .await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_group_edition)
        })
    }

    fn decide<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_group_edition_command_http::FinanceGroupEditionDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_group_edition_command_http::FinanceGroupEditionCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_group_edition_command::DecidedGroupEditionResult,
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
            let headers = request.headers.clone();
            let input_company = company.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let group_edition_id = request.group_edition_id.to_owned();
            let action = request.action;
            let captured =
                CapturedHoldingMutation::capture(request.headers, branch, department);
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
                        let resolved = captured.resolve()?;
                        if resolved.company_id != input_company {
                            return Err(scope());
                        }
                        Ok(resolved)
                    },
                    WorkAuthorizationRequest {
                        permission: "finance.approve".into(),
                        module: Some("finance".into()),
                        destination: "finance/group-editions".into(),
                        api: true,
                    },
                    GroupEditionCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let group_edition_id = group_edition_id.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.approve")?;
                            lock_finance_group_edition_command_sources(c).await?;
                            // TS `groupEditionPurchases` read:
                            // retained entity Companies on this
                            // locked unit, before inspection.
                            let source_companies = group_edition_purchase_companies(
                                c,
                                holding.as_str(),
                                company.as_str(),
                                &group_edition_id,
                            )
                            .await?;
                            let (facts, witnesses) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceGroupEditionCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
                                        holding_scoped: current
                                            .selection()
                                            .assignment()
                                            .scope_kind
                                            == WorkScopeKind::Holding,
                                        advanced_purchased: false,
                                        source_purchased: false,
                                        history_companies: source_companies.clone(),
                                        enforcement_disabled: true,
                                    },
                                    Vec::new(),
                                )
                            } else {
                                let (advanced_purchased, source_purchased, witnesses) =
                                    inspect_group_scopes(
                                        c,
                                        &holding,
                                        &company,
                                        &source_companies,
                                        &catalogue,
                                        mode,
                                        clock.now(),
                                    )
                                    .await?;
                                (
                                    FinanceGroupEditionCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
                                        holding_scoped: current
                                            .selection()
                                            .assignment()
                                            .scope_kind
                                            == WorkScopeKind::Holding,
                                        advanced_purchased,
                                        source_purchased,
                                        history_companies: source_companies.clone(),
                                        enforcement_disabled: false,
                                    },
                                    witnesses,
                                )
                            };
                            let (actor, _) = group_edition_actor(current);
                            let result = decide_group_edition(
                                c,
                                &actor,
                                &facts,
                                Decision {
                                    command: &command_key,
                                    edition_id: &group_edition_id,
                                    action,
                                    input: &input,
                                    now: clock.now().get(),
                                },
                            )
                            .await?;
                            revalidate_witnesses(
                                c,
                                &holding,
                                &witnesses,
                                &catalogue,
                                clock.now(),
                            )
                            .await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_group_edition)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{
        HeaderMap, HeaderName, HeaderValue,
    };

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
    fn mutation_without_selection_stamps_fails_closed() {
        let bare = headers(&[("x-erpx-context-company", "co-a")]);
        let error = CapturedHoldingMutation::capture(&bare, None, None)
            .resolve()
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let unstamped = CapturedHoldingMutation::capture(&HeaderMap::new(), None, None)
            .resolve()
            .unwrap_err();
        assert_eq!(unstamped.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn mutation_with_partial_selection_stamps_fails_closed() {
        let partial = headers(&[
            ("x-erpx-context-company", "co-a"),
            ("x-erpx-context-assignment", "grant-1"),
        ]);
        let error = CapturedHoldingMutation::capture(&partial, None, None)
            .resolve()
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }
}

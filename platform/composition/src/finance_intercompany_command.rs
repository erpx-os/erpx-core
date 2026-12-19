//! DRAFT r19 (not merged): composition backend for `intercompany_command_http`.
//!
//! Lead integration: copy to `platform/composition/src/finance_intercompany_command.rs`, declare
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
use erpx_finance_server::public::company_money::company_currency_scale;
use erpx_finance_server::public::intercompany_command::{
    IntercompanyCommandActor, IntercompanyCommandFacts, IntercompanyDecideParams,
    IntercompanyPairDecideParams, create_group_entity, create_intercompany, decide_intercompany,
    decide_intercompany_pair, lock_intercompany_command_sources, prepare_intercompany_pair,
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

fn business_intercompany(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_INTERCOMPANY_COMMAND_UNAVAILABLE",
            "The intercompany command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct IntercompanyCommandSources {
    history_enforced: bool,
}

impl HoldingWorkSourcePreparation for IntercompanyCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_intercompany_command_sources(c, self.history_enforced).await?;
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
fn intercompany_actor(current: &AuthorizedWorkContext) -> IntercompanyCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    IntercompanyCommandActor {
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

fn holding_scope(current: &AuthorizedWorkContext) -> bool {
    let workspace = current.selection().workspace();
    workspace.branch_id.is_none()
        && workspace.department_id.is_none()
        && matches!(
            current.selection().assignment().scope_kind,
            WorkScopeKind::Holding
        )
}

struct InspectAllowed<'a> {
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
    args: &InspectAllowed<'_>,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    if args.mode == PackageEnforcementMode::Disabled {
        return Ok((false, None));
    }
    let inspection = PgCompanyPurchaseReader::new(
        args.holding.clone(),
        args.company.clone(),
        &mut *c,
        args.catalogue,
    )
    .inspect(
        &PurchaseRequest {
            capabilities: vec![args.capability.to_owned()],
            purpose: args.purpose,
            mode: args.mode,
        },
        args.now,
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

pub struct FinanceIntercompanyCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl FinanceIntercompanyCommandBackend {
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
struct GroupScopes<'a> {
    holding: &'a HoldingId,
    actor_company: &'a CompanyId,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    purpose: CapabilityPurpose,
    source_companies: &'a [String],
    now: TimestampMillis,
}

async fn inspect_group_scopes(
    c: &mut PgConnection,
    args: &GroupScopes<'_>,
) -> Result<(bool, bool, Vec<(CompanyId, PurchaseWitness)>), Error> {
    let (advanced_purchased, advanced_witness) = inspect_allowed(
        c,
        &InspectAllowed {
            holding: args.holding,
            company: args.actor_company,
            catalogue: args.catalogue,
            mode: args.mode,
            capability: "finance.advanced",
            purpose: args.purpose,
            now: args.now,
        },
    )
    .await?;
    let mut witnesses = Vec::new();
    if let Some(witness) = advanced_witness {
        witnesses.push((args.actor_company.clone(), witness));
    }
    let mut history_purchased = true;
    for company in args.source_companies {
        let company_id = CompanyId::new(company.clone())?;
        let (source_purchased, witness) = inspect_allowed(
            c,
            &InspectAllowed {
                holding: args.holding,
                company: &company_id,
                catalogue: args.catalogue,
                mode: args.mode,
                capability: "finance.accounting",
                purpose: CapabilityPurpose::History,
                now: args.now,
            },
        )
        .await?;
        history_purchased = history_purchased && source_purchased;
        if let Some(witness) = witness {
            witnesses.push((company_id, witness));
        }
    }
    Ok((advanced_purchased, history_purchased, witnesses))
}

/// Registered plan `finance_rd_group_purchase_intercompany_companies`
/// verbatim (`$1,$2` bind order): source/target companies of one
/// transaction in this Holding.
async fn intercompany_companies(
    c: &mut PgConnection,
    holding: &HoldingId,
    transaction_id: &str,
) -> Result<Vec<String>, Error> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT source_company_id,target_company_id FROM finance_intercompany_transactions WHERE id=$1 AND holding_id=$2",
    )
    .bind(transaction_id)
    .bind(holding.as_str())
    .fetch_optional(&mut *c)
    .await?;
    Ok(match row {
        Some((source, target)) => dedup_companies(&[source, target]),
        None => Vec::new(),
    })
}

/// Registered plan `finance_rd_group_purchase_pair_companies`
/// verbatim (`$1,$2` bind order): source/target companies of one
/// document pair in this Holding.
async fn intercompany_pair_companies(
    c: &mut PgConnection,
    holding: &HoldingId,
    pair_id: &str,
) -> Result<Vec<String>, Error> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT source_company_id,target_company_id FROM finance_intercompany_document_pairs WHERE id=$1 AND holding_id=$2",
    )
    .bind(pair_id)
    .bind(holding.as_str())
    .fetch_optional(&mut *c)
    .await?;
    Ok(match row {
        Some((source, target)) => dedup_companies(&[source, target]),
        None => Vec::new(),
    })
}

/// Currency scale for a pair decide: the stored pair currency
/// (owner `pair_source` gate). ADAPTATION: the `currency` column
/// read is drafted here; verify the column against the owner's
/// pair row read before pinning pair decides.
async fn pair_currency_scale(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    pair_id: &str,
) -> Result<Option<i64>, Error> {
    let currency: Option<String> = sqlx::query_scalar(
        "SELECT currency FROM finance_intercompany_document_pairs WHERE id=$1 AND holding_id=$2",
    )
    .bind(pair_id)
    .bind(holding.as_str())
    .fetch_optional(&mut *c)
    .await?;
    match currency {
        Some(currency) => company_currency_scale(c, company.as_str(), &currency).await,
        None => Ok(None),
    }
}

impl erpx_finance_server::public::intercompany_command_http::FinanceIntercompanyCommandHttpBackend
    for FinanceIntercompanyCommandBackend
{
    fn create_group_entity<'a>(
        &'a self,
        request: erpx_finance_server::public::intercompany_command_http::FinanceGroupEntityCreateRequest<'a>,
    ) -> erpx_finance_server::public::intercompany_command_http::FinanceIntercompanyCommandHttpFuture<'a, erpx_finance_server::public::intercompany_command::GroupEntityCommandResult>{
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
                        destination: "finance/group-entities".into(),
                        api: true,
                    },
                    IntercompanyCommandSources {
                        history_enforced: self.purchase_mode == PackageEnforcementMode::Enforced,
                    },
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
                            let source_companies = dedup_companies(std::slice::from_ref(&input.company_id));
                            let (advanced_purchased, history_purchased, witnesses) =
                                inspect_group_scopes(
                                    c,
                                    &GroupScopes {
                                        holding: &holding,
                                        actor_company: &company,
                                        catalogue: &catalogue,
                                        mode,
                                        purpose: CapabilityPurpose::NewWork,
                                        source_companies: &source_companies,
                                        now: clock.now(),
                                    },
                                )
                                .await?;
                            let purchased = advanced_purchased && history_purchased;
                            lock_intercompany_command_sources(c, history_enforced).await?;
                            let actor = intercompany_actor(current);
                            let facts = IntercompanyCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                holding_scoped: holding_scope(current),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                                history_enforced,
                                currency_scale: None,
                            };
                            let result = create_group_entity(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &input,
                                clock.now().get(),
                            )
                            .await?;
                            revalidate_witnesses(c, &holding, &witnesses, &catalogue, clock.now())
                                .await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_intercompany)
        })
    }
    fn create_intercompany<'a>(
        &'a self,
        request: erpx_finance_server::public::intercompany_command_http::FinanceIntercompanyCreateRequest<'a>,
    ) -> erpx_finance_server::public::intercompany_command_http::FinanceIntercompanyCommandHttpFuture<'a, erpx_finance_server::public::intercompany_command::IntercompanyCommandResult>{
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
                        destination: "finance/intercompany".into(),
                        api: true,
                    },
                    IntercompanyCommandSources {
                        history_enforced: self.purchase_mode == PackageEnforcementMode::Enforced,
                    },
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
                            let source_companies = dedup_companies(&[
                                company.as_str().to_owned(),
                                input.target_company_id.clone(),
                            ]);
                            let (advanced_purchased, history_purchased, witnesses) =
                                inspect_group_scopes(
                                    c,
                                    &GroupScopes {
                                        holding: &holding,
                                        actor_company: &company,
                                        catalogue: &catalogue,
                                        mode,
                                        purpose: CapabilityPurpose::NewWork,
                                        source_companies: &source_companies,
                                        now: clock.now(),
                                    },
                                )
                                .await?;
                            let purchased = advanced_purchased && history_purchased;
                            lock_intercompany_command_sources(c, history_enforced).await?;
                            let actor = intercompany_actor(current);
                            let facts = IntercompanyCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                holding_scoped: holding_scope(current),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                                history_enforced,
                                currency_scale: None,
                            };
                            let result = create_intercompany(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &input,
                                clock.now().get(),
                            )
                            .await?;
                            revalidate_witnesses(c, &holding, &witnesses, &catalogue, clock.now())
                                .await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_intercompany)
        })
    }
    fn decide_intercompany<'a>(
        &'a self,
        request: erpx_finance_server::public::intercompany_command_http::FinanceIntercompanyDecideRequest<'a>,
    ) -> erpx_finance_server::public::intercompany_command_http::FinanceIntercompanyCommandHttpFuture<'a, erpx_finance_server::public::intercompany_command::IntercompanyCommandResult>{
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
            let transaction_id = request.transaction_id.to_owned();
            let action = request.action;
            let permission = if action == "settle" {
                "finance.pay"
            } else {
                "finance.approve"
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
                        destination: "finance/intercompany".into(),
                        api: true,
                    },
                    IntercompanyCommandSources {
                        history_enforced: self.purchase_mode == PackageEnforcementMode::Enforced,
                    },
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let transaction_id = transaction_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission(permission)?;
                            let history_enforced = mode == PackageEnforcementMode::Enforced;
                            let source_companies =
                                intercompany_companies(c, &holding, &transaction_id).await?;
                            let (advanced_purchased, history_purchased, witnesses) =
                                inspect_group_scopes(
                                    c,
                                    &GroupScopes {
                                        holding: &holding,
                                        actor_company: &company,
                                        catalogue: &catalogue,
                                        mode,
                                        purpose: CapabilityPurpose::SettleExisting,
                                        source_companies: &source_companies,
                                        now: clock.now(),
                                    },
                                )
                                .await?;
                            let purchased = advanced_purchased && history_purchased;
                            lock_intercompany_command_sources(c, history_enforced).await?;
                            let actor = intercompany_actor(current);
                            let facts = IntercompanyCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                holding_scoped: holding_scope(current),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                                history_enforced,
                                currency_scale: None,
                            };
                            let result = decide_intercompany(
                                c,
                                IntercompanyDecideParams {
                                    actor: &actor,
                                    facts: &facts,
                                    command: &command_key,
                                    transaction_id: &transaction_id,
                                    action,
                                    input: &input,
                                    now: clock.now().get(),
                                },
                            )
                            .await?;
                            revalidate_witnesses(c, &holding, &witnesses, &catalogue, clock.now())
                                .await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_intercompany)
        })
    }
    fn prepare_pair<'a>(
        &'a self,
        request: erpx_finance_server::public::intercompany_command_http::FinanceIntercompanyPairPrepareRequest<'a>,
    ) -> erpx_finance_server::public::intercompany_command_http::FinanceIntercompanyCommandHttpFuture<'a, erpx_finance_server::public::intercompany_command::IntercompanyPairCommandResult>{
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
                        destination: "finance/intercompany-pairs".into(),
                        api: true,
                    },
                    IntercompanyCommandSources {
                        history_enforced: self.purchase_mode == PackageEnforcementMode::Enforced,
                    },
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
                            let source_companies = dedup_companies(&[
                                input.source.company_id.clone(),
                                input.target.company_id.clone(),
                            ]);
                            let (advanced_purchased, history_purchased, witnesses) =
                                inspect_group_scopes(
                                    c,
                                    &GroupScopes {
                                        holding: &holding,
                                        actor_company: &company,
                                        catalogue: &catalogue,
                                        mode,
                                        purpose: CapabilityPurpose::SettleExisting,
                                        source_companies: &source_companies,
                                        now: clock.now(),
                                    },
                                )
                                .await?;
                            let purchased = advanced_purchased && history_purchased;
                            lock_intercompany_command_sources(c, history_enforced).await?;
                            let actor = intercompany_actor(current);
                            let facts = IntercompanyCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                holding_scoped: holding_scope(current),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                                history_enforced,
                                currency_scale: company_currency_scale(
                                    c,
                                    company.as_str(),
                                    &input.currency,
                                )
                                .await?,
                            };
                            let result = prepare_intercompany_pair(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &input,
                                clock.now().get(),
                            )
                            .await?;
                            revalidate_witnesses(c, &holding, &witnesses, &catalogue, clock.now())
                                .await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_intercompany)
        })
    }
    fn decide_pair<'a>(
        &'a self,
        request: erpx_finance_server::public::intercompany_command_http::FinanceIntercompanyPairDecideRequest<'a>,
    ) -> erpx_finance_server::public::intercompany_command_http::FinanceIntercompanyCommandHttpFuture<'a, erpx_finance_server::public::intercompany_command::IntercompanyPairCommandResult>{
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
            let pair_id = request.pair_id.to_owned();
            let action = request.action;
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
                        destination: "finance/intercompany-pairs".into(),
                        api: true,
                    },
                    IntercompanyCommandSources {
                        history_enforced: self.purchase_mode == PackageEnforcementMode::Enforced,
                    },
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let pair_id = pair_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.approve")?;
                            let history_enforced = mode == PackageEnforcementMode::Enforced;
                            let source_companies =
                                intercompany_pair_companies(c, &holding, &pair_id).await?;
                            let (advanced_purchased, history_purchased, witnesses) =
                                inspect_group_scopes(
                                    c,
                                    &GroupScopes {
                                        holding: &holding,
                                        actor_company: &company,
                                        catalogue: &catalogue,
                                        mode,
                                        purpose: CapabilityPurpose::SettleExisting,
                                        source_companies: &source_companies,
                                        now: clock.now(),
                                    },
                                )
                                .await?;
                            let purchased = advanced_purchased && history_purchased;
                            lock_intercompany_command_sources(c, history_enforced).await?;
                            let actor = intercompany_actor(current);
                            let facts = IntercompanyCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                has_pay_permission: current.has_permission("finance.pay"),
                                holding_scoped: holding_scope(current),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                                history_enforced,
                                currency_scale: pair_currency_scale(
                                    c, &holding, &company, &pair_id,
                                )
                                .await?,
                            };
                            let result = decide_intercompany_pair(
                                c,
                                IntercompanyPairDecideParams {
                                    actor: &actor,
                                    facts: &facts,
                                    command: &command_key,
                                    pair_id: &pair_id,
                                    action,
                                    input: &input,
                                    now: clock.now().get(),
                                },
                            )
                            .await?;
                            revalidate_witnesses(c, &holding, &witnesses, &catalogue, clock.now())
                                .await?;
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_intercompany)
        })
    }
}

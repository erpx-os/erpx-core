//! Native Finance instrument composition backend.
//!
//! Payments-shaped backend for `POST .../finance/instruments`,
//! `POST .../finance/instruments/{id}/approve|reject`,
//! `POST .../finance/instruments/{id}/runs`,
//! `POST .../finance/instrument-runs/{id}/post|reject` and
//! `POST .../finance/instrument-runs/{id}/reverse`, mirroring
//! `FinanceBookRuleCommandBackend` in `finance_book_rule_command.rs`:
//! Account session + Holding audience, Company from the gateway
//! context header, the write/approve permissions and the purchase
//! gate rechecked inside the Holding unit, then the owner lock +
//! command on that unit. The permission and purpose differ per
//! method (edition prepare: `finance.write` + new-work; run
//! prepare and every decide/reverse: settle-existing; approve
//! family: `finance.approve`; all on `finance.advanced` per the
//! TS `withFinancePurchasedCommand` wrappers), so this backend is
//! a custom impl like `FinanceBookRuleCommandBackend`.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_instrument_command::{
    Decision, FinanceInstrumentCommandActor, FinanceInstrumentCommandFacts, decide_instrument,
    decide_instrument_run, lock_finance_instrument_command_sources, prepare_instrument,
    prepare_instrument_run, reverse_instrument_run,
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

fn business_instrument(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_INSTRUMENT_COMMAND_UNAVAILABLE",
            "The instrument command is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct InstrumentCommandSources;

impl HoldingWorkSourcePreparation for InstrumentCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_instrument_command_sources(c).await?;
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
fn instrument_actor(current: &AuthorizedWorkContext) -> FinanceInstrumentCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    FinanceInstrumentCommandActor {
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

pub struct FinanceInstrumentCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentCommandHttpBackend
    for FinanceInstrumentCommandBackend
{
    fn prepare<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentPrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_instrument_command::PreparedInstrumentResult,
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
                        destination: "finance/instruments".into(),
                        api: true,
                    },
                    InstrumentCommandSources,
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
                            let (facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceInstrumentCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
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
                                        capabilities: vec!["finance.advanced".into()],
                                        purpose: CapabilityPurpose::NewWork,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.require_allowed()?.clone();
                                let purchased =
                                    inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = FinanceInstrumentCommandFacts {
                                    has_write_permission: current
                                        .has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_instrument_command_sources(c).await?;
                            let actor = instrument_actor(current);
                            let result = prepare_instrument(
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
                .map_err(business_instrument)
        })
    }

    fn decide<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_instrument_command::DecidedInstrumentResult,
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
            let input_branch = branch.clone();
            let input_department = department.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let instrument_id = request.instrument_id.to_owned();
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
                        destination: "finance/instruments".into(),
                        api: true,
                    },
                    InstrumentCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let instrument_id = instrument_id.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.approve")?;
                            let (facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceInstrumentCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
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
                                        capabilities: vec!["finance.advanced".into()],
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.require_allowed()?.clone();
                                let purchased =
                                    inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = FinanceInstrumentCommandFacts {
                                    has_write_permission: current
                                        .has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_instrument_command_sources(c).await?;
                            let actor = instrument_actor(current);
                            let result = decide_instrument(
                                c,
                                &actor,
                                &facts,
                                Decision {
                                    command: &command_key,
                                    id: &instrument_id,
                                    action,
                                    input: &input,
                                    now: clock.now().get(),
                                },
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
                .map_err(business_instrument)
        })
    }

    fn prepare_run<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentRunPrepareRequest<'a>,
    ) -> erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_instrument_command::PreparedInstrumentRunResult,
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
            let input_branch = branch.clone();
            let input_department = department.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let instrument_id = request.instrument_id.to_owned();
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
                        destination: "finance/instrument-runs".into(),
                        api: true,
                    },
                    InstrumentCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let instrument_id = instrument_id.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.write")?;
                            let (facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceInstrumentCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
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
                                        capabilities: vec!["finance.advanced".into()],
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.require_allowed()?.clone();
                                let purchased =
                                    inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = FinanceInstrumentCommandFacts {
                                    has_write_permission: current
                                        .has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_instrument_command_sources(c).await?;
                            let actor = instrument_actor(current);
                            let result = prepare_instrument_run(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &instrument_id,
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
                .map_err(business_instrument)
        })
    }

    fn decide_run<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentRunDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_instrument_command::DecidedInstrumentResult,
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
            let input_branch = branch.clone();
            let input_department = department.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let run_id = request.run_id.to_owned();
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
                        destination: "finance/instrument-runs".into(),
                        api: true,
                    },
                    InstrumentCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let run_id = run_id.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.approve")?;
                            let (facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceInstrumentCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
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
                                        capabilities: vec!["finance.advanced".into()],
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.require_allowed()?.clone();
                                let purchased =
                                    inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = FinanceInstrumentCommandFacts {
                                    has_write_permission: current
                                        .has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_instrument_command_sources(c).await?;
                            let actor = instrument_actor(current);
                            let result = decide_instrument_run(
                                c,
                                &actor,
                                &facts,
                                Decision {
                                    command: &command_key,
                                    id: &run_id,
                                    action,
                                    input: &input,
                                    now: clock.now().get(),
                                },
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
                .map_err(business_instrument)
        })
    }

    fn reverse_run<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentReverseRequest<'a>,
    ) -> erpx_finance_server::public::finance_instrument_command_http::FinanceInstrumentCommandHttpFuture<
        'a,
        erpx_finance_server::public::finance_instrument_command::ReversedInstrumentResult,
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
            let input_branch = branch.clone();
            let input_department = department.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let run_id = request.run_id.to_owned();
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
                        destination: "finance/instrument-runs".into(),
                        api: true,
                    },
                    InstrumentCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let run_id = run_id.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.approve")?;
                            let (facts, witness) = if mode
                                == PackageEnforcementMode::Disabled
                            {
                                (
                                    FinanceInstrumentCommandFacts {
                                        has_write_permission: current
                                            .has_permission("finance.write"),
                                        has_approve_permission: current
                                            .has_permission("finance.approve"),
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
                                        capabilities: vec!["finance.advanced".into()],
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    clock.now(),
                                )
                                .await?;
                                let witness = inspection.require_allowed()?.clone();
                                let purchased =
                                    inspection.access.iter().all(|a| a.allowed_by_mode);
                                let facts = FinanceInstrumentCommandFacts {
                                    has_write_permission: current
                                        .has_permission("finance.write"),
                                    has_approve_permission: current
                                        .has_permission("finance.approve"),
                                    purchased,
                                    enforcement_disabled: false,
                                };
                                (facts, Some(witness))
                            };
                            lock_finance_instrument_command_sources(c).await?;
                            let actor = instrument_actor(current);
                            let result = reverse_instrument_run(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &run_id,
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
                .map_err(business_instrument)
        })
    }
}

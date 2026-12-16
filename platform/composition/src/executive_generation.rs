//! Compose a signed Holding request, the Executive queue, and Workflow receipt.

use crate::business_http::BusinessScopeSlugs;
use erpx_agent_server::public::guided_intake_ports::{
    AiProviderEnv, AiProviderKind, AiProviderSnapshot, AiUsageStatement, AiUsageStatus,
    ai_usage_matches,
    ai_usage_statement, executive_generation_budget_available, lock_ai_provider_snapshot_sources,
    lock_ai_request_budget, resolve_ai_provider,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    command_metadata::{project_command_iam, project_queued_command_iam},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        PgQueuedWorkAuthorizer, PgQueuedWorkSourcePort, QueuedWorkBinding,
        WorkAuthorizationRequest,
    },
    selected_command_authority::require_selected_actor_current,
    work_context::WorkScopeKind,
};
use erpx_people_payroll_server::public::workforce_reference::inspect_workforce_reference;
use erpx_platform_runtime_server::public::{
    executive_connections::active_executive_engagement,
    executive_generation::{
        CANCEL_OPERATION, CurrentExecutiveGenerationSource, ExecutiveGenerationCancel,
        ExecutiveGenerationInput, ExecutiveGenerationLease, ExecutiveGenerationProposal,
        ExecutiveGenerationReport, ExecutiveGenerationTerminal, ExecutiveMetricBinding,
        PgExecutiveGeneration, QueuedExecutiveGeneration, cancel_result,
        load_current_executive_generation_source, load_executive_generation_settlement,
        parse_job_id,
    },
    http_support::{
        HeaderMap, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode, get,
        header, post, to_bytes,
    },
    native_command::FeaturePredicateConfig,
    postgres::{PgTransactionError, PgWorkFuture},
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, IdentifierSource, RecordId,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandField, CommandJson, PgCommandAuthority,
    PgCommandLedger, PgOwnerCommandEffects, WorkAuthority, WorkflowOutput, WorkflowRequest,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use time::{Date, OffsetDateTime};

type Error = PgTransactionError<BusinessError>;

const OPERATION: &str = "executive.generation.queue";
const MAX_BODY: usize = 256_000;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_UNAVAILABLE",
        "The Executive generation queue is unavailable.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "This report is unavailable.",
    )
}

fn author_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXECUTIVE_AUTHOR_REQUIRED",
        "Executive authoring requires an active Level 1 or Level 2 engagement and a reviewed Executive access grant. Holding owners are also eligible.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This request key belongs to another generation.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct ExecutiveSources;

impl HoldingWorkSourcePreparation for ExecutiveSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn scope_key(binding: &QueuedWorkBinding) -> String {
    json!([
        binding.company_id,
        binding.assignment_id,
        binding.branch_id,
        binding.department_id,
        binding.role_revision,
        binding.identity_version,
    ])
    .to_string()
}

#[derive(Clone)]
struct ExecutiveQueuedSource {
    holding: HoldingId,
    lease: ExecutiveGenerationLease,
    terminal: Option<ExecutiveGenerationTerminal>,
}

fn queued_source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXECUTIVE_GENERATION_SOURCE_CHANGED",
        "The original Executive generation source changed.",
    )
}

impl PgQueuedWorkSourcePort for ExecutiveQueuedSource {
    type Source = CurrentExecutiveGenerationSource;

    fn load_source<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        now: i64,
    ) -> PgWorkFuture<'c, Self::Source, BusinessError> {
        Box::pin(async move {
            match &self.terminal {
                Some(terminal) => {
                    lock_ai_provider_snapshot_sources(connection).await?;
                    load_executive_generation_settlement(
                        connection,
                        self.lease.clone(),
                        terminal.clone(),
                        now,
                    )
                    .await
                }
                None => {
                    load_current_executive_generation_source(connection, self.lease.clone(), now)
                        .await
                }
            }
        })
    }

    fn binding(&self, source: &Self::Source) -> Result<QueuedWorkBinding, BusinessError> {
        let job = source.job();
        let binding = QueuedWorkBinding::parse(&job.actor_json)?;
        if binding.holding_id != self.holding
            || binding.company_id != self.lease.company_id
            || binding.company_id.as_str() != job.company_id
            || binding.user_id.as_str() != job.user_id
            || binding.assignment_id.as_str() != job.assignment_id
            || scope_key(&binding) != job.scope_key
        {
            return Err(queued_source_changed());
        }
        Ok(binding)
    }

    fn require_current<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        source: &'c Self::Source,
        now: i64,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(source.require_current(connection, now))
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecutiveGenerationSnapshot {
    pub question: String,
    pub selected_widget: Option<String>,
    pub definition: Value,
    pub filters: Value,
    pub version: i64,
}

#[derive(Clone, PartialEq)]
pub struct ExecutiveGenerationDispatch {
    pub job_id: RecordId,
    pub report_id: RecordId,
    pub snapshot: ExecutiveGenerationSnapshot,
    pub provider: AiProviderSnapshot,
    source_digest: [u8; 32],
    lease_version: (i64, i64),
}

impl ExecutiveGenerationDispatch {
    fn from_source(
        job_id: RecordId,
        source: &CurrentExecutiveGenerationSource,
    ) -> Result<Self, BusinessError> {
        let job = source.job();
        let snapshot: ExecutiveGenerationSnapshot =
            serde_json::from_str(&job.input_json).map_err(|_| queued_source_changed())?;
        let provider: AiProviderSnapshot =
            serde_json::from_str(&job.provider_json).map_err(|_| queued_source_changed())?;
        if snapshot.question != job.question
            || provider.company_id != job.company_id
            || provider.kind != AiProviderKind::Text
        {
            return Err(queued_source_changed());
        }
        let mut digest = Sha256::new();
        for value in [&job.actor_json, &job.input_json, &job.provider_json] {
            digest.update(value.len().to_be_bytes());
            digest.update(value.as_bytes());
        }
        Ok(Self {
            job_id,
            report_id: RecordId::new(job.report_id.clone())?,
            snapshot,
            provider,
            source_digest: digest.finalize().into(),
            lease_version: source.lease_version(),
        })
    }

    async fn require_current_report(
        &self,
        connection: &mut PgConnection,
        current: &AuthorizedWorkContext,
        clock: &impl Clock,
    ) -> Result<(), Error> {
        let report = editable_report(connection, current, clock, self.report_id.as_str()).await?;
        if report.version != self.snapshot.version
            || report.definition != self.snapshot.definition
            || report.filters != self.snapshot.filters
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "REPORT_CHANGED",
                "The report changed. Retry with its current design.",
            )
            .into());
        }
        Ok(())
    }
}

/// Read and revalidate owned generation context in its current Holding unit.
/// The callback may read native owner facts. Provider I/O takes place after
/// the unit returns, and completion requires a fresh lease/authority check.
pub async fn with_current_executive_generation<C, F, T>(
    authorizer: &PgQueuedWorkAuthorizer,
    holding: HoldingId,
    lease: ExecutiveGenerationLease,
    clock: Arc<C>,
    read: F,
) -> Result<T, Error>
where
    C: Clock + Send + Sync + 'static,
    F: for<'c> Fn(
            &'c mut PgConnection,
            &'c AuthorizedWorkContext,
            &'c ExecutiveGenerationDispatch,
        ) -> PgWorkFuture<'c, T, BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
    T: Send + 'static,
{
    let job_id = lease.job_id.clone();
    authorizer
        .execute(
            ExecutiveQueuedSource {
                holding,
                lease,
                terminal: None,
            },
            WorkAuthorizationRequest {
                permission: "executive.report.edit".into(),
                module: None,
                destination: "executive/generate".into(),
                api: true,
            },
            move |connection, current, source| {
                let read = read.clone();
                let job_id = job_id.clone();
                let clock = clock.clone();
                Box::pin(async move {
                    let dispatch = ExecutiveGenerationDispatch::from_source(job_id, source)?;
                    dispatch
                        .require_current_report(connection, current, clock.as_ref())
                        .await?;
                    let result = read(connection, current, &dispatch).await?;
                    dispatch
                        .require_current_report(connection, current, clock.as_ref())
                        .await?;
                    Ok(result)
                })
            },
        )
        .await
}

/// A provider attempt can only be prepared from a current leased job and an
/// authorized native metric read. It is revalidated before any durable result.
pub struct PreparedExecutiveGeneration {
    holding: HoldingId,
    lease: ExecutiveGenerationLease,
    dispatch: ExecutiveGenerationDispatch,
    metrics: BTreeSet<ExecutiveMetricBinding>,
    policy: Arc<FeaturePredicateConfig>,
}

impl PreparedExecutiveGeneration {
    pub fn dispatch(&self) -> &ExecutiveGenerationDispatch {
        &self.dispatch
    }
}

pub async fn prepare_executive_generation<C, F, T>(
    authorizer: &PgQueuedWorkAuthorizer,
    holding: HoldingId,
    lease: ExecutiveGenerationLease,
    clock: Arc<C>,
    policy: Arc<FeaturePredicateConfig>,
    read_metrics: F,
) -> Result<(PreparedExecutiveGeneration, T), Error>
where
    C: Clock + Send + Sync + 'static,
    F: for<'c> Fn(
            &'c mut PgConnection,
            &'c AuthorizedWorkContext,
            &'c ExecutiveGenerationDispatch,
        )
            -> PgWorkFuture<'c, (BTreeSet<ExecutiveMetricBinding>, T), BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
    T: Send + 'static,
{
    with_current_executive_generation(
        authorizer,
        holding.clone(),
        lease.clone(),
        clock,
        move |connection, current, dispatch| {
            let read_metrics = read_metrics.clone();
            let holding = holding.clone();
            let lease = lease.clone();
            let policy = policy.clone();
            Box::pin(async move {
                PgExecutiveGeneration::new(connection)
                    .require_worker_features(&policy, &lease.company_id)
                    .await?;
                let (metrics, context) = read_metrics(connection, current, dispatch).await?;
                Ok((
                    PreparedExecutiveGeneration {
                        holding,
                        lease,
                        dispatch: dispatch.clone(),
                        metrics,
                        policy,
                    },
                    context,
                ))
            })
        },
    )
    .await
}

#[derive(Clone, Copy)]
pub enum ExecutiveGenerationFailure {
    InvalidProposal,
    ProviderUnavailable,
}

impl ExecutiveGenerationFailure {
    fn message(self) -> &'static str {
        match self {
            Self::InvalidProposal => {
                "AI could not produce a valid English report. Your saved report is unchanged. Try a simpler request."
            }
            Self::ProviderUnavailable => {
                "The report generation provider is unavailable. Your saved report is unchanged. Try again later."
            }
        }
    }
}

pub enum ExecutiveProviderOutcome {
    Ready {
        proposal: ExecutiveGenerationProposal,
        input_tokens: i64,
        output_tokens: i64,
    },
    Failed(ExecutiveGenerationFailure),
}

struct Settlement {
    terminal: ExecutiveGenerationTerminal,
    operation: &'static str,
    command_key: String,
    command_input: CommandJson,
    usage: AiUsageStatus,
    input_tokens: i64,
    output_tokens: i64,
}

fn provider_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PROVIDER_CHANGED",
        "The AI provider changed. Start a new generation.",
    )
}

impl Settlement {
    fn prepare(
        attempt: &PreparedExecutiveGeneration,
        outcome: ExecutiveProviderOutcome,
    ) -> Result<Self, BusinessError> {
        let job = attempt.lease.job_id.as_str();
        let snapshot = &attempt.dispatch.snapshot;
        let (terminal, suffix, operation, usage, input_tokens, output_tokens, digest) =
            match outcome {
                ExecutiveProviderOutcome::Ready {
                    proposal,
                    input_tokens,
                    output_tokens,
                } => {
                    if ![input_tokens, output_tokens]
                        .iter()
                        .all(|value| (0..=9_007_199_254_740_991).contains(value))
                    {
                        return Err(BusinessError::invalid(
                            "AI_USAGE_INVALID",
                            "The AI provider returned invalid usage counts.",
                        ));
                    }
                    let proposal_json = proposal.checked_json(
                        &attempt.metrics,
                        &snapshot.definition,
                        snapshot.selected_widget.as_deref(),
                    )?;
                    let digest = hex::encode(Sha256::digest(proposal_json.as_bytes()));
                    (
                        ExecutiveGenerationTerminal::Ready { proposal_json },
                        "complete",
                        "executive.generation.complete",
                        AiUsageStatus::Succeeded,
                        input_tokens,
                        output_tokens,
                        digest,
                    )
                }
                ExecutiveProviderOutcome::Failed(failure) => (
                    ExecutiveGenerationTerminal::Failed {
                        message: failure.message(),
                    },
                    "failed",
                    "executive.generation.failed",
                    AiUsageStatus::Failed,
                    0,
                    0,
                    hex::encode(Sha256::digest(failure.message().as_bytes())),
                ),
            };
        let command_input = CommandJson::from_serializable(&json!({
            "id": job, "outcomeDigest": digest, "inputTokens": input_tokens, "outputTokens": output_tokens,
        }))?;
        Ok(Self {
            terminal,
            operation,
            command_key: format!("{job}:{suffix}"),
            command_input,
            usage,
            input_tokens,
            output_tokens,
        })
    }
}

/// Settle a trusted worker's result on a fresh Holding unit. A repeated exact
/// outcome can replay only after reading the matching terminal row and receipt.
pub async fn settle_executive_generation<C: Clock + Send + Sync + 'static>(
    authorizer: &PgQueuedWorkAuthorizer,
    attempt: Arc<PreparedExecutiveGeneration>,
    provider_at_dispatch: &AiProviderSnapshot,
    provider_env: Arc<AiProviderEnv>,
    holding_slug: String,
    clock: Arc<C>,
    outcome: ExecutiveProviderOutcome,
) -> Result<(), Error> {
    if attempt.policy.production != provider_env.production {
        return Err(unavailable().into());
    }
    if provider_at_dispatch != &attempt.dispatch.provider {
        return Err(provider_changed().into());
    }
    let settlement = Arc::new(Settlement::prepare(&attempt, outcome)?);
    authorizer
        .execute(
            ExecutiveQueuedSource {
                holding: attempt.holding.clone(),
                lease: attempt.lease.clone(),
                terminal: Some(settlement.terminal.clone()),
            },
            WorkAuthorizationRequest {
                permission: "executive.report.edit".into(),
                module: None,
                destination: "executive/generate".into(),
                api: true,
            },
            move |connection, current, source| {
                let attempt = attempt.clone();
                let provider_env = provider_env.clone();
                let holding_slug = holding_slug.clone();
                let clock = clock.clone();
                let settlement = settlement.clone();
                Box::pin(async move {
                    let dispatch = ExecutiveGenerationDispatch::from_source(
                        attempt.lease.job_id.clone(),
                        source,
                    )?;
                    if dispatch != attempt.dispatch {
                        return Err(queued_source_changed().into());
                    }
                    let request = WorkflowRequest {
                        key: settlement.command_key.clone(),
                        operation: settlement.operation.into(),
                        record_id: dispatch.report_id.as_str().into(),
                        input: settlement.command_input.clone(),
                    };
                    let mut authority = SettlementAuthority {
                        current,
                        dispatch: &dispatch,
                        clock: clock.as_ref(),
                        provider_env: provider_env.as_ref(),
                        holding_slug: &holding_slug,
                        policy: &attempt.policy,
                    };
                    let mut effects = SettlementEffects {
                        source,
                        dispatch: &dispatch,
                        plan: &settlement,
                        clock: clock.as_ref(),
                    };
                    let mut ids = Ids;
                    let mut ledger = PgCommandLedger::new(
                        attempt.lease.company_id.clone(),
                        connection,
                        &mut authority,
                        clock.as_ref(),
                        &mut ids,
                    );
                    if source.was_settled() {
                        ledger
                            .replay(&request, &mut effects)
                            .await?
                            .ok_or_else(queued_source_changed)?;
                    } else {
                        ledger.execute(&request, &mut effects).await?;
                    }
                    source
                        .require_settled(connection, clock.now().get())
                        .await?;
                    let branch = current.selection().workspace().branch_id.as_ref();
                    if !ai_usage_matches(
                        connection,
                        dispatch.job_id.as_str(),
                        &dispatch.provider,
                        "executive-canvas",
                        settlement.usage,
                        (settlement.input_tokens, settlement.output_tokens),
                        branch.map(RecordId::as_str),
                    )
                    .await?
                    {
                        return Err(BusinessError::new(
                            FailureKind::Conflict,
                            "EXECUTIVE_GENERATION_USAGE_CHANGED",
                            "The provider usage does not match this generation result.",
                        )
                        .into());
                    }
                    Ok(())
                })
            },
        )
        .await
}

struct SettlementAuthority<'a, C> {
    current: &'a AuthorizedWorkContext,
    dispatch: &'a ExecutiveGenerationDispatch,
    clock: &'a C,
    provider_env: &'a AiProviderEnv,
    holding_slug: &'a str,
    policy: &'a FeaturePredicateConfig,
}

impl<C: Clock + Sync> PgCommandAuthority for SettlementAuthority<'_, C> {
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        if self.clock.now().get() >= self.current.expires_at() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "WORK_AUTHORITY_EXPIRED",
                "Your work authority expired. Review your current access.",
            )
            .into());
        }
        Ok(actor(self.current, true)?)
    }

    async fn verify_command(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), Error> {
        self.dispatch
            .require_current_report(connection, self.current, self.clock)
            .await?;
        PgExecutiveGeneration::new(connection)
            .require_worker_features(
                self.policy,
                &self.current.selection().workspace().company_id,
            )
            .await?;
        let current = resolve_ai_provider(
            connection,
            &self.dispatch.provider.company_id,
            self.provider_env,
            AiProviderKind::Text,
            Some(self.holding_slug),
        )
        .await?;
        if current != self.dispatch.provider {
            return Err(provider_changed().into());
        }
        Ok(())
    }
}

struct SettlementEffects<'a, C> {
    source: &'a CurrentExecutiveGenerationSource,
    dispatch: &'a ExecutiveGenerationDispatch,
    plan: &'a Settlement,
    clock: &'a C,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for SettlementEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        self.source
            .require_current(connection, self.clock.now().get())
            .await?;
        Ok(WorkflowOutput {
            version: self.dispatch.snapshot.version,
            result: CommandJson::from_serializable(&json!({"id": self.dispatch.job_id}))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let now = self.clock.now().get();
        self.source.settle(connection, now).await?;
        let branch = match &actor.branch_id {
            CommandField::Value(value) => Some(value.as_str()),
            _ => None,
        };
        ai_usage_statement(
            connection,
            AiUsageStatement {
                id: self.dispatch.job_id.as_str(),
                snapshot: &self.dispatch.provider,
                feature: "executive-canvas",
                status: self.plan.usage,
                input_tokens: self.plan.input_tokens,
                output_tokens: self.plan.output_tokens,
                branch_id: branch,
                now,
            },
        )
        .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        self.source
            .require_settled(connection, self.clock.now().get())
            .await
    }
}

fn actor(current: &AuthorizedWorkContext, queued: bool) -> Result<CommandActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let field = |id: Option<&RecordId>| match id {
        Some(id) => CommandField::Value(id.as_str().to_owned()),
        None => CommandField::Null,
    };
    Ok(CommandActor {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.clone(),
        branch_id: field(workspace.branch_id.as_ref()),
        department_id: field(workspace.department_id.as_ref()),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: selected.revision(),
            assignment_version: assignment.version,
        }),
        iam: CommandField::Value(CommandJson::from_serializable(&if queued {
            project_queued_command_iam(current)?
        } else {
            project_command_iam(current)?
        })?),
        assignment_scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|id| id.as_str().into()),
    })
}

async fn editable_report(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    clock: &impl Clock,
    report_id: &str,
) -> Result<ExecutiveGenerationReport, Error> {
    for permission in [
        "executive.access",
        "executive.report.create",
        "executive.report.edit",
    ] {
        if !current.has_permission(permission) {
            return Err(author_required().into());
        }
    }
    let company = &current.selection().workspace().company_id;
    let user = current.user_id();
    let now = clock.now();
    let holding_owner = current.selection().assignment().role == "holding_owner"
        && current.has_permission("company.owner");
    let active_engagement = if holding_owner {
        inspect_workforce_reference(connection, company, user, now)
            .await?
            .is_eligible()
    } else {
        active_executive_engagement(connection, company.as_str(), user.as_str()).await?
    };
    if !holding_owner && !active_engagement {
        return Err(author_required().into());
    }
    PgExecutiveGeneration::new(connection)
        .report(
            company.as_str(),
            user.as_str(),
            report_id,
            now.get(),
            active_engagement,
        )
        .await
}

async fn require_ai_budget(
    connection: &mut PgConnection,
    company: &str,
    now: i64,
) -> Result<(), Error> {
    let date = OffsetDateTime::from_unix_timestamp(now.div_euclid(1000))
        .map_err(|_| unavailable())?
        .date();
    let month = format!("{:04}-{:02}", date.year(), u8::from(date.month()));
    let start = Date::from_calendar_date(date.year(), date.month(), 1)
        .map_err(|_| unavailable())?
        .midnight()
        .assume_utc()
        .unix_timestamp()
        * 1000;
    let available =
        executive_generation_budget_available(connection, company, start, &month).await?;
    if !available {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "AI_QUOTA_EXHAUSTED",
            "The Company's AI request quota has been reached.",
        )
        .into());
    }
    Ok(())
}

struct QueueAuthority<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
}

impl<C: Clock + Sync> PgCommandAuthority for QueueAuthority<'_, C> {
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn authorize(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        require_selected_actor_current(connection, self.current, self.clock.now().get()).await?;
        Ok(actor(self.current, false)?)
    }

    async fn verify_command(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), Error> {
        editable_report(connection, self.current, self.clock, &request.record_id).await?;
        Ok(())
    }
}

struct QueueEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    holding_slug: &'a str,
    provider: &'a AiProviderEnv,
    key: &'a str,
    input: &'a ExecutiveGenerationInput,
    prepared: Option<(QueuedExecutiveGeneration, i64)>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for QueueEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let company = &self.current.selection().workspace().company_id;
        lock_ai_request_budget(connection, company.as_str()).await
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let company = actor.company_id.as_str();
        let report =
            editable_report(connection, self.current, self.clock, &request.record_id).await?;
        let input_json = report.generation_snapshot(self.input)?;
        let now = self.clock.now().get();
        PgExecutiveGeneration::new(connection)
            .require_available(company, now)
            .await?;
        require_ai_budget(connection, company, now).await?;
        let provider = resolve_ai_provider(
            connection,
            company,
            self.provider,
            AiProviderKind::Text,
            Some(self.holding_slug),
        )
        .await?;
        let native_authority = QueuedWorkBinding::from_current(self.current);
        self.prepared = Some((
            QueuedExecutiveGeneration {
                report_id: request.record_id.clone(),
                company_id: company.to_owned(),
                user_id: actor.user_id.as_str().into(),
                assignment_id: actor.assignment_id.as_str().into(),
                scope_key: scope_key(&native_authority),
                question: self.input.question.clone(),
                input_json,
                actor_json: native_authority.to_json()?,
                provider_json: serde_json::to_string(&provider).map_err(|_| unavailable())?,
            },
            now,
        ));
        Ok(WorkflowOutput {
            version: report.version,
            result: CommandJson::from_serializable(&json!({"id": self.key}))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let (job, now) = self.prepared.as_ref().ok_or_else(unavailable)?;
        PgExecutiveGeneration::new(connection)
            .enqueue(self.key, job, *now)
            .await
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let (job, _) = self.prepared.as_ref().ok_or_else(unavailable)?;
        if PgExecutiveGeneration::new(connection)
            .job(self.key)
            .await?
            .as_ref()
            != Some(job)
        {
            return Err(conflict().into());
        }
        Ok(())
    }
}

/// The retained cancel command (`executive.generation.cancel`, application
/// `cancelGeneration`): report access is re-checked in `prepare` (the unit
/// also runs `QueueAuthority::verify_command`), the single effect is the
/// ownership-bound cancel UPDATE, and the ledger result version mirrors the
/// TypeScript commit's literal `1`. A zero-row update (terminal or foreign
/// job) stays the retained success-no-op, so `retain` has nothing to assert.
struct CancelEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    job_id: &'a str,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for CancelEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        editable_report(connection, self.current, self.clock, &request.record_id).await?;
        Ok(WorkflowOutput {
            version: 1,
            result: CommandJson::from_serializable(&cancel_result(self.job_id))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let cancel = ExecutiveGenerationCancel::new(
            actor.company_id.as_str().to_owned(),
            request.record_id.clone(),
            self.job_id.to_owned(),
            actor.user_id.as_str().to_owned(),
            actor.assignment_id.as_str().to_owned(),
        )?;
        PgExecutiveGeneration::new(connection)
            .cancel(&cancel, self.clock.now().get())
            .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }
}

struct Ids;

impl IdentifierSource for Ids {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("UUID record id")
    }
}

pub struct ExecutiveGenerationTarget<C> {
    pub host: String,
    pub holding_slug: String,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub clock: Arc<C>,
    pub provider: Arc<AiProviderEnv>,
}

async fn enqueue<C: Clock + Send + Sync + 'static>(
    target: &ExecutiveGenerationTarget<C>,
    headers: &HeaderMap,
    report_id: String,
    key: String,
    input: ExecutiveGenerationInput,
) -> Result<Value, BusinessError> {
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(missing());
    }
    if unique_request_header(headers, "origin")? != Some(inbound.expected_origin()) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let (branch, department) = target.scopes.slugs(headers)?;
    let scope = CapturedHoldingMutation::capture(headers, branch, department);
    let holding = target.holding.clone();
    let holding_slug = target.holding_slug.clone();
    let company = target.company.clone();
    let clock = target.clock.clone();
    let provider = target.provider.clone();
    let request = WorkflowRequest {
        key: format!("{key}:queue"),
        operation: OPERATION.into(),
        record_id: report_id,
        input: CommandJson::from_serializable(&input)?,
    };
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || scope.resolve(),
            WorkAuthorizationRequest {
                permission: "executive.report.edit".into(),
                module: None,
                destination: "executive/generate".into(),
                api: true,
            },
            ExecutiveSources,
            move |connection, current| {
                let holding = holding.clone();
                let holding_slug = holding_slug.clone();
                let company = company.clone();
                let key = key.clone();
                let clock = clock.clone();
                let provider = provider.clone();
                let request = request.clone();
                let input = input.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing().into());
                    }
                    // Older jobs already own their queue key. Preserve exact
                    // replay in the current scope without treating their saved
                    // WorkContext projection as a native authority witness.
                    if let Some(prior) = PgExecutiveGeneration::new(connection).job(&key).await? {
                        if QueuedWorkBinding::parse(&prior.actor_json).is_err() {
                            editable_report(
                                connection,
                                current,
                                clock.as_ref(),
                                &request.record_id,
                            )
                            .await?;
                            let selected = current.selection();
                            let prior_input: Value =
                                serde_json::from_str(&prior.input_json).map_err(|_| conflict())?;
                            if prior.report_id != request.record_id
                                || prior.company_id != company.as_str()
                                || prior.user_id != current.user_id().as_str()
                                || prior.assignment_id != selected.assignment().id.as_str()
                                || prior.scope_key
                                    != scope_key(&QueuedWorkBinding::from_current(current))
                                || prior.question != input.question
                                || prior_input.get("selectedWidget").unwrap_or(&Value::Null)
                                    != &json!(input.selected_widget)
                            {
                                return Err(conflict().into());
                            }
                            return Ok(json!({"id": key}));
                        }
                    }
                    let mut authority = QueueAuthority {
                        current,
                        clock: clock.as_ref(),
                    };
                    let mut effects = QueueEffects {
                        current,
                        clock: clock.as_ref(),
                        holding_slug: &holding_slug,
                        provider: provider.as_ref(),
                        key: &key,
                        input: &input,
                        prepared: None,
                    };
                    let result = PgCommandLedger::new(
                        company,
                        connection,
                        &mut authority,
                        clock.as_ref(),
                        &mut Ids,
                    )
                    .execute(&request, &mut effects)
                    .await?;
                    serde_json::from_str(result.result.as_str()).map_err(|_| unavailable().into())
                })
            },
        )
        .await
        .map_err(business)
}

async fn cancel<C: Clock + Send + Sync + 'static>(
    target: &ExecutiveGenerationTarget<C>,
    headers: &HeaderMap,
    report_id: String,
    key: String,
    job_id: String,
) -> Result<Value, BusinessError> {
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(missing());
    }
    if unique_request_header(headers, "origin")? != Some(inbound.expected_origin()) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let (branch, department) = target.scopes.slugs(headers)?;
    let scope = CapturedHoldingMutation::capture(headers, branch, department);
    let holding = target.holding.clone();
    let company = target.company.clone();
    let clock = target.clock.clone();
    // The retained TS commit uses the raw idempotency key (no `:queue`
    // suffix): `commands.commit(a, key, "executive.generation.cancel", ...)`.
    let request = WorkflowRequest {
        key,
        operation: CANCEL_OPERATION.into(),
        record_id: report_id,
        input: CommandJson::from_serializable(&json!({"jobId": job_id}))?,
    };
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || scope.resolve(),
            WorkAuthorizationRequest {
                permission: "executive.report.edit".into(),
                module: None,
                destination: "executive/cancel".into(),
                api: true,
            },
            ExecutiveSources,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let request = request.clone();
                let job_id = job_id.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing().into());
                    }
                    let mut authority = QueueAuthority {
                        current,
                        clock: clock.as_ref(),
                    };
                    let mut effects = CancelEffects {
                        current,
                        clock: clock.as_ref(),
                        job_id: &job_id,
                    };
                    let result = PgCommandLedger::new(
                        company,
                        connection,
                        &mut authority,
                        clock.as_ref(),
                        &mut Ids,
                    )
                    .execute(&request, &mut effects)
                    .await?;
                    serde_json::from_str(result.result.as_str()).map_err(|_| unavailable().into())
                })
            },
        )
        .await
        .map_err(business)
}

/// Parse and normalize one stored proposal exactly as the retained
/// `proposalSchema.parse` in `generationHistory` does: the drain validator
/// rejects corrupt rows, and absent fields take the schema's defaults (the
/// native drain stores optional fields as absent, the TS drain as filled).
fn generation_proposal(raw: &str) -> Result<Value, BusinessError> {
    ExecutiveGenerationProposal::parse(raw.as_bytes())?;
    let mut value: Value = serde_json::from_str(raw).map_err(|_| unavailable())?;
    if let Some(proposal) = value.as_object_mut() {
        proposal.entry("followUps").or_insert_with(|| json!([]));
        if let Some(definition) = proposal
            .get_mut("definition")
            .and_then(Value::as_object_mut)
        {
            for (field, fallback) in [
                ("description", json!("")),
                ("theme", json!("midnight")),
                ("accent", json!("violet")),
                ("density", json!("comfortable")),
                ("navigation", json!("sections")),
            ] {
                definition.entry(field).or_insert(fallback);
            }
            if let Some(widgets) = definition
                .get_mut("widgets")
                .and_then(Value::as_array_mut)
            {
                for widget in widgets.iter_mut() {
                    if let Some(widget) = widget.as_object_mut() {
                        for (field, fallback) in [
                            ("kind", json!("kpi")),
                            ("width", json!("half")),
                            ("section", json!("Overview")),
                            ("description", json!("")),
                        ] {
                            widget.entry(field).or_insert(fallback);
                        }
                    }
                }
            }
        }
    }
    Ok(value)
}

async fn jobs<C: Clock + Send + Sync + 'static>(
    target: &ExecutiveGenerationTarget<C>,
    headers: &HeaderMap,
    report_id: String,
) -> Result<Value, BusinessError> {
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(missing());
    }
    if unique_request_header(headers, "origin")?
        .is_some_and(|value| value != inbound.expected_origin())
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let (branch, department) = target.scopes.slugs(headers)?;
    let captured = CapturedHoldingMutation::capture(headers, branch, department);
    let holding = target.holding.clone();
    let company = target.company.clone();
    let expected_company = target.company.clone();
    let clock = target.clock.clone();
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || captured.resolve_read(company),
            WorkAuthorizationRequest {
                permission: "executive.report.edit".into(),
                module: None,
                destination: "executive/jobs".into(),
                api: true,
            },
            ExecutiveSources,
            move |connection, current| {
                let holding = holding.clone();
                let company = expected_company.clone();
                let clock = clock.clone();
                let report_id = report_id.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing().into());
                    }
                    editable_report(connection, current, clock.as_ref(), &report_id).await?;
                    let selection = current.selection();
                    let scope_key = scope_key(&QueuedWorkBinding::from_current(current));
                    let mut history = PgExecutiveGeneration::new(connection)
                        .history(
                            &report_id,
                            current.user_id().as_str(),
                            selection.assignment().id.as_str(),
                            &scope_key,
                        )
                        .await?;
                    // `source2` is newest-first; the TS history reverses it.
                    history.reverse();
                    let mut jobs = Vec::with_capacity(history.len());
                    for job in &history {
                        let proposal = match &job.proposal_json {
                            None => Value::Null,
                            Some(raw) => generation_proposal(raw)?,
                        };
                        jobs.push(json!({
                            "id": job.id,
                            "question": job.question,
                            "state": job.state,
                            "proposal": proposal,
                            "error": job.error,
                            "createdAt": job.created_at,
                        }));
                    }
                    Ok(Value::Array(jobs))
                })
            },
        )
        .await
        .map_err(business)
}

type Targets<C> = Arc<BTreeMap<(String, String, String), ExecutiveGenerationTarget<C>>>;

pub fn executive_generation_router<C: Clock + Send + Sync + 'static>(
    targets: Vec<ExecutiveGenerationTarget<C>>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.company.as_str().to_owned(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(unavailable());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/generate",
            post(handle::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/cancel",
            post(handle_cancel::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/{report_id}/jobs",
            get(handle_jobs::<C>),
        )
        .with_state(Arc::new(configured)))
}

fn resolve_target<'a, C>(
    targets: &'a Targets<C>,
    headers: &HeaderMap,
    holding_slug: &str,
) -> Result<&'a ExecutiveGenerationTarget<C>, BusinessError> {
    let host = unique_request_header(headers, "host")?.ok_or_else(missing)?;
    let requested = unique_request_header(headers, "x-erpx-context-company")?;
    if let Some(company) = requested {
        targets
            .get(&(host.to_owned(), holding_slug.to_owned(), company.to_owned()))
            .ok_or_else(missing)
    } else {
        let mut candidates = targets
            .iter()
            .filter(|((h, s, _), _)| h == &host && s == holding_slug);
        let (_, target) = candidates.next().ok_or_else(missing)?;
        if candidates.next().is_some() {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            ));
        }
        Ok(target)
    }
}

fn respond(result: Result<Value, BusinessError>) -> Response {
    let mut response = match result {
        Ok(result) => Json(json!({"data": result})).into_response(),
        Err(error) => {
            let status = match error.kind {
                FailureKind::InvalidInput if error.code == "BODY_TOO_LARGE" => {
                    StatusCode::PAYLOAD_TOO_LARGE
                }
                FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                FailureKind::NotFound => StatusCode::NOT_FOUND,
                FailureKind::Conflict => StatusCode::CONFLICT,
                FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            };
            (
                status,
                Json(json!({"error": {"code": error.code, "message": error.message}})),
            )
                .into_response()
        }
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        "private, no-store".parse().expect("fixed cache policy"),
    );
    response
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique_request_header(headers, "idempotency-key")?
        .filter(|key| {
            (8..=100).contains(&key.len())
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
        })
}

async fn handle<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let target = resolve_target(&targets, &headers, &holding_slug)?;
        RecordId::new(report_id.clone()).map_err(|_| missing())?;
        let invalid = || {
            BusinessError::invalid(
                "EXECUTIVE_GENERATION_INVALID",
                "Provide one Executive generation request.",
            )
        };
        if request.uri().query().is_some()
            || unique_request_header(&headers, "content-type")?.is_none_or(|value| {
                !value
                    .split(';')
                    .next()
                    .is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"))
            })
        {
            return Err(invalid());
        }
        let key = command_key(&headers)?;
        let body = to_bytes(request.into_body(), MAX_BODY).await.map_err(|_| {
            BusinessError::invalid("BODY_TOO_LARGE", "This report request is too large.")
        })?;
        let input = ExecutiveGenerationInput::parse(&body)?;
        enqueue(target, &headers, report_id, key, input).await
    }
    .await;
    respond(result)
}

async fn handle_cancel<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let target = resolve_target(&targets, &headers, &holding_slug)?;
        RecordId::new(report_id.clone()).map_err(|_| missing())?;
        let invalid = || {
            BusinessError::invalid(
                "EXECUTIVE_GENERATION_INVALID",
                "Provide one Executive generation request.",
            )
        };
        if request.uri().query().is_some()
            || unique_request_header(&headers, "content-type")?.is_none_or(|value| {
                !value
                    .split(';')
                    .next()
                    .is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"))
            })
        {
            return Err(invalid());
        }
        let key = command_key(&headers)?;
        let body = to_bytes(request.into_body(), MAX_BODY).await.map_err(|_| {
            BusinessError::invalid("BODY_TOO_LARGE", "This report request is too large.")
        })?;
        let job_id = parse_job_id(&body)?;
        cancel(target, &headers, report_id, key, job_id).await
    }
    .await;
    respond(result)
}

async fn handle_jobs<C: Clock + Send + Sync + 'static>(
    State(targets): State<Targets<C>>,
    Path((holding_slug, report_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let target = resolve_target(&targets, &headers, &holding_slug)?;
        RecordId::new(report_id.clone()).map_err(|_| missing())?;
        jobs(target, &headers, report_id).await
    }
    .await;
    respond(result)
}

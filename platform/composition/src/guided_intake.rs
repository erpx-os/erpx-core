//! Cross-owner assembly for the native guided-intake cutover.
//!
//! The Operations owner keeps the wire shapes, validation and draft rules.
//! This module supplies the AI transport and binds every owner port to one
//! caller-owned serializable unit. The runtime borrows that unit through an
//! async mutex so reserve, provider reads and completion share exactly one
//! transaction: no pool checkout, no second transaction and no split commit.
//! The authority effect stages work-context and IAM fences, then clears the
//! bootstrap assertions on that same unit.

use crate::agent_ai_providers::ai_provider_env_from_environment;
#[cfg(feature = "private-field-api")]
use crate::private_development_api::DevelopmentApiConfiguration;
use erpx_agent_server::public::governance::{AssistantGovernance, AssistantPolicy};
use erpx_agent_server::public::guided_intake_ports::{
    AiProviderEnv, AiProviderKind, AiProviderSnapshot, AiUsageStatement, AiUsageStatus,
    AssistantInvocationOutcome, AssistantInvocationTurn, GuidedIntakeActor,
    ai_snapshot_guard, ai_usage_statement,
    assistant_governance_context, assistant_governance_guards, assistant_quota_guard,
    assistant_rate_guard, record_assistant_invocation, resolve_ai_provider,
    validate_assistant_governance,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience, SystemAccountClock,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    iam_mutation_guards::{IamGuardActor, IamGuardFacts, iam_mutation_guards},
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_operations_server::public::guided_intake::{
    ai_config_missing, ai_transport_failed, GuidedIntakeAction, GuidedIntakeAi,
    GuidedIntakeAiFuture, GuidedIntakeAiRequest, GuidedIntakeAiResponse, GuidedIntakeBackend,
    CompleteGuidedIntake, GuidedIntakeHttpRequest, GuidedIntakeOptions, GuidedIntakeRequest,
    GuidedIntakeResult, GuidedIntakeRuntime, IntakeGovernance, IntakeIntent, IntakeProvider,
    IntakeSource, InvocationOutcome, PrepareInput, PreviousIntake, ai_http_client,
    fail_turn, guided_intake_options, prepare_guided_intake, read_previous, read_sources,
    ready_turn, request_quota_lock, reserve_turn, router_with_backends, sha256_hex, stage_guard,
    stage_statement, transport_available,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_work_projection_server::public::guided_intake_ports::{
    GuidedIntakeCapabilities, GuidedIntakeHrefs, GuidedIntakeTarget, GuidedIntakeWorkspaceScope,
    guided_intake_hrefs, read_guided_intake_capabilities,
};
use erpx_work_projection_server::public::work_capability_probes::{
    ExpenseCreationProbe, InventoryPreparation, WorkCapabilityScope, expense_creation_available,
};
use erpx_workflow_server::public::agent_bootstrap_assertions::clear_agent_bootstrap_assertion;
use erpx_workflow_server::public::command_guards::work_context_guards;
use erpx_workflow_server::public::commands::{CommandActor, CommandField, WorkAuthority};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::Mutex;

fn unavailable() -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "GUIDED_INTAKE_UNAVAILABLE", "The guided-intake authority is unavailable.")
}

fn scope_error() -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "GUIDED_INTAKE_SCOPE_REQUIRED", "Choose the current authorized Company workspace.")
}

fn changed() -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "WORK_CONTEXT_CHANGED", "Your access changed. Reload before using the assistant.")
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let name = erpx_platform_runtime_server::public::http_support::HeaderName::from_bytes(name.as_bytes())
        .map_err(|_| scope_error())?;
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(scope_error());
    }
    first.map(|value| value.to_str().map_err(|_| scope_error())).transpose()
}

// ---------------------------------------------------------------------------
// Production transport. Configuration is read from the retained environment;
// the TLS client is owned by the Operations adapter so no second dependency
// edge is introduced here. Every failure fails closed.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuidedIntakeProviderConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

impl GuidedIntakeProviderConfig {
    pub fn from_env() -> Result<Self, BusinessError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    fn from_lookup(mut lookup: impl FnMut(&str) -> Option<String>) -> Result<Self, BusinessError> {
        let base_url = lookup("AI_BASE_URL").ok_or_else(ai_config_missing)?;
        let api_key = lookup("AI_API_KEY").ok_or_else(ai_config_missing)?;
        let model = lookup("AI_MODEL").ok_or_else(ai_config_missing)?;
        if base_url.trim().is_empty()
            || api_key.trim().is_empty()
            || model.trim().is_empty()
            || api_key.chars().any(char::is_control)
        {
            return Err(ai_config_missing());
        }
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            api_key,
            model,
        })
    }
}

#[derive(Clone)]
pub struct ReqwestGuidedIntakeAi {
    client: reqwest::Client,
    config: GuidedIntakeProviderConfig,
}

impl ReqwestGuidedIntakeAi {
    pub fn from_env() -> Result<Self, BusinessError> {
        Self::new(GuidedIntakeProviderConfig::from_env()?)
    }

    pub fn new(config: GuidedIntakeProviderConfig) -> Result<Self, BusinessError> {
        Ok(Self {
            client: ai_http_client()?,
            config,
        })
    }

    fn messages(&self, request: &GuidedIntakeAiRequest) -> Vec<Value> {
        let mut messages = vec![json!({"role":"system","content":request.system})];
        if let Some(specialization) = &request.specialization {
            messages.push(json!({"role":"system","content":specialization}));
        }
        messages.push(json!({"role":"user","content":request.user}));
        messages
    }
}

impl GuidedIntakeAi for ReqwestGuidedIntakeAi {
    fn generate(&self, request: GuidedIntakeAiRequest) -> GuidedIntakeAiFuture<'_> {
        Box::pin(async move {
            let url = format!("{}/chat/completions", self.config.base_url);
            let body = json!({
                "model": self.config.model,
                "messages": self.messages(&request),
                "max_tokens": request.max_tokens,
                "temperature": 0,
            });
            let response = self
                .client
                .post(url)
                .header(reqwest::header::AUTHORIZATION, format!("Bearer {}", self.config.api_key))
                .json(&body)
                .send()
                .await
                .map_err(|_| ai_transport_failed())?;
            if !response.status().is_success() {
                return Err(ai_transport_failed());
            }
            let value: Value = response.json().await.map_err(|_| ai_transport_failed())?;
            let content = value
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|choices| choices.first())
                .and_then(|choice| choice.get("message"))
                .and_then(|message| message.get("content"))
                .and_then(Value::as_str)
                .ok_or_else(ai_transport_failed)?;
            let usage = value.get("usage");
            let input_tokens = usage
                .and_then(|usage| usage.get("prompt_tokens"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let output_tokens = usage
                .and_then(|usage| usage.get("completion_tokens"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            Ok(GuidedIntakeAiResponse {
                content: content.to_owned(),
                input_tokens,
                output_tokens,
            })
        })
    }
}

/// The retained simulation-only double; production always uses reqwest.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeterministicGuidedIntakeAi;

impl GuidedIntakeAi for DeterministicGuidedIntakeAi {
    fn generate(&self, _: GuidedIntakeAiRequest) -> GuidedIntakeAiFuture<'_> {
        Box::pin(async {
            Ok(GuidedIntakeAiResponse {
                content: json!({
                    "intent":"unknown",
                    "summary":"Choose an available form to start this work.",
                    "draft":{},
                    "sourceIds":[]
                })
                .to_string(),
                input_tokens: 0,
                output_tokens: 0,
            })
        })
    }
}

// ---------------------------------------------------------------------------
// One caller-owned unit runtime.
// ---------------------------------------------------------------------------

struct GuidedIntakeUnitRuntime<'c> {
    connection: Mutex<&'c mut PgConnection>,
    now: i64,
    request: GuidedIntakeRequest,
    actor: GuidedIntakeActor,
    command_actor: CommandActor,
    iam_actor: IamGuardActor,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    capabilities: GuidedIntakeCapabilities,
    provider: Result<(AiProviderSnapshot, IntakeProvider), BusinessError>,
    sources: Mutex<Value>,
    ai: Arc<dyn GuidedIntakeAi>,
}

impl GuidedIntakeRuntime for GuidedIntakeUnitRuntime<'_> {
    fn now(&self) -> i64 {
        self.now
    }

    async fn check_authority(&self) -> Result<(), BusinessError> {
        let mut connection = self.connection.lock().await;
        let key = format!("{}:authority", self.request.key);
        let work = work_context_guards(&mut connection, &self.command_actor, &key)?;
        let iam = iam_mutation_guards(&mut connection, &self.iam_actor, &key)?;
        for statement in work {
            stage_statement(&mut connection, &statement.sql, &statement.values).await?;
        }
        for statement in iam {
            stage_statement(&mut connection, &statement.sql, &statement.values).await?;
        }
        clear_agent_bootstrap_assertion(&mut connection, &self.request.company_id, &key).await
    }

    fn actions(&self, suggested: IntakeIntent) -> Vec<GuidedIntakeAction> {
        let scope = GuidedIntakeWorkspaceScope {
            holding_slug: &self.request.holding_slug,
            branch_slug: self.branch_slug.as_deref(),
            department_slug: self.department_slug.as_deref(),
        };
        guided_actions(self.capabilities, &guided_intake_hrefs(scope), suggested)
    }

    fn canonical_page(&self, path: &str) -> Result<String, BusinessError> {
        erpx_agent_server::public::native_assistant_sources::canonical(path)
    }

    fn source_allowed(&self, path: &str, allowed: &[String]) -> bool {
        erpx_agent_server::public::governance::agent_source_allowed(path, allowed)
    }

    fn provider(&self) -> Result<IntakeProvider, BusinessError> {
        self.provider
            .as_ref()
            .map(|(_, provider)| provider.clone())
            .map_err(Clone::clone)
    }

    async fn governance(
        &self,
        conversation: &str,
        scope: &str,
        path: &str,
    ) -> Result<IntakeGovernance, BusinessError> {
        let mut connection = self.connection.lock().await;
        let current = assistant_governance_context(
            &mut connection,
            &self.actor,
            conversation,
            scope,
            path,
            self.now,
        )
        .await
        .map_err(into_business)?;
        Ok(governance_from_agent(&current))
    }

    async fn validate_governance(
        &self,
        path: &str,
        governance: &IntakeGovernance,
    ) -> Result<(), BusinessError> {
        let mut connection = self.connection.lock().await;
        validate_assistant_governance(
            &mut connection,
            &self.actor,
            path,
            &governance_to_agent(governance),
        )
        .await
        .map_err(into_business)
    }

    async fn sources(&self, path: &str) -> Result<Vec<IntakeSource>, BusinessError> {
        let mut connection = self.connection.lock().await;
        let sources = read_sources(
            &mut connection,
            &self.request.company_id,
            &self.request.user_id,
            &self.request.assignment_id,
            &self.request.scope_key,
            path,
        )
        .await?;
        *self.sources.lock().await = serde_json::to_value(&sources).map_err(|_| unavailable())?;
        Ok(sources)
    }

    async fn previous(&self, id: &str) -> Result<Option<PreviousIntake>, BusinessError> {
        let mut connection = self.connection.lock().await;
        read_previous(&mut connection, id).await
    }

    async fn reserve(
        &self,
        request: &GuidedIntakeRequest,
        path: &str,
        governance: &IntakeGovernance,
    ) -> Result<(), BusinessError> {
        let mut connection = self.connection.lock().await;
        let key = request.key.clone();
        let guard_key = format!("{key}:reserve");
        let agent_governance = governance_to_agent(governance);
        let guards = assistant_governance_guards(
            &mut connection,
            &self.actor,
            &guard_key,
            path,
            &agent_governance,
        );
        for statement in guards {
            stage_guard(&mut connection, &statement).await?;
        }
        let rate = assistant_rate_guard(
            &mut connection,
            &guard_key,
            &self.request.company_id,
            self.now,
        );
        stage_guard(&mut connection, &rate).await?;
        request_quota_lock(&mut connection, &self.request.company_id).await?;
        let month = month_of(self.now);
        let quota = assistant_quota_guard(
            &mut connection,
            &guard_key,
            &self.request.company_id,
            self.now,
            &month,
        );
        stage_guard(&mut connection, &quota).await?;
        reserve_turn(&mut connection, request, path, governance, self.now).await?;
        clear_agent_bootstrap_assertion(&mut connection, &request.company_id, &key).await
    }

    async fn complete(
        &self,
        completion: CompleteGuidedIntake<'_>,
    ) -> Result<(), BusinessError> {
        let CompleteGuidedIntake {
            request,
            path,
            governance,
            provider,
            result,
            sources_json,
            input_tokens,
            output_tokens,
        } = completion;
        let mut connection = self.connection.lock().await;
        let guard_key = format!("{}:complete", request.key);
        let agent_governance = governance_to_agent(governance);
        for statement in assistant_governance_guards(
            &mut connection,
            &self.actor,
            &guard_key,
            path,
            &agent_governance,
        ) {
            stage_guard(&mut connection, &statement).await?;
        }
        let snapshot = snapshot_from_value(&provider.snapshot)?;
        let snapshot_guard = ai_snapshot_guard(&mut connection, &guard_key, &snapshot);
        stage_guard(&mut connection, &snapshot_guard).await?;
        ready_turn(&mut connection, request, result, sources_json, self.now).await?;
        usage_write(
            &mut connection,
            AiUsageStatement {
                id: &request.key,
                snapshot: &snapshot,
                feature: "guided-intake",
                status: AiUsageStatus::Succeeded,
                input_tokens,
                output_tokens,
                branch_id: request.branch_id.as_deref(),
                now: self.now,
            },
        )
        .await
    }

    async fn failed(
        &self,
        request: &GuidedIntakeRequest,
        message: &str,
        provider: &IntakeProvider,
    ) -> Result<(), BusinessError> {
        let mut connection = self.connection.lock().await;
        fail_turn(&mut connection, request, message, self.now).await?;
        let snapshot = snapshot_from_value(&provider.snapshot)?;
        usage_write(
            &mut connection,
            AiUsageStatement {
                id: &request.key,
                snapshot: &snapshot,
                feature: "guided-intake",
                status: AiUsageStatus::Failed,
                input_tokens: 0,
                output_tokens: 0,
                branch_id: request.branch_id.as_deref(),
                now: self.now,
            },
        )
        .await
    }

    async fn record_invocation(
        &self,
        governance: &IntakeGovernance,
        request: &GuidedIntakeRequest,
        provider: &IntakeProvider,
        outcome: InvocationOutcome,
    ) -> Result<(), BusinessError> {
        let mut connection = self.connection.lock().await;
        let turn = AssistantInvocationTurn {
            governance: governance_to_agent(governance),
            turn_id: request.key.clone(),
            question: request.message.clone(),
            sources: self.sources.lock().await.clone(),
            provider: provider.snapshot.clone(),
            outcome: match outcome {
                InvocationOutcome::Succeeded { input_tokens, output_tokens } => {
                    AssistantInvocationOutcome::Succeeded { input_tokens, output_tokens }
                }
                InvocationOutcome::Failed { error } => AssistantInvocationOutcome::Failed { error },
            },
        };
        record_assistant_invocation(&mut connection, &self.actor, &turn, self.now)
            .await
            .map(|_| ())
            .map_err(into_business)
    }

    async fn hash(&self, value: &str) -> Result<String, BusinessError> {
        let mut connection = self.connection.lock().await;
        sha256_hex(&mut connection, value).await
    }

    fn ai(&self) -> &dyn GuidedIntakeAi {
        self.ai.as_ref()
    }
}

fn into_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn governance_from_agent(current: &AssistantGovernance) -> IntakeGovernance {
    IntakeGovernance {
        session_id: current.session_id.clone(),
        assignment_id: current.policy.assignment_id.clone(),
        assignment_version: current.policy.assignment_version,
        agent_version_id: current.policy.agent_version_id.clone(),
        agent_version_revision: current.policy.agent_version_revision,
        catalog_version: current.policy.catalog_version,
        pool_id: current.policy.pool_id.clone(),
        pool_version: current.policy.pool_version,
        prompt: current.policy.prompt.clone(),
        allowed_sources: current.policy.allowed_sources.clone(),
    }
}

fn governance_to_agent(governance: &IntakeGovernance) -> AssistantGovernance {
    AssistantGovernance {
        session_id: governance.session_id.clone(),
        policy: AssistantPolicy {
            assignment_id: governance.assignment_id.clone(),
            assignment_version: governance.assignment_version,
            agent_version_id: governance.agent_version_id.clone(),
            agent_version_revision: governance.agent_version_revision,
            catalog_version: governance.catalog_version,
            pool_id: governance.pool_id.clone(),
            pool_version: governance.pool_version,
            prompt: governance.prompt.clone(),
            allowed_sources: governance.allowed_sources.clone(),
        },
    }
}

fn snapshot_from_value(value: &Value) -> Result<AiProviderSnapshot, BusinessError> {
    serde_json::from_value(value.clone()).map_err(|_| unavailable())
}

fn month_of(now: i64) -> String {
    // Exact UTC calendar month from the same clock the guards bind.
    let mut days = now.div_euclid(1000).div_euclid(86_400);
    let mut year = 1970_i64;
    loop {
        let length = if leap(year) { 366 } else { 365 };
        if days < length {
            break;
        }
        days -= length;
        year += 1;
    }
    let lengths = [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 1;
    for length in lengths {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    format!("{year:04}-{month:02}")
}

fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

async fn usage_write(
    connection: &mut PgConnection,
    usage: AiUsageStatement<'_>,
) -> Result<(), BusinessError> {
    ai_usage_statement(connection, usage)
        .await
        .map(|_| ())
        .map_err(into_business)
}

// ---------------------------------------------------------------------------
// Composition authority + backend.
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Target {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
    company: CompanyId,
    origin: String,
    ai: Arc<dyn GuidedIntakeAi>,
    simulation: bool,
}

#[derive(Clone)]
pub struct GuidedIntakeAuthority {
    targets: Arc<BTreeMap<(String, String), Target>>,
    expense_probe: Option<Arc<dyn ExpenseCreationProbe>>,
}

impl GuidedIntakeAuthority {
    pub fn new(
        targets: impl IntoIterator<
            Item = (
                (String, String),
                Arc<HoldingWorkAuthorizer>,
                Arc<AccountPolicy>,
                HoldingId,
                CompanyId,
                String,
                Arc<dyn GuidedIntakeAi>,
                bool,
            ),
        >,
    ) -> Self {
        Self {
            targets: Arc::new(
                targets
                    .into_iter()
                    .map(|(key, authorizer, policy, holding, company, origin, ai, simulation)| {
                        (key, Target { authorizer, policy, holding, company, origin, ai, simulation })
                    })
                    .collect(),
            ),
            expense_probe: None,
        }
    }

    pub fn with_expense_probe(mut self, probe: Arc<dyn ExpenseCreationProbe>) -> Self {
        self.expense_probe = Some(probe);
        self
    }

    /// The single composition mount: one backend per registered Holding.
    pub fn router(&self) -> Result<axum::Router, BusinessError> {
        let targets: Vec<_> = self
            .targets
            .iter()
            .map(|((host, slug), target)| {
                let backend: Arc<dyn GuidedIntakeBackend> = Arc::new(self.clone());
                let _ = (host, slug);
                (
                    erpx_operations_server::public::guided_intake::GuidedIntakeTarget {
                        host: host.clone(),
                        holding_slug: slug.clone(),
                        origin: target.origin.clone(),
                    },
                    backend,
                )
            })
            .collect();
        router_with_backends(targets)
    }

    fn target(&self, host: &str, slug: &str) -> Result<Target, BusinessError> {
        self.targets
            .get(&(host.to_owned(), slug.to_owned()))
            .cloned()
            .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Assistant intake not found."))
    }

    fn run<'a>(
        &'a self,
        request: GuidedIntakeHttpRequest<'a>,
        input: Option<PrepareInput>,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<GuidedIntakeResultOrOptions, BusinessError>> + Send + 'a>,
    > {
        let host = request.host.to_owned();
        let slug = request.holding_slug.to_owned();
        let headers = request.headers.clone();
        let key = request.key.map(str::to_owned);
        Box::pin(async move {
            let target = self.target(&host, &slug)?;
            let (proof, selection) = parse_selection(&target, &headers)?;
            let now = SystemAccountClock.now().get();
            let ai = target.ai.clone();
            let company = target.company.clone();
            let holding = target.holding.clone();
            let origin = target.origin.clone();
            let simulation = target.simulation;
            let authorizer = target.authorizer.clone();
            let holding_slug = slug.clone();
            let expense_probe = self.expense_probe.clone();
            let action = hrtb_action::<GuidedIntakeResultOrOptions, _>(
                move |connection: &mut PgConnection, current: &AuthorizedWorkContext| {
                    let facts = IntakeFacts::from_context(
                        current,
                        IntakeContext {
                            company: &company,
                            holding: &holding,
                            holding_slug: &holding_slug,
                            expense_probe: expense_probe.clone(),
                            key: key.clone().unwrap_or_else(|| format!("intake:{now}")),
                            input: input.clone(),
                            ai: ai.clone(),
                            simulation,
                            now,
                        },
                    );
                    let _ = &origin;
                    Box::pin(async move {
                        build_and_run(connection, facts)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                },
            );
            authorizer
                .execute_with_sources_deferred(
                    &host,
                    proof,
                    move || Ok(selection),
                    access(),
                    Sources,
                    action,
                )
                .await
                .map_err(into_business)
        })
    }
}

enum GuidedIntakeResultOrOptions {
    Options(GuidedIntakeOptions),
    Result(GuidedIntakeResult),
}

fn parse_selection(
    target: &Target,
    headers: &HeaderMap,
) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(unavailable());
    }
    if header(headers, "origin")? != Some(target.origin.as_str()) {
        return Err(BusinessError::new(FailureKind::Forbidden, "ORIGIN_FORBIDDEN", "Use the application origin."));
    }
    let company = header(headers, "x-erpx-context-company")?.ok_or_else(scope_error)?;
    if company != target.company.as_str() {
        return Err(scope_error());
    }
    let assignment = header(headers, "x-erpx-context-assignment")?.ok_or_else(scope_error)?;
    let revision: i64 = header(headers, "x-erpx-context-revision")?
        .ok_or_else(scope_error)?
        .parse()
        .map_err(|_| scope_error())?;
    let assignment_version: i64 = header(headers, "x-erpx-context-assignment-version")?
        .ok_or_else(scope_error)?
        .parse()
        .map_err(|_| scope_error())?;
    if !(1..=9_007_199_254_740_991).contains(&revision)
        || !(1..=9_007_199_254_740_991).contains(&assignment_version)
    {
        return Err(scope_error());
    }
    Ok((
        inbound.into_proof(),
        HoldingWorkspaceRequest {
            company_id: target.company.clone(),
            branch_slug: header(headers, "x-erpx-workspace-branch")?.map(str::to_owned),
            department_slug: header(headers, "x-erpx-workspace-department")?.map(str::to_owned),
            expected: Some(ExpectedWorkSelection {
                revision,
                assignment_id: AssignmentId::new(assignment)?,
                assignment_version,
            }),
            mutation: true,
        },
    ))
}

fn access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        // The original ingress required a current Holding Work selection. The
        // live identity-based permission admits that principal; the sealed
        // work/IAM guards and owner capabilities still gate actions and data.
        permission: "iam.self".into(),
        module: None,
        destination: "assistant/intake".into(),
        api: true,
    }
}

/// Force the authorizer's higher-ranked closure signature so the lent unit and
/// the sealed context share one lifetime inside the returned future.
fn hrtb_action<T, F>(action: F) -> F
where
    F: for<'c> Fn(
            &'c mut PgConnection,
            &'c AuthorizedWorkContext,
        ) -> PgWorkFuture<'c, T, BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
{
    action
}

#[derive(Clone, Copy)]
struct Sources;

impl HoldingWorkSourcePreparation for Sources {
    fn prepare<'c>(
        &'c self,
        _: &'c mut PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

struct IntakeFacts {
    company: CompanyId,
    holding: HoldingId,
    holding_slug: String,
    expense_probe: Option<Arc<dyn ExpenseCreationProbe>>,
    user_id: String,
    assignment_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    role: String,
    scope_kind: String,
    scope_node_id: Option<String>,
    session_id: String,
    revision: i64,
    assignment_version: i64,
    role_revision: i64,
    identity_version: i64,
    emergency_until: Option<i64>,
    hr_appointment_version: Option<i64>,
    beta: bool,
    can_prepare_inventory: bool,
    now: i64,
    key: String,
    input: Option<PrepareInput>,
    ai: Arc<dyn GuidedIntakeAi>,
    simulation: bool,
}

struct IntakeContext<'a> {
    company: &'a CompanyId,
    holding: &'a HoldingId,
    holding_slug: &'a str,
    expense_probe: Option<Arc<dyn ExpenseCreationProbe>>,
    key: String,
    input: Option<PrepareInput>,
    ai: Arc<dyn GuidedIntakeAi>,
    simulation: bool,
    now: i64,
}

impl IntakeFacts {
    fn from_context(current: &AuthorizedWorkContext, ctx: IntakeContext<'_>) -> Self {
        let IntakeContext {
            company,
            holding,
            holding_slug,
            expense_probe,
            key,
            input,
            ai,
            simulation,
            now,
        } = ctx;
        let selected = current.selection();
        let assignment = selected.assignment();
        let workspace = selected.workspace();
        let metadata = current.command_iam_metadata();
        let scope_kind = match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        };
        Self {
            company: company.clone(),
            holding: holding.clone(),
            holding_slug: holding_slug.to_owned(),
            expense_probe,
            user_id: current.user_id().as_str().to_owned(),
            assignment_id: assignment.id.as_str().to_owned(),
            branch_id: workspace.branch_id.as_ref().map(|id| id.as_str().to_owned()),
            department_id: workspace.department_id.as_ref().map(|id| id.as_str().to_owned()),
            branch_slug: workspace.branch_slug.clone(),
            department_slug: workspace.department_slug.clone(),
            role: assignment.role.clone(),
            scope_kind: scope_kind.to_owned(),
            scope_node_id: assignment.scope_node_id.as_ref().map(|id| id.as_str().to_owned()),
            session_id: current.session_id().as_str().to_owned(),
            revision: selected.revision(),
            assignment_version: assignment.version,
            role_revision: metadata.role_revision,
            identity_version: metadata.identity_version,
            emergency_until: metadata.emergency_until,
            hr_appointment_version: metadata.hr_appointment_version,
            beta: current.beta(),
            can_prepare_inventory: workspace.department_id.is_none()
                && current.has_permission("inventory.prepare"),
            now,
            key,
            input,
            ai,
            simulation,
        }
    }
}

fn guided_actions(
    capabilities: GuidedIntakeCapabilities,
    hrefs: &GuidedIntakeHrefs,
    suggested: IntakeIntent,
) -> Vec<GuidedIntakeAction> {
    capabilities
        .available_targets()
        .into_iter()
        .map(|target| {
            let (intent, label) = match target {
                GuidedIntakeTarget::Purchase => (IntakeIntent::Purchase, "Buy something"),
                GuidedIntakeTarget::Expense => (IntakeIntent::Expense, "Claim an expense"),
                GuidedIntakeTarget::Leave => (IntakeIntent::Leave, "Request leave"),
                GuidedIntakeTarget::Task => (IntakeIntent::Task, "Create a task"),
                GuidedIntakeTarget::Post => (IntakeIntent::Post, "Post an update"),
            };
            GuidedIntakeAction {
                id: intent,
                label: label.to_owned(),
                href: hrefs.for_target(target).to_owned(),
                suggested: suggested == intent,
            }
        })
        .collect()
}

fn provider_env(simulation: bool) -> AiProviderEnv {
    let mut env = ai_provider_env_from_environment();
    env.simulation_enabled = simulation;
    env
}

async fn build_and_run(
    connection: &mut PgConnection,
    facts: IntakeFacts,
) -> Result<GuidedIntakeResultOrOptions, BusinessError> {
    let IntakeFacts {
        company,
        holding,
        holding_slug,
        expense_probe,
        user_id,
        assignment_id,
        branch_id,
        department_id,
        branch_slug,
        department_slug,
        role,
        scope_kind,
        scope_node_id,
        session_id,
        revision,
        assignment_version,
        role_revision,
        identity_version,
        emergency_until,
        hr_appointment_version,
        beta,
        can_prepare_inventory,
        now,
        key,
        input,
        ai,
        simulation,
    } = facts;
    let actor = GuidedIntakeActor {
        company_id: company.as_str().to_owned(),
        user_id: user_id.clone(),
        assignment_id: assignment_id.clone(),
        branch_id: branch_id.clone(),
        department_id: department_id.clone(),
    };
    let command_actor = CommandActor {
        user_id: erpx_platform_shared_server::public::UserId::new(user_id.as_str())
            .map_err(|_| changed())?,
        assignment_id: AssignmentId::new(assignment_id.as_str()).map_err(|_| changed())?,
        role: role.clone(),
        company_id: company.clone(),
        branch_id: branch_id
            .clone()
            .map(CommandField::Value)
            .unwrap_or(CommandField::Null),
        department_id: department_id
            .clone()
            .map(CommandField::Value)
            .unwrap_or(CommandField::Null),
        authority: CommandField::Value(WorkAuthority {
            session_id: session_id.clone(),
            revision,
            assignment_version,
        }),
        iam: CommandField::Omitted,
        assignment_scope_kind: scope_kind,
        assignment_scope_node_id: scope_node_id,
    };
    let iam_actor = IamGuardActor {
        user_id: user_id.clone(),
        company_id: company.as_str().to_owned(),
        assignment_id: assignment_id.clone(),
        role,
        session_id: Some(session_id),
        iam: Some(IamGuardFacts {
            queued_assignment_version: Some(assignment_version),
            identity_version: Some(identity_version),
            emergency_until,
            role_revision: Some(role_revision),
            hr_appointment_version,
        }),
    };
    let scope_key = json!([
        holding.as_str(),
        company.as_str(),
        assignment_id,
        branch_id,
        department_id,
        role_revision,
        identity_version,
    ])
    .to_string();
    let expense_available = match expense_probe.as_deref() {
        Some(probe) => {
            expense_creation_available(
                probe,
                connection,
                company.as_str(),
                TimestampMillis::new(now),
            )
            .await
            .map_err(into_business)?
        }
        None => false,
    };
    let capabilities = read_guided_intake_capabilities(
        connection,
        &WorkCapabilityScope {
            company_id: company.as_str(),
            user_id: user_id.as_str(),
            branch_id: branch_id.as_deref(),
            department_id: department_id.as_deref(),
            beta,
        },
        now,
        InventoryPreparation {
            can_prepare_counts: can_prepare_inventory,
            can_prepare_transfers: can_prepare_inventory,
        },
        expense_available,
    )
    .await
    .map_err(|_| unavailable())?;

    let env = provider_env(simulation);
    let provider = match resolve_ai_provider(
        connection,
        company.as_str(),
        &env,
        AiProviderKind::Text,
        Some(holding_slug.as_str()),
    )
    .await
    {
        Ok(snapshot) => match transport_available(&snapshot) {
            Ok(()) => Ok((
                snapshot.clone(),
                IntakeProvider {
                    snapshot: serde_json::to_value(snapshot).map_err(|_| unavailable())?,
                },
            )),
            Err(error) => Err(error),
        },
        Err(error) => Err(into_business(error)),
    };

    let request = GuidedIntakeRequest {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        scope_key: scope_key.clone(),
        holding_slug,
        branch_id: actor.branch_id.clone(),
        context_path: input.as_ref().map(|value| value.context_path.clone()).unwrap_or_default(),
        message: input.as_ref().map(|value| value.message.clone()).unwrap_or_default(),
        key,
    };
    let transport: Arc<dyn GuidedIntakeAi> = if simulation {
        Arc::new(DeterministicGuidedIntakeAi)
    } else {
        ai
    };
    let runtime = GuidedIntakeUnitRuntime {
        connection: Mutex::new(connection),
        now,
        request,
        actor,
        command_actor,
        iam_actor,
        branch_slug,
        department_slug,
        capabilities,
        provider,
        sources: Mutex::new(Value::Null),
        ai: transport,
    };
    match input {
        None => guided_intake_options(&runtime).await.map(GuidedIntakeResultOrOptions::Options),
        Some(input) => prepare_guided_intake(&runtime, &runtime_request(&runtime), &input)
            .await
            .map(GuidedIntakeResultOrOptions::Result),
    }
}

fn runtime_request(runtime: &GuidedIntakeUnitRuntime<'_>) -> GuidedIntakeRequest {
    GuidedIntakeRequest {
        user_id: runtime.request.user_id.clone(),
        company_id: runtime.request.company_id.clone(),
        assignment_id: runtime.request.assignment_id.clone(),
        scope_key: runtime.request.scope_key.clone(),
        holding_slug: runtime.request.holding_slug.clone(),
        branch_id: runtime.request.branch_id.clone(),
        context_path: runtime.request.context_path.clone(),
        message: runtime.request.message.clone(),
        key: runtime.request.key.clone(),
    }
}

impl GuidedIntakeBackend for GuidedIntakeAuthority {
    fn options<'a>(
        &'a self,
        request: GuidedIntakeHttpRequest<'a>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<GuidedIntakeOptions, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            match self.run(request, None).await? {
                GuidedIntakeResultOrOptions::Options(options) => Ok(options),
                GuidedIntakeResultOrOptions::Result(_) => Err(unavailable()),
            }
        })
    }

    fn prepare<'a>(
        &'a self,
        request: GuidedIntakeHttpRequest<'a>,
        input: PrepareInput,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<GuidedIntakeResult, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            match self.run(request, Some(input)).await? {
                GuidedIntakeResultOrOptions::Result(result) => Ok(result),
                GuidedIntakeResultOrOptions::Options(_) => Err(unavailable()),
            }
        })
    }
}

/// One transport shared by every Holding: the real reqwest client when the
/// retained environment is configured, otherwise a typed fail-closed port.
#[derive(Clone)]
pub struct ConfiguredGuidedIntakeAi(Option<ReqwestGuidedIntakeAi>);

impl GuidedIntakeAi for ConfiguredGuidedIntakeAi {
    fn generate(&self, request: GuidedIntakeAiRequest) -> GuidedIntakeAiFuture<'_> {
        match &self.0 {
            Some(transport) => transport.generate(request),
            None => Box::pin(async { Err(ai_config_missing()) }),
        }
    }
}

/// Resolve the startup transport once; a missing configuration never prevents
/// mounting the route or a typed provider-unavailable receipt.
pub fn transport() -> Arc<dyn GuidedIntakeAi> {
    Arc::new(ConfiguredGuidedIntakeAi(ReqwestGuidedIntakeAi::from_env().ok()))
}

/// Build the authority for registered Holdings with a Company scope.
#[cfg(feature = "private-field-api")]
pub fn authority(
    config: &DevelopmentApiConfiguration,
    control: erpx_platform_runtime_server::public::postgres::DatabasePool,
    pools: &[erpx_platform_runtime_server::public::postgres::DatabasePool],
) -> Result<Option<GuidedIntakeAuthority>, &'static str> {
    const ERROR: &str = "PRIVATE_API_GUIDED_INTAKE_INVALID";
    if pools.len() != config.holdings.len() {
        return Err(ERROR);
    }
    let simulation = std::env::var("NODE_ENV").as_deref() == Ok("development")
        && std::env::var("ERPX_ENVIRONMENT").as_deref() == Ok("local")
        && std::env::var("ERPX_AI_ADAPTER").as_deref() == Ok("deterministic-v1")
        && std::env::var("ERPX_BROWSER_SIMULATION").is_ok();
    let ai = transport();
    let mut targets = Vec::new();
    for (index, holding) in config.holdings.iter().enumerate() {
        let Some(company) = config.holding_company(&holding.registration.holding_id) else {
            continue;
        };
        let policy = config.account_policy();
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                control.clone(),
                pools[index].clone(),
                holding.registration.holding_id.clone(),
                (*policy).clone(),
                Arc::new(SystemAccountClock),
                config.configured_holdings(),
            )
            .map_err(|_| ERROR)?,
        );
        targets.push((
            (holding.host.clone(), holding.registration.slug.clone()),
            authorizer,
            policy.clone(),
            holding.registration.holding_id.clone(),
            CompanyId::new(company).map_err(|_| ERROR)?,
            format!("https://{}", holding.host),
            ai.clone(),
            simulation
                && holding.registration.slug
                    == erpx_agent_server::public::guided_intake_ports::THAI_HOTEL_SIMULATION_SLUG,
        ));
    }
    if targets.is_empty() {
        return Ok(None);
    }
    let expense_probe = Arc::new(crate::work_expense_probe::CommercialExpenseProbe::new(
        Arc::new(
            erpx_commercial_server::public::purchases::current_package_catalogue()
                .map_err(|_| ERROR)?,
        ),
    ));
    Ok(Some(
        GuidedIntakeAuthority::new(targets).with_expense_probe(expense_probe),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_config_fails_closed_on_missing_or_blank_values() {
        assert_eq!(
            GuidedIntakeProviderConfig::from_lookup(|_| None),
            Err(ai_config_missing())
        );
        let values = [
            ("AI_BASE_URL", "https://ai.example.test/v1"),
            ("AI_API_KEY", "key"),
            ("AI_MODEL", "model"),
        ];
        let config = GuidedIntakeProviderConfig::from_lookup(|name| {
            values.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned())
        })
        .unwrap();
        assert_eq!(config.base_url, "https://ai.example.test/v1");
        assert_eq!(config.model, "model");
    }

    #[test]
    fn deterministic_transport_matches_the_retained_simulation_double() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let response = runtime
            .block_on(DeterministicGuidedIntakeAi.generate(GuidedIntakeAiRequest {
                system: "You are ERPX's guided work intake.".into(),
                specialization: None,
                user: "{}".into(),
                max_tokens: 2400,
            }))
            .unwrap();
        let value: Value = serde_json::from_str(&response.content).unwrap();
        assert_eq!(value.get("intent").and_then(Value::as_str), Some("unknown"));
        assert_eq!(
            value.get("summary").and_then(Value::as_str),
            Some("Choose an available form to start this work.")
        );
    }

    #[test]
    fn byok_snapshot_never_uses_the_deployment_key() {
        let snapshot = AiProviderSnapshot {
            company_id: "company".into(),
            connection_id: Some("byok".into()),
            revision: 2,
            settings_version: 3,
            model: "model".into(),
            kind: AiProviderKind::Text,
            deployment_digest: None,
            funding_source: erpx_agent_server::public::guided_intake_ports::AiProviderFunding::Unknown,
        };
        assert!(transport_available(&snapshot).is_err());
        let deployment = AiProviderSnapshot { connection_id: None, deployment_digest: Some("digest".into()), ..snapshot };
        assert!(transport_available(&deployment).is_ok());
    }

    #[test]
    fn actions_keep_target_identity_when_earlier_targets_unavailable() {
        let hrefs = GuidedIntakeHrefs {
            purchase: "/purchase".into(),
            expense: "/expense".into(),
            leave: "/leave".into(),
            task: "/task".into(),
            post: "/post".into(),
        };
        let actions = guided_actions(
            GuidedIntakeCapabilities {
                purchase: false,
                expense: true,
                leave: false,
                task: true,
                post: true,
            },
            &hrefs,
            IntakeIntent::Task,
        );
        assert_eq!(
            actions.iter().map(|action| action.id).collect::<Vec<_>>(),
            vec![IntakeIntent::Expense, IntakeIntent::Task, IntakeIntent::Post]
        );
        assert_eq!(
            actions.iter().map(|action| action.label.as_str()).collect::<Vec<_>>(),
            vec!["Claim an expense", "Create a task", "Post an update"]
        );
        assert_eq!(
            actions.iter().map(|action| action.href.as_str()).collect::<Vec<_>>(),
            vec!["/expense", "/task", "/post"]
        );
        assert_eq!(
            actions.iter().map(|action| action.suggested).collect::<Vec<_>>(),
            vec![false, true, false]
        );
    }

    #[test]
    fn provider_env_preserves_mount_time_simulation_local() {
        assert!(!provider_env(false).simulation_enabled);
        assert!(provider_env(true).simulation_enabled);
    }
}

//! Production Social AI draft execution port (agent owner): the
//! reserve + provider + finish/failure remainder of TS `createAiDraft`
//! (`modules/collaboration/server/src/application/social-ai.ts:88-215`)
//! that the collaboration orchestration in `PgBetaBackend::ai_draft`
//! delegates to its `BetaAiDraftPort` (snapshot, prior-draft replay and
//! roster probe stay there). This crate cannot depend on the
//! collaboration crate, so the trait-shaped contract is mirrored with
//! agent-owned types; composition adapts it to `BetaAiDraftPort`
//! field-by-field and binds a thin owner port for the cross-owner
//! statements (workflow context guards, collaboration source guard,
//! phase lock prelude, draft/usage row statements, snapshot re-read,
//! result validation) plus the composition AI transport
//! (`generate_provider_json` over `AiTransportPorts`, whose production
//! HTTP impl lives in composition) behind [`SocialAiDraftGenerator`].
//!
//! Phase order mirrors TS exactly: reserve transaction (context guards,
//! source guard, `aiRequestQuotaLock`, quota guard, prepare + usage
//! reserve writes, assertion clear, provider/actor capture) ->
//! provider call outside any transaction -> source/provider rechecks ->
//! finish transaction (usage statement `succeeded`, draft/usage finish,
//! assertion clear) or, on any post-reserve failure, a failure
//! transaction (usage statement `failed`, draft/usage fail) answering
//! the `503 AI_UNAVAILABLE` provider-failure shape. Reserve failures
//! answer `429 AI_LIMIT`. The work-social phase prelude statements run
//! first inside every phase transaction (`withWorkSocialAiPhase`).
use crate::providers::adapters_credential::CredentialKeys;
use crate::guided_intake::adapters_guided_intake_ports::{
    AiProviderEnv, AiProviderSnapshot, AiUsageStatement, AiUsageStatus, GuidedIntakeError,
    ai_snapshot_holds,
    ai_usage_statement, lock_ai_request_budget, resolve_ai_endpoint, sha256_hex,
};
use crate::transport::application_transport::GeneratedJson;

use crate::transport::domain_transport::{AiEndpoint, AiGatewayScope, AiMessage};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, QueryBuilder};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Collaboration draft/usage write kinds (TS repository writes,
/// `social-ai.ts:60-73`); composition renders their SQL from the
/// collaboration owner registry.
pub const AI_DRAFT_PREPARE: &str = "ai_draft_prepare";
pub const AI_USAGE_RESERVE: &str = "ai_usage_reserve";
pub const AI_DRAFT_CAPTURE_PROVIDER: &str = "ai_draft_capture_provider";
pub const AI_DRAFT_CAPTURE_ACTOR: &str = "ai_draft_capture_actor";
pub const AI_DRAFT_FINISH: &str = "ai_draft_finish";
pub const AI_USAGE_FINISH: &str = "ai_usage_finish";
pub const AI_DRAFT_FAIL: &str = "ai_draft_fail";
pub const AI_USAGE_FAIL: &str = "ai_usage_fail";

/// TS `socialAiLimits` (`domain/ai-policy.ts`).
const CONCURRENT_LIMIT: i64 = 2;
const PER_MINUTE_LIMIT: i64 = 6;
const RATE_WINDOW_MS: i64 = 60_000;
/// Draft lifetime stamped at reserve: `now + 86400000` (TS literal).
const DRAFT_TTL_MS: i64 = 86_400_000;
/// Usage lease stamped at reserve: `now + 60000` (TS literal).
const RESERVE_LEASE_MS: i64 = 60_000;
/// TS `generateProviderJson` default `maxTokens`.
const MAX_TOKENS: i64 = 2000;

/// TS reserve-phase catch-all: `429 AI_LIMIT`.
pub fn reserve_failure() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "AI_LIMIT",
        "AI quota or request limit reached, or the source changed. Continue manually or try again later.",
    )
}

/// TS post-reservation catch-all: `503 AI_UNAVAILABLE`.
pub fn provider_failure() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AI_UNAVAILABLE",
        "AI could not prepare a valid draft. Your text is safe; create the task manually.",
    )
}

fn db_unavailable() -> BusinessError {
    provider_failure()
}

/// Gateway actor facts the draft phases need. `assignment_id` mirrors
/// the optional gateway assignment header; role/authority stay behind
/// the owner port's `actor_context_json` resolution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SocialAiDraftActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: Option<String>,
    pub branch_id: Option<String>,
}

impl SocialAiDraftActor {
    pub fn new(
        company_id: impl Into<String>,
        user_id: impl Into<String>,
        assignment_id: Option<String>,
        branch_id: Option<String>,
    ) -> Self {
        Self {
            company_id: company_id.into(),
            user_id: user_id.into(),
            assignment_id,
            branch_id,
        }
    }
}

/// TS `AiDraftKind` wire value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SocialAiDraftKind {
    Summary,
    Task,
}

impl SocialAiDraftKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Task => "task",
        }
    }
}

/// One staff-directory candidate (`staffPeople` read, operations owner).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SocialAiStaffPerson {
    pub user_id: String,
    pub legal_name: String,
}

/// Per-actor draft context: the stored actor-context expectation
/// (`{assignmentId, role, authority}` JSON), the configured-provider
/// snapshot JSON (`None` on the unconfigured env path), the resolved
/// provider endpoint behind that snapshot, and the staff candidates
/// the caller probes for post readability.
#[derive(Clone, Debug)]
pub struct SocialAiDraftContext {
    pub expected_actor_json: String,
    pub provider_json: Option<String>,
    pub provider: Option<crate::guided_intake::adapters_guided_intake_ports::ResolvedAiEndpoint>,
    pub staff_people: Vec<SocialAiStaffPerson>,
}

/// One fresh-draft execution. `snapshot` is the assembled
/// `{post, sources, hash, commentIds}` value; `roster` holds readable
/// `{id, name}` entries only.
#[derive(Clone, Debug)]
pub struct SocialAiDraftRun {
    pub actor: SocialAiDraftActor,
    pub post_id: String,
    pub key: String,
    pub kind: SocialAiDraftKind,
    pub draft_id: String,
    pub expected_actor_json: String,
    pub provider_json: Option<String>,
    pub provider: Option<crate::guided_intake::adapters_guided_intake_ports::ResolvedAiEndpoint>,
    pub month: String,
    pub now_ms: i64,
    pub snapshot: Value,
    pub roster: Vec<Value>,
}

/// Write-phase labels for the work-social phase prelude.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SocialAiDraftPhase {
    Reserve,
    Finish,
    Failure,
}

impl SocialAiDraftPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reserve => "reserve",
            Self::Finish => "finish",
            Self::Failure => "failure",
        }
    }
}

/// One owner-rendered statement with `$n` positional binds. Write
/// statements execute directly; guard statements carry a boolean
/// expression and execute as `SELECT (<sql>)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SocialAiDraftStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

impl SocialAiDraftStatement {
    pub fn new(sql: impl Into<String>, values: Vec<Value>) -> Self {
        Self {
            sql: sql.into(),
            values,
        }
    }
}

pub type SocialAiDraftFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Provider generation over the composition transport. Composition
/// implements this with `generate_provider_json` (gateway reserve/
/// finish inside the transport) and maps its transaction error onto
/// `BusinessError`; the endpoint handed here already carries the
/// `social` gateway scope when a provider is configured.
pub trait SocialAiDraftGenerator: Send + Sync {
    fn generate<'a>(
        &'a self,
        endpoint: &'a AiEndpoint,
        messages: &'a [AiMessage],
        max_tokens: i64,
    ) -> SocialAiDraftFuture<'a, GeneratedJson>;
}

/// Cross-owner statements and reads composition binds: workflow
/// context guards and assertion clears, the collaboration source
/// guard, phase prelude, draft/usage row statements (owner registry),
/// snapshot re-read for the source-changed recheck, the byte-exact
/// output prompt, result validation (`aiResultSchema` parse plus
/// citation/roster and summary-field rules, answering the normalized
/// result JSON), and the operations staff read.
pub trait SocialAiDraftOwnerPort: Send + Sync {
    fn actor_context_json<'a>(
        &'a self,
        actor: &'a SocialAiDraftActor,
    ) -> SocialAiDraftFuture<'a, String>;

    fn staff_people<'a>(
        &'a self,
        company_id: &'a str,
    ) -> SocialAiDraftFuture<'a, Vec<SocialAiStaffPerson>>;

    fn phase_statements(
        &self,
        actor: &SocialAiDraftActor,
        phase: SocialAiDraftPhase,
        draft_id: &str,
        post_id: &str,
        source_hash: &str,
        provider_json: Option<&str>,
    ) -> Vec<SocialAiDraftStatement>;

    fn context_guards(
        &self,
        actor: &SocialAiDraftActor,
        draft_id: &str,
    ) -> Vec<SocialAiDraftStatement>;

    fn source_guard(
        &self,
        draft_id: &str,
        post: &Value,
        user_id: &str,
        label: &'static str,
    ) -> SocialAiDraftStatement;

    fn clear_assertions(
        &self,
        company_id: &str,
        draft_id: &str,
    ) -> SocialAiDraftStatement;

    fn draft_statement(&self, kind: &str, values: Vec<Value>) -> SocialAiDraftStatement;

    fn snapshot_hash<'a>(
        &'a self,
        actor: &'a SocialAiDraftActor,
        post_id: &'a str,
        comment_ids: &'a [String],
    ) -> SocialAiDraftFuture<'a, String>;

    fn social_output_prompt(&self) -> String;

    fn validate_result(
        &self,
        kind: SocialAiDraftKind,
        result: &Value,
        source_ids: &[String],
        roster_ids: &[String],
    ) -> Result<Value, BusinessError>;
}

fn simulation_snapshot(snapshot: &AiProviderSnapshot) -> bool {
    snapshot
        .deployment_digest
        .as_deref()
        .is_some_and(|digest| digest.starts_with("simulation:"))
}

/// The retained `guardQuota` predicate (`ag_guard_collaboration_ai_quota`,
/// TS `collaboration-ai-sources.ts`): monthly allowance across the four
/// social usage arms, live reserved leases below the concurrent limit,
/// and the actor's per-minute count below the limit. Binds follow SQL
/// placeholder order.
pub fn quota_guard_statement(
    company_id: &str,
    month: &str,
    user_id: &str,
    now_ms: i64,
) -> SocialAiDraftStatement {
    const SQL: &str = "(SELECT count(*) FROM social_ai_usage WHERE company_id=$1 AND month=$2) \
        +(SELECT COUNT(*) FROM expense_ai_usage WHERE company_id=$3 AND month=$4) \
        +(SELECT count(*) FROM (SELECT company_id,month FROM request_ai_usage UNION ALL SELECT company_id,month FROM finance_ai_usage UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM ai_workspace_turns UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM (SELECT \"company_id\",\"created_at\" FROM executive_generation_jobs) executive_generation_jobs) WHERE company_id=$5 AND month=$6) \
        < COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=$7),100) \
        AND (SELECT count(*) FROM social_ai_usage WHERE company_id=$8 AND state='reserved' AND lease_until>$9)<$10 \
        AND (SELECT count(*) FROM social_ai_usage WHERE actor_id=$11 AND created_at>$12)<$13";
    SocialAiDraftStatement::new(
        SQL,
        vec![
            json!(company_id),
            json!(month),
            json!(company_id),
            json!(month),
            json!(company_id),
            json!(month),
            json!(company_id),
            json!(company_id),
            json!(now_ms),
            json!(CONCURRENT_LIMIT),
            json!(user_id),
            json!(now_ms - RATE_WINDOW_MS),
            json!(PER_MINUTE_LIMIT),
        ],
    )
}

const UNCONFIGURED_MESSAGE: &str = "No AI connection is configured. Continue manually or ask an owner or IT administrator to configure AI providers.";

/// Map a provider resolution onto the context contract: configured
/// resolution passes through, the unconfigured deployment path becomes
/// `None` (the env-provider path), and every other retained refusal
/// (disabled, pilot opt-in, missing revision, capability) propagates
/// exactly as TS `resolveAiProvider` throws it before reserve.
pub fn classify_resolve(
    resolved: Result<crate::guided_intake::adapters_guided_intake_ports::ResolvedAiEndpoint, GuidedIntakeError>,
) -> Result<Option<crate::guided_intake::adapters_guided_intake_ports::ResolvedAiEndpoint>, BusinessError> {
    match resolved {
        Ok(found) => Ok(Some(found)),
        Err(GuidedIntakeError::Business(error))
            if error.code == "AI_UNAVAILABLE" && error.message == UNCONFIGURED_MESSAGE =>
        {
            Ok(None)
        }
        Err(GuidedIntakeError::Business(error)) => Err(error),
        Err(GuidedIntakeError::Persistence(_)) => Err(db_unavailable()),
    }
}

/// The `social` gateway billing scope for a configured provider,
/// mirroring TS `gatewayEndpoint` + `withAiGatewayScope(id, "social",
/// branchId)`: holding from the bootstrap binding, funding by
/// connection presence, request and usage id both the draft id.
/// Simulation snapshots carry no gateway scope, exactly as retained.
pub fn social_gateway_scope(
    holding_id: &str,
    actor: &SocialAiDraftActor,
    snapshot: &AiProviderSnapshot,
    draft_id: &str,
) -> Option<AiGatewayScope> {
    if simulation_snapshot(snapshot) {
        return None;
    }
    Some(AiGatewayScope {
        holding_id: holding_id.to_owned(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        connection_id: snapshot.connection_id.clone(),
        funding_source: snapshot.billable_funding(),
        feature: "social".to_owned(),
        request_id: draft_id.to_owned(),
        usage_id: None,
    })
}

/// Attach the scope with retained `withAiGatewayScope` semantics: an
/// endpoint that already carries gateway facts gets request/usage id,
/// feature and branch overwritten; a scopeless endpoint is unchanged.
pub fn with_social_gateway_scope(
    mut endpoint: AiEndpoint,
    scope: Option<AiGatewayScope>,
) -> AiEndpoint {
    if let (Some(existing), Some(scope)) = (endpoint.gateway.as_mut(), scope) {
        existing.request_id = scope.request_id;
        existing.usage_id = scope.usage_id;
        existing.feature = scope.feature;
        existing.branch_id = scope.branch_id;
    }
    endpoint
}

/// The TS `callAi` env endpoint: configured only when base URL, model
/// and key are all present; never gateway-scoped.
pub fn env_endpoint(env: &AiProviderEnv) -> Option<AiEndpoint> {
    let base_url = env.deployment_base_url.as_deref()?;
    let model = env.deployment_model.as_deref()?;
    let api_key = env.deployment_api_key.as_deref()?;
    if base_url.is_empty() || model.is_empty() || api_key.is_empty() {
        return None;
    }
    let mut endpoint = AiEndpoint::new(base_url.to_owned(), model.to_owned());
    endpoint.api_key = Some(api_key.to_owned());
    Some(endpoint)
}

/// TS `socialOutput` messages: byte-exact system prompt from the
/// owner port, user content the compact `{kind, sources, roster}`
/// request JSON.
pub fn social_output_messages(
    prompt: String,
    kind: SocialAiDraftKind,
    sources: &Value,
    roster: &[Value],
) -> Vec<AiMessage> {
    vec![
        AiMessage::system(prompt),
        AiMessage::user(
            json!({"kind": kind.as_str(), "sources": sources, "roster": roster}).to_string(),
        ),
    ]
}

fn snapshot_hash_value(snapshot: &Value) -> String {
    snapshot
        .get("hash")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn snapshot_comment_ids(snapshot: &Value) -> Vec<String> {
    snapshot
        .get("commentIds")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn snapshot_source_ids(snapshot: &Value) -> Vec<String> {
    snapshot
        .get("sources")
        .and_then(Value::as_array)
        .map(|sources| {
            sources
                .iter()
                .filter_map(|source| source.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// `prepareDraft` binds in TS repository order
/// (`social-ai.ts:60-61`); the model falls back to the env model, then
/// the literal `unconfigured`, exactly as retained.
pub fn prepare_values(run: &SocialAiDraftRun, env_model: Option<&str>) -> Vec<Value> {
    let model = match (&run.provider, env_model) {
        (Some(found), _) => found.snapshot.model.clone(),
        (None, Some(model)) if !model.is_empty() => model.to_owned(),
        (None, _) => "unconfigured".to_owned(),
    };
    let post_version = run
        .snapshot
        .get("post")
        .and_then(|post| post.get("version"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    vec![
        json!(run.draft_id),
        json!(run.post_id),
        json!(run.actor.user_id),
        json!(run.kind.as_str()),
        json!(post_version),
        json!(snapshot_hash_value(&run.snapshot)),
        json!(snapshot_comment_ids(&run.snapshot)),
        run.snapshot.get("sources").cloned().unwrap_or(Value::Null),
        json!(model),
        json!(run.now_ms),
        json!(run.now_ms + DRAFT_TTL_MS),
    ]
}

/// TS `SocialAiDraft` reply shared by the fresh path (the replay path
/// stays in the collaboration orchestration).
pub fn draft_reply(run: &SocialAiDraftRun, normalized_result: Value) -> Value {
    let sources = run
        .snapshot
        .get("sources")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    json!({
                        "id": item.get("id").cloned().unwrap_or(Value::Null),
                        "version": item.get("version").and_then(Value::as_i64).unwrap_or(0),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({
        "id": run.draft_id,
        "kind": run.kind.as_str(),
        "result": normalized_result,
        "sourceVersion": run.snapshot.get("post")
            .and_then(|post| post.get("version"))
            .and_then(Value::as_i64)
            .unwrap_or(0),
        "sourceHash": snapshot_hash_value(&run.snapshot),
        "sources": sources,
        "commentIds": snapshot_comment_ids(&run.snapshot),
    })
}

fn push_binds(builder: &mut QueryBuilder<sqlx::Postgres>, values: &[Value]) {
    for value in values {
        match value {
            Value::Null => {
                builder.push_bind(Option::<String>::None);
            }
            Value::Bool(value) => {
                builder.push_bind(*value);
            }
            Value::Number(number) if number.is_i64() => {
                builder.push_bind(number.as_i64().unwrap_or(0));
            }
            Value::Number(number) if number.is_u64() => {
                builder.push_bind(number.as_u64().unwrap_or(0) as i64);
            }
            Value::Number(number) => {
                builder.push_bind(number.as_f64().unwrap_or(0.0));
            }
            Value::String(value) => {
                builder.push_bind(value.clone());
            }
            other => {
                builder.push_bind(other.to_string());
            }
        }
    }
}

async fn exec_write(
    connection: &mut PgConnection,
    statement: &SocialAiDraftStatement,
) -> Result<(), BusinessError> {
    let mut builder = QueryBuilder::new(statement.sql.as_str());
    push_binds(&mut builder, &statement.values);
    builder
        .build()
        .execute(&mut *connection)
        .await
        .map_err(|_| db_unavailable())?;
    Ok(())
}

async fn exec_assert(
    connection: &mut PgConnection,
    statement: &SocialAiDraftStatement,
) -> Result<(), BusinessError> {
    let mut builder = QueryBuilder::new("SELECT (");
    builder.push(statement.sql.as_str());
    builder.push(") AS ok");
    push_binds(&mut builder, &statement.values);
    let ok: bool = builder
        .build_query_scalar()
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| db_unavailable())?;
    if ok {
        Ok(())
    } else {
        Err(db_unavailable())
    }
}

async fn exec_writes(
    connection: &mut PgConnection,
    statements: &[SocialAiDraftStatement],
) -> Result<(), BusinessError> {
    for statement in statements {
        exec_write(connection, statement).await?;
    }
    Ok(())
}

async fn exec_asserts(
    connection: &mut PgConnection,
    statements: &[SocialAiDraftStatement],
) -> Result<(), BusinessError> {
    for statement in statements {
        exec_assert(connection, statement).await?;
    }
    Ok(())
}

fn tx_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => db_unavailable(),
    }
}

/// Production draft port over the Holding pool. Each phase runs in its
/// own serializable unit through `PgUnitOfWork`; the provider call
/// itself runs outside any transaction, exactly as retained.
pub struct PgSocialAiDraftPort {
    pool: DatabasePool,
    env: AiProviderEnv,
    credential_keys: Option<CredentialKeys>,
    generator: Arc<dyn SocialAiDraftGenerator>,
    owner: Arc<dyn SocialAiDraftOwnerPort>,
}

impl PgSocialAiDraftPort {
    pub fn new(
        pool: DatabasePool,
        env: AiProviderEnv,
        credential_keys: Option<CredentialKeys>,
        generator: Arc<dyn SocialAiDraftGenerator>,
        owner: Arc<dyn SocialAiDraftOwnerPort>,
    ) -> Self {
        Self {
            pool,
            env,
            credential_keys,
            generator,
            owner,
        }
    }

    async fn resolve_provider(
        &self,
        company_id: &str,
    ) -> Result<Option<crate::guided_intake::adapters_guided_intake_ports::ResolvedAiEndpoint>, BusinessError>
    {
        use crate::guided_intake::adapters_guided_intake_ports::AiProviderKind;
        let mut connection = self
            .pool
            .raw()
            .acquire()
            .await
            .map_err(|_| db_unavailable())?;
        let resolved = resolve_ai_endpoint(
            &mut connection,
            company_id,
            &self.env,
            AiProviderKind::Text,
            None,
            self.credential_keys.as_ref(),
        )
        .await;
        classify_resolve(resolved)
    }

    async fn holding_id(&self) -> Result<String, BusinessError> {
        let mut connection = self
            .pool
            .raw()
            .acquire()
            .await
            .map_err(|_| db_unavailable())?;
        let holding: Option<String> = sqlx::query_scalar(
            "SELECT holding_id FROM beta_bootstrap WHERE singleton=1",
        )
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| db_unavailable())?;
        holding.ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unavailable,
                "AI_GATEWAY_SCOPE",
                "The Holding's AI billing scope is unavailable.",
            )
        })
    }

    /// Per-actor context (TS `resolveAiProvider` + actor context +
    /// `staffPeople`): the unconfigured deployment path answers
    /// `provider: None` instead of throwing.
    pub async fn context(
        &self,
        actor: &SocialAiDraftActor,
    ) -> Result<SocialAiDraftContext, BusinessError> {
        let expected_actor_json = self.owner.actor_context_json(actor).await?;
        let provider = self.resolve_provider(&actor.company_id).await?;
        let provider_json = match &provider {
            Some(found) => Some(
                serde_json::to_string(&found.snapshot).map_err(|_| db_unavailable())?,
            ),
            None => None,
        };
        let staff_people = self.owner.staff_people(&actor.company_id).await?;
        Ok(SocialAiDraftContext {
            expected_actor_json,
            provider_json,
            provider,
            staff_people,
        })
    }

    fn phase_prelude(
        &self,
        run: &SocialAiDraftRun,
        phase: SocialAiDraftPhase,
    ) -> Vec<SocialAiDraftStatement> {
        self.owner.phase_statements(
            &run.actor,
            phase,
            &run.draft_id,
            &run.post_id,
            &snapshot_hash_value(&run.snapshot),
            run.provider_json.as_deref(),
        )
    }

    async fn reserve_phase(&self, run: &SocialAiDraftRun) -> Result<(), BusinessError> {
        let prelude = self.phase_prelude(run, SocialAiDraftPhase::Reserve);
        let guards = self.owner.context_guards(&run.actor, &run.draft_id);
        let post = run.snapshot.get("post").cloned().unwrap_or(Value::Null);
        let source_guard = self.owner.source_guard(
            &run.draft_id,
            &post,
            &run.actor.user_id,
            "source",
        );
        let quota = quota_guard_statement(
            &run.actor.company_id,
            &run.month,
            &run.actor.user_id,
            run.now_ms,
        );
        let prepare = self.owner.draft_statement(
            AI_DRAFT_PREPARE,
            prepare_values(run, self.env.deployment_model.as_deref()),
        );
        let reserve_usage = self.owner.draft_statement(
            AI_USAGE_RESERVE,
            vec![
                json!(run.draft_id),
                json!(run.actor.company_id),
                json!(run.actor.user_id),
                json!(run.month),
                json!(run.now_ms + RESERVE_LEASE_MS),
                json!(run.now_ms),
            ],
        );
        let clear = self
            .owner
            .clear_assertions(&run.actor.company_id, &run.draft_id);
        let capture_provider = run.provider_json.as_ref().map(|provider_json| {
            self.owner.draft_statement(
                AI_DRAFT_CAPTURE_PROVIDER,
                vec![json!(provider_json), json!(run.draft_id)],
            )
        });
        let capture_actor = self.owner.draft_statement(
            AI_DRAFT_CAPTURE_ACTOR,
            vec![json!(run.expected_actor_json), json!(run.draft_id)],
        );
        let company_id = run.actor.company_id.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        let result: Result<(), PgTransactionError<BusinessError>> = unit
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    exec_writes(connection, &prelude).await?;
                    exec_asserts(connection, &guards).await?;
                    exec_assert(connection, &source_guard).await?;
                    lock_ai_request_budget(connection, &company_id)
                        .await
                        .map_err(tx_error)?;
                    exec_assert(connection, &quota).await?;
                    exec_write(connection, &prepare).await?;
                    exec_write(connection, &reserve_usage).await?;
                    exec_write(connection, &clear).await?;
                    if let Some(statement) = &capture_provider {
                        exec_write(connection, statement).await?;
                    }
                    exec_write(connection, &capture_actor).await?;
                    Ok(())
                })
            })
            .await;
        result.map_err(tx_error)
    }

    async fn finish_phase(
        &self,
        run: &SocialAiDraftRun,
        result_json: &str,
        input_tokens: i64,
        output_tokens: i64,
    ) -> Result<(), BusinessError> {
        let prelude = self.phase_prelude(run, SocialAiDraftPhase::Finish);
        let guards = self.owner.context_guards(&run.actor, &run.draft_id);
        let post = run.snapshot.get("post").cloned().unwrap_or(Value::Null);
        let source_guard = self.owner.source_guard(
            &run.draft_id,
            &post,
            &run.actor.user_id,
            "source-finish",
        );
        let clear = self
            .owner
            .clear_assertions(&run.actor.company_id, &run.draft_id);
        let finish_draft = self.owner.draft_statement(
            AI_DRAFT_FINISH,
            vec![json!(result_json), json!(run.draft_id)],
        );
        let finish_usage = self.owner.draft_statement(
            AI_USAGE_FINISH,
            vec![
                json!(input_tokens),
                json!(output_tokens),
                json!(run.draft_id),
            ],
        );
        let provider_snapshot = run.provider.as_ref().map(|found| found.snapshot.clone());
        let draft_id = run.draft_id.clone();
        let branch_id = run.actor.branch_id.clone();
        let now_ms = run.now_ms;
        let unit = PgUnitOfWork::new(self.pool.clone());
        let result: Result<(), PgTransactionError<BusinessError>> = unit
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    exec_writes(connection, &prelude).await?;
                    exec_asserts(connection, &guards).await?;
                    exec_assert(connection, &source_guard).await?;
                    if let Some(snapshot) = &provider_snapshot {
                        let holds = ai_snapshot_holds(connection, snapshot)
                            .await
                            .map_err(tx_error)?;
                        if !holds {
                            Err(db_unavailable())?;
                        }
                        ai_usage_statement(
                            connection,
                            AiUsageStatement {
                                id: &draft_id,
                                snapshot,
                                feature: "social",
                                status: AiUsageStatus::Succeeded,
                                input_tokens,
                                output_tokens,
                                branch_id: branch_id.as_deref(),
                                now: now_ms,
                            },
                        )
                        .await
                        .map_err(tx_error)?;
                    }
                    exec_write(connection, &finish_draft).await?;
                    exec_write(connection, &finish_usage).await?;
                    exec_write(connection, &clear).await?;
                    Ok(())
                })
            })
            .await;
        result.map_err(tx_error)
    }

    async fn failure_phase(&self, run: &SocialAiDraftRun) -> Result<(), BusinessError> {
        let prelude = self.phase_prelude(run, SocialAiDraftPhase::Failure);
        let fail_draft = self
            .owner
            .draft_statement(AI_DRAFT_FAIL, vec![json!(run.draft_id)]);
        let fail_usage = self
            .owner
            .draft_statement(AI_USAGE_FAIL, vec![json!(run.draft_id)]);
        let provider_snapshot = run.provider.as_ref().map(|found| found.snapshot.clone());
        let draft_id = run.draft_id.clone();
        let branch_id = run.actor.branch_id.clone();
        let now_ms = run.now_ms;
        let unit = PgUnitOfWork::new(self.pool.clone());
        let result: Result<(), PgTransactionError<BusinessError>> = unit
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    exec_writes(connection, &prelude).await?;
                    if let Some(snapshot) = &provider_snapshot {
                        ai_usage_statement(
                            connection,
                            AiUsageStatement {
                                id: &draft_id,
                                snapshot,
                                feature: "social",
                                status: AiUsageStatus::Failed,
                                input_tokens: 0,
                                output_tokens: 0,
                                branch_id: branch_id.as_deref(),
                                now: now_ms,
                            },
                        )
                        .await
                        .map_err(tx_error)?;
                    }
                    exec_write(connection, &fail_draft).await?;
                    exec_write(connection, &fail_usage).await?;
                    Ok(())
                })
            })
            .await;
        result.map_err(tx_error)
    }

    async fn provider_endpoint(
        &self,
        run: &SocialAiDraftRun,
    ) -> Result<AiEndpoint, BusinessError> {
        let Some(found) = &run.provider else {
            return env_endpoint(&self.env).ok_or_else(provider_failure);
        };
        let scope = if simulation_snapshot(&found.snapshot) {
            None
        } else {
            let holding_id = self.holding_id().await?;
            social_gateway_scope(&holding_id, &run.actor, &found.snapshot, &run.draft_id)
        };
        let mut endpoint = found.endpoint.clone();
        if endpoint.gateway.is_some() {
            endpoint = with_social_gateway_scope(endpoint, scope);
        } else {
            endpoint.gateway = scope;
        }
        let mut connection = self
            .pool
            .raw()
            .acquire()
            .await
            .map_err(|_| db_unavailable())?;
        endpoint.session_id = Some(
            sha256_hex(
                &mut connection,
                &format!("post:{}:{}", run.actor.company_id, run.post_id),
            )
            .await
            .map_err(tx_error)?,
        );
        Ok(endpoint)
    }

    async fn provider_and_finish(
        &self,
        run: &SocialAiDraftRun,
    ) -> Result<Value, BusinessError> {
        let endpoint = self.provider_endpoint(run).await?;
        let sources = run.snapshot.get("sources").cloned().unwrap_or(Value::Null);
        let messages = social_output_messages(
            self.owner.social_output_prompt(),
            run.kind,
            &sources,
            &run.roster,
        );
        let generated = self
            .generator
            .generate(&endpoint, &messages, MAX_TOKENS)
            .await?;
        let roster_ids: Vec<String> = run
            .roster
            .iter()
            .filter_map(|person| {
                person
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .collect();
        let normalized = self.owner.validate_result(
            run.kind,
            &generated.result,
            &snapshot_source_ids(&run.snapshot),
            &roster_ids,
        )?;
        let comment_ids = snapshot_comment_ids(&run.snapshot);
        let refreshed = self
            .owner
            .snapshot_hash(&run.actor, &run.post_id, &comment_ids)
            .await?;
        if refreshed != snapshot_hash_value(&run.snapshot) {
            return Err(provider_failure());
        }
        if run.provider.is_some() {
            let current = self.resolve_provider(&run.actor.company_id).await?;
            let current_json = match &current {
                Some(found) => Some(
                    serde_json::to_string(&found.snapshot).map_err(|_| db_unavailable())?,
                ),
                None => None,
            };
            if current_json != run.provider_json {
                return Err(provider_failure());
            }
        }
        let result_json = serde_json::to_string(&normalized).map_err(|_| db_unavailable())?;
        self.finish_phase(run, &result_json, generated.input_tokens, generated.output_tokens)
            .await?;
        Ok(draft_reply(run, normalized))
    }

    /// Fresh-draft execution (TS reserve -> provider -> finish, with
    /// the failure phase answering any post-reserve failure).
    pub async fn run(&self, request: SocialAiDraftRun) -> Result<Value, BusinessError> {
        self.reserve_phase(&request)
            .await
            .map_err(|_| reserve_failure())?;
        match self.provider_and_finish(&request).await {
            Ok(reply) => Ok(reply),
            Err(_) => {
                let _ = self.failure_phase(&request).await;
                Err(provider_failure())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guided_intake::adapters_guided_intake_ports::{
        AiProviderKind, ResolvedAiEndpoint,
    };
    use crate::quota::domain_quota::FundingSource;
    use crate::transport::domain_transport::AiRole;

    fn actor() -> SocialAiDraftActor {
        SocialAiDraftActor::new(
            "company",
            "user",
            Some("assignment".to_owned()),
            Some("branch".to_owned()),
        )
    }

    fn snapshot(
        connection_id: Option<&str>,
        deployment_digest: Option<&str>,
    ) -> AiProviderSnapshot {
        AiProviderSnapshot {
            company_id: "company".to_owned(),
            connection_id: connection_id.map(str::to_owned),
            revision: 7,
            settings_version: 9,
            model: "model".to_owned(),
            kind: AiProviderKind::Text,
            funding_source: if connection_id.is_some() {
                crate::guided_intake::adapters_guided_intake_ports::AiProviderFunding::Byok
            } else {
                crate::guided_intake::adapters_guided_intake_ports::AiProviderFunding::Erpx
            },
            deployment_digest: deployment_digest.map(str::to_owned),
        }
    }

    fn run(provider: Option<ResolvedAiEndpoint>) -> SocialAiDraftRun {
        SocialAiDraftRun {
            actor: actor(),
            post_id: "post".to_owned(),
            key: "key".to_owned(),
            kind: SocialAiDraftKind::Task,
            draft_id: "draft".to_owned(),
            expected_actor_json: "{}".to_owned(),
            provider_json: None,
            provider,
            month: "2026-12".to_owned(),
            now_ms: 1_700_000_000_000,
            snapshot: json!({
                "post": {"id": "post", "version": 3},
                "sources": [
                    {"id": "post", "body": "hi", "author": "Ada", "version": 3},
                    {"id": "c1", "body": "yo", "author": "Bo", "version": 1},
                ],
                "hash": "hash1",
                "commentIds": ["c1"],
            }),
            roster: vec![json!({"id": "u1", "name": "Ada"})],
        }
    }

    #[test]
    fn quota_guard_binds_follow_sql_placeholder_order() {
        let statement = quota_guard_statement("company", "2026-12", "user", 120_000);
        assert_eq!(statement.values.len(), 13);
        assert_eq!(statement.values[0], json!("company"));
        assert_eq!(statement.values[1], json!("2026-12"));
        assert_eq!(statement.values[8], json!(120_000));
        assert_eq!(statement.values[9], json!(CONCURRENT_LIMIT));
        assert_eq!(statement.values[10], json!("user"));
        assert_eq!(statement.values[11], json!(60_000));
        assert_eq!(statement.values[12], json!(PER_MINUTE_LIMIT));
        assert!(statement.sql.contains("state='reserved' AND lease_until>$9"));
        assert!(statement.sql.contains("actor_id=$11 AND created_at>$12"));
    }

    #[test]
    fn classify_resolve_keeps_configured_and_propagates_refusals() {
        let resolved = ResolvedAiEndpoint {
            snapshot: snapshot(Some("conn"), None),
            endpoint: AiEndpoint::new("https://provider.example", "model"),
        };
        let classified = classify_resolve(Ok(resolved)).expect("configured");
        assert!(classified.is_some());

        let unconfigured = GuidedIntakeError::from(BusinessError::new(
            FailureKind::Unavailable,
            "AI_UNAVAILABLE",
            UNCONFIGURED_MESSAGE,
        ));
        assert!(classify_resolve(Err(unconfigured))
            .expect("unconfigured path")
            .is_none());

        let disabled = GuidedIntakeError::from(BusinessError::new(
            FailureKind::Conflict,
            "AI_DISABLED",
            "AI is disabled for this capability. Continue manually.",
        ));
        let error = classify_resolve(Err(disabled)).expect_err("disabled propagates");
        assert_eq!(error.code, "AI_DISABLED");
    }

    #[test]
    fn gateway_scope_uses_draft_id_and_funding_source() {
        let byok = social_gateway_scope("holding", &actor(), &snapshot(Some("conn"), None), "draft")
            .expect("byok scope");
        assert_eq!(byok.holding_id, "holding");
        assert_eq!(byok.company_id, "company");
        assert_eq!(byok.branch_id.as_deref(), Some("branch"));
        assert_eq!(byok.connection_id.as_deref(), Some("conn"));
        assert_eq!(byok.funding_source, FundingSource::Byok);
        assert_eq!(byok.feature, "social");
        assert_eq!(byok.request_id, "draft");
        assert_eq!(byok.usage_id(), "draft");

        let erpx = social_gateway_scope("holding", &actor(), &snapshot(None, Some("digest")), "d2")
            .expect("erpx scope");
        assert_eq!(erpx.funding_source, FundingSource::Erpx);
        assert_eq!(erpx.connection_id, None);

        let simulation =
            social_gateway_scope("holding", &actor(), &snapshot(None, Some("simulation:x")), "d3");
        assert_eq!(simulation, None);
    }

    #[test]
    fn with_social_gateway_scope_overrides_existing_facts_only() {
        let mut existing = AiGatewayScope {
            holding_id: "holding".to_owned(),
            company_id: "company".to_owned(),
            branch_id: None,
            connection_id: None,
            funding_source: FundingSource::Erpx,
            feature: String::new(),
            request_id: String::new(),
            usage_id: None,
        };
        existing.feature = "old".to_owned();
        let scope = social_gateway_scope("holding", &actor(), &snapshot(None, Some("dg")), "draft")
            .expect("scope");
        let endpoint = AiEndpoint::new("https://p.example", "m").with_gateway(existing);
        let scoped = with_social_gateway_scope(endpoint, Some(scope));
        let gateway = scoped.gateway.expect("gateway retained");
        assert_eq!(gateway.request_id, "draft");
        assert_eq!(gateway.feature, "social");
        assert_eq!(gateway.branch_id.as_deref(), Some("branch"));

        let scopeless = AiEndpoint::new("https://p.example", "m");
        let untouched = with_social_gateway_scope(scopeless, Some(gateway));
        assert_eq!(untouched.gateway, None);
    }

    #[test]
    fn env_endpoint_requires_the_full_deployment_triple() {
        let mut env = AiProviderEnv::default();
        assert_eq!(env_endpoint(&env), None);
        env.deployment_base_url = Some("https://provider.example".to_owned());
        env.deployment_model = Some("model".to_owned());
        assert_eq!(env_endpoint(&env), None);
        env.deployment_api_key = Some(String::new());
        assert_eq!(env_endpoint(&env), None);
        env.deployment_api_key = Some("key".to_owned());
        let endpoint = env_endpoint(&env).expect("env endpoint");
        assert_eq!(endpoint.base_url, "https://provider.example");
        assert_eq!(endpoint.model, "model");
        assert_eq!(endpoint.api_key.as_deref(), Some("key"));
        assert_eq!(endpoint.gateway, None);
    }

    #[test]
    fn output_messages_carry_prompt_and_request_json() {
        let request = run(None);
        let sources = request.snapshot.get("sources").expect("sources").clone();
        let messages = social_output_messages(
            "PROMPT".to_owned(),
            SocialAiDraftKind::Task,
            &sources,
            &request.roster,
        );
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, AiRole::System);
        assert_eq!(messages[1].role, AiRole::User);
        let text = match &messages[1].content {
            crate::transport::domain_transport::AiMessageContent::Text(text) => text.clone(),
            other => panic!("expected text content, got {other:?}"),
        };
        let user: Value = serde_json::from_str(&text).expect("request json");
        assert_eq!(user["kind"], "task");
        assert_eq!(user["sources"], sources);
        assert_eq!(user["roster"][0]["id"], "u1");
    }

    #[test]
    fn prepare_values_follow_repository_bind_order() {
        let resolved = ResolvedAiEndpoint {
            snapshot: snapshot(Some("conn"), None),
            endpoint: AiEndpoint::new("https://provider.example", "model"),
        };
        let values = prepare_values(&run(Some(resolved)), Some("env-model"));
        assert_eq!(values.len(), 11);
        assert_eq!(values[0], json!("draft"));
        assert_eq!(values[1], json!("post"));
        assert_eq!(values[2], json!("user"));
        assert_eq!(values[3], json!("task"));
        assert_eq!(values[4], json!(3));
        assert_eq!(values[5], json!("hash1"));
        assert_eq!(values[6].to_string(), "[\"c1\"]");
        assert_eq!(values[7][1]["id"], "c1");
        assert_eq!(values[8], json!("model"));
        assert_eq!(values[9], json!(1_700_000_000_000_i64));
        assert_eq!(values[10], json!(1_700_000_000_000_i64 + DRAFT_TTL_MS));

        let env_fallback = prepare_values(&run(None), Some("env-model"));
        assert_eq!(env_fallback[8], json!("env-model"));
        let unconfigured = prepare_values(&run(None), None);
        assert_eq!(unconfigured[8], json!("unconfigured"));
    }

    #[test]
    fn draft_reply_matches_social_ai_draft_shape() {
        let result = json!({"summary": "Two updates.", "citations": ["post"]});
        let reply = draft_reply(&run(None), result.clone());
        assert_eq!(reply["id"], "draft");
        assert_eq!(reply["kind"], "task");
        assert_eq!(reply["result"], result);
        assert_eq!(reply["sourceVersion"], 3);
        assert_eq!(reply["sourceHash"], "hash1");
        assert_eq!(reply["sources"][0], json!({"id": "post", "version": 3}));
        assert_eq!(reply["sources"][1], json!({"id": "c1", "version": 1}));
        assert_eq!(reply["commentIds"], json!(["c1"]));
    }

    #[test]
    fn failure_shapes_match_ts_catch_alls() {
        let reserve = reserve_failure();
        assert_eq!(reserve.code, "AI_LIMIT");
        assert_eq!(reserve.kind, FailureKind::InvalidInput);
        let provider = provider_failure();
        assert_eq!(provider.code, "AI_UNAVAILABLE");
        assert_eq!(provider.kind, FailureKind::Unavailable);
        assert_eq!(
            SocialAiDraftPhase::Reserve.as_str(),
            "reserve"
        );
        assert_eq!(SocialAiDraftPhase::Failure.as_str(), "failure");
        assert_eq!(SocialAiDraftKind::Summary.as_str(), "summary");
    }
}

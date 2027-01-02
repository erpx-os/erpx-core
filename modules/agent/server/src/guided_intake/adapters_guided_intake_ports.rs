//! Native Agent ports required by the Operations guided-intake orchestration.
//!
//! Every function runs on the caller's serializable `PgConnection`: this module
//! opens no pool, starts no transaction and returns no borrowed row. Guard
//! helpers render owner-authored statements for the caller's command commit;
//! write helpers reuse the existing owner-write ledger on the same unit.
use crate::providers::adapters_credential::{CredentialKeys, open_ai_key};
use crate::governance::governance_postgres::{
    active_private_session_for, latest_private_session_for, policy_candidates_for,
};
use crate::owner_write::owner_write_postgres::PgOwnerWrite;
use crate::governance::application_governance::AgentActor;
use crate::owner_write::application_owner_write::{OwnerWriteCommand, execute_owner_write};
use crate::governance::domain_governance::{
    AssistantGovernance, AssistantPolicy, assert_current_assistant_policy, assistant_policy,
    session_expired,
};
use crate::owner_write::owner_write_registry::{
    AG_INVOCATION_EVIDENCE_INSERT, AG_PROVIDER_USAGE_INSERT,
};
use crate::providers::domain_providers::{AiProtocol, AuthMode};
use crate::quota::domain_quota::FundingSource;
use crate::transport::domain_transport::AiEndpoint;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, QueryBuilder, Row};
use std::future::Future;
use std::pin::Pin;

pub type GuidedIntakeError = PgTransactionError<BusinessError>;
pub type GuidedIntakeOwnerFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, GuidedIntakeError>> + Send + 'a>>;

/// Retained identity facts. No permission decision is made here; authority is
/// asserted by the caller before the read unit opens.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuidedIntakeActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl GuidedIntakeActor {
    pub fn new(
        company_id: impl Into<String>,
        user_id: impl Into<String>,
        assignment_id: impl Into<String>,
    ) -> Self {
        Self {
            company_id: company_id.into(),
            user_id: user_id.into(),
            assignment_id: assignment_id.into(),
            branch_id: None,
            department_id: None,
        }
    }

    /// Bind an existing governance actor without losing its branch/department
    /// authority snapshot, which is recorded on invocation evidence.
    pub fn from_agent(actor: &AgentActor) -> Self {
        use erpx_workflow_server::public::commands::CommandField;
        let optional = |field: &CommandField<String>| match field {
            CommandField::Value(value) => Some(value.clone()),
            CommandField::Null | CommandField::Omitted => None,
        };
        Self {
            company_id: actor.company_id().to_owned(),
            user_id: actor.user_id().to_owned(),
            assignment_id: actor.assignment_id().to_owned(),
            branch_id: optional(&actor.command.branch_id),
            department_id: optional(&actor.command.department_id),
        }
    }
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

/// SHA-256 over owner-owned SQL, so the crate needs no new hashing dependency.
pub(crate) async fn sha256_hex(
    connection: &mut PgConnection,
    value: &str,
) -> Result<String, GuidedIntakeError> {
    Ok(sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
        .bind(value)
        .fetch_one(&mut *connection)
        .await?)
}

const SESSION_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// Reuse an unexpired private session or create the next generation, then
/// return the exact approved governance snapshot retained by the owner.
pub async fn assistant_governance_context(
    connection: &mut PgConnection,
    actor: &GuidedIntakeActor,
    conversation: &str,
    scope: &str,
    path: &str,
    now: i64,
) -> Result<AssistantGovernance, GuidedIntakeError> {
    let candidates = policy_candidates_for(connection, &actor.company_id, &actor.user_id).await?;
    let policy: AssistantPolicy = assistant_policy(&candidates, path)?;
    let existing = latest_private_session_for(
        connection,
        &actor.company_id,
        &actor.user_id,
        &actor.assignment_id,
        scope,
        conversation,
    )
    .await?;
    if existing.as_ref().is_some_and(|row| {
        row.status == "active" && row.expires_at > now
    }) {
        return Ok(AssistantGovernance {
            session_id: existing.expect("checked above").id,
            policy,
        });
    }
    let generation = existing.map_or(1, |row| row.generation + 1);
    let digest_input = json!([
        actor.company_id,
        actor.user_id,
        actor.assignment_id,
        scope,
        conversation,
        generation,
    ])
    .to_string();
    let session_id = format!("ai-session-{}", sha256_hex(connection, &digest_input).await?);
    let values = vec![
        json!(session_id),
        json!(actor.company_id),
        json!(actor.user_id),
        json!(actor.assignment_id),
        json!(scope),
        json!(conversation),
        json!(policy.assignment_id),
        json!(now),
        json!(now),
        json!(generation),
    ];
    let command = OwnerWriteCommand {
        kind: crate::owner_write::owner_write_registry::AG_PRIVATE_SESSION_INSERT,
        values: &values,
        company_id: &actor.company_id,
        actor_id: &actor.user_id,
        now,
    };
    let mut writer = PgOwnerWrite::new(&mut *connection);
    execute_owner_write(&mut writer, &command, &format!("ag-session:{session_id}")).await?;
    let control_values = vec![json!(session_id), json!(now + SESSION_TTL_MS), json!(now), json!(now)];
    let control = OwnerWriteCommand {
        kind: crate::owner_write::owner_write_registry::AG_SESSION_CONTROLS_INSERT,
        values: &control_values,
        company_id: &actor.company_id,
        actor_id: &actor.user_id,
        now,
    };
    let mut writer = PgOwnerWrite::new(&mut *connection);
    execute_owner_write(
        &mut writer,
        &control,
        &format!("ag-session-controls:{session_id}"),
    )
    .await?;
    Ok(AssistantGovernance { session_id, policy })
}

/// Re-read the approved policy and the live private session on the caller's
/// connection. The session witness binds the actor's assignment, matching the
/// retained TypeScript owner; the policy comparison is the Rust owner rule.
pub async fn validate_assistant_governance(
    connection: &mut PgConnection,
    actor: &GuidedIntakeActor,
    path: &str,
    governance: &AssistantGovernance,
) -> Result<(), GuidedIntakeError> {
    let candidates = policy_candidates_for(connection, &actor.company_id, &actor.user_id).await?;
    let current = assistant_policy(&candidates, path)?;
    assert_current_assistant_policy(&current, &governance.policy)?;
    let active = active_private_session_for(
        connection,
        &governance.session_id,
        &actor.company_id,
        &actor.user_id,
        Some(actor.assignment_id.as_str()),
    )
    .await?;
    if !active {
        return Err(session_expired().into());
    }
    Ok(())
}

/// One owner-authored statement staged in the caller's command unit. Locks are
/// full `SELECT ... FOR SHARE` statements; assertions are boolean predicates
/// with positional binds, matching the retained workflow assertion shape.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuidedIntakeStatementKind {
    Lock,
    Assertion,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuidedIntakeStatement {
    pub kind: GuidedIntakeStatementKind,
    pub key: String,
    pub label: &'static str,
    pub sql: String,
    pub values: Vec<Value>,
}

impl GuidedIntakeStatement {
    fn lock(sql: &'static str, value: &str) -> Self {
        Self {
            kind: GuidedIntakeStatementKind::Lock,
            key: String::new(),
            label: "",
            sql: sql.to_owned(),
            values: vec![json!(value)],
        }
    }

    fn assertion(key: &str, label: &'static str, sql: String, values: Vec<Value>) -> Self {
        Self {
            kind: GuidedIntakeStatementKind::Assertion,
            key: key.to_owned(),
            label,
            sql,
            values,
        }
    }
}

const LOCK_SESSION_SQL: &str =
    "SELECT session_id FROM ai_private_session_controls WHERE session_id=$1 FOR SHARE";
const PRIVATE_SESSION_ASSERTION_SQL: &str =
    "EXISTS(SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id \
     WHERE s.id=$1 AND s.company_id=$2 AND s.user_id=$3 AND s.assignment_id=$4 \
     AND c.status='active' AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
const DEFAULT_POLICY_ASSERTION_SQL: &str =
    "NOT EXISTS(SELECT 1 FROM agent_assignments x WHERE x.company_id=$1 AND x.status='active' \
     AND (x.scope_path='/' OR $2=x.scope_path OR starts_with($2,x.scope_path||'/') OR starts_with($2,x.scope_path||'?')) \
     AND (x.user_id=$3 OR EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=x.pool_id AND m.user_id=$3 AND m.revoked_at IS NULL)))";
const LOCK_APPROVED_ASSIGNMENT_SQL: &str =
    "SELECT x.id FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id \
     JOIN agent_catalog c ON c.id=v.agent_id WHERE x.id=$1 FOR SHARE OF x,v,c";
const LOCK_ASSIGNED_POOL_SQL: &str = "SELECT id FROM agent_pools WHERE id=$1 FOR SHARE";
const APPROVED_POLICY_ASSERTION_SQL: &str =
    "EXISTS(SELECT 1 FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id \
     JOIN agent_catalog c ON c.id=v.agent_id LEFT JOIN agent_pools p ON p.id=x.pool_id \
     WHERE x.id=$1 AND x.company_id=$2 AND c.company_id=x.company_id AND x.version=$3 AND x.status='active' \
     AND v.id=$4 AND v.version=$5 AND v.status='approved' AND c.version=$6 AND c.status='approved' \
     AND (x.user_id=$7 OR p.id=$8 AND p.status='active' AND p.version=$9 \
     AND EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=p.id AND m.user_id=$7 AND m.revoked_at IS NULL)))";

/// The retained lock/assertion sequence for one guided-intake command step.
/// `connection` is accepted for composition parity; these statements are
/// executed by the caller inside the same serializable command unit.
pub fn assistant_governance_guards(
    _connection: &mut PgConnection,
    actor: &GuidedIntakeActor,
    key: &str,
    path: &str,
    governance: &AssistantGovernance,
) -> Vec<GuidedIntakeStatement> {
    assistant_governance_guards_plan(actor, key, path, governance)
}

/// Pure form of the guard sequence, usable without a connection in tests or
/// when the caller already holds a statement builder.
pub fn assistant_governance_guards_plan(
    actor: &GuidedIntakeActor,
    key: &str,
    path: &str,
    governance: &AssistantGovernance,
) -> Vec<GuidedIntakeStatement> {
    let mut statements = vec![
        GuidedIntakeStatement::lock(LOCK_SESSION_SQL, &governance.session_id),
        GuidedIntakeStatement::assertion(
            key,
            "private-session",
            PRIVATE_SESSION_ASSERTION_SQL.to_owned(),
            vec![
                json!(governance.session_id),
                json!(actor.company_id),
                json!(actor.user_id),
                json!(actor.assignment_id),
            ],
        ),
    ];
    let Some(assignment_id) = governance.policy.assignment_id.as_deref() else {
        statements.push(GuidedIntakeStatement::assertion(
            key,
            "agent-default",
            DEFAULT_POLICY_ASSERTION_SQL.to_owned(),
            vec![json!(actor.company_id), json!(path), json!(actor.user_id)],
        ));
        return statements;
    };
    statements.push(GuidedIntakeStatement::lock(
        LOCK_APPROVED_ASSIGNMENT_SQL,
        assignment_id,
    ));
    if let Some(pool_id) = governance.policy.pool_id.as_deref() {
        statements.push(GuidedIntakeStatement::lock(LOCK_ASSIGNED_POOL_SQL, pool_id));
    }
    statements.push(GuidedIntakeStatement::assertion(
        key,
        "approved-agent",
        APPROVED_POLICY_ASSERTION_SQL.to_owned(),
        vec![
            json!(assignment_id),
            json!(actor.company_id),
            json!(governance.policy.assignment_version),
            json!(governance.policy.agent_version_id),
            json!(governance.policy.agent_version_revision),
            json!(governance.policy.catalog_version),
            json!(actor.user_id),
            json!(governance.policy.pool_id),
            json!(governance.policy.pool_version),
        ],
    ));
    statements
}

/// Outcome recorded on the retained invocation evidence row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssistantInvocationOutcome {
    Succeeded {
        input_tokens: i64,
        output_tokens: i64,
    },
    Failed {
        error: String,
    },
}

impl AssistantInvocationOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Succeeded { .. } => "succeeded",
            Self::Failed { .. } => "failed",
        }
    }
}

/// All facts retained on one invocation evidence row. No credential and no
/// prompt text is stored: prompt/provider/source values carry digests only.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssistantInvocationTurn {
    pub governance: AssistantGovernance,
    pub turn_id: String,
    pub question: String,
    pub sources: Value,
    pub provider: Value,
    pub outcome: AssistantInvocationOutcome,
}

/// Record one invocation with the existing `ag_invocation_evidence_insert`
/// owner write on the caller's unit. Failures here never mask the caller error.
pub async fn record_assistant_invocation(
    connection: &mut PgConnection,
    actor: &GuidedIntakeActor,
    turn: &AssistantInvocationTurn,
    now: i64,
) -> Result<Value, GuidedIntakeError> {
    let policy: AssistantPolicy = turn.governance.policy.clone();
    let question_digest = sha256_hex(connection, &turn.question).await?;
    let sources_digest = sha256_hex(connection, &turn.sources.to_string()).await?;
    let prompt_digest = match policy.prompt.as_deref() {
        Some(prompt) => json!(sha256_hex(connection, prompt).await?),
        None => Value::Null,
    };
    let authority = json!({
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
    });
    let governance_snapshot = json!({
        "assignmentId": policy.assignment_id,
        "assignmentVersion": policy.assignment_version,
        "agentVersionId": policy.agent_version_id,
        "agentVersionRevision": policy.agent_version_revision,
        "catalogVersion": policy.catalog_version,
        "poolId": policy.pool_id,
        "poolVersion": policy.pool_version,
        "promptDigest": prompt_digest,
        "allowedSources": policy.allowed_sources,
    });
    let (input_tokens, output_tokens, error) = match &turn.outcome {
        AssistantInvocationOutcome::Succeeded {
            input_tokens,
            output_tokens,
        } => (json!(input_tokens), json!(output_tokens), Value::Null),
        AssistantInvocationOutcome::Failed { error } => (Value::Null, Value::Null, json!(error)),
    };
    let id = format!("ai-evidence-{}", turn.turn_id);
    let values = vec![
        json!(id),
        json!(turn.governance.session_id),
        json!(turn.turn_id),
        json!(actor.company_id),
        json!(actor.user_id),
        json!(policy.agent_version_id),
        question_digest.into(),
        sources_digest.into(),
        authority,
        turn.provider.clone(),
        json!(turn.outcome.as_str()),
        input_tokens,
        output_tokens,
        error,
        json!(now),
        governance_snapshot,
    ];
    let command = OwnerWriteCommand {
        kind: AG_INVOCATION_EVIDENCE_INSERT,
        values: &values,
        company_id: &actor.company_id,
        actor_id: &actor.user_id,
        now,
    };
    let mut writer = PgOwnerWrite::new(&mut *connection);
    execute_owner_write(
        &mut writer,
        &command,
        &format!("ag-invocation:{}", turn.turn_id),
    )
    .await
}

const ASSISTANT_RATE_LIMIT: i64 = 20;
const ASSISTANT_RATE_WINDOW_MS: i64 = 60_000;
const ASSISTANT_RATE_GUARD_SQL: &str =
    "(SELECT count(*) FROM ai_workspace_turns WHERE company_id=$1 AND created_at>$2)<20";

/// The retained assistant-rate assertion: fewer than twenty turns in the last
/// minute. `connection` is accepted for composition parity; the caller's
/// command writer stages the predicate on the same unit.
pub fn assistant_rate_guard(
    _connection: &mut PgConnection,
    key: &str,
    company_id: &str,
    now: i64,
) -> GuidedIntakeStatement {
    assistant_rate_guard_plan(key, company_id, now)
}

/// Pure form of the retained rate predicate.
pub fn assistant_rate_guard_plan(
    key: &str,
    company_id: &str,
    now: i64,
) -> GuidedIntakeStatement {
    GuidedIntakeStatement::assertion(
        key,
        "assistant-rate",
        ASSISTANT_RATE_GUARD_SQL.to_owned(),
        vec![json!(company_id), json!(now - ASSISTANT_RATE_WINDOW_MS)],
    )
}

/// Evaluate the same predicate directly for callers that need the boolean
/// result without staging a workflow assertion.
pub async fn assistant_rate_allows(
    connection: &mut PgConnection,
    company_id: &str,
    now: i64,
) -> Result<bool, GuidedIntakeError> {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM ai_workspace_turns WHERE company_id=$1 AND created_at>$2",
    )
    .bind(company_id)
    .bind(now - ASSISTANT_RATE_WINDOW_MS)
    .fetch_one(&mut *connection)
    .await?;
    Ok(count < ASSISTANT_RATE_LIMIT)
}

/// Full native `assistant-quota` predicate for guided-intake `guard4`. Every
/// arm stays in its owning crate; only the fixed `ai_workspace_turns` head and
/// the nine positional placeholders are staged here. The runtime-owned
/// executive projection is rendered into `{executive}` whenever the predicate
/// is built, so the union cannot drift from its native contract.
const ASSISTANT_QUOTA_SQL_TEMPLATE: &str = concat!(
    "(SELECT count(*) FROM (SELECT company_id,created_at FROM ai_workspace_turns UNION ALL {executive} ",
    "UNION ALL SELECT company_id,created_at FROM finance_ai_usage) ai_calls ",
    "WHERE company_id=$1 AND created_at>=$2)",
    "+(SELECT count(*) FROM social_ai_usage WHERE company_id=$3 AND month=$4)",
    "+(SELECT count(*) FROM expense_ai_usage WHERE company_id=$5 AND month=$6)",
    "+(SELECT count(*)::int count FROM request_ai_usage WHERE company_id=$7 AND month=$8)",
    "<COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=$9),100)"
);

/// Render the exact predicate. Placeholders follow the retained bind order:
/// company, now, company, month, company, month, company, month, company.
pub fn assistant_quota_predicate_sql() -> String {
    let executive = erpx_platform_runtime_server::public::read_tail::executive_generation_jobs()
        .replace("{columns}", "company_id,created_at")
        .replace("{suffix}", "");
    ASSISTANT_QUOTA_SQL_TEMPLATE.replace("{executive}", &executive)
}

/// The same Company lock used by Executive and other AI request producers.
pub async fn lock_ai_request_budget(
    connection: &mut PgConnection,
    company: &str,
) -> Result<(), GuidedIntakeError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("ai-request-budget:{company}"))
        .execute(connection)
        .await?;
    Ok(())
}

/// Executive counts Finance usage by its recorded accounting month. It counts
/// Executive jobs and workspace turns from the start of the UTC month.
pub async fn executive_generation_budget_available(
    connection: &mut PgConnection,
    company: &str,
    month_start: i64,
    month: &str,
) -> Result<bool, GuidedIntakeError> {
    let executive = erpx_platform_runtime_server::public::read_tail::executive_generation_jobs()
        .replace("{columns}", "company_id,created_at")
        .replace("{suffix}", "");
    let sql = format!(
        "SELECT (SELECT count(*) FROM ({executive} UNION ALL \
         SELECT company_id,created_at FROM ai_workspace_turns) dated_calls \
         WHERE company_id=$1 AND created_at>=$2) + \
         (SELECT count(*) FROM (SELECT company_id,month FROM social_ai_usage UNION ALL \
         SELECT company_id,month FROM expense_ai_usage UNION ALL \
         SELECT company_id,month FROM request_ai_usage UNION ALL \
         SELECT company_id,month FROM finance_ai_usage) monthly_calls \
         WHERE company_id=$1 AND month=$3) \
         < COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=$1),100)",
    );
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(month_start)
        .bind(month)
        .fetch_one(connection)
        .await?)
}

/// Native `assistant-quota` assertion for guided-intake `guard4`. `connection`
/// is accepted for composition parity; the caller's writer stages the returned
/// predicate and its nine binds on the same serializable command unit.
pub fn assistant_quota_guard(
    _connection: &mut PgConnection,
    key: &str,
    company_id: &str,
    now: i64,
    month: &str,
) -> GuidedIntakeStatement {
    assistant_quota_guard_plan(key, company_id, now, month)
}

/// Pure form of the retained quota guard, usable without a connection.
pub fn assistant_quota_guard_plan(
    key: &str,
    company_id: &str,
    now: i64,
    month: &str,
) -> GuidedIntakeStatement {
    GuidedIntakeStatement::assertion(
        key,
        "assistant-quota",
        assistant_quota_predicate_sql(),
        vec![
            json!(company_id),
            json!(now),
            json!(company_id),
            json!(month),
            json!(company_id),
            json!(month),
            json!(company_id),
            json!(month),
            json!(company_id),
        ],
    )
}

/// Provider kind retained by `AiProviderSnapshot.kind`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiProviderKind {
    Text,
    Image,
}

/// Retain the effective provider selection before the Holding unit's first
/// snapshot. This also fences insertion of a previously missing settings row.
pub async fn lock_ai_provider_snapshot_sources(
    connection: &mut PgConnection,
) -> Result<(), GuidedIntakeError> {
    sqlx::query("LOCK TABLE ai_company_settings,ai_connections,ai_connection_revisions IN SHARE MODE")
        .execute(connection)
        .await?;
    Ok(())
}

impl AiProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
        }
    }
}

/// Startup/runtime facts supplied by composition. Secrets are used only to
/// derive the deployment digest inside owner SQL; no value is persisted here.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AiProviderEnv {
    pub production: bool,
    pub deployment_base_url: Option<String>,
    pub deployment_model: Option<String>,
    pub deployment_api_key: Option<String>,
    /// Resolved by the caller from process startup configuration only.
    pub simulation_enabled: bool,
}

pub const THAI_HOTEL_SIMULATION_SLUG: &str = "riverside-lantern";
pub const THAI_HOTEL_AI_MOCK_MODEL: &str = "thai-hotel-v1-ai-deterministic-v1";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiProviderFunding {
    Erpx,
    Byok,
    Local,
    Simulation,
    #[default]
    Unknown,
}

impl AiProviderFunding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Erpx => "erpx",
            Self::Byok => "byok",
            Self::Local => "local",
            Self::Simulation => "simulation",
            Self::Unknown => "unknown",
        }
    }

    pub fn billable(self) -> Option<FundingSource> {
        match self {
            Self::Erpx => Some(FundingSource::Erpx),
            Self::Byok => Some(FundingSource::Byok),
            Self::Local | Self::Simulation | Self::Unknown => None,
        }
    }
}

/// The exact retained provider snapshot. `deploymentDigest` is absent for BYOK.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderSnapshot {
    pub company_id: String,
    pub connection_id: Option<String>,
    pub revision: i64,
    pub settings_version: i64,
    pub model: String,
    pub kind: AiProviderKind,
    #[serde(default)]
    pub funding_source: AiProviderFunding,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deployment_digest: Option<String>,
}

impl AiProviderSnapshot {
    pub fn billable_funding(&self) -> FundingSource {
        if self.funding_source == AiProviderFunding::Local {
            return FundingSource::Local;
        }
        self.funding_source.billable().unwrap_or_else(|| {
            if self.connection_id.is_some() {
                FundingSource::Byok
            } else {
                FundingSource::Erpx
            }
        })
    }
}

fn ai_disabled() -> BusinessError {
    conflict("AI_DISABLED", "AI is disabled for this capability. Continue manually.")
}

fn pilot_opt_in_required() -> BusinessError {
    unavailable(
        "AI_PILOT_OPT_IN_REQUIRED",
        "AI is not enabled for this company. Continue manually or ask an administrator to enable a provider.",
    )
}

fn ai_unavailable(message: &'static str) -> BusinessError {
    unavailable("AI_UNAVAILABLE", message)
}

fn capability_unavailable() -> BusinessError {
    unavailable(
        "AI_CAPABILITY_UNAVAILABLE",
        "The selected connection is disabled or has not passed the required capability test.",
    )
}

/// Wire facts behind one snapshot, captured atomically with it so
/// [`resolve_ai_endpoint`] never re-reads settings or revisions. The
/// BYOK credential stays sealed here; opening happens only in
/// `byok_endpoint` when the caller supplies the deployment ring.
#[derive(Clone, Debug)]
enum EndpointFacts {
    /// Retained simulation endpoint. Callers branch on the snapshot
    /// digest and must never send this base URL to a real transport.
    Simulation,
    Deployment {
        base_url: String,
        model: String,
        api_key: String,
    },
    Byok {
        base_url: String,
        auth_mode: AuthMode,
        credential_json: Option<String>,
        text_protocol: AiProtocol,
        image_protocol: AiProtocol,
        text_model: String,
        image_model: Option<String>,
    },
    Local {
        base_url: String,
        auth_mode: AuthMode,
        credential_json: Option<String>,
        text_protocol: AiProtocol,
        image_protocol: AiProtocol,
        text_model: String,
        image_model: Option<String>,
    },
}

fn parse_auth(value: &str) -> AuthMode {
    if value == "none" {
        AuthMode::None
    } else {
        AuthMode::Bearer
    }
}

fn parse_protocol(value: &str) -> AiProtocol {
    match value {
        "responses" => AiProtocol::Responses,
        "messages" => AiProtocol::Messages,
        _ => AiProtocol::ChatCompletions,
    }
}

/// Resolve the provider snapshot from Company settings and the active BYOK
/// revision on the caller's connection. No endpoint or credential is returned;
/// the AI transport is injected separately by the orchestration gate.
pub async fn resolve_ai_provider(
    connection: &mut PgConnection,
    company_id: &str,
    env: &AiProviderEnv,
    kind: AiProviderKind,
    holding_slug: Option<&str>,
) -> Result<AiProviderSnapshot, GuidedIntakeError> {
    Ok(resolve_ai_provider_facts(connection, company_id, env, kind, holding_slug)
        .await?
        .0)
}

async fn resolve_ai_provider_facts(
    connection: &mut PgConnection,
    company_id: &str,
    env: &AiProviderEnv,
    kind: AiProviderKind,
    holding_slug: Option<&str>,
) -> Result<(AiProviderSnapshot, EndpointFacts), GuidedIntakeError> {
    use crate::providers::domain_providers::{ImageMode, ProviderPreset, SelectionMode};

    let row = sqlx::query(
        "SELECT version,mode,text_connection_id,image_connection_id,image_mode \
         FROM ai_company_settings WHERE company_id=$1",
    )
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await?;
    let has_settings = row.is_some();
    let (settings_version, mode, text_id, image_id, image_mode) = match row {
        Some(row) => {
            let version: i64 = row.try_get("version")?;
            let mode = SelectionMode::parse(&row.try_get::<String, _>("mode")?)
                .unwrap_or(SelectionMode::Disabled);
            let image_mode = ImageMode::parse(&row.try_get::<String, _>("image_mode")?)
                .unwrap_or(ImageMode::Default);
            (
                version,
                mode,
                row.try_get::<Option<String>, _>("text_connection_id")?,
                row.try_get::<Option<String>, _>("image_connection_id")?,
                image_mode,
            )
        }
        None => (
            0,
            SelectionMode::Deployment,
            None,
            None,
            ImageMode::Default,
        ),
    };
    let image_disabled = kind == AiProviderKind::Image && image_mode == ImageMode::Disabled;
    if env.simulation_enabled && holding_slug == Some(THAI_HOTEL_SIMULATION_SLUG) {
        if mode == SelectionMode::Disabled || image_disabled {
            return Err(ai_disabled().into());
        }
        return Ok((
            AiProviderSnapshot {
                company_id: company_id.to_owned(),
                connection_id: None,
                revision: 1,
                settings_version,
                model: THAI_HOTEL_AI_MOCK_MODEL.to_owned(),
                kind,
                funding_source: AiProviderFunding::Simulation,
                deployment_digest: Some(format!("simulation:{THAI_HOTEL_AI_MOCK_MODEL}")),
            },
            EndpointFacts::Simulation,
        ));
    }
    if env.production && (!has_settings || mode == SelectionMode::Disabled) {
        return Err(pilot_opt_in_required().into());
    }
    if mode == SelectionMode::Disabled || image_disabled {
        return Err(ai_disabled().into());
    }
    if mode == SelectionMode::Deployment {
        let (base_url, model, key) = match (
            env.deployment_base_url.as_deref(),
            env.deployment_model.as_deref(),
            env.deployment_api_key.as_deref(),
        ) {
            (Some(base_url), Some(model), Some(key))
                if !base_url.is_empty() && !model.is_empty() && !key.is_empty() =>
            {
                (base_url, model, key)
            }
            _ => {
                return Err(ai_unavailable(
                    "No AI connection is configured. Continue manually or ask an owner or IT administrator to configure AI providers.",
                )
                .into());
            }
        };
        if kind == AiProviderKind::Image {
            return Err(ai_unavailable(
                "Configure and test an image model in AI providers to read documents.",
            )
            .into());
        }
        let digest = sha256_hex(connection, &format!("{base_url}:{model}:{key}")).await?;
        return Ok((
            AiProviderSnapshot {
                company_id: company_id.to_owned(),
                connection_id: None,
                revision: 0,
                settings_version,
                model: model.to_owned(),
                kind,
                funding_source: AiProviderFunding::Erpx,
                deployment_digest: Some(digest),
            },
            EndpointFacts::Deployment {
                base_url: base_url.to_owned(),
                model: model.to_owned(),
                api_key: key.to_owned(),
            },
        ));
    }
    let id = if kind == AiProviderKind::Image && image_mode == ImageMode::Custom {
        image_id
    } else {
        text_id
    };
    let Some(id) = id else {
        return Err(ai_unavailable("Choose an AI connection in Administration.").into());
    };
    let connection_row = sqlx::query(
        "SELECT active_revision,disabled FROM ai_connections \
         WHERE id=$1 AND company_id=$2 AND deleted_at IS NULL",
    )
    .bind(&id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "AI_CONNECTION_NOT_FOUND",
            "AI connection not found in this company.",
        )
    })?;
    let active_revision: Option<i64> = connection_row.try_get("active_revision")?;
    let disabled: bool = connection_row.try_get::<i64, _>("disabled")? != 0;
    let Some(active_revision) = active_revision else {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "AI_REVISION_UNAVAILABLE",
            "This connection has no usable configuration revision.",
        )
        .into());
    };
    let revision_row = sqlx::query(
        "SELECT revision,base_url,auth_mode,provider_preset,text_protocol,image_protocol,text_model,image_model,\
         text_verified,image_verified,credential_json \
         FROM ai_connection_revisions WHERE connection_id=$1 AND revision=$2",
    )
    .bind(&id)
    .bind(active_revision)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| {
        BusinessError::new(
            FailureKind::Conflict,
            "AI_REVISION_UNAVAILABLE",
            "This connection has no usable configuration revision.",
        )
    })?;
    let text_verified: bool = revision_row.try_get::<i64, _>("text_verified")? != 0;
    let image_verified: bool = revision_row.try_get::<i64, _>("image_verified")? != 0;
    if disabled || !text_verified || (kind == AiProviderKind::Image && !image_verified) {
        return Err(capability_unavailable().into());
    }
    let text_model: String = revision_row.try_get("text_model")?;
    let image_model: Option<String> = revision_row.try_get("image_model")?;
    let model = if kind == AiProviderKind::Image {
        image_model.clone().unwrap_or_else(|| text_model.clone())
    } else {
        text_model.clone()
    };
    let preset = ProviderPreset::parse(&revision_row.try_get::<String, _>("provider_preset")?)
        .unwrap_or(ProviderPreset::Custom);
    let base_url: String = revision_row.try_get("base_url")?;
    let auth_mode = parse_auth(&revision_row.try_get::<String, _>("auth_mode")?);
    let credential_json: Option<String> = revision_row.try_get("credential_json")?;
    let text_protocol = parse_protocol(&revision_row.try_get::<String, _>("text_protocol")?);
    let image_protocol = parse_protocol(&revision_row.try_get::<String, _>("image_protocol")?);
    let facts = if preset == ProviderPreset::Local {
        EndpointFacts::Local {
            base_url,
            auth_mode,
            credential_json,
            text_protocol,
            image_protocol,
            text_model,
            image_model,
        }
    } else {
        EndpointFacts::Byok {
            base_url,
            auth_mode,
            credential_json,
            text_protocol,
            image_protocol,
            text_model,
            image_model,
        }
    };
    Ok((
        AiProviderSnapshot {
            company_id: company_id.to_owned(),
            connection_id: Some(id),
            revision: active_revision,
            settings_version,
            model,
            kind,
            funding_source: if preset == ProviderPreset::Local {
                AiProviderFunding::Local
            } else {
                AiProviderFunding::Byok
            },
            deployment_digest: None,
        },
        facts,
    ))
}

/// Snapshot and wire endpoint resolved atomically on one connection.
/// The endpoint carries the opened provider key (for BYOK Bearer) or the
/// deployment key; neither is ever serialized or logged (`AiEndpoint`
/// debug redacts the key). No gateway scope is attached: the drain
/// binds `AiGatewayScope` (feature/request id) at its call site, as the
/// retained `withAiGatewayScope` did. Simulation snapshots carry the
/// retained simulation endpoint and must be branched on before any
/// real transport call.
#[derive(Clone, Debug)]
pub struct ResolvedAiEndpoint {
    pub snapshot: AiProviderSnapshot,
    pub endpoint: AiEndpoint,
}

pub async fn resolve_ai_endpoint(
    connection: &mut PgConnection,
    company_id: &str,
    env: &AiProviderEnv,
    kind: AiProviderKind,
    holding_slug: Option<&str>,
    credential_keys: Option<&CredentialKeys>,
) -> Result<ResolvedAiEndpoint, GuidedIntakeError> {
    let (snapshot, facts) =
        resolve_ai_provider_facts(connection, company_id, env, kind, holding_slug).await?;
    let endpoint = endpoint_for_facts(company_id, &snapshot, &facts, kind, credential_keys)?;
    Ok(ResolvedAiEndpoint { snapshot, endpoint })
}

fn endpoint_for_facts(
    company_id: &str,
    snapshot: &AiProviderSnapshot,
    facts: &EndpointFacts,
    kind: AiProviderKind,
    credential_keys: Option<&CredentialKeys>,
) -> Result<AiEndpoint, GuidedIntakeError> {
    match facts {
        EndpointFacts::Simulation => Ok(AiEndpoint::new(
            "simulation://thai-hotel-v1",
            THAI_HOTEL_AI_MOCK_MODEL,
        )),
        EndpointFacts::Deployment {
            base_url,
            model,
            api_key,
        } => {
            let mut endpoint = AiEndpoint::new(base_url.clone(), model.clone());
            endpoint.api_key = Some(api_key.clone());
            Ok(endpoint)
        }
        EndpointFacts::Byok {
            base_url,
            auth_mode,
            credential_json,
            text_protocol,
            image_protocol,
            text_model,
            image_model,
        }
        | EndpointFacts::Local {
            base_url,
            auth_mode,
            credential_json,
            text_protocol,
            image_protocol,
            text_model,
            image_model,
        } => {
            let connection_id = snapshot
                .connection_id
                .as_deref()
                .expect("BYOK snapshot carries its connection id");
            byok_endpoint(
                company_id,
                connection_id,
                base_url,
                *auth_mode,
                credential_json.as_deref(),
                *text_protocol,
                *image_protocol,
                text_model,
                image_model.as_deref(),
                kind,
                credential_keys,
            )
        }
    }
}

/// Retained BYOK `endpoint()` projection: kind selects protocol and
/// model (image falls back to the text model); only Bearer with a
/// sealed credential opens a key, with the retained AAD binding.
#[allow(clippy::too_many_arguments)]
fn byok_endpoint(
    company_id: &str,
    connection_id: &str,
    base_url: &str,
    auth_mode: AuthMode,
    credential_json: Option<&str>,
    text_protocol: AiProtocol,
    image_protocol: AiProtocol,
    text_model: &str,
    image_model: Option<&str>,
    kind: AiProviderKind,
    credential_keys: Option<&CredentialKeys>,
) -> Result<AiEndpoint, GuidedIntakeError> {
    let (protocol, model) = if kind == AiProviderKind::Image {
        (image_protocol, image_model.unwrap_or(text_model))
    } else {
        (text_protocol, text_model)
    };
    let api_key = match auth_mode {
        AuthMode::Bearer => {
            let sealed = credential_json.ok_or_else(|| {
                GuidedIntakeError::from(BusinessError::invalid(
                    "AI_KEY_REQUIRED",
                    "Enter an API key before testing this Bearer connection.",
                ))
            })?;
            let keys = credential_keys.ok_or_else(|| {
                GuidedIntakeError::from(crate::providers::domain_providers::credential_unavailable())
            })?;
            let opened = open_ai_key(keys, company_id, connection_id, sealed)
                .map_err(GuidedIntakeError::from)?;
            Some(opened)
        }
        AuthMode::None => None,
    };
    let mut endpoint = AiEndpoint::new(base_url.to_owned(), model.to_owned());
    endpoint.protocol = protocol;
    endpoint.api_key = api_key;
    Ok(endpoint)
}

fn simulation_snapshot(snapshot: &AiProviderSnapshot) -> bool {
    snapshot
        .deployment_digest
        .as_deref()
        .is_some_and(|digest| digest.starts_with("simulation:"))
}

/// Assert that the provider snapshot used for a turn is still the live one.
/// The retained settings/connection witnesses are rendered here; `connection`
/// is accepted for composition parity and the predicate is staged on that unit.
pub fn ai_snapshot_guard(
    _connection: &mut PgConnection,
    key: &str,
    snapshot: &AiProviderSnapshot,
) -> GuidedIntakeStatement {
    ai_snapshot_guard_plan(key, snapshot)
}

/// Pure form of the snapshot assertion.
pub fn ai_snapshot_guard_plan(
    key: &str,
    snapshot: &AiProviderSnapshot,
) -> GuidedIntakeStatement {
    let mut sql =
        "COALESCE((SELECT version FROM ai_company_settings WHERE company_id=$1),0)=$2".to_owned();
    let mut values = vec![json!(snapshot.company_id), json!(snapshot.settings_version)];
    if snapshot.connection_id.is_some() {
        sql.push_str(
            " AND EXISTS(SELECT 1 FROM ai_connections c JOIN ai_connection_revisions r \
             ON r.connection_id=c.id AND r.revision=c.active_revision \
             WHERE c.id=$3 AND c.company_id=$1 AND c.active_revision=$4 AND c.disabled=0 \
             AND c.deleted_at IS NULL AND r.text_verified=1 AND ($5='text' OR r.image_verified=1))",
        );
        values.push(json!(snapshot.connection_id));
        values.push(json!(snapshot.revision));
        values.push(json!(snapshot.kind.as_str()));
    } else if !simulation_snapshot(snapshot) {
        sql.push_str(
            " AND COALESCE((SELECT mode FROM ai_company_settings WHERE company_id=$1),'deployment')='deployment'",
        );
    }
    GuidedIntakeStatement::assertion(key, "ai-provider-revision", sql, values)
}

/// Evaluate the snapshot witness directly for callers that need the boolean.
pub async fn ai_snapshot_holds(
    connection: &mut PgConnection,
    snapshot: &AiProviderSnapshot,
) -> Result<bool, GuidedIntakeError> {
    let statement = ai_snapshot_guard_plan("snapshot-read", snapshot);
    // The predicate text is owner-authored; values are always bound.
    let mut builder = QueryBuilder::new("SELECT ");
    builder.push(statement.sql);
    builder.push(" AS ok");
    for value in &statement.values {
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
    Ok(builder
        .build_query_scalar::<bool>()
        .fetch_one(&mut *connection)
        .await?)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiUsageStatus {
    Succeeded,
    Failed,
}

impl AiUsageStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AiUsageStatement<'a> {
    pub id: &'a str,
    pub snapshot: &'a AiProviderSnapshot,
    pub feature: &'a str,
    pub status: AiUsageStatus,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub branch_id: Option<&'a str>,
    pub now: i64,
}

/// Write one provider-usage row with the retained funding-source decision and
/// the existing `ag_provider_usage_insert` owner ledger on the caller's unit.
pub async fn ai_usage_statement(
    connection: &mut PgConnection,
    usage: AiUsageStatement<'_>,
) -> Result<Value, GuidedIntakeError> {
    let AiUsageStatement {
        id,
        snapshot,
        feature,
        status,
        input_tokens,
        output_tokens,
        branch_id,
        now,
    } = usage;
    let funding_source = usage_funding_source(snapshot);
    let values = vec![
        json!(id),
        json!(snapshot.company_id),
        json!(snapshot.connection_id),
        json!(snapshot.revision),
        json!(snapshot.model),
        json!(feature),
        json!(status.as_str()),
        json!(input_tokens),
        json!(output_tokens),
        json!(now),
        json!(branch_id),
        json!(funding_source),
    ];
    let command = OwnerWriteCommand {
        kind: AG_PROVIDER_USAGE_INSERT,
        values: &values,
        company_id: &snapshot.company_id,
        actor_id: &snapshot.company_id,
        now,
    };
    let mut writer = PgOwnerWrite::new(&mut *connection);
    execute_owner_write(&mut writer, &command, &format!("ag-usage:{id}")).await
}

fn usage_funding_source(snapshot: &AiProviderSnapshot) -> &'static str {
    match snapshot.funding_source {
        AiProviderFunding::Unknown => {
            if simulation_snapshot(snapshot) {
                "simulation"
            } else if snapshot.connection_id.is_some() {
                "byok"
            } else if snapshot.deployment_digest.is_some() {
                "erpx"
            } else {
                "unknown"
            }
        }
        funding => funding.as_str(),
    }
}

/// Require exact provider usage on its owner's connection before completion or
/// replay. The usage writer is idempotent on row ID, which alone is no witness.
pub async fn ai_usage_matches(
    connection: &mut PgConnection,
    id: &str,
    snapshot: &AiProviderSnapshot,
    feature: &str,
    status: AiUsageStatus,
    tokens: (i64, i64),
    branch_id: Option<&str>,
) -> Result<bool, GuidedIntakeError> {
    let matching: Option<bool> = sqlx::query_scalar(
        "SELECT true FROM ai_provider_usage WHERE id=$1 AND company_id=$2 \
         AND connection_id IS NOT DISTINCT FROM $3 AND revision=$4 AND model=$5 \
         AND feature=$6 AND status=$7 AND input_tokens=$8 AND output_tokens=$9 \
         AND branch_id IS NOT DISTINCT FROM $10 AND funding_source=$11 FOR SHARE",
    ).bind(id).bind(&snapshot.company_id).bind(&snapshot.connection_id)
        .bind(snapshot.revision).bind(&snapshot.model).bind(feature).bind(status.as_str())
        .bind(tokens.0).bind(tokens.1).bind(branch_id).bind(usage_funding_source(snapshot))
        .fetch_optional(connection).await?;
    Ok(matching.unwrap_or(false))
}

/// Object-safe bundle for composition. Every method borrows only the caller's
/// serializable connection; no implementation owns a pool or a transaction.
pub trait GuidedIntakeOwnerPorts: Send + Sync {
    fn governance<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a GuidedIntakeActor,
        conversation: &'a str,
        scope: &'a str,
        path: &'a str,
        now: i64,
    ) -> GuidedIntakeOwnerFuture<'a, AssistantGovernance>;

    fn validate_governance<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a GuidedIntakeActor,
        path: &'a str,
        governance: &'a AssistantGovernance,
    ) -> GuidedIntakeOwnerFuture<'a, ()>;

    fn governance_guards(
        &self,
        connection: &mut PgConnection,
        actor: &GuidedIntakeActor,
        key: &str,
        path: &str,
        governance: &AssistantGovernance,
    ) -> Vec<GuidedIntakeStatement>;

    fn record_invocation<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a GuidedIntakeActor,
        turn: &'a AssistantInvocationTurn,
        now: i64,
    ) -> GuidedIntakeOwnerFuture<'a, Value>;

    fn rate_guard(
        &self,
        connection: &mut PgConnection,
        key: &str,
        company_id: &str,
        now: i64,
    ) -> GuidedIntakeStatement;

    fn resolve_provider<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        env: &'a AiProviderEnv,
        kind: AiProviderKind,
        holding_slug: Option<&'a str>,
    ) -> GuidedIntakeOwnerFuture<'a, AiProviderSnapshot>;

    fn snapshot_guard(
        &self,
        connection: &mut PgConnection,
        key: &str,
        snapshot: &AiProviderSnapshot,
    ) -> GuidedIntakeStatement;

    fn usage_statement<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        usage: AiUsageStatement<'a>,
    ) -> GuidedIntakeOwnerFuture<'a, Value>;
}

/// Zero-sized handle implementing the object-safe composition surface.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgGuidedIntakeOwner;

impl GuidedIntakeOwnerPorts for PgGuidedIntakeOwner {
    fn governance<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a GuidedIntakeActor,
        conversation: &'a str,
        scope: &'a str,
        path: &'a str,
        now: i64,
    ) -> GuidedIntakeOwnerFuture<'a, AssistantGovernance> {
        Box::pin(assistant_governance_context(
            connection, actor, conversation, scope, path, now,
        ))
    }

    fn validate_governance<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a GuidedIntakeActor,
        path: &'a str,
        governance: &'a AssistantGovernance,
    ) -> GuidedIntakeOwnerFuture<'a, ()> {
        Box::pin(validate_assistant_governance(
            connection, actor, path, governance,
        ))
    }

    fn governance_guards(
        &self,
        connection: &mut PgConnection,
        actor: &GuidedIntakeActor,
        key: &str,
        path: &str,
        governance: &AssistantGovernance,
    ) -> Vec<GuidedIntakeStatement> {
        assistant_governance_guards(connection, actor, key, path, governance)
    }

    fn record_invocation<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a GuidedIntakeActor,
        turn: &'a AssistantInvocationTurn,
        now: i64,
    ) -> GuidedIntakeOwnerFuture<'a, Value> {
        Box::pin(record_assistant_invocation(connection, actor, turn, now))
    }

    fn rate_guard(
        &self,
        connection: &mut PgConnection,
        key: &str,
        company_id: &str,
        now: i64,
    ) -> GuidedIntakeStatement {
        assistant_rate_guard(connection, key, company_id, now)
    }

    fn resolve_provider<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        env: &'a AiProviderEnv,
        kind: AiProviderKind,
        holding_slug: Option<&'a str>,
    ) -> GuidedIntakeOwnerFuture<'a, AiProviderSnapshot> {
        Box::pin(resolve_ai_provider(
            connection, company_id, env, kind, holding_slug,
        ))
    }

    fn snapshot_guard(
        &self,
        connection: &mut PgConnection,
        key: &str,
        snapshot: &AiProviderSnapshot,
    ) -> GuidedIntakeStatement {
        ai_snapshot_guard(connection, key, snapshot)
    }

    fn usage_statement<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        usage: AiUsageStatement<'a>,
    ) -> GuidedIntakeOwnerFuture<'a, Value> {
        Box::pin(ai_usage_statement(connection, usage))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::governance::domain_governance::AssistantPolicy;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
    use erpx_workflow_server::public::commands::{CommandActor, CommandField};

    fn actor() -> GuidedIntakeActor {
        GuidedIntakeActor::new("company", "user", "actor-assignment")
    }

    fn governance() -> AssistantGovernance {
        AssistantGovernance {
            session_id: "session-1".to_owned(),
            policy: AssistantPolicy {
                assignment_id: Some("assignment".to_owned()),
                assignment_version: Some(2),
                agent_version_id: Some("version".to_owned()),
                agent_version_revision: Some(3),
                catalog_version: Some(4),
                pool_id: Some("pool".to_owned()),
                pool_version: Some(5),
                prompt: Some("approved prompt".to_owned()),
                allowed_sources: vec!["/".to_owned()],
            },
        }
    }

    #[test]
    fn governance_guards_follow_the_retained_sequence() {
        let statements = assistant_governance_guards_plan(&actor(), "key:reserve", "/home", &governance());
        assert_eq!(statements.len(), 5);
        assert_eq!(statements[0].kind, GuidedIntakeStatementKind::Lock);
        assert_eq!(statements[0].values, vec![json!("session-1")]);
        assert_eq!(statements[1].label, "private-session");
        assert_eq!(
            statements[1].values,
            vec![json!("session-1"), json!("company"), json!("user"), json!("actor-assignment")]
        );
        assert_eq!(statements[2].kind, GuidedIntakeStatementKind::Lock);
        assert_eq!(statements[2].values, vec![json!("assignment")]);
        assert_eq!(statements[3].kind, GuidedIntakeStatementKind::Lock);
        assert_eq!(statements[3].values, vec![json!("pool")]);
        assert_eq!(statements[4].label, "approved-agent");
        assert_eq!(statements[4].values.len(), 9);
        assert!(statements[4].sql.contains("v.status='approved'"));
    }

    #[test]
    fn manual_policy_uses_the_default_policy_assertion() {
        let mut policy = governance();
        policy.policy.assignment_id = None;
        let statements = assistant_governance_guards_plan(&actor(), "key", "/home", &policy);
        assert_eq!(statements.len(), 3);
        assert_eq!(statements[2].label, "agent-default");
        assert_eq!(statements[2].values, vec![json!("company"), json!("/home"), json!("user")]);
    }

    #[test]
    fn rate_guard_is_twenty_turns_in_the_last_minute() {
        let statement = assistant_rate_guard_plan("key", "company", 1_000_000);
        assert_eq!(statement.label, "assistant-rate");
        assert_eq!(statement.sql, ASSISTANT_RATE_GUARD_SQL);
        assert!(statement.sql.contains("<20"));
        assert_eq!(statement.values, vec![json!("company"), json!(940_000)]);
    }

    fn snapshot(
        connection_id: Option<&str>,
        deployment_digest: Option<&str>,
    ) -> AiProviderSnapshot {
        let funding_source = if connection_id.is_some() {
            AiProviderFunding::Byok
        } else if deployment_digest.is_some_and(|digest| digest.starts_with("simulation:")) {
            AiProviderFunding::Simulation
        } else if deployment_digest.is_some() {
            AiProviderFunding::Erpx
        } else {
            AiProviderFunding::Unknown
        };
        AiProviderSnapshot {
            company_id: "company".to_owned(),
            connection_id: connection_id.map(str::to_owned),
            revision: 7,
            settings_version: 9,
            model: "model".to_owned(),
            kind: AiProviderKind::Text,
            funding_source,
            deployment_digest: deployment_digest.map(str::to_owned),
        }
    }

    #[test]
    fn snapshot_guard_renders_the_retained_witnesses() {
        let byok = ai_snapshot_guard_plan("key:complete", &snapshot(Some("conn"), None));
        assert_eq!(byok.label, "ai-provider-revision");
        assert_eq!(byok.values.len(), 5);
        assert!(byok.sql.contains("r.text_verified=1"));
        let deployment = ai_snapshot_guard_plan("key", &snapshot(None, Some("digest")));
        assert_eq!(deployment.values.len(), 2);
        assert!(deployment.sql.contains("'deployment'"));
        let simulation = ai_snapshot_guard_plan(
            "key",
            &snapshot(None, Some("simulation:thai-hotel-v1-ai-deterministic-v1")),
        );
        assert_eq!(simulation.values.len(), 2);
        assert!(!simulation.sql.contains("'deployment'"));
    }

    #[test]
    fn snapshot_serializes_with_the_retained_camel_case_shape() {
        let value = serde_json::to_value(snapshot(Some("conn"), None)).unwrap();
        assert_eq!(value["companyId"], json!("company"));
        assert_eq!(value["connectionId"], json!("conn"));
        assert_eq!(value["revision"], json!(7));
        assert_eq!(value["settingsVersion"], json!(9));
        assert_eq!(value["kind"], json!("text"));
        assert_eq!(value["fundingSource"], json!("byok"));
        assert!(value.get("deploymentDigest").is_none());
    }

    #[test]
    fn snapshot_funding_is_explicit_and_local_stays_local() {
        let mut local = snapshot(Some("conn"), None);
        local.funding_source = AiProviderFunding::Local;
        assert_eq!(usage_funding_source(&local), "local");
        assert_eq!(local.billable_funding(), FundingSource::Local);
        assert_eq!(local.funding_source.billable(), None);

        let byok = snapshot(Some("conn"), None);
        assert_eq!(usage_funding_source(&byok), "byok");
        assert_eq!(byok.billable_funding(), FundingSource::Byok);

        let erpx = snapshot(None, Some("digest"));
        assert_eq!(usage_funding_source(&erpx), "erpx");
        assert_eq!(erpx.billable_funding(), FundingSource::Erpx);

        let simulation = snapshot(None, Some("simulation:thai-hotel-v1-ai-deterministic-v1"));
        assert_eq!(usage_funding_source(&simulation), "simulation");
        assert_eq!(simulation.funding_source.billable(), None);

        let mut legacy = snapshot(Some("conn"), None);
        legacy.funding_source = AiProviderFunding::Unknown;
        assert_eq!(usage_funding_source(&legacy), "byok");
        assert_eq!(legacy.billable_funding(), FundingSource::Byok);

        let legacy_erpx = AiProviderSnapshot {
            funding_source: AiProviderFunding::Unknown,
            ..snapshot(None, Some("digest"))
        };
        assert_eq!(usage_funding_source(&legacy_erpx), "erpx");
        assert_eq!(legacy_erpx.billable_funding(), FundingSource::Erpx);
    }

    #[test]
    fn actor_conversion_keeps_branch_and_department() {
        let command = CommandActor {
            user_id: UserId::new("user").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            role: "holding_owner".to_owned(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: CommandField::Value("branch".to_owned()),
            department_id: CommandField::Omitted,
            authority: CommandField::Omitted,
            iam: CommandField::Omitted,
            assignment_scope_kind: "holding".to_owned(),
            assignment_scope_node_id: None,
        };
        let agent = AgentActor::new("holding", command, vec![], vec![]);
        let converted = GuidedIntakeActor::from_agent(&agent);
        assert_eq!(converted.company_id, "company");
        assert_eq!(converted.assignment_id, "assignment");
        assert_eq!(converted.branch_id.as_deref(), Some("branch"));
        assert_eq!(converted.department_id, None);
    }

    #[test]
    fn assistant_quota_predicate_is_byte_exact_to_the_retained_guard() {
        assert_eq!(
            assistant_quota_predicate_sql(),
            concat!(
                "(SELECT count(*) FROM (SELECT company_id,created_at FROM ai_workspace_turns ",
                "UNION ALL SELECT company_id,created_at FROM executive_generation_jobs ",
                "UNION ALL SELECT company_id,created_at FROM finance_ai_usage) ai_calls ",
                "WHERE company_id=$1 AND created_at>=$2)",
                "+(SELECT count(*) FROM social_ai_usage WHERE company_id=$3 AND month=$4)",
                "+(SELECT count(*) FROM expense_ai_usage WHERE company_id=$5 AND month=$6)",
                "+(SELECT count(*)::int count FROM request_ai_usage WHERE company_id=$7 AND month=$8)",
                "<COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=$9),100)"
            )
        );
    }

    #[test]
    fn assistant_quota_guard_stages_nine_positional_binds() {
        let statement = assistant_quota_guard_plan("key:guard4", "company", 1_700_000_000_000, "2026-11");
        assert_eq!(statement.kind, GuidedIntakeStatementKind::Assertion);
        assert_eq!(statement.key, "key:guard4");
        assert_eq!(statement.label, "assistant-quota");
        assert_eq!(statement.sql, assistant_quota_predicate_sql());
        assert_eq!(
            statement.values,
            vec![
                json!("company"),
                json!(1_700_000_000_000i64),
                json!("company"),
                json!("2026-11"),
                json!("company"),
                json!("2026-11"),
                json!("company"),
                json!("2026-11"),
                json!("company"),
            ]
        );
    }

    fn ring_keys() -> CredentialKeys {
        // Bytes 0..32, base64: the fixture ring used by credential tests.
        CredentialKeys::new(
            "{\"v1\":\"AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=\"}",
            None,
        )
    }

    fn byok_facts(
        auth_mode: AuthMode,
        credential_json: Option<String>,
        image_model: Option<String>,
    ) -> EndpointFacts {
        EndpointFacts::Byok {
            base_url: "https://api.example.com/v1".to_owned(),
            auth_mode,
            credential_json,
            text_protocol: AiProtocol::ChatCompletions,
            image_protocol: AiProtocol::Responses,
            text_model: "text-1".to_owned(),
            image_model,
        }
    }

    fn byok_snapshot(kind: AiProviderKind) -> AiProviderSnapshot {
        AiProviderSnapshot {
            company_id: "company".to_owned(),
            connection_id: Some("ai-1".to_owned()),
            revision: 2,
            settings_version: 3,
            model: "text-1".to_owned(),
            kind,
            funding_source: AiProviderFunding::Byok,
            deployment_digest: None,
        }
    }

    fn error_code(error: GuidedIntakeError) -> String {
        match error {
            PgTransactionError::Business(error) => error.code.to_owned(),
            PgTransactionError::Persistence(_) => "PERSISTENCE".to_owned(),
        }
    }

    #[test]
    fn byok_bearer_text_endpoint_opens_the_sealed_key() {
        use crate::providers::adapters_credential::seal_ai_key_random;
        let keys = ring_keys();
        let sealed = seal_ai_key_random(&keys, "company", "ai-1", "sk-test").unwrap();
        let facts = byok_facts(AuthMode::Bearer, Some(sealed), Some("image-1".to_owned()));
        let endpoint =
            endpoint_for_facts("company", &byok_snapshot(AiProviderKind::Text), &facts, AiProviderKind::Text, Some(&keys))
                .unwrap();
        assert_eq!(endpoint.base_url, "https://api.example.com/v1");
        assert_eq!(endpoint.model, "text-1");
        assert_eq!(endpoint.protocol, AiProtocol::ChatCompletions);
        assert_eq!(endpoint.api_key.as_deref(), Some("sk-test"));
        assert!(!format!("{endpoint:?}").contains("sk-test"));
    }

    #[test]
    fn byok_image_endpoint_falls_back_to_the_text_model() {
        use crate::providers::adapters_credential::seal_ai_key_random;
        let keys = ring_keys();
        let sealed = seal_ai_key_random(&keys, "company", "ai-1", "sk-test").unwrap();
        let facts = byok_facts(AuthMode::Bearer, Some(sealed), None);
        let endpoint =
            endpoint_for_facts("company", &byok_snapshot(AiProviderKind::Image), &facts, AiProviderKind::Image, Some(&keys))
                .unwrap();
        assert_eq!(endpoint.model, "text-1");
        assert_eq!(endpoint.protocol, AiProtocol::Responses);
    }

    #[test]
    fn byok_none_auth_never_opens_a_key() {
        let facts = byok_facts(AuthMode::None, Some("sealed".to_owned()), None);
        let endpoint =
            endpoint_for_facts("company", &byok_snapshot(AiProviderKind::Text), &facts, AiProviderKind::Text, None)
                .unwrap();
        assert_eq!(endpoint.api_key, None);
    }

    #[test]
    fn byok_bearer_without_credential_fails_key_required() {
        let facts = byok_facts(AuthMode::Bearer, None, None);
        let error = endpoint_for_facts(
            "company",
            &byok_snapshot(AiProviderKind::Text),
            &facts,
            AiProviderKind::Text,
            Some(&ring_keys()),
        )
        .unwrap_err();
        assert_eq!(error_code(error), "AI_KEY_REQUIRED");
    }

    #[test]
    fn byok_bearer_without_key_ring_fails_closed() {
        let facts = byok_facts(AuthMode::Bearer, Some("sealed".to_owned()), None);
        let error = endpoint_for_facts(
            "company",
            &byok_snapshot(AiProviderKind::Text),
            &facts,
            AiProviderKind::Text,
            None,
        )
        .unwrap_err();
        assert_eq!(error_code(error), "AI_CREDENTIAL_STORAGE_UNAVAILABLE");
    }

    #[test]
    fn deployment_and_simulation_endpoints_match_the_retained_shapes() {
        let deployment = EndpointFacts::Deployment {
            base_url: "https://deployment.example.com/v1".to_owned(),
            model: "deploy-1".to_owned(),
            api_key: "deploy-key".to_owned(),
        };
        let snapshot = AiProviderSnapshot {
            company_id: "company".to_owned(),
            connection_id: None,
            revision: 0,
            settings_version: 0,
            model: "deploy-1".to_owned(),
            kind: AiProviderKind::Text,
            funding_source: AiProviderFunding::Erpx,
            deployment_digest: Some("digest".to_owned()),
        };
        let endpoint =
            endpoint_for_facts("company", &snapshot, &deployment, AiProviderKind::Text, None)
                .unwrap();
        assert_eq!(endpoint.base_url, "https://deployment.example.com/v1");
        assert_eq!(endpoint.model, "deploy-1");
        assert_eq!(endpoint.api_key.as_deref(), Some("deploy-key"));

        let snapshot = AiProviderSnapshot {
            funding_source: AiProviderFunding::Simulation,
            deployment_digest: Some(format!("simulation:{THAI_HOTEL_AI_MOCK_MODEL}")),
            ..snapshot
        };
        let endpoint = endpoint_for_facts(
            "company",
            &snapshot,
            &EndpointFacts::Simulation,
            AiProviderKind::Text,
            None,
        )
        .unwrap();
        assert_eq!(endpoint.base_url, "simulation://thai-hotel-v1");
        assert_eq!(endpoint.model, THAI_HOTEL_AI_MOCK_MODEL);
        assert_eq!(endpoint.api_key, None);
    }

    fn local_facts(
        auth_mode: AuthMode,
        credential_json: Option<String>,
        image_model: Option<String>,
    ) -> EndpointFacts {
        EndpointFacts::Local {
            base_url: "http://127.0.0.1:11434/v1".to_owned(),
            auth_mode,
            credential_json,
            text_protocol: AiProtocol::ChatCompletions,
            image_protocol: AiProtocol::Responses,
            text_model: "llama3".to_owned(),
            image_model,
        }
    }

    fn local_snapshot() -> AiProviderSnapshot {
        AiProviderSnapshot {
            company_id: "company".to_owned(),
            connection_id: Some("ai-local".to_owned()),
            revision: 1,
            settings_version: 3,
            model: "llama3".to_owned(),
            kind: AiProviderKind::Text,
            funding_source: AiProviderFunding::Local,
            deployment_digest: None,
        }
    }

    #[test]
    fn local_endpoint_facts_build_the_loopback_endpoint() {
        let facts = local_facts(AuthMode::None, None, Some("vision-1".to_owned()));
        let endpoint = endpoint_for_facts(
            "company",
            &local_snapshot(),
            &facts,
            AiProviderKind::Text,
            None,
        )
        .unwrap();
        assert_eq!(endpoint.base_url, "http://127.0.0.1:11434/v1");
        assert_eq!(endpoint.model, "llama3");
        assert_eq!(endpoint.protocol, AiProtocol::ChatCompletions);
        assert_eq!(endpoint.api_key, None);

        let image = endpoint_for_facts(
            "company",
            &local_snapshot(),
            &facts,
            AiProviderKind::Image,
            None,
        )
        .unwrap();
        assert_eq!(image.model, "vision-1");
        assert_eq!(image.protocol, AiProtocol::Responses);
    }

    #[test]
    fn local_bearer_endpoint_opens_the_sealed_key() {
        use crate::providers::adapters_credential::seal_ai_key_random;
        let keys = ring_keys();
        let sealed = seal_ai_key_random(&keys, "company", "ai-local", "local-key").unwrap();
        let facts = local_facts(AuthMode::Bearer, Some(sealed), None);
        let endpoint = endpoint_for_facts(
            "company",
            &local_snapshot(),
            &facts,
            AiProviderKind::Text,
            Some(&keys),
        )
        .unwrap();
        assert_eq!(endpoint.api_key.as_deref(), Some("local-key"));
        assert!(!format!("{endpoint:?}").contains("local-key"));
    }

    #[test]
    fn local_funding_is_non_billable_but_stays_local() {
        assert_eq!(AiProviderFunding::Local.billable(), None);
        assert_eq!(AiProviderFunding::Simulation.billable(), None);
        let snapshot = local_snapshot();
        assert_eq!(snapshot.billable_funding(), FundingSource::Local);
        assert_eq!(usage_funding_source(&snapshot), "local");
    }
}

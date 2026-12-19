//! Native Records request-AI queue/status use cases.
//!
//! Transport (headers, route params and JSON) is deliberately absent: the
//! caller supplies a verified `DeviceProof`, a `HoldingWorkspaceRequest`
//! selector and the App identity, exactly as the employee-request save path
//! does. Current IAM authority is rechecked inside the Holding unit; the queue
//! write goes through the shared `PgCommandLedger` so it gets the same receipt,
//! audit and outbox treatment as every other Records command.
//!
//! The response shapes are byte-for-byte the retained TS contract consumed by
//! `platform/workplace/src/components/request-ai.tsx`:
//!
//! - status: `{ allowed, unavailable, state, proposalId, sourceVersion,
//!   error, result }`
//! - queue: `{ id, proposalId, state }`
//!
//! Fail-closed rules: a provider/config that is unavailable returns a business
//! error; no TS path is consulted and no fake result is written.
use crate::records::{RecordsSources, context_value};
use crate::records_request_ai_provider::{
    CompositionRequestAiProvider, RequestAiProviderConfig, RequestAiProviderMode,
};
use erpx_identity_access_server::public::{
    DeviceProof,
    command_metadata::project_command_iam,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, IdentifierSource,
    RecordId, TimestampMillis,
};
use erpx_records_server::public::request_ai_drain::{DrainOutcome, run_drain_job};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandField, CommandJson, PgCommandAuthority,
    PgCommandLedger, PgOwnerCommandEffects, WorkAuthority, WorkflowOutput, WorkflowRequest,
};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use std::sync::Arc;

// The durable worker is compiled through this path so it shares the exact
// drain core that queue-time simulation and the PostgreSQL tests exercise.
// The lead mounts `records_request_ai::worker::run_once_file` in the native
// binary; no separate lib.rs module is required (see the task report).
#[path = "records_request_ai_worker.rs"]
pub mod worker;

type Error = PgTransactionError<BusinessError>;
type RequestRow = (i64, String, Option<String>, Option<String>, String);
type ProposalRow = (String, String, i64, String, Option<String>, Option<String>);

const QUEUE_OPERATION: &str = "request.ai.prepare";

// The Records-owned write literals from
// `modules/records/server/src/adapters/native_command_sql.rs` (records_stmt_1,
// 2, 3 and 4), expressed with Postgres placeholders. No other source is used
// so the ledger unit matches the retained `queueRequestAi` effects exactly.
const REQUEUE: &str = "UPDATE request_ai_proposals SET state='queued',error=NULL,attempts=0,\
 lease_token=NULL,claim_until=NULL,actor_json=$1,updated_at=$2 WHERE id=$3 \
 AND state IN ('failed','stale')";
const INSERT_PROPOSAL: &str = "INSERT INTO request_ai_proposals\
 (id,company_id,request_id,source_version,provider_json,actor_json,state,created_at,updated_at)\
 VALUES($1,$2,$3,$4,$5,$6,'queued',$7,$8)";
const RESERVE_USAGE: &str = "UPDATE request_ai_usage SET state='reserved',lease_until=$1 WHERE id=$2";
const INSERT_USAGE: &str = "INSERT INTO request_ai_usage\
 (id,company_id,actor_id,month,state,lease_until,created_at)\
 VALUES($1,$2,$3,$4,'reserved',$5,$6)";

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RECORDS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Choose a current role again.",
    )
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "REQUEST_NOT_FOUND", "Request not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "REQUEST_AI_QUEUE_UNAVAILABLE",
        "AI preparation is unavailable.",
    )
}

fn transport_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AI_TRANSPORT_UNAVAILABLE",
        "No native AI HTTP transport is mounted. Add reqwest to platform/composition/Cargo.toml and mount a real transport here.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 180
        && !value.contains('\0')
}

/// Body of `POST /requests/{id}/ai`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueueRequestAiInput {
    pub expected_version: i64,
    #[serde(default)]
    pub retry: bool,
}

#[derive(Clone, Debug)]
pub struct RequestAiConfiguration {
    holding: HoldingId,
    company: CompanyId,
    holding_slug: String,
}

impl RequestAiConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId, holding_slug: String) -> Self {
        Self {
            holding,
            company,
            holding_slug,
        }
    }

    pub fn holding_id(&self) -> &HoldingId {
        &self.holding
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn access() -> WorkAuthorizationRequest {
    // Mutation is carried by the HoldingWorkspaceRequest selector; the route
    // policy only declares the current read requirement. No module is pinned
    // here because the retained path enabled the capability through the
    // production-feature oracle rather than assignment membership.
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::Exact("records.read".into()),
        module: None,
        destination: "records".into(),
        api: true,
    }
}

/// The actor is minted from current Identity facts only. No request body can
/// supply a role, assignment, company or authority revision.
fn ai_actor(
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
) -> Result<CommandActor, BusinessError> {
    if now.get() >= current.expires_at() {
        return Err(changed());
    }
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(CommandActor {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| CommandField::Value(value.as_str().into()))
            .unwrap_or(CommandField::Null),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| CommandField::Value(value.as_str().into()))
            .unwrap_or(CommandField::Null),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: selected.revision(),
            assignment_version: assignment.version,
        }),
        iam: CommandField::Value(CommandJson::from_serializable(
            &project_command_iam(current)?,
        )?),
        assignment_scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|value| value.as_str().into()),
    })
}

/// Compact actor fact stored on the proposal. This is exactly the shape the
/// Records drain's `parse_actor` rechecks (plus a non-authoritative slug).
fn actor_json(current: &AuthorizedWorkContext) -> Result<String, BusinessError> {
    let selected = current.selection();
    let assignment = selected.assignment();
    let value = json!({
        "assignmentId": assignment.id.as_str(),
        "userId": current.user_id().as_str(),
        "companyId": selected.workspace().company_id.as_str(),
        "role": assignment.role,
        "holdingSlug": current.holding_id().as_str(),
        "authority": {"assignmentVersion": assignment.version},
        "workspaces": [],
        "assignments": [],
        "email": "",
    });
    serde_json::to_string(&value).map_err(|_| unavailable())
}

struct AiAuthority<'a, C> {
    current: &'a AuthorizedWorkContext,
    request: &'a WorkflowRequest,
    clock: &'a C,
}

impl<C: Clock + Sync> PgCommandAuthority for AiAuthority<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "REQUEST_AI_QUEUE_TRANSACTION_REQUIRED",
            )
            .into());
        }
        Ok(())
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        if request.key != self.request.key
            || request.operation != self.request.operation
            || request.record_id != self.request.record_id
            || request.input.as_str() != self.request.input.as_str()
        {
            return Err(changed().into());
        }
        Ok(ai_actor(self.current, self.clock.now())?)
    }

    async fn verify_command(
        &mut self,
        _: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), Error> {
        if &ai_actor(self.current, self.clock.now())? != current {
            return Err(changed().into());
        }
        Ok(())
    }
}

#[derive(Clone)]
struct StagedQueue {
    proposal_id: String,
    reused: bool,
    now: i64,
    actor: String,
    expected_state: String,
}

struct QueueEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    company: &'a CompanyId,
    request_id: &'a str,
    data: &'a QueueRequestAiInput,
    provider_json: &'a str,
    key: &'a str,
    staged: Option<StagedQueue>,
}

/// Whether the current actor may prepare suggestions. The retained TS path
/// accepted edit capability, the assignee, or an approval relationship; the
/// native equivalent reads the saved request row (requester/assignee) plus the
/// saved approval pool/route.
fn approval_allows(approval_json: Option<&str>, user_id: &str) -> bool {
    let Some(raw) = approval_json else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return false;
    };
    let in_pool = value
        .get("pool")
        .and_then(Value::as_array)
        .is_some_and(|pool| pool.iter().any(|item| item.as_str() == Some(user_id)));
    let in_route = value.get("route").and_then(|route| route.get("steps")).and_then(Value::as_array)
        .is_some_and(|steps| {
            steps
                .iter()
                .any(|step| step.get("userId").and_then(Value::as_str) == Some(user_id))
        });
    in_pool || in_route
}

impl<C: Clock + Sync> PgOwnerCommandEffects for QueueEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query(
            "LOCK TABLE request_ai_proposals,request_ai_usage \
             IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        )
        .execute(&mut *connection)
        .await?;
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let row: Option<RequestRow> = sqlx::query_as(
            "SELECT version,requester_user_id,assignee_user_id,approval_json,description \
             FROM employee_requests WHERE id=$1 AND company_id=$2 FOR UPDATE",
        )
        .bind(self.request_id)
        .bind(self.company.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        let Some((version, requester, assignee, approval, description)) = row else {
            return Err(not_found().into());
        };
        if version != self.data.expected_version {
            return Err(conflict(
                "VERSION_CONFLICT",
                "Save and review the current request before preparing suggestions.",
            )
            .into());
        }
        if description.trim().encode_utf16().count() < 4 {
            return Err(BusinessError::invalid(
                "REQUEST_TEXT_REQUIRED",
                "Save a description of the issue or need before asking AI for suggestions.",
            )
            .into());
        }
        let user = self.current.user_id().as_str();
        let allowed = requester == user
            || assignee.as_deref() == Some(user)
            || approval_allows(approval.as_deref(), user);
        if !allowed {
            return Err(forbidden(
                "AI_STAGE_FORBIDDEN",
                "Only a person preparing or handling this step can request AI suggestions.",
            )
            .into());
        }
        let old: Option<(String, String)> = sqlx::query_as(
            "SELECT id,state FROM request_ai_proposals \
             WHERE company_id=$1 AND request_id=$2 AND source_version=$3 AND provider_json=$4 \
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(self.company.as_str())
        .bind(self.request_id)
        .bind(version)
        .bind(self.provider_json)
        .fetch_optional(&mut *connection)
        .await?;
        let now = self.clock.now().get();
        let actor = actor_json(self.current)?;
        let (proposal_id, reused, state) = match old {
            Some((id, old_state))
                if !self.data.retry || !matches!(old_state.as_str(), "failed" | "stale") =>
            {
                (id, true, old_state)
            }
            Some((id, _)) => (id, true, "queued".to_owned()),
            None => (format!("request-ai-{}", self.key), false, "queued".to_owned()),
        };
        self.staged = Some(StagedQueue {
            proposal_id: proposal_id.clone(),
            reused,
            now,
            actor,
            expected_state: state.clone(),
        });
        Ok(WorkflowOutput {
            version,
            result: CommandJson::from_serializable(&json!({
                "id": self.request_id,
                "proposalId": proposal_id,
                "state": state,
            }))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let staged = self.staged.as_ref().ok_or_else(unavailable)?;
        if staged.reused {
            sqlx::query(REQUEUE)
                .bind(&staged.actor)
                .bind(staged.now)
                .bind(&staged.proposal_id)
                .execute(&mut *connection)
                .await?;
        } else {
            sqlx::query(INSERT_PROPOSAL)
                .bind(&staged.proposal_id)
                .bind(self.company.as_str())
                .bind(self.request_id)
                .bind(self.data.expected_version)
                .bind(self.provider_json)
                .bind(&staged.actor)
                .bind(staged.now)
                .bind(staged.now)
                .execute(&mut *connection)
                .await?;
            // The 15-minute capacity lease uses the UTC year-month bucket.
            let month = month_bucket(staged.now);
            sqlx::query(INSERT_USAGE)
                .bind(&staged.proposal_id)
                .bind(self.company.as_str())
                .bind(self.current.user_id().as_str())
                .bind(month)
                .bind(staged.now + 15 * 60_000)
                .bind(staged.now)
                .execute(&mut *connection)
                .await?;
        }
        sqlx::query(RESERVE_USAGE)
            .bind(staged.now + 15 * 60_000)
            .bind(&staged.proposal_id)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let staged = self.staged.as_ref().ok_or_else(unavailable)?;
        let state: Option<String> = sqlx::query_scalar(
            "SELECT state FROM request_ai_proposals WHERE id=$1 AND company_id=$2",
        )
        .bind(&staged.proposal_id)
        .bind(self.company.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        if state.as_deref() != Some(staged.expected_state.as_str()) {
            return Err(changed().into());
        }
        Ok(())
    }
}

/// UTC `YYYY-MM`, matching the retained `new Date(now).toISOString().slice(0,7)`.
fn month_bucket(now: i64) -> String {
    // Civil date from days since the Unix epoch (Howard Hinnant's algorithm),
    // with the 0000-03-01 epoch shift so the era division stays integral.
    let days = now.div_euclid(1000).div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 }.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}")
}

struct Ids;

impl IdentifierSource for Ids {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}

/// The native drain core. A resolved provider config, a caller-owned Holding
/// writer connection and the caller clock are the only inputs. The provider is
/// called at most once per claimed row while its lease is held, and the Records
/// owner owns the serializable unit and commit. Non-simulation modes fail
/// closed: no fake result is ever written.
pub async fn drain_due_request_ai_on<C: Clock + Send + Sync>(
    config: RequestAiProviderConfig,
    connection: &mut PgConnection,
    clock: &C,
    request_id: Option<&str>,
) -> Result<DrainOutcome, BusinessError> {
    if !matches!(config.mode, RequestAiProviderMode::Simulation) {
        return Err(transport_unavailable());
    }
    let provider = CompositionRequestAiProvider::new(config);
    run_drain_job(connection, clock.now().get(), request_id, &provider).await
}

/// Acquire one Holding writer connection and run [`drain_due_request_ai_on`].
/// This is the entry used by the queue-time simulation and the focused tests.
pub async fn drain_due_request_ai_with_config<C: Clock + Send + Sync>(
    config: RequestAiProviderConfig,
    pool: &DatabasePool,
    clock: &C,
    request_id: Option<&str>,
) -> Result<DrainOutcome, BusinessError> {
    let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
    drain_due_request_ai_on(config, &mut connection, clock, request_id).await
}

struct EventClock(i64);
impl Clock for EventClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

/// Projection-handler entry for one exact `request.ai.prepare` event. Resolves
/// the provider through the reviewed Holding slug and runs the Records-owned
/// bounded drain before the outbox event can be acknowledged.
pub async fn drain_request_ai_for_event(
    pool: &DatabasePool,
    holding_slug: &str,
    request_id: &str,
    now: i64,
) -> Result<(), &'static str> {
    let config = RequestAiProviderConfig::from_env(holding_slug).map_err(|error| error.code)?;
    drain_due_request_ai_with_config(config, pool, &EventClock(now), Some(request_id))
        .await
        .map(|_| ())
        .map_err(|error| error.code)
}

/// Resolve the process provider config for one registered Holding slug and run
/// one bounded drain unit. `request_id` narrows the drain to a single request;
/// `None` drains every due proposal (the durable retry sweep). A missing or
/// partial configuration, or a real provider with no mounted transport, fails
/// closed before any connection is opened.
pub async fn drain_due_request_ai<C: Clock + Send + Sync>(
    holding_slug: &str,
    pool: &DatabasePool,
    clock: &C,
    request_id: Option<&str>,
) -> Result<DrainOutcome, BusinessError> {
    let config = RequestAiProviderConfig::from_env(holding_slug)?;
    drain_due_request_ai_with_config(config, pool, clock, request_id).await
}

pub struct RequestAiService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: RequestAiConfiguration,
    clock: Arc<C>,
    provider_config: Option<RequestAiProviderConfig>,
    /// Holding writer pool used only by the development simulation drain.
    /// Composition injects it; focused use-case tests leave it unset.
    holding: Option<DatabasePool>,
}

impl<C: Clock + Send + Sync + 'static> RequestAiService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: RequestAiConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            provider_config: None,
            holding: None,
        }
    }

    /// Inject a resolved provider config. Composition uses this at mount time
    /// (or falls back to process env); focused tests use the deterministic
    /// double without mutating process globals.
    pub fn with_provider_config(mut self, config: RequestAiProviderConfig) -> Self {
        self.provider_config = Some(config);
        self
    }

    /// Bind the Holding writer pool used by the inline simulation drain. The
    /// queue/status use cases never touch this pool: they run on the caller's
    /// authorized Holding unit via the work authorizer.
    pub fn with_holding_pool(mut self, holding: DatabasePool) -> Self {
        self.holding = Some(holding);
        self
    }

    fn provider_config(&self) -> Result<RequestAiProviderConfig, BusinessError> {
        match &self.provider_config {
            Some(config) => Ok(config.clone()),
            None => RequestAiProviderConfig::from_env(&self.configuration.holding_slug),
        }
    }

    fn provider_json(&self) -> Result<String, BusinessError> {
        self.provider_config()?
            .snapshot_json(self.configuration.company().as_str())
    }

    /// Run one native `request.ai.prepare` drain unit for a queued proposal on
    /// the Holding writer. This is the native counterpart of the retained
    /// inline `runRequestAi` simulation. It is strictly gated to the resolved
    /// deterministic provider: a real provider has no mounted HTTP transport
    /// here and fails closed rather than fabricating a result. A failed drain
    /// is recorded on the proposal by the Records owner; it never turns an
    /// accepted queue command into a failed HTTP response.
    pub async fn drain_request_ai_for(&self, request_id: &str) -> Result<DrainOutcome, BusinessError> {
        let pool = self.holding.as_ref().ok_or_else(unavailable)?;
        drain_due_request_ai_with_config(
            self.provider_config()?,
            pool,
            self.clock.as_ref(),
            Some(request_id),
        )
        .await
    }

    /// `POST /requests/{id}/ai`. Current IAM authority and the command ledger
    /// are both owned by the caller's serializable Holding unit.
    pub async fn queue_request_ai_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request_id: String,
        data: QueueRequestAiInput,
        key: CommandKey,
    ) -> Result<(Value, Value, Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !valid_id(&request_id) || !(1..=9_007_199_254_740_991).contains(&data.expected_version) {
            return Err(BusinessError::invalid(
                "REQUEST_INVALID",
                "Use one bounded employee request and version.",
            )
            .into());
        }
        let provider_json = self.provider_json()?;
        let holding = self.configuration.holding_id().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let wire = CommandJson::from_serializable(&json!({
            "id": request_id,
            "expectedVersion": data.expected_version,
            "retry": data.retry,
        }))?;
        let request = WorkflowRequest {
            key: key.as_str().to_owned(),
            operation: QUEUE_OPERATION.into(),
            record_id: request_id.clone(),
            input: wire,
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                access(),
                RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let request_id = request_id.clone();
                    let data = data;
                    let provider_json = provider_json.clone();
                    let request = request.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let mut authority = AiAuthority {
                            current,
                            request: &request,
                            clock: clock.as_ref(),
                        };
                        let mut effects = QueueEffects {
                            current,
                            clock: clock.as_ref(),
                            company: &company,
                            request_id: &request_id,
                            data: &data,
                            provider_json: &provider_json,
                            key: request.key.as_str(),
                            staged: None,
                        };
                        let mut ids = Ids;
                        let outcome = PgCommandLedger::new(
                            company.clone(),
                            connection,
                            &mut authority,
                            clock.as_ref(),
                            &mut ids,
                        )
                        .execute(&request, &mut effects)
                        .await?;
                        let data: Value = serde_json::from_str(outcome.result.as_str())
                            .map_err(|_| unavailable())?;
                        Ok((data.clone(), context_value(current), data))
                    })
                },
            )
            .await
    }

    /// `GET /requests/{id}/ai`. Read-only authority check on the same Holding
    /// unit; no ledger receipt is written because nothing is mutated.
    pub async fn request_ai_status_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request_id: String,
    ) -> Result<(Value, Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !valid_id(&request_id) {
            return Err(BusinessError::invalid("REQUEST_INVALID", "Use one bounded employee request.")
                .into());
        }
        let provider_json = self.provider_json()?;
        let holding = self.configuration.holding_id().clone();
        let company = self.configuration.company().clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                access(),
                RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let request_id = request_id.clone();
                    let provider_json = provider_json.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let status = request_ai_status(
                            connection,
                            current,
                            &request_id,
                            &provider_json,
                        )
                        .await?;
                        Ok((status, context_value(current)))
                    })
                },
            )
            .await
    }
}

/// Read the retained status projection on the caller's authorized connection.
/// `unavailable` is kept in the response for shape parity; provider failures
/// are returned as business errors by [`RequestAiProviderConfig::from_env`]
/// before this read runs, never swallowed into a fake success.
async fn request_ai_status(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    request_id: &str,
    provider_json: &str,
) -> Result<Value, Error> {
    let company = current.selection().workspace().company_id.as_str();
    let user = current.user_id().as_str();
    let row: Option<(i64, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT version,requester_user_id,assignee_user_id,approval_json \
         FROM employee_requests WHERE id=$1 AND company_id=$2",
    )
    .bind(request_id)
    .bind(company)
    .fetch_optional(&mut *connection)
    .await?;
    let Some((version, requester, assignee, approval)) = row else {
        return Err(not_found().into());
    };
    let allowed = requester == user
        || assignee.as_deref() == Some(user)
        || approval_allows(approval.as_deref(), user);
    let proposal: Option<ProposalRow> = sqlx::query_as(
            "SELECT id,state,source_version,provider_json,error,result_json \
             FROM request_ai_proposals WHERE request_id=$1 AND company_id=$2 \
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(request_id)
        .bind(company)
        .fetch_optional(&mut *connection)
        .await?;
    let (state, proposal_id, error, result) = match proposal {
        None => ("none".to_owned(), Value::Null, Value::Null, Value::Null),
        Some((id, stored_state, source_version, stored_provider, stored_error, stored_result)) => {
            let current_proposal = source_version == version && stored_provider == provider_json;
            if !current_proposal {
                ("stale".to_owned(), Value::Null, Value::Null, Value::Null)
            } else {
                let result = if stored_state == "ready" {
                    stored_result
                        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                        .unwrap_or(Value::Null)
                } else {
                    Value::Null
                };
                (
                    stored_state,
                    Value::String(id),
                    stored_error.map(Value::String).unwrap_or(Value::Null),
                    result,
                )
            }
        }
    };
    Ok(json!({
        "allowed": allowed,
        "unavailable": Value::Null,
        "state": state,
        "proposalId": proposal_id,
        "sourceVersion": version,
        "error": error,
        "result": result,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_input_and_ids_are_bounded() {
        assert!(valid_id("request-1"));
        assert!(!valid_id(""));
        assert!(!valid_id("bad\0id"));
        assert!(!valid_id(&"x".repeat(181)));
        assert_eq!(
            QueueRequestAiInput {
                expected_version: 1,
                retry: false
            },
            QueueRequestAiInput {
                expected_version: 1,
                retry: false
            }
        );
    }

    #[test]
    fn approval_relationship_uses_the_saved_route() {
        let saved = r#"{"pool":["actor"],"route":{"steps":[{"userId":"other"}]}}"#;
        assert!(approval_allows(Some(saved), "actor"));
        assert!(!approval_allows(Some(saved), "stranger"));
        assert!(!approval_allows(Some("not json"), "actor"));
        assert!(!approval_allows(None, "actor"));
    }

    #[test]
    fn month_bucket_matches_the_retained_iso_slice() {
        assert_eq!(month_bucket(0), "1970-01");
        // 2026-11-29T00:00:00Z in milliseconds.
        assert_eq!(month_bucket(1_795_910_400_000), "2026-11");
    }
}

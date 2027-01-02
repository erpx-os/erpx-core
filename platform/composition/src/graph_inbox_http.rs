use crate::graph_approval::TrustedAuthority;
use crate::graph_monitor::READ_PERMISSION as GRAPH_READ_PERMISSION;
use crate::graph_resume::step_key;
use crate::http_scope::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
    AccountPolicy, DeviceProof, RequestAudience,
};
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes,
    header,
    routing::{get, post},
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, UserId,
};
use erpx_workflow_server::public::graph::{EdgeKind, GraphDocument, NodeKind};
use erpx_workflow_server::public::graph_approval::{
    ApprovalDecision, ApprovalScope, ApprovalState, ApprovalStatus, PgGraphApprovalStore,
};
use erpx_workflow_server::public::graph_inbox::{DecideArgs, ResumeArgs, MAX_OPEN};
use erpx_workflow_server::public::graph_revision::PgGraphRevisionStore;
use erpx_workflow_server::public::graph_run::{GraphRunScope, PgGraphRunStore, RunCompleteStepArgs};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use sqlx::PgConnection;
use std::{collections::{BTreeMap, HashSet}, sync::Arc};

type Error = PgTransactionError<BusinessError>;

pub const DECIDE_PERMISSION: &str = "workflow.graph.decide";

const DECIDE_BODY_LIMIT: usize = 64 * 1024;
const LEASE_SPAN: i64 = 600_000;
const PENDING_PAGE: i64 = MAX_OPEN as i64;
const PENDING_SQL: &str = "WITH pending AS (\
 SELECT product,workflow,run_key,node_id,iteration,state,\
 CASE WHEN (state -> 'expiresAt')::text ~ '^-?[0-9]+$' \
 AND char_length(state ->> 'expiresAt') <= 19 \
 THEN CASE WHEN (state ->> 'expiresAt')::numeric \
 BETWEEN '-9223372036854775808'::numeric AND '9223372036854775807'::numeric \
 THEN (state ->> 'expiresAt')::bigint END END AS expires_at,\
 CASE WHEN (state -> 'suspendedAt')::text ~ '^-?[0-9]+$' \
 AND char_length(state ->> 'suspendedAt') <= 19 \
 THEN CASE WHEN (state ->> 'suspendedAt')::numeric \
 BETWEEN '-9223372036854775808'::numeric AND '9223372036854775807'::numeric \
 THEN (state ->> 'suspendedAt')::bigint END END AS suspended_at \
 FROM workflow_graph_approvals \
 WHERE company_id=$1 AND state->>'status'='pending') \
SELECT product,workflow,run_key,node_id,iteration,expires_at,suspended_at \
 FROM pending \
 WHERE expires_at > $2 AND suspended_at IS NOT NULL \
 AND ((state->>'approverUserId')=$3 \
 OR state->'approverPool' @> jsonb_build_array($3::text)) \
 AND ((state->>'phase')='completion' OR (state->>'requesterUserId') <> $3) \
 AND (state->>'assigneeUserId') IS DISTINCT FROM $3 \
 AND ($5::bigint IS NULL OR (expires_at,suspended_at,run_key,node_id,iteration,product,workflow) > \
 ($5::bigint,$6::bigint,$7::text,$8::text,$9::bigint,$10::text,$11::text)) \
 ORDER BY expires_at,suspended_at,run_key,node_id,iteration,product,workflow LIMIT $4";

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_INBOX_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_INBOX_INVALID",
        "Provide a valid graph inbox decision request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_INBOX_HTTP_UNAVAILABLE",
        "The graph inbox service is unavailable.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn valid_scope_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn valid_key(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn integer(value: Option<&Value>) -> Result<i64, BusinessError> {
    value.and_then(Value::as_i64).ok_or_else(invalid)
}

fn text(value: &Value) -> Result<String, BusinessError> {
    value.as_str().map(str::to_owned).ok_or_else(invalid)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DecideBody {
    product: Value,
    workflow: Value,
    #[serde(rename = "runKey")]
    run_key: Value,
    #[serde(rename = "nodeId")]
    node_id: Value,
    iteration: Value,
    #[serde(rename = "expectedRevision")]
    expected_revision: Value,
    action: Value,
    note: Option<Value>,
    #[serde(rename = "idempotencyKey")]
    idempotency_key: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DecideRawBody {
    product: Box<RawValue>,
    workflow: Box<RawValue>,
    #[serde(rename = "runKey")]
    run_key: Box<RawValue>,
    #[serde(rename = "nodeId")]
    node_id: Box<RawValue>,
    iteration: Box<RawValue>,
    #[serde(rename = "expectedRevision")]
    expected_revision: Box<RawValue>,
    action: Box<RawValue>,
    note: Option<Box<RawValue>>,
    #[serde(rename = "idempotencyKey")]
    idempotency_key: Box<RawValue>,
}

#[derive(Debug)]
struct DecideInput {
    product: String,
    workflow: String,
    run_key: String,
    node_id: String,
    iteration: u32,
    expected_revision: u64,
    action: ApprovalDecision,
    note: Option<String>,
    idempotency_key: String,
}

fn decide_input(body: &[u8]) -> Result<DecideInput, BusinessError> {
    let parsed: DecideBody = serde_json::from_slice(body).map_err(|_| invalid())?;
    let iteration = integer(Some(&parsed.iteration))?;
    let expected = integer(Some(&parsed.expected_revision))?;
    let raw: DecideRawBody = serde_json::from_slice(body).map_err(|_| invalid())?;
    let raw_text = |raw: &RawValue| -> Result<String, BusinessError> {
        serde_json::from_str::<String>(raw.get()).map_err(|_| invalid())
    };
    if raw_text(&raw.product)? != text(&parsed.product)?
        || raw_text(&raw.workflow)? != text(&parsed.workflow)?
        || raw_text(&raw.run_key)? != text(&parsed.run_key)?
        || raw_text(&raw.node_id)? != text(&parsed.node_id)?
        || raw_text(&raw.action)? != text(&parsed.action)?
        || raw_text(&raw.idempotency_key)? != text(&parsed.idempotency_key)?
        || integer(serde_json::from_str::<Value>(raw.iteration.get()).ok().as_ref())? != iteration
        || integer(serde_json::from_str::<Value>(raw.expected_revision.get()).ok().as_ref())
            ? != expected
    {
        return Err(invalid());
    }
    let note = match &parsed.note {
        None | Some(Value::Null) => None,
        Some(value) => Some(text(value)?),
    };
    if let Some(note) = &note {
        if note.chars().count() > 2048 {
            return Err(invalid());
        }
        match &raw.note {
            Some(raw) if raw_text(raw)? != *note => return Err(invalid()),
            None if parsed.note.is_some() => return Err(invalid()),
            _ => {}
        }
    }
    let product = text(&parsed.product)?;
    let workflow = text(&parsed.workflow)?;
    let run_key = text(&parsed.run_key)?;
    let node_id = text(&parsed.node_id)?;
    let idempotency_key = text(&parsed.idempotency_key)?;
    if !valid_scope_id(&product)
        || !valid_scope_id(&workflow)
        || !valid_scope_id(&run_key)
        || !valid_scope_id(&node_id)
        || !valid_key(&idempotency_key)
        || iteration < 0
        || iteration > i64::from(u32::MAX)
        || expected < 0
    {
        return Err(invalid());
    }
    let action = match text(&parsed.action)?.as_str() {
        "approve" => ApprovalDecision::Approve,
        "reject" => ApprovalDecision::Reject,
        _ => return Err(invalid()),
    };
    Ok(DecideInput {
        product,
        workflow,
        run_key,
        node_id,
        iteration: iteration as u32,
        expected_revision: expected as u64,
        action,
        note,
        idempotency_key,
    })
}

struct GraphInboxActor {
    user_id: UserId,
}

fn check_context(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
    company: &CompanyId,
    permission: &str,
) -> Result<GraphInboxActor, BusinessError> {
    let workspace = current.selection().workspace();
    if current.holding_id() != holding || workspace.company_id != *company {
        return Err(scope());
    }
    current.require_permission(permission)?;
    Ok(GraphInboxActor {
        user_id: current.user_id().clone(),
    })
}

#[derive(Clone, Copy)]
enum Kind {
    List,
    Decide,
}

fn permission(kind: Kind) -> &'static str {
    match kind {
        Kind::List => GRAPH_READ_PERMISSION,
        Kind::Decide => DECIDE_PERMISSION,
    }
}

fn access_request(kind: Kind) -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: permission(kind).into(),
        module: None,
        destination: "workflow".into(),
        api: true,
    }
}

fn is_mutation(kind: Kind) -> bool {
    matches!(kind, Kind::Decide)
}

#[derive(Clone, Copy)]
struct GraphInboxSources(Kind);

fn lock_statement(kind: Kind) -> &'static str {
    match kind {
        Kind::List => "LOCK TABLE public.workflow_graph_approvals IN SHARE MODE",
        Kind::Decide => {
            "LOCK TABLE public.workflow_graph_approvals IN SHARE ROW EXCLUSIVE MODE"
        }
    }
}

impl HoldingWorkSourcePreparation for GraphInboxSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            sqlx::query(lock_statement(self.0))
                .execute(&mut *connection)
                .await?;
            Ok(())
        })
    }
}

#[derive(Clone)]
pub struct GraphInboxConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl GraphInboxConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }
}

async fn db_now(connection: &mut PgConnection) -> Result<i64, Error> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint",
    )
    .fetch_one(&mut *connection)
    .await?)
}

fn lease_token(user_id: &str, run_key: &str, now: i64) -> String {
    let mut token = format!("graph-inbox:{user_id}:{run_key}:{now}");
    while token.chars().count() < 16 {
        token.push('x');
    }
    token.chars().take(200).collect()
}

fn next_node(document: &GraphDocument, node_id: &str) -> Result<String, BusinessError> {
    if !document
        .node(node_id)
        .is_some_and(|node| node.kind == NodeKind::Approval)
    {
        return Err(invalid());
    }
    let mut targets: Vec<&str> = Vec::new();
    for edge in &document.edges {
        if edge.kind == EdgeKind::Next && edge.from == node_id && !targets.contains(&edge.to.as_str()) {
            targets.push(edge.to.as_str());
        }
    }
    match targets.as_slice() {
        [target] => Ok((*target).to_owned()),
        _ => Err(invalid()),
    }
}

fn status_text(status: ApprovalStatus) -> &'static str {
    match status {
        ApprovalStatus::Pending => "pending",
        ApprovalStatus::Approved => "approved",
        ApprovalStatus::Rejected => "rejected",
        ApprovalStatus::Expired => "expired",
    }
}

fn approval_json(state: &ApprovalState, product: &str, workflow: &str) -> Value {
    let scope = state.scope();
    serde_json::json!({
        "product": product,
        "workflow": workflow,
        "runKey": scope.run_id(),
        "nodeId": scope.node_id(),
        "iteration": scope.iteration(),
        "expiresAt": state.expires_at(),
        "revision": state.revision(),
        "phase": state.phase(),
        "status": status_text(state.status()),
    })
}

pub struct GraphInboxService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: GraphInboxConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> GraphInboxService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: GraphInboxConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        &self.configuration.company
    }

    async fn execute<Input, F>(
        &self,
        kind: Kind,
        host: &str,
        proof: DeviceProof,
        input: Input,
        action: F,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> PgWorkFuture<'c, Value, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                access_request(kind),
                GraphInboxSources(kind),
                action,
            )
            .await
    }

    pub async fn inbox_list<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.execute(
            Kind::List,
            host,
            proof,
            input,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                Box::pin(async move {
                    let actor = check_context(current, &holding, &company, GRAPH_READ_PERMISSION)
                        .map_err(PgTransactionError::Business)?;
                    let now = clock.now().get();
                    let decider = actor.user_id.as_str().to_owned();
                    let mut authority = TrustedAuthority::from_context(current);
                    let mut emitted: Vec<(ApprovalState, String, String)> = Vec::new();
                    let mut seen: HashSet<ApprovalScope> = HashSet::new();
                    let mut cursor: Option<(i64, i64, String, String, i64, String, String)> =
                        None;
                    loop {
                        let rows = sqlx::query_as::<_, (String, String, String, String, i64, i64, i64)>(
                            PENDING_SQL,
                        )
                        .bind(company.as_str())
                        .bind(now)
                        .bind(decider.as_str())
                        .bind(PENDING_PAGE)
                        .bind(cursor.as_ref().map(|c| c.0))
                        .bind(cursor.as_ref().map(|c| c.1))
                        .bind(cursor.as_ref().map(|c| c.2.clone()))
                        .bind(cursor.as_ref().map(|c| c.3.clone()))
                        .bind(cursor.as_ref().map(|c| c.4))
                        .bind(cursor.as_ref().map(|c| c.5.clone()))
                        .bind(cursor.as_ref().map(|c| c.6.clone()))
                        .fetch_all(&mut *connection)
                        .await?;
                        if rows.is_empty() {
                            break;
                        }
                        let full = rows.len() as i64 == PENDING_PAGE;
                        cursor = rows.last().map(|r| {
                            (
                                r.5,
                                r.6,
                                r.2.clone(),
                                r.3.clone(),
                                r.4,
                                r.0.clone(),
                                r.1.clone(),
                            )
                        });
                        let mut scopes: BTreeMap<(String, String, u32), (String, String)> =
                            BTreeMap::new();
                        let mut keys: Vec<(GraphRunScope, &str, u32)> = Vec::new();
                        for (product, workflow, run_key, node_id, iteration, _, _) in &rows {
                            let Ok(iteration) = u32::try_from(*iteration) else {
                                continue;
                            };
                            scopes
                                .entry((run_key.clone(), node_id.clone(), iteration))
                                .or_insert_with(|| (product.clone(), workflow.clone()));
                            keys.push((
                                GraphRunScope {
                                    company: company.clone(),
                                    product: product.clone(),
                                    workflow: workflow.clone(),
                                    run_key: run_key.clone(),
                                },
                                node_id.as_str(),
                                iteration,
                            ));
                        }
                        if !keys.is_empty() {
                            let open = authority
                                .open_live_persisted(
                                    connection,
                                    &keys,
                                    company.as_str(),
                                    decider.as_str(),
                                    now,
                                    MAX_OPEN,
                                )
                                .await?;
                            for state in open {
                                if emitted.len() >= MAX_OPEN {
                                    break;
                                }
                                if !seen.insert(state.scope().clone()) {
                                    continue;
                                }
                                let scope = state.scope();
                                let (product, workflow) = scopes
                                    .get(&(
                                        scope.run_id().to_owned(),
                                        scope.node_id().to_owned(),
                                        scope.iteration(),
                                    ))
                                    .cloned()
                                    .unwrap_or_default();
                                emitted.push((state, product, workflow));
                            }
                        }
                        if emitted.len() >= MAX_OPEN || !full {
                            break;
                        }
                    }
                    let items = emitted
                        .iter()
                        .map(|(state, product, workflow)| approval_json(state, product, workflow))
                        .collect::<Vec<_>>();
                    Ok(serde_json::json!({ "items": items }))
                })
            },
        )
        .await
    }

    pub async fn inbox_decide<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        body: Arc<Vec<u8>>,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.execute(
            Kind::Decide,
            host,
            proof,
            input,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let body = body.clone();
                Box::pin(async move {
                    let actor = check_context(current, &holding, &company, DECIDE_PERMISSION)
                        .map_err(PgTransactionError::Business)?;
                    let dto = decide_input(&body).map_err(PgTransactionError::Business)?;
                    let user_id = actor.user_id.as_str().to_owned();
                    let run_scope = GraphRunScope {
                        company: company.clone(),
                        product: dto.product.clone(),
                        workflow: dto.workflow.clone(),
                        run_key: dto.run_key.clone(),
                    };
                    let runs = PgGraphRunStore::new();
                    let loaded = runs
                        .load(connection, &run_scope)
                        .await?
                        .ok_or_else(|| PgTransactionError::Business(not_found()))?;
                    let approval_scope = ApprovalScope::new(
                        company.as_str(),
                        &dto.run_key,
                        &dto.node_id,
                        dto.iteration,
                    )
                    .map_err(PgTransactionError::Business)?;
                    let decide_now = clock.now().get();
                    let stored = PgGraphApprovalStore::new()
                        .load_locked(connection, &run_scope, &dto.node_id, dto.iteration)
                        .await?;
                    if let Some(state) = &stored {
                        if state.status() != ApprovalStatus::Pending {
                            let mut authority = TrustedAuthority::from_context(current);
                            let prior = authority
                                .decide(
                                    state,
                                    DecideArgs {
                                        expected_revision: dto.expected_revision,
                                        scope: &approval_scope,
                                        decider: &user_id,
                                        action: dto.action,
                                        note: dto.note.as_deref().unwrap_or(""),
                                        key: &dto.idempotency_key,
                                        now: decide_now,
                                    },
                                )
                                .await
                                .map_err(PgTransactionError::Business)?;
                            let scope = prior.scope();
                            return Ok(serde_json::json!({
                                "product": dto.product,
                                "workflow": dto.workflow,
                                "runKey": scope.run_id(),
                                "nodeId": scope.node_id(),
                                "iteration": scope.iteration(),
                                "status": status_text(prior.status()),
                                "decision": match dto.action {
                                    ApprovalDecision::Approve => "approve",
                                    ApprovalDecision::Reject => "reject",
                                },
                                "revision": prior.revision(),
                                "checkpointRevision": loaded.checkpoint.revision(),
                                "cursorNode": loaded.checkpoint.current_node(),
                                "runStatus": loaded.status,
                            }));
                        }
                    }
                    if loaded.checkpoint.current_node() != Some(dto.node_id.as_str())
                        || loaded.checkpoint.is_finished()
                    {
                        return Err(PgTransactionError::Business(invalid()));
                    }
                    let revision = PgGraphRevisionStore::new()
                        .revision(
                            connection,
                            &company,
                            &dto.product,
                            &dto.workflow,
                            loaded.version,
                        )
                        .await?
                        .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
                    if revision.company != company
                        || revision.product != dto.product
                        || revision.workflow != dto.workflow
                        || revision.version != loaded.version
                    {
                        return Err(PgTransactionError::Business(unavailable()));
                    }
                    revision.validate().map_err(PgTransactionError::Business)?;
                    let next = next_node(&revision.document, &dto.node_id)
                        .map_err(PgTransactionError::Business)?;
                    let lease_now = db_now(connection).await?;
                    let token = lease_token(&user_id, &dto.run_key, lease_now);
                    let leased = runs
                        .acquire_lease(
                            connection,
                            &run_scope,
                            &token,
                            lease_now,
                            lease_now + LEASE_SPAN,
                        )
                        .await?;
                    let key = step_key(
                        &run_scope,
                        &dto.node_id,
                        leased.checkpoint.steps().len(),
                    );
                    let mut authority = TrustedAuthority::from_context(current);
                    let decided = authority
                        .decide_and_resume_persisted(
                            connection,
                            &run_scope,
                            DecideArgs {
                                expected_revision: dto.expected_revision,
                                scope: &approval_scope,
                                decider: &user_id,
                                action: dto.action,
                                note: dto.note.as_deref().unwrap_or(""),
                                key: &dto.idempotency_key,
                                now: decide_now,
                            },
                            ResumeArgs {
                                checkpoint: &leased.checkpoint,
                                checkpoint_revision: leased.checkpoint.revision(),
                                checkpoint_scope: &leased.checkpoint.scope(),
                                lease_generation: leased.checkpoint.lease_generation(),
                                step_key: &key,
                                next_node: Some(&next),
                            },
                        )
                        .await?;
                    if dto.action == ApprovalDecision::Approve
                        && decided.checkpoint != leased.checkpoint
                    {
                        let complete_now = db_now(connection).await?;
                        let completed = runs
                            .complete_step(
                                connection,
                                RunCompleteStepArgs {
                                    scope: &run_scope,
                                    owner_token: &token,
                                    expected_revision: leased.checkpoint.revision(),
                                    node_id: &dto.node_id,
                                    step_key: &key,
                                    output: "approved",
                                    next_node: Some(&next),
                                    now: complete_now,
                                },
                            )
                            .await?;
                        if completed.checkpoint != decided.checkpoint {
                            return Err(PgTransactionError::Business(unavailable()));
                        }
                    }
                    let release_now = db_now(connection).await?;
                    let released = runs
                        .release_lease(connection, &run_scope, &token, release_now)
                        .await?;
                    let scope = decided.approval.scope();
                    Ok(serde_json::json!({
                        "product": dto.product,
                        "workflow": dto.workflow,
                        "runKey": scope.run_id(),
                        "nodeId": scope.node_id(),
                        "iteration": scope.iteration(),
                        "status": status_text(decided.approval.status()),
                        "decision": match dto.action {
                            ApprovalDecision::Approve => "approve",
                            ApprovalDecision::Reject => "reject",
                        },
                        "revision": decided.approval.revision(),
                        "checkpointRevision": decided.checkpoint.revision(),
                        "cursorNode": decided.checkpoint.current_node(),
                        "runStatus": released.status,
                    }))
                })
            },
        )
        .await
    }
}

pub struct GraphInboxTarget<C> {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub service: Arc<GraphInboxService<C>>,
}

struct GraphInboxState<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: BTreeMap<(String, String, String), GraphInboxTarget<C>>,
}

pub fn graph_inbox_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<GraphInboxTarget<C>>,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let mut registered = BTreeMap::new();
    for target in targets {
        if target.host.is_empty() || target.holding_slug.is_empty() || target.origin.is_empty() {
            return Err(BusinessError::invalid(
                "GRAPH_INBOX_HTTP_CONFIGURATION_INVALID",
                "Configure distinct actual Holding hosts, slugs and origins.",
            ));
        }
        let key = (
            target.host.clone(),
            target.holding_slug.clone(),
            target.service.company().as_str().to_owned(),
        );
        if registered.insert(key, target).is_some() {
            return Err(BusinessError::invalid(
                "GRAPH_INBOX_HTTP_CONFIGURATION_INVALID",
                "Configure distinct actual Graph Company targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/graph/inbox",
            get(list_handler::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/graph/inbox/decisions",
            post(decide_handler::<C>),
        )
        .with_state(Arc::new(GraphInboxState {
            policy,
            scopes,
            targets: registered,
        })))
}

fn workspace_input(
    scopes: Arc<dyn BusinessScopeSlugs>,
    headers: HeaderMap,
    company: CompanyId,
    mutation: bool,
) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static {
    move || {
        let (branch_slug, department_slug) = scopes.slugs(&headers)?;
        let captured =
            CapturedHoldingMutation::capture(&headers, branch_slug, department_slug);
        if mutation {
            let request = captured.resolve()?;
            if request.company_id != company {
                return Err(changed());
            }
            Ok(request)
        } else {
            captured.resolve_read(company)
        }
    }
}

async fn list_handler<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<GraphInboxState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    handle(state, slug, request, Kind::List).await
}

async fn decide_handler<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<GraphInboxState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    handle(state, slug, request, Kind::Decide).await
}

async fn handle<C: Clock + Send + Sync + 'static>(
    state: Arc<GraphInboxState<C>>,
    slug: String,
    request: Request,
    kind: Kind,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?.ok_or_else(not_found)?;
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            host,
            &slug,
            request.headers(),
        )?;
        let mutation = is_mutation(kind);
        if mutation
            && unique_request_header(request.headers(), "origin")? != Some(target.origin.as_str())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let host = inbound.host().to_owned();
        let proof = inbound.into_proof();
        let company = target.service.company().clone();
        let input = workspace_input(
            state.scopes.clone(),
            request.headers().clone(),
            company,
            mutation,
        );
        let service = target.service.clone();
        let data = match kind {
            Kind::List => service.inbox_list(&host, proof, input).await,
            Kind::Decide => {
                let body = read_body(request, DECIDE_BODY_LIMIT).await?;
                service.inbox_decide(&host, proof, input, body).await
            }
        };
        data.map_err(business)
    }
    .await;
    let status = match kind {
        Kind::List => StatusCode::OK,
        Kind::Decide => StatusCode::OK,
    };
    match result {
        Ok(data) => private((status, Json(serde_json::json!({"data": data}))).into_response()),
        Err(error) => failure(error),
    }
}

async fn read_body(request: Request, limit: usize) -> Result<Arc<Vec<u8>>, BusinessError> {
    to_bytes(request.into_body(), limit)
        .await
        .map(|bytes| Arc::new(bytes.to_vec()))
        .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))
}

fn private(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn failure(error: BusinessError) -> Response {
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
    if status == StatusCode::NOT_FOUND {
        private((status, "Not found.").into_response())
    } else {
        private(
            (
                status,
                Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
            )
                .into_response(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::AssignmentId;

    struct FixedScopes;

    impl BusinessScopeSlugs for FixedScopes {
        fn slugs(
            &self,
            _headers: &HeaderMap,
        ) -> Result<(Option<String>, Option<String>), BusinessError> {
            Ok((Some("north".to_owned()), Some("engineering".to_owned())))
        }
    }

    fn company() -> CompanyId {
        CompanyId::new("company").unwrap()
    }

    fn stamped(
        company: Option<&str>,
        revision: Option<&str>,
        assignment: Option<&str>,
        version: Option<&str>,
    ) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", company),
            ("x-erpx-context-revision", revision),
            ("x-erpx-context-assignment", assignment),
            ("x-erpx-context-assignment-version", version),
        ] {
            if let Some(value) = value {
                headers.insert(name, HeaderValue::from_str(value).unwrap());
            }
        }
        headers
    }

    fn complete() -> HeaderMap {
        stamped(Some("company"), Some("7"), Some("grant"), Some("3"))
    }

    fn decide_body(extra: Option<(&str, Value)>) -> Vec<u8> {
        let mut value = serde_json::json!({
            "product": "finance",
            "workflow": "approve",
            "runKey": "run-1",
            "nodeId": "a",
            "iteration": 0,
            "expectedRevision": 0,
            "action": "approve",
            "idempotencyKey": "key-1",
        });
        if let Some((key, claim)) = extra {
            value.as_object_mut().unwrap().insert(key.to_owned(), claim);
        }
        serde_json::to_vec(&value).unwrap()
    }

    #[test]
    fn decide_accepts_only_run_scope_and_decision_fields() {
        let parsed = decide_input(&decide_body(None)).unwrap();
        assert_eq!(parsed.run_key, "run-1");
        assert_eq!(parsed.node_id, "a");
        assert_eq!(parsed.action, ApprovalDecision::Approve);
        assert_eq!(parsed.note, None);
    }

    #[test]
    fn decide_rejects_identity_claims_and_extra_keys() {
        for claim in ["userId", "companyId", "decider", "decidedBy", "holdingId"] {
            let body = decide_body(Some((claim, serde_json::json!("x"))));
            assert_eq!(
                decide_input(&body).unwrap_err().code,
                "GRAPH_INBOX_INVALID",
                "{claim}"
            );
        }
    }

    #[test]
    fn decide_rejects_fractional_negative_and_unknown_action_values() {
        for body in [
            serde_json::json!({"product":"finance","workflow":"approve","runKey":"run-1","nodeId":"a","iteration":1.5,"expectedRevision":0,"action":"approve","idempotencyKey":"key-1"}),
            serde_json::json!({"product":"finance","workflow":"approve","runKey":"run-1","nodeId":"a","iteration":0,"expectedRevision":-1,"action":"approve","idempotencyKey":"key-1"}),
            serde_json::json!({"product":"finance","workflow":"approve","runKey":"run-1","nodeId":"a","iteration":0,"expectedRevision":0,"action":"maybe","idempotencyKey":"key-1"}),
            serde_json::json!({"product":"finance","workflow":"approve","runKey":"run-1","nodeId":"a","iteration":0,"expectedRevision":0,"action":"approve","idempotencyKey":"has space"}),
        ] {
            assert_eq!(
                decide_input(&serde_json::to_vec(&body).unwrap()).unwrap_err().code,
                "GRAPH_INBOX_INVALID",
                "{body}"
            );
        }
    }

    #[test]
    fn decide_rejects_duplicate_and_escaped_duplicate_keys() {
        for body in [
            br#"{"product":"finance","product":"ops","workflow":"approve","runKey":"run-1","nodeId":"a","iteration":0,"expectedRevision":0,"action":"approve","idempotencyKey":"key-1"}"#.as_slice(),
            br#"{"product":"finance","workflow":"approve","runKey":"run-1","nodeId":"a","iteration":0,"expectedRevision":0,"action":"approve","action":"reject","idempotencyKey":"key-1"}"#.as_slice(),
            br#"{"product":"finance","workflow":"approve","runKey":"run-1","nodeId":"a","iteration":0,"expectedRevision":0,"action":"approve","idempotencyKey":"key-1","\u0061ction":"reject"}"#.as_slice(),
        ] {
            assert_eq!(
                decide_input(body).unwrap_err().code,
                "GRAPH_INBOX_INVALID",
                "{}",
                String::from_utf8_lossy(body)
            );
        }
    }

    #[test]
    fn list_uses_the_read_permission_and_decide_uses_the_decide_permission() {
        assert_eq!(permission(Kind::List), "workflow.graph.read");
        assert_eq!(permission(Kind::Decide), "workflow.graph.decide");
        assert!(!is_mutation(Kind::List));
        assert!(is_mutation(Kind::Decide));
    }

    #[test]
    fn access_requests_carry_the_operation_permission() {
        use std::collections::BTreeSet;
        let read = BTreeSet::from(["workflow.graph.read".to_owned()]);
        let decide = BTreeSet::from(["workflow.graph.decide".to_owned()]);
        let list = access_request(Kind::List);
        assert!(list.permission.is_satisfied_by(&read));
        assert!(!list.permission.is_satisfied_by(&decide));
        assert!(list.permission.is_satisfied_by(&BTreeSet::from([
            "workflow.graph.read".to_owned(),
            "workflow.graph.decide".to_owned(),
        ])));
        let action = access_request(Kind::Decide);
        assert!(action.permission.is_satisfied_by(&decide));
        assert!(!action.permission.is_satisfied_by(&read));
        assert_eq!(action.module, None);
        assert_eq!(action.destination, "workflow");
        assert!(action.api);
    }

    #[test]
    fn reads_lock_shared_and_decide_locks_share_row_exclusive() {
        assert!(lock_statement(Kind::List).ends_with("IN SHARE MODE"));
        assert!(!lock_statement(Kind::List).contains("EXCLUSIVE"));
        assert!(lock_statement(Kind::Decide).ends_with("IN SHARE ROW EXCLUSIVE MODE"));
        assert!(lock_statement(Kind::List).contains("workflow_graph_approvals"));
        assert!(lock_statement(Kind::Decide).contains("workflow_graph_approvals"));
        assert!(!lock_statement(Kind::Decide).contains("NOWAIT"));
    }

    #[test]
    fn lease_tokens_stay_within_store_bounds() {
        for (user, run_key) in [("u", "r"), ("user-1", "run-key-1"), ("x", "y")] {
            let token = lease_token(user, run_key, 1_800_000_000_000);
            assert!((16..=200).contains(&token.chars().count()), "{token}");
            assert!(!token.chars().any(char::is_control), "{token}");
        }
    }

    #[test]
    fn mutation_captures_the_stamped_work_context() {
        let request = workspace_input(Arc::new(FixedScopes), complete(), company(), true)()
            .unwrap();
        assert_eq!(request.company_id, company());
        assert!(request.mutation);
        assert_eq!(request.branch_slug.as_deref(), Some("north"));
        assert_eq!(request.department_slug.as_deref(), Some("engineering"));
        let expected = request.expected.unwrap();
        assert_eq!(expected.revision, 7);
        assert_eq!(
            expected.assignment_id,
            AssignmentId::new("grant").unwrap()
        );
        assert_eq!(expected.assignment_version, 3);
    }

    #[test]
    fn mutation_rejects_missing_stamps_as_changed() {
        for headers in [
            stamped(None, None, None, None),
            stamped(Some("company"), None, Some("grant"), Some("3")),
            stamped(Some("company"), Some("7"), None, Some("3")),
            stamped(Some("company"), Some("7"), Some("grant"), None),
        ] {
            let error = workspace_input(Arc::new(FixedScopes), headers, company(), true)()
                .unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }
}

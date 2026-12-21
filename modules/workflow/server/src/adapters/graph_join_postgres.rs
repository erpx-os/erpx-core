use super::graph_revision_postgres::PgGraphRevisionStore;
use crate::domain::default_workflow::MAX_VERSION;
use crate::domain::graph_checkpoint::CheckpointState;
use crate::domain::graph_document::{EdgeKind, GraphDocument, NodeKind};
use crate::domain::graph_join::{JoinScope, JoinState, JoinStatus};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};
use std::collections::{HashSet, VecDeque};

type Error = PgTransactionError<BusinessError>;

const JOIN_BY_KEY: &str = "SELECT company_id,product,workflow,run_key,node_id,iteration,state,status,revision,version,created_at,updated_at,joined_at \
 FROM workflow_graph_joins WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND node_id=$5 AND iteration=$6";
const JOIN_FOR_UPDATE: &str = "SELECT company_id,product,workflow,run_key,node_id,iteration,state,status,revision,version,created_at,updated_at,joined_at \
 FROM workflow_graph_joins WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND node_id=$5 AND iteration=$6 FOR UPDATE";
const LOCK_RUN: &str = "SELECT status,version,lease_token,lease_fence,lease_until,output FROM workflow_graph_runs \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 FOR UPDATE";
const RUN_PIN: &str = "SELECT version,lease_fence,output FROM workflow_graph_runs \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4";
const MIGRATIONS_BY_RUN: &str = "SELECT from_version,to_version,migrated_output \
 FROM workflow_graph_migrations WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY from_version";
const JOINS_BY_RUN: &str = "SELECT company_id,product,workflow,run_key,node_id,iteration,state,status,revision,version,created_at,updated_at,joined_at \
 FROM workflow_graph_joins WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY node_id,iteration";
const INSERT_JOIN: &str = "INSERT INTO workflow_graph_joins(company_id,product,workflow,run_key,node_id,iteration,state,status,revision,version,created_at,updated_at,joined_at) \
 VALUES($1,$2,$3,$4,$5,$6,$7,'pending',0,1,$8,$8,NULL) \
 ON CONFLICT(company_id,product,workflow,run_key,node_id,iteration) DO NOTHING";
const UPDATE_JOIN: &str = "UPDATE workflow_graph_joins SET state=$7,status=$8,revision=$9,version=$10,joined_at=$11,updated_at=$12 \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND node_id=$5 AND iteration=$6 \
 AND revision=$13 AND version=$14 AND updated_at<=$12";
const STEPS_BY_BRANCH: &str = "SELECT company_id,product,workflow,run_key,join_id,iteration,branch_id,seq,step_key,node_id,next_node,output,lease_fence,created_at \
 FROM workflow_graph_branch_steps WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND join_id=$5 AND iteration=$6 AND branch_id=$7 ORDER BY seq";
const INSERT_BRANCH_STEP: &str = "INSERT INTO workflow_graph_branch_steps(company_id,product,workflow,run_key,join_id,iteration,branch_id,seq,step_key,node_id,next_node,output,lease_fence,created_at) \
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)";
const MAX_OUTPUT_BYTES: usize = 524_288;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_JOIN_INVALID",
        "A scoped graph join with a valid run, node, iteration, branches, and time is required.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_JOIN_NOT_FOUND",
        "The graph join does not exist in this scope.",
    )
}

fn run_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_JOIN_RUN_NOT_FOUND",
        "The graph run does not exist in this scope.",
    )
}

fn lease_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_JOIN_LEASE_STALE",
        "The caller does not hold the current graph run lease.",
    )
}

fn run_terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_JOIN_RUN_TERMINATED",
        "The graph run has already finished; no join can be forked or receive receipts for it.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_JOIN_CONFLICT",
        "A different graph join already exists for this node and iteration.",
    )
}

fn revision_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_JOIN_REVISION_CONFLICT",
        "The graph join changed; reload it and retry the receipt.",
    )
}

fn step_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_JOIN_STEP_INVALID",
        "A branch step with a registered branch, pinned edge, step key, and output is required.",
    )
}

fn step_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_JOIN_STEP_CONFLICT",
        "A different branch step already exists for this step key.",
    )
}

fn cursor_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_JOIN_STEP_CURSOR_CONFLICT",
        "The branch step cursor changed; reload the branch steps and retry.",
    )
}

fn branch_received() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_JOIN_BRANCH_RECEIVED",
        "The branch has already been received; no branch step can be appended.",
    )
}

fn run_not_running() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_JOIN_RUN_NOT_RUNNING",
        "The graph run is not running; no branch step can be appended.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_JOIN_SOURCE_INVALID",
        "The stored graph join is invalid.",
    )
}

fn legacy_receipts_blocked() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_JOIN_LEGACY_RECEIPTS_BLOCKED",
        "A durable graph join has persisted branch receipts without branch-step proof under the pinned revision; cutover is blocked for this scope until the receipts are reconciled.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn valid_node(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn valid_branch(value: &str) -> bool {
    valid_node(value)
}

fn valid_token(value: &str) -> bool {
    (16..=200).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn valid_revision(revision: i64) -> bool {
    (0..=MAX_VERSION).contains(&revision)
}

fn valid_status(status: &str) -> bool {
    matches!(status, "pending" | "joined")
}

fn valid_version(version: i64) -> bool {
    (1..=MAX_VERSION).contains(&version)
}

fn valid_fence(fence: i64) -> bool {
    (1..=MAX_VERSION).contains(&fence)
}

fn output_ok(output: &Value) -> bool {
    serde_json::to_string(output).is_ok_and(|text| text.len() <= MAX_OUTPUT_BYTES)
}

fn is_terminal_run(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "cancelled")
}

fn is_active_run(status: &str) -> bool {
    matches!(status, "pending" | "running" | "paused")
}

fn revision_i64(revision: u64) -> Result<i64, BusinessError> {
    i64::try_from(revision)
        .ok()
        .filter(|value| valid_revision(*value))
        .ok_or_else(invalid)
}

fn iteration_i64(iteration: u32) -> Result<i64, BusinessError> {
    let value = i64::from(iteration);
    if valid_revision(value) {
        Ok(value)
    } else {
        Err(invalid())
    }
}

fn require_transaction(connection: &PgConnection) -> Result<(), Error> {
    if connection.is_in_transaction() {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "GRAPH_JOIN_TRANSACTION_REQUIRED",
            "A caller transaction is required.",
        )
        .into())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphJoinScope {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub node_id: String,
    pub iteration: u32,
}

impl GraphJoinScope {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if valid_id(self.company.as_str())
            && valid_id(&self.product)
            && valid_id(&self.workflow)
            && valid_id(&self.run_key)
            && valid_node(&self.node_id)
            && iteration_i64(self.iteration).is_ok()
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    fn domain_scope(&self) -> Result<JoinScope, BusinessError> {
        JoinScope::new(
            self.company.as_str(),
            &self.run_key,
            &self.node_id,
            self.iteration,
        )
        .map_err(|_| invalid())
    }

    fn iteration_value(&self) -> Result<i64, BusinessError> {
        iteration_i64(self.iteration)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphJoin {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub node_id: String,
    pub iteration: u32,
    pub state: JoinState,
    pub status: String,
    pub revision: i64,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub joined_at: Option<i64>,
}

impl GraphJoin {
    pub fn scope(&self) -> GraphJoinScope {
        GraphJoinScope {
            company: self.company.clone(),
            product: self.product.clone(),
            workflow: self.workflow.clone(),
            run_key: self.run_key.clone(),
            node_id: self.node_id.clone(),
            iteration: self.iteration,
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.scope().validate().is_err()
            || !valid_status(&self.status)
            || !valid_revision(self.revision)
            || self.version != self.revision + 1
            || self.created_at <= 0
            || self.updated_at < self.created_at
            || !times_coherent(
                &self.status,
                self.joined_at,
                self.created_at,
                self.state.is_joined(),
            )
            || !state_coherent(&self.scope(), &self.state, self.revision, &self.status)
        {
            return Err(invalid());
        }
        Ok(())
    }
}

fn times_coherent(status: &str, joined_at: Option<i64>, created_at: i64, joined: bool) -> bool {
    match (status, joined_at, joined) {
        ("pending", None, false) => true,
        ("joined", Some(at), true) => at >= created_at,
        _ => false,
    }
}

fn state_coherent(scope: &GraphJoinScope, state: &JoinState, revision: i64, status: &str) -> bool {
    let Ok(domain) = scope.domain_scope() else {
        return false;
    };
    if state.scope() != &domain || revision_i64(state.revision()).ok() != Some(revision) {
        return false;
    }
    match state.status() {
        JoinStatus::Pending => status == "pending",
        JoinStatus::Joined => status == "joined",
    }
}

fn status_of(state: &JoinState) -> &'static str {
    match state.status() {
        JoinStatus::Pending => "pending",
        JoinStatus::Joined => "joined",
    }
}

fn encode(state: &JoinState) -> Result<Value, BusinessError> {
    serde_json::to_value(state).map_err(|_| invalid())
}

#[allow(clippy::too_many_arguments)]
fn join_from_stored(
    company: &str,
    product: &str,
    workflow: &str,
    run_key: &str,
    node_id: &str,
    iteration: i64,
    state_json: &Value,
    status: &str,
    revision: i64,
    version: i64,
    created_at: i64,
    updated_at: i64,
    joined_at: Option<i64>,
) -> Result<GraphJoin, Error> {
    if iteration < 0
        || !valid_revision(iteration)
        || !valid_status(status)
        || !valid_revision(revision)
        || version != revision + 1
        || created_at <= 0
        || updated_at < created_at
    {
        return Err(source_invalid().into());
    }
    let iteration_u32 = u32::try_from(iteration).map_err(|_| source_invalid())?;
    let state = JoinState::parse(&state_json.to_string()).map_err(|_| source_invalid())?;
    let scope = GraphJoinScope {
        company: CompanyId::new(company.to_owned()).map_err(|_| source_invalid())?,
        product: product.to_owned(),
        workflow: workflow.to_owned(),
        run_key: run_key.to_owned(),
        node_id: node_id.to_owned(),
        iteration: iteration_u32,
    };
    if scope.validate().is_err()
        || !times_coherent(status, joined_at, created_at, state.is_joined())
        || !state_coherent(&scope, &state, revision, status)
    {
        return Err(source_invalid().into());
    }
    let join = GraphJoin {
        company: scope.company.clone(),
        product: product.to_owned(),
        workflow: workflow.to_owned(),
        run_key: run_key.to_owned(),
        node_id: node_id.to_owned(),
        iteration: iteration_u32,
        state,
        status: status.to_owned(),
        revision,
        version,
        created_at,
        updated_at,
        joined_at,
    };
    join.validate().map_err(|_| source_invalid())?;
    Ok(join)
}

fn join_from_row(row: &PgRow) -> Result<GraphJoin, Error> {
    let company: String = row.try_get("company_id")?;
    let product: String = row.try_get("product")?;
    let workflow: String = row.try_get("workflow")?;
    let run_key: String = row.try_get("run_key")?;
    let node_id: String = row.try_get("node_id")?;
    let iteration: i64 = row.try_get("iteration")?;
    let state_json: Value = row.try_get("state")?;
    let status: String = row.try_get("status")?;
    let revision: i64 = row.try_get("revision")?;
    let version: i64 = row.try_get("version")?;
    let created_at: i64 = row.try_get("created_at")?;
    let updated_at: i64 = row.try_get("updated_at")?;
    let joined_at: Option<i64> = row.try_get("joined_at")?;
    join_from_stored(
        &company,
        &product,
        &workflow,
        &run_key,
        &node_id,
        iteration,
        &state_json,
        &status,
        revision,
        version,
        created_at,
        updated_at,
        joined_at,
    )
}

fn scoped(join: &GraphJoin, scope: &GraphJoinScope) -> Result<(), Error> {
    if join.company.as_str() == scope.company.as_str()
        && join.product == scope.product
        && join.workflow == scope.workflow
        && join.run_key == scope.run_key
        && join.node_id == scope.node_id
        && join.iteration == scope.iteration
    {
        Ok(())
    } else {
        Err(source_invalid().into())
    }
}

async fn fetch_join(
    connection: &mut PgConnection,
    scope: &GraphJoinScope,
    lock: bool,
) -> Result<Option<GraphJoin>, Error> {
    let query = if lock { JOIN_FOR_UPDATE } else { JOIN_BY_KEY };
    let row = sqlx::query(query)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(&scope.node_id)
        .bind(scope.iteration_value()?)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let join = join_from_row(&row)?;
    scoped(&join, scope)?;
    Ok(Some(join))
}

struct LockedRun {
    status: String,
    record_version: i64,
    graph_revision: i64,
    lease_token: Option<String>,
    lease_fence: i64,
    lease_until: Option<i64>,
}

#[derive(Clone, Debug)]
struct SuccessorLink {
    from_version: i64,
    to_version: i64,
    migrated: CheckpointState,
}

fn checkpoint_of(output: &Value) -> Result<Option<CheckpointState>, Error> {
    if output.as_object().is_some_and(|object| object.is_empty()) {
        return Ok(None);
    }
    CheckpointState::parse(&output.to_string())
        .map(Some)
        .map_err(|_| Error::from(source_invalid()))
}

fn effective_revision(
    scope: &GraphJoinScope,
    record_version: i64,
    output: &Value,
    successors: &[SuccessorLink],
) -> Result<i64, Error> {
    if !valid_version(record_version) {
        return Err(source_invalid().into());
    }
    let mut current = record_version;
    let mut visited: HashSet<i64> = HashSet::from([current]);
    let mut head_pin = None;
    for link in successors {
        let migrated = &link.migrated;
        let coherent = link.from_version == current
            && valid_version(link.from_version)
            && valid_version(link.to_version)
            && link.to_version > link.from_version
            && u64::try_from(link.to_version).ok() == Some(migrated.pin().graph_revision())
            && migrated.pin().graph_id() == scope.workflow
            && migrated.scope().tenant_id() == scope.company.as_str()
            && migrated.scope().run_id() == scope.run_key
            && visited.insert(link.to_version);
        if !coherent {
            return Err(source_invalid().into());
        }
        current = link.to_version;
        head_pin = Some(migrated.pin().clone());
    }
    let Some(checkpoint) = checkpoint_of(output)? else {
        return if successors.is_empty() {
            Ok(record_version)
        } else {
            Err(source_invalid().into())
        };
    };
    let coherent = checkpoint.scope().tenant_id() == scope.company.as_str()
        && checkpoint.scope().run_id() == scope.run_key
        && checkpoint.pin().graph_id() == scope.workflow
        && i64::try_from(checkpoint.pin().graph_revision()).ok() == Some(current)
        && head_pin.as_ref().is_none_or(|pin| pin == checkpoint.pin());
    if !coherent {
        return Err(source_invalid().into());
    }
    Ok(current)
}

async fn fetch_successors(
    connection: &mut PgConnection,
    scope: &GraphJoinScope,
) -> Result<Vec<SuccessorLink>, Error> {
    let rows = sqlx::query(MIGRATIONS_BY_RUN)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_all(&mut *connection)
        .await?;
    let mut links = Vec::with_capacity(rows.len());
    for row in &rows {
        let migrated_output: Value = row.try_get("migrated_output")?;
        links.push(SuccessorLink {
            from_version: row.try_get("from_version")?,
            to_version: row.try_get("to_version")?,
            migrated: CheckpointState::parse(&migrated_output.to_string())
                .map_err(|_| source_invalid())?,
        });
    }
    Ok(links)
}

async fn authoritative_revision(
    connection: &mut PgConnection,
    scope: &GraphJoinScope,
    record_version: i64,
    output: &Value,
) -> Result<i64, Error> {
    let successors = fetch_successors(connection, scope).await?;
    effective_revision(scope, record_version, output, &successors)
}

fn deny_terminal(run: &LockedRun) -> Result<(), Error> {
    if is_terminal_run(&run.status) {
        return Err(run_terminated().into());
    }
    Ok(())
}

fn require_running(run: &LockedRun) -> Result<(), Error> {
    if run.status == "running" {
        Ok(())
    } else {
        Err(run_not_running().into())
    }
}

fn require_unreceived(state: &JoinState, branch_id: &str) -> Result<(), Error> {
    if state.branch_received(branch_id) {
        Err(branch_received().into())
    } else {
        Ok(())
    }
}

fn require_owner(run: &LockedRun, owner_token: &str, now: i64) -> Result<(), Error> {
    let held = run.lease_until.is_some_and(|until| until > now);
    if held && run.lease_token.as_deref() == Some(hash_token(owner_token).as_str()) {
        Ok(())
    } else {
        Err(lease_stale().into())
    }
}

async fn db_now(connection: &mut PgConnection) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(&mut *connection)
        .await
        .map_err(Error::from)
}

async fn lock_run(
    connection: &mut PgConnection,
    scope: &GraphJoinScope,
) -> Result<LockedRun, Error> {
    let row = sqlx::query(LOCK_RUN)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(run_not_found().into());
    };
    let status: String = row.try_get("status")?;
    let record_version: i64 = row.try_get("version")?;
    let output: Value = row.try_get("output")?;
    if !is_terminal_run(&status) && !is_active_run(&status) {
        return Err(source_invalid().into());
    }
    let graph_revision = authoritative_revision(connection, scope, record_version, &output).await?;
    Ok(LockedRun {
        status,
        record_version,
        graph_revision,
        lease_token: row.try_get("lease_token")?,
        lease_fence: row.try_get("lease_fence")?,
        lease_until: row.try_get("lease_until")?,
    })
}

#[allow(clippy::too_many_arguments)]
async fn update_join(
    connection: &mut PgConnection,
    join: &GraphJoin,
    state: &Value,
    status: &str,
    revision: i64,
    joined_at: Option<i64>,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(UPDATE_JOIN)
        .bind(join.company.as_str())
        .bind(&join.product)
        .bind(&join.workflow)
        .bind(&join.run_key)
        .bind(&join.node_id)
        .bind(join.scope().iteration_value()?)
        .bind(state)
        .bind(status)
        .bind(revision)
        .bind(revision + 1)
        .bind(joined_at)
        .bind(now)
        .bind(join.revision)
        .bind(join.version)
        .execute(&mut *connection)
        .await?;
    if result.rows_affected() == 1 {
        Ok(())
    } else {
        Err(revision_conflict().into())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphJoinFork {
    Forked,
    Replayed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphJoinReceive {
    Recorded,
    Joined,
    Replayed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphBranchStep {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub join_id: String,
    pub iteration: u32,
    pub branch_id: String,
    pub seq: i64,
    pub step_key: String,
    pub node_id: String,
    pub next_node: Option<String>,
    pub output: Value,
    pub lease_fence: i64,
    pub created_at: i64,
}

impl GraphBranchStep {
    pub fn scope(&self) -> GraphJoinScope {
        GraphJoinScope {
            company: self.company.clone(),
            product: self.product.clone(),
            workflow: self.workflow.clone(),
            run_key: self.run_key.clone(),
            node_id: self.join_id.clone(),
            iteration: self.iteration,
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.scope().validate().is_err()
            || !valid_branch(&self.branch_id)
            || !valid_version(self.seq)
            || !valid_id(&self.step_key)
            || !valid_node(&self.node_id)
            || !self.next_node.as_deref().is_none_or(valid_node)
            || !output_ok(&self.output)
            || !valid_fence(self.lease_fence)
            || self.created_at <= 0
        {
            return Err(step_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphBranchStepAppend {
    Appended,
    Replayed,
}

#[derive(Clone, Debug, PartialEq)]
enum StepDisposition {
    New,
    Replay(GraphBranchStep),
    Conflict,
    CursorConflict,
    Discontinuous,
}

fn branch_region<'a>(
    document: &'a GraphDocument,
    join_id: &str,
    branch_id: &str,
) -> Option<HashSet<&'a str>> {
    let split = document
        .nodes
        .iter()
        .find(|node| node.kind == NodeKind::Split && document.join_target(&node.id) == Some(join_id))?;
    if branch_id == join_id
        || !document
            .edges
            .iter()
            .any(|edge| edge.kind == EdgeKind::Next && edge.from == split.id && edge.to == branch_id)
    {
        return None;
    }
    let root = document.node(branch_id)?;
    if root.kind == NodeKind::Join {
        return None;
    }
    let mut region: HashSet<&'a str> = HashSet::from([root.id.as_str()]);
    let mut visited: HashSet<&'a str> = HashSet::from([root.id.as_str()]);
    let mut queue: VecDeque<&'a str> = VecDeque::from([root.id.as_str()]);
    while let Some(current) = queue.pop_front() {
        for edge in &document.edges {
            if edge.kind != EdgeKind::Next || edge.from != current || edge.to == join_id {
                continue;
            }
            if visited.insert(edge.to.as_str()) {
                region.insert(edge.to.as_str());
                queue.push_back(edge.to.as_str());
            }
        }
    }
    Some(region)
}

fn validate_step_edge(
    document: &GraphDocument,
    join_id: &str,
    branch_id: &str,
    node_id: &str,
    next_node: Option<&str>,
) -> Result<(), Error> {
    let fail = || Err(step_invalid().into());
    if document.node(join_id).map(|node| node.kind) != Some(NodeKind::Join) {
        return fail();
    }
    let Some(region) = branch_region(document, join_id, branch_id) else {
        return fail();
    };
    if !region.contains(node_id) {
        return fail();
    }
    if let Some(next) = next_node {
        let target_ok = next == join_id || region.contains(next);
        let edge_ok = document
            .edges
            .iter()
            .any(|edge| edge.kind == EdgeKind::Next && edge.from == node_id && edge.to == next);
        if !target_ok || !edge_ok {
            return fail();
        }
    }
    Ok(())
}

fn step_disposition(
    existing: &[GraphBranchStep],
    branch_id: &str,
    expected_seq: i64,
    step_key: &str,
    node_id: &str,
    next_node: Option<&str>,
    output: &Value,
) -> StepDisposition {
    if let Some(found) = existing.iter().find(|step| step.step_key == step_key) {
        let same = found.node_id == node_id
            && found.next_node.as_deref() == next_node
            && found.output == *output;
        return if same && found.seq == expected_seq + 1 {
            StepDisposition::Replay(found.clone())
        } else if same {
            StepDisposition::CursorConflict
        } else {
            StepDisposition::Conflict
        };
    }
    if expected_seq != existing.len() as i64 {
        StepDisposition::CursorConflict
    } else if !chain_continues(existing, branch_id, node_id) {
        StepDisposition::Discontinuous
    } else {
        StepDisposition::New
    }
}

fn chain_continues(existing: &[GraphBranchStep], branch_id: &str, node_id: &str) -> bool {
    match existing.last() {
        None => node_id == branch_id,
        Some(last) => last.next_node.as_deref() == Some(node_id),
    }
}

fn steps_coherent(steps: &[GraphBranchStep]) -> Result<(), Error> {
    let mut previous_fence: i64 = 0;
    let mut keys: HashSet<&str> = HashSet::new();
    for (index, step) in steps.iter().enumerate() {
        let seq = i64::try_from(index + 1).map_err(|_| source_invalid())?;
        if step.validate().is_err()
            || step.seq != seq
            || (index == 0 && step.node_id != step.branch_id)
            || !keys.insert(step.step_key.as_str())
            || step.lease_fence < previous_fence
        {
            return Err(source_invalid().into());
        }
        if index > 0 {
            let previous = &steps[index - 1];
            if previous.company.as_str() != step.company.as_str()
                || previous.product != step.product
                || previous.workflow != step.workflow
                || previous.run_key != step.run_key
                || previous.join_id != step.join_id
                || previous.iteration != step.iteration
                || previous.branch_id != step.branch_id
                || previous.next_node.as_deref() != Some(step.node_id.as_str())
            {
                return Err(source_invalid().into());
            }
        }
        previous_fence = step.lease_fence;
    }
    Ok(())
}

fn steps_proven(
    document: &GraphDocument,
    join_id: &str,
    branch_id: &str,
    steps: &[GraphBranchStep],
    lease_fence: i64,
) -> Result<(), Error> {
    if !valid_fence(lease_fence) {
        return Err(source_invalid().into());
    }
    if steps
        .last()
        .is_none_or(|step| step.next_node.as_deref() != Some(join_id))
    {
        return Err(step_invalid().into());
    }
    for step in steps {
        if step.lease_fence > lease_fence {
            return Err(source_invalid().into());
        }
        validate_step_edge(
            document,
            join_id,
            branch_id,
            &step.node_id,
            step.next_node.as_deref(),
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn step_from_stored(
    scope: &GraphJoinScope,
    branch_id: &str,
    stored_company: &str,
    stored_product: &str,
    stored_workflow: &str,
    stored_run_key: &str,
    join_id: &str,
    iteration: i64,
    stored_branch: &str,
    seq: i64,
    step_key: &str,
    node_id: &str,
    next_node: Option<&str>,
    output: &Value,
    lease_fence: i64,
    created_at: i64,
) -> Result<GraphBranchStep, Error> {
    let iteration_u32 = u32::try_from(iteration).map_err(|_| source_invalid())?;
    if stored_company != scope.company.as_str()
        || stored_product != scope.product
        || stored_workflow != scope.workflow
        || stored_run_key != scope.run_key
        || join_id != scope.node_id
        || iteration_u32 != scope.iteration
        || stored_branch != branch_id
    {
        return Err(source_invalid().into());
    }
    let step = GraphBranchStep {
        company: scope.company.clone(),
        product: scope.product.clone(),
        workflow: scope.workflow.clone(),
        run_key: scope.run_key.clone(),
        join_id: join_id.to_owned(),
        iteration: iteration_u32,
        branch_id: stored_branch.to_owned(),
        seq,
        step_key: step_key.to_owned(),
        node_id: node_id.to_owned(),
        next_node: next_node.map(str::to_owned),
        output: output.clone(),
        lease_fence,
        created_at,
    };
    step.validate().map_err(|_| source_invalid())?;
    Ok(step)
}

fn step_from_row(scope: &GraphJoinScope, branch_id: &str, row: &PgRow) -> Result<GraphBranchStep, Error> {
    let stored_company: String = row.try_get("company_id")?;
    let stored_product: String = row.try_get("product")?;
    let stored_workflow: String = row.try_get("workflow")?;
    let stored_run_key: String = row.try_get("run_key")?;
    let join_id: String = row.try_get("join_id")?;
    let iteration: i64 = row.try_get("iteration")?;
    let stored_branch: String = row.try_get("branch_id")?;
    let seq: i64 = row.try_get("seq")?;
    let step_key: String = row.try_get("step_key")?;
    let node_id: String = row.try_get("node_id")?;
    let next_node: Option<String> = row.try_get("next_node")?;
    let output: Value = row.try_get("output")?;
    let lease_fence: i64 = row.try_get("lease_fence")?;
    let created_at: i64 = row.try_get("created_at")?;
    step_from_stored(
        scope,
        branch_id,
        &stored_company,
        &stored_product,
        &stored_workflow,
        &stored_run_key,
        &join_id,
        iteration,
        &stored_branch,
        seq,
        &step_key,
        &node_id,
        next_node.as_deref(),
        &output,
        lease_fence,
        created_at,
    )
}

async fn fetch_branch_steps(
    connection: &mut PgConnection,
    scope: &GraphJoinScope,
    branch_id: &str,
) -> Result<Vec<GraphBranchStep>, Error> {
    let rows = sqlx::query(STEPS_BY_BRANCH)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(&scope.node_id)
        .bind(scope.iteration_value()?)
        .bind(branch_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut steps = Vec::with_capacity(rows.len());
    for row in &rows {
        steps.push(step_from_row(scope, branch_id, row)?);
    }
    steps_coherent(&steps)?;
    Ok(steps)
}

async fn fetch_pinned_document(
    connection: &mut PgConnection,
    scope: &GraphJoinScope,
    version: i64,
) -> Result<GraphDocument, Error> {
    if !valid_version(version) {
        return Err(source_invalid().into());
    }
    let Some(revision) = PgGraphRevisionStore::new()
        .revision(connection, &scope.company, &scope.product, &scope.workflow, version)
        .await?
    else {
        return Err(source_invalid().into());
    };
    if revision.company.as_str() != scope.company.as_str()
        || revision.product != scope.product
        || revision.workflow != scope.workflow
        || revision.version != version
    {
        return Err(source_invalid().into());
    }
    Ok(revision.document)
}

async fn fetch_run_pin(
    connection: &mut PgConnection,
    scope: &GraphJoinScope,
) -> Result<(i64, i64), Error> {
    let row = sqlx::query(RUN_PIN)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(run_not_found().into());
    };
    let record_version: i64 = row.try_get("version")?;
    let lease_fence: i64 = row.try_get("lease_fence")?;
    let output: Value = row.try_get("output")?;
    if !valid_version(record_version) || lease_fence < 0 || lease_fence > MAX_VERSION {
        return Err(source_invalid().into());
    }
    let graph_revision = authoritative_revision(connection, scope, record_version, &output).await?;
    Ok((graph_revision, lease_fence))
}

async fn require_steps_complete(
    connection: &mut PgConnection,
    scope: &GraphJoinScope,
    branch_id: &str,
    version: i64,
    lease_fence: i64,
) -> Result<(), Error> {
    let document = fetch_pinned_document(connection, scope, version).await?;
    let steps = fetch_branch_steps(connection, scope, branch_id).await?;
    steps_proven(&document, &scope.node_id, branch_id, &steps, lease_fence)
}

fn require_replayable(join: &GraphJoin) -> Result<(), Error> {
    let resumed = join.state.resume().map_err(|_| source_invalid())?;
    if resumed != join.state
        || join.status != status_of(&join.state)
        || join.validate().is_err()
    {
        return Err(source_invalid().into());
    }
    Ok(())
}

fn receipt_branches(state: &JoinState) -> Vec<&str> {
    state
        .receipts()
        .iter()
        .map(|receipt| receipt.branch())
        .collect()
}

fn legacy_receipt_blocked(join: &GraphJoin, branch: &str, steps: &[GraphBranchStep]) -> bool {
    steps.is_empty() && join.state.branch_received(branch)
}

async fn require_receipts_proven(
    connection: &mut PgConnection,
    scope: &GraphJoinScope,
    state: &JoinState,
    version: i64,
    lease_fence: i64,
) -> Result<(), Error> {
    for branch in receipt_branches(state) {
        require_steps_complete(connection, scope, branch, version, lease_fence).await?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgGraphJoinStore;

impl PgGraphJoinStore {
    pub const fn new() -> Self {
        Self
    }

    pub async fn fork(
        &self,
        connection: &mut PgConnection,
        scope: &GraphJoinScope,
        owner_token: &str,
        branches: &[&str],
        now: i64,
    ) -> Result<(GraphJoin, GraphJoinFork), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token) || now <= 0 {
            return Err(invalid().into());
        }
        let domain = scope.domain_scope()?;
        let proposed = JoinState::fork(domain, branches)?;
        let locked = lock_run(connection, scope).await?;
        deny_terminal(&locked)?;
        require_owner(&locked, owner_token, db_now(connection).await?)?;
        if let Some(existing) = fetch_join(connection, scope, false).await? {
            if existing.state.expected() == proposed.expected() {
                require_replayable(&existing)?;
                require_receipts_proven(
                    connection,
                    scope,
                    &existing.state,
                    locked.graph_revision,
                    locked.lease_fence,
                )
                .await?;
                return Ok((existing, GraphJoinFork::Replayed));
            }
        }
        let result = sqlx::query(INSERT_JOIN)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .bind(&scope.node_id)
            .bind(scope.iteration_value()?)
            .bind(encode(&proposed)?)
            .bind(now)
            .execute(&mut *connection)
            .await?;
        if result.rows_affected() == 1 {
            let join = GraphJoin {
                company: scope.company.clone(),
                product: scope.product.clone(),
                workflow: scope.workflow.clone(),
                run_key: scope.run_key.clone(),
                node_id: scope.node_id.clone(),
                iteration: scope.iteration,
                state: proposed,
                status: "pending".to_owned(),
                revision: 0,
                version: 1,
                created_at: now,
                updated_at: now,
                joined_at: None,
            };
            join.validate()?;
            return Ok((join, GraphJoinFork::Forked));
        }
        let Some(existing) = fetch_join(connection, scope, true).await? else {
            return Err(source_invalid().into());
        };
        if existing.state.expected() != proposed.expected() {
            return Err(conflict().into());
        }
        require_replayable(&existing)?;
        require_receipts_proven(
            connection,
            scope,
            &existing.state,
            locked.graph_revision,
            locked.lease_fence,
        )
        .await?;
        Ok((existing, GraphJoinFork::Replayed))
    }

    pub async fn load(
        &self,
        connection: &mut PgConnection,
        scope: &GraphJoinScope,
    ) -> Result<Option<GraphJoin>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        fetch_join(connection, scope, false).await
    }

    pub async fn list_for_run(
        &self,
        connection: &mut PgConnection,
        scope: &GraphJoinScope,
    ) -> Result<Vec<GraphJoin>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        let rows = sqlx::query(JOINS_BY_RUN)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .fetch_all(&mut *connection)
            .await?;
        let mut joins = Vec::with_capacity(rows.len());
        for row in &rows {
            let join = join_from_row(row)?;
            if join.company.as_str() != scope.company.as_str()
                || join.product != scope.product
                || join.workflow != scope.workflow
                || join.run_key != scope.run_key
            {
                return Err(source_invalid().into());
            }
            joins.push(join);
        }
        Ok(joins)
    }

    pub async fn require_cutover_ready(
        &self,
        connection: &mut PgConnection,
        scope: &GraphJoinScope,
    ) -> Result<(), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        let (graph_revision, lease_fence) = fetch_run_pin(connection, scope).await?;
        let document = fetch_pinned_document(connection, scope, graph_revision).await?;
        for join in self.list_for_run(connection, scope).await? {
            require_replayable(&join)?;
            for branch in receipt_branches(&join.state) {
                let steps = fetch_branch_steps(connection, &join.scope(), branch).await?;
                if legacy_receipt_blocked(&join, branch, &steps) {
                    return Err(legacy_receipts_blocked().into());
                }
                steps_proven(&document, &join.node_id, branch, &steps, lease_fence)?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn append_branch_step(
        &self,
        connection: &mut PgConnection,
        scope: &GraphJoinScope,
        owner_token: &str,
        branch_id: &str,
        expected_seq: i64,
        step_key: &str,
        node_id: &str,
        next_node: Option<&str>,
        output: &Value,
        now: i64,
    ) -> Result<(GraphBranchStep, GraphBranchStepAppend), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token)
            || !valid_branch(branch_id)
            || !(0..=MAX_VERSION).contains(&expected_seq)
            || !valid_id(step_key)
            || !valid_node(node_id)
            || !next_node.is_none_or(valid_node)
            || !output_ok(output)
            || now <= 0
        {
            return Err(step_invalid().into());
        }
        let locked = lock_run(connection, scope).await?;
        deny_terminal(&locked)?;
        require_owner(&locked, owner_token, db_now(connection).await?)?;
        if !valid_fence(locked.lease_fence) {
            return Err(source_invalid().into());
        }
        let Some(join) = fetch_join(connection, scope, true).await? else {
            return Err(not_found().into());
        };
        if !join.state.expected().iter().any(|branch| branch == branch_id) {
            return Err(step_invalid().into());
        }
        let document = fetch_pinned_document(connection, scope, locked.graph_revision).await?;
        validate_step_edge(&document, &scope.node_id, branch_id, node_id, next_node)?;
        let existing = fetch_branch_steps(connection, scope, branch_id).await?;
        for step in &existing {
            if step.lease_fence > locked.lease_fence {
                return Err(source_invalid().into());
            }
            validate_step_edge(&document, &scope.node_id, branch_id, &step.node_id, step.next_node.as_deref())?;
        }
        match step_disposition(&existing, branch_id, expected_seq, step_key, node_id, next_node, output) {
            StepDisposition::Replay(step) => {
                require_unreceived(&join.state, branch_id)?;
                Ok((step, GraphBranchStepAppend::Replayed))
            }
            StepDisposition::Conflict => Err(step_conflict().into()),
            StepDisposition::CursorConflict => Err(cursor_conflict().into()),
            StepDisposition::Discontinuous => Err(step_invalid().into()),
            StepDisposition::New => {
                require_running(&locked)?;
                require_unreceived(&join.state, branch_id)?;
                let step = GraphBranchStep {
                    company: scope.company.clone(),
                    product: scope.product.clone(),
                    workflow: scope.workflow.clone(),
                    run_key: scope.run_key.clone(),
                    join_id: scope.node_id.clone(),
                    iteration: scope.iteration,
                    branch_id: branch_id.to_owned(),
                    seq: expected_seq + 1,
                    step_key: step_key.to_owned(),
                    node_id: node_id.to_owned(),
                    next_node: next_node.map(str::to_owned),
                    output: output.clone(),
                    lease_fence: locked.lease_fence,
                    created_at: now,
                };
                step.validate()?;
                let result = sqlx::query(INSERT_BRANCH_STEP)
                    .bind(step.company.as_str())
                    .bind(&step.product)
                    .bind(&step.workflow)
                    .bind(&step.run_key)
                    .bind(&step.join_id)
                    .bind(scope.iteration_value()?)
                    .bind(&step.branch_id)
                    .bind(step.seq)
                    .bind(&step.step_key)
                    .bind(&step.node_id)
                    .bind(step.next_node.as_deref())
                    .bind(&step.output)
                    .bind(step.lease_fence)
                    .bind(step.created_at)
                    .execute(&mut *connection)
                    .await?;
                if result.rows_affected() == 1 {
                    Ok((step, GraphBranchStepAppend::Appended))
                } else {
                    Err(source_invalid().into())
                }
            }
        }
    }

    pub async fn load_branch_steps(
        &self,
        connection: &mut PgConnection,
        scope: &GraphJoinScope,
        branch_id: &str,
    ) -> Result<Vec<GraphBranchStep>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_branch(branch_id) {
            return Err(step_invalid().into());
        }
        let Some(join) = fetch_join(connection, scope, false).await? else {
            return Err(not_found().into());
        };
        if !join.state.expected().iter().any(|branch| branch == branch_id) {
            return Err(step_invalid().into());
        }
        let (graph_revision, _) = fetch_run_pin(connection, scope).await?;
        let document = fetch_pinned_document(connection, scope, graph_revision).await?;
        let steps = fetch_branch_steps(connection, scope, branch_id).await?;
        for step in &steps {
            validate_step_edge(&document, &scope.node_id, branch_id, &step.node_id, step.next_node.as_deref())?;
        }
        Ok(steps)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn receive(
        &self,
        connection: &mut PgConnection,
        scope: &GraphJoinScope,
        owner_token: &str,
        expected_revision: u64,
        branch: &str,
        key: &str,
        now: i64,
    ) -> Result<(GraphJoin, GraphJoinReceive), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token) || now <= 0 {
            return Err(invalid().into());
        }
        revision_i64(expected_revision)?;
        let domain = scope.domain_scope()?;
        let locked = lock_run(connection, scope).await?;
        deny_terminal(&locked)?;
        require_owner(&locked, owner_token, db_now(connection).await?)?;
        let Some(mut join) = fetch_join(connection, scope, true).await? else {
            return Err(not_found().into());
        };
        let resumed = join.state.resume().map_err(|_| source_invalid())?;
        let next = resumed.receive(expected_revision, &domain, branch, key)?;
        require_steps_complete(connection, scope, branch, locked.graph_revision, locked.lease_fence)
            .await?;
        if next.revision() == resumed.revision() {
            require_replayable(&join)?;
            join.state = resumed;
            return Ok((join, GraphJoinReceive::Replayed));
        }
        let revision = revision_i64(next.revision())?;
        let status = status_of(&next);
        let joined_at = if next.is_joined() { Some(now) } else { None };
        update_join(
            connection,
            &join,
            &encode(&next)?,
            status,
            revision,
            joined_at,
            now,
        )
        .await?;
        join.state = next.clone();
        join.status = status.to_owned();
        join.revision = revision;
        join.version = revision + 1;
        join.joined_at = joined_at;
        join.updated_at = now;
        join.validate()?;
        let outcome = if next.is_joined() {
            GraphJoinReceive::Joined
        } else {
            GraphJoinReceive::Recorded
        };
        Ok((join, outcome))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn company() -> CompanyId {
        CompanyId::new("company-1").unwrap()
    }

    fn scope() -> GraphJoinScope {
        GraphJoinScope {
            company: company(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
            node_id: "join-1".into(),
            iteration: 0,
        }
    }

    fn domain() -> JoinScope {
        JoinScope::new("company-1", "run-key-1", "join-1", 0).unwrap()
    }

    fn pending() -> GraphJoin {
        GraphJoin {
            company: company(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
            node_id: "join-1".into(),
            iteration: 0,
            state: JoinState::fork(domain(), &["c", "a", "b"]).unwrap(),
            status: "pending".to_owned(),
            revision: 0,
            version: 1,
            created_at: 100,
            updated_at: 100,
            joined_at: None,
        }
    }

    fn joined() -> GraphJoin {
        let mut join = pending();
        join.state = join
            .state
            .receive(0, &domain(), "a", "k1")
            .unwrap()
            .receive(1, &domain(), "b", "k2")
            .unwrap()
            .receive(2, &domain(), "c", "k3")
            .unwrap();
        join.status = "joined".to_owned();
        join.revision = 3;
        join.version = 4;
        join.updated_at = 300;
        join.joined_at = Some(300);
        join
    }

    fn stored(join: &GraphJoin) -> Result<GraphJoin, Error> {
        join_from_stored(
            join.company.as_str(),
            &join.product,
            &join.workflow,
            &join.run_key,
            &join.node_id,
            i64::from(join.iteration),
            &encode(&join.state).unwrap(),
            &join.status,
            join.revision,
            join.version,
            join.created_at,
            join.updated_at,
            join.joined_at,
        )
    }

    fn business(error: Error) -> BusinessError {
        match error {
            Error::Business(error) => error,
            Error::Persistence(error) => panic!("expected business error, got {error:?}"),
        }
    }

    fn code<T: std::fmt::Debug>(result: Result<T, Error>) -> &'static str {
        business(result.unwrap_err()).code
    }

    #[test]
    fn scope_and_row_validation_accept_scoped_join() {
        assert_eq!(scope().validate(), Ok(()));
        assert_eq!(scope().domain_scope().unwrap(), domain());
        let pending = pending();
        assert!(pending.validate().is_ok());
        assert_eq!(pending.scope(), scope());
        assert_eq!(status_of(&pending.state), "pending");
        let joined = joined();
        assert!(joined.validate().is_ok());
        assert_eq!(status_of(&joined.state), "joined");
        assert!(joined.state.is_joined());
        assert_eq!(joined.state.remaining(), 0);
    }

    #[test]
    fn scope_validation_rejects_bad_fields() {
        for value in [
            GraphJoinScope {
                product: String::new(),
                ..scope()
            },
            GraphJoinScope {
                node_id: String::new(),
                ..scope()
            },
            GraphJoinScope {
                node_id: "has space".into(),
                ..scope()
            },
            GraphJoinScope {
                run_key: "bad\u{1}id".into(),
                ..scope()
            },
        ] {
            assert_eq!(value.validate().unwrap_err().code, "GRAPH_JOIN_INVALID");
        }
    }

    #[test]
    fn pending_and_joined_round_trip_through_stored_form() {
        assert_eq!(stored(&pending()).unwrap(), pending());
        assert_eq!(stored(&joined()).unwrap(), joined());
    }

    #[test]
    fn incoherent_stored_columns_are_source_invalid() {
        let mut join = joined();
        join.status = "pending".to_owned();
        assert_eq!(code(stored(&join)), "GRAPH_JOIN_SOURCE_INVALID");
        let mut join = pending();
        join.joined_at = Some(150);
        assert_eq!(code(stored(&join)), "GRAPH_JOIN_SOURCE_INVALID");
        let mut join = joined();
        join.joined_at = None;
        assert_eq!(code(stored(&join)), "GRAPH_JOIN_SOURCE_INVALID");
        let mut join = pending();
        join.revision = 1;
        join.version = 2;
        assert_eq!(code(stored(&join)), "GRAPH_JOIN_SOURCE_INVALID");
        let mut join = pending();
        join.version = 2;
        assert_eq!(code(stored(&join)), "GRAPH_JOIN_SOURCE_INVALID");
        let mut join = pending();
        join.status = "claimed".to_owned();
        assert_eq!(code(stored(&join)), "GRAPH_JOIN_SOURCE_INVALID");
    }

    #[test]
    fn forged_state_json_is_source_invalid() {
        let wrong_tenant = json!({
            "version": 1,
            "scope": {"tenantId": "company-2", "runId": "run-key-1", "nodeId": "join-1", "iteration": 0},
            "expected": ["a"],
            "receipts": [],
            "revision": 0,
            "status": "pending"
        });
        let mut join = pending();
        join.state = JoinState::fork(domain(), &["a"]).unwrap();
        let result = join_from_stored(
            join.company.as_str(),
            &join.product,
            &join.workflow,
            &join.run_key,
            &join.node_id,
            0,
            &wrong_tenant,
            "pending",
            0,
            1,
            100,
            100,
            None,
        );
        assert_eq!(code(result), "GRAPH_JOIN_SOURCE_INVALID");
        let duplicate_branch = json!({
            "version": 1,
            "scope": {"tenantId": "company-1", "runId": "run-key-1", "nodeId": "join-1", "iteration": 0},
            "expected": ["a", "b"],
            "receipts": [{"branch": "a", "key": "k1"}, {"branch": "a", "key": "k2"}],
            "revision": 2,
            "status": "pending"
        });
        let result = join_from_stored(
            "company-1",
            "finance",
            "approve",
            "run-key-1",
            "join-1",
            0,
            &duplicate_branch,
            "pending",
            2,
            3,
            100,
            100,
            None,
        );
        assert_eq!(code(result), "GRAPH_JOIN_SOURCE_INVALID");
    }

    #[test]
    fn revision_bounds_to_max_version() {
        assert_eq!(revision_i64(0), Ok(0));
        assert_eq!(revision_i64(MAX_VERSION as u64), Ok(MAX_VERSION));
        for value in [MAX_VERSION as u64 + 1, u64::MAX] {
            assert_eq!(revision_i64(value).unwrap_err().code, "GRAPH_JOIN_INVALID");
        }
        assert!(is_active_run("pending"));
        assert!(is_active_run("running"));
        assert!(is_active_run("paused"));
        assert!(!is_active_run("completed"));
        assert!(is_terminal_run("completed"));
        assert!(is_terminal_run("failed"));
        assert!(is_terminal_run("cancelled"));
        assert!(!is_terminal_run("running"));
    }

    #[test]
    fn sql_is_scoped_locked_and_cas_bound() {
        assert!(JOIN_BY_KEY.contains("node_id=$5"), "{JOIN_BY_KEY}");
        assert!(JOIN_BY_KEY.contains("iteration=$6"), "{JOIN_BY_KEY}");
        assert!(JOIN_FOR_UPDATE.ends_with("FOR UPDATE"), "{JOIN_FOR_UPDATE}");
        assert!(LOCK_RUN.contains("lease_token"), "{LOCK_RUN}");
        assert!(LOCK_RUN.contains("lease_until"), "{LOCK_RUN}");
        assert!(LOCK_RUN.ends_with("FOR UPDATE"), "{LOCK_RUN}");
        assert!(
            INSERT_JOIN.contains(
                "ON CONFLICT(company_id,product,workflow,run_key,node_id,iteration) DO NOTHING"
            ),
            "{INSERT_JOIN}"
        );
        assert!(
            INSERT_JOIN.contains("'pending',0,1,$8,$8,NULL"),
            "{INSERT_JOIN}"
        );
        assert!(
            JOINS_BY_RUN.contains("ORDER BY node_id,iteration"),
            "{JOINS_BY_RUN}"
        );
        assert!(UPDATE_JOIN.contains("revision=$13"), "{UPDATE_JOIN}");
        assert!(UPDATE_JOIN.contains("version=$14"), "{UPDATE_JOIN}");
        assert!(UPDATE_JOIN.contains("updated_at<=$12"), "{UPDATE_JOIN}");
    }

    #[test]
    fn store_constructs_as_default() {
        assert_eq!(PgGraphJoinStore::new(), PgGraphJoinStore::default());
        assert!(scope().validate().is_ok());
    }

    fn locked_run() -> LockedRun {
        LockedRun {
            status: "running".to_owned(),
            record_version: 1,
            graph_revision: 1,
            lease_token: Some(hash_token("owner-1-token-0001")),
            lease_fence: 1,
            lease_until: Some(200),
        }
    }

    #[test]
    fn replay_requires_current_lease_owner() {
        let run = locked_run();
        assert!(require_owner(&run, "owner-1-token-0001", 100).is_ok());
        assert_eq!(
            code(require_owner(&run, "owner-2-token-0002", 100)),
            "GRAPH_JOIN_LEASE_STALE"
        );
        assert_eq!(
            code(require_owner(&run, "owner-1-token-0001", 200)),
            "GRAPH_JOIN_LEASE_STALE"
        );
        let expired = LockedRun {
            lease_until: Some(100),
            ..locked_run()
        };
        assert_eq!(
            code(require_owner(&expired, "owner-1-token-0001", 100)),
            "GRAPH_JOIN_LEASE_STALE"
        );
        let unleased = LockedRun {
            lease_token: None,
            lease_until: None,
            ..locked_run()
        };
        assert_eq!(
            code(require_owner(&unleased, "owner-1-token-0001", 100)),
            "GRAPH_JOIN_LEASE_STALE"
        );
        assert!(!valid_token("owner-1-token-0"));
        assert!(valid_token("owner-1-token-00"));
        assert!(valid_token("owner-1-token-0001"));
        assert!(!valid_token("owner-1-token-00\u{1}1"));
        assert_eq!(hash_token("owner-1-token-0001").len(), 64);
        assert_ne!(
            hash_token("owner-1-token-0001"),
            hash_token("owner-2-token-0002")
        );
        assert!(LOCK_RUN.contains("lease_token"), "{LOCK_RUN}");
        assert!(LOCK_RUN.ends_with("FOR UPDATE"), "{LOCK_RUN}");
    }

    #[test]
    fn terminal_run_denied_before_owner_and_replay() {
        for status in ["completed", "failed", "cancelled"] {
            let run = LockedRun {
                status: status.to_owned(),
                ..locked_run()
            };
            assert_eq!(code(deny_terminal(&run)), "GRAPH_JOIN_RUN_TERMINATED");
        }
        for status in ["pending", "running", "paused"] {
            let run = LockedRun {
                status: status.to_owned(),
                ..locked_run()
            };
            assert!(deny_terminal(&run).is_ok());
        }
    }

    fn parallel_doc() -> GraphDocument {
        use crate::domain::graph_document::{GraphEdge, GraphNode};
        fn node(id: &str, kind: NodeKind) -> GraphNode {
            GraphNode {
                id: id.into(),
                kind,
                label: None,
                config: None,
            }
        }
        fn edge(id: &str, from: &str, to: &str) -> GraphEdge {
            GraphEdge {
                id: id.into(),
                from: from.into(),
                to: to.into(),
                kind: EdgeKind::Next,
                label: None,
                config: None,
            }
        }
        let mut split = node("p", NodeKind::Split);
        split.config = Some(json!({ "join": "join-1" }));
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                split,
                node("a", NodeKind::Task),
                node("a2", NodeKind::Task),
                node("b", NodeKind::Task),
                node("join-1", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "a"),
                edge("e3", "p", "b"),
                edge("e4", "a", "a2"),
                edge("e5", "a2", "join-1"),
                edge("e6", "b", "join-1"),
                edge("e7", "join-1", "e"),
            ],
        )
        .unwrap()
    }

    fn branch_step(seq: i64, step_key: &str, node_id: &str, next_node: Option<&str>) -> GraphBranchStep {
        GraphBranchStep {
            company: company(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
            join_id: "join-1".into(),
            iteration: 0,
            branch_id: "a".into(),
            seq,
            step_key: step_key.into(),
            node_id: node_id.into(),
            next_node: next_node.map(str::to_owned),
            output: json!({ "ok": true }),
            lease_fence: 1,
            created_at: 100,
        }
    }

    #[test]
    fn branch_step_validation_bounds() {
        assert!(valid_branch("a"));
        assert!(valid_branch("a2"));
        assert!(!valid_branch(""));
        assert!(!valid_branch("has space"));
        assert!(!valid_branch("a\tb"));
        assert!(!valid_branch("a\u{1}b"));
        assert!(valid_branch(&"x".repeat(128)));
        assert!(!valid_branch(&"x".repeat(129)));
        let step = branch_step(1, "k1", "a", Some("a2"));
        assert!(step.validate().is_ok());
        assert_eq!(step.scope(), scope());
        for bad in [
            GraphBranchStep {
                seq: 0,
                ..branch_step(1, "k1", "a", Some("a2"))
            },
            GraphBranchStep {
                branch_id: "has space".into(),
                ..branch_step(1, "k1", "a", Some("a2"))
            },
            GraphBranchStep {
                step_key: String::new(),
                ..branch_step(1, "k1", "a", Some("a2"))
            },
            GraphBranchStep {
                next_node: Some("has space".into()),
                ..branch_step(1, "k1", "a", Some("a2"))
            },
            GraphBranchStep {
                lease_fence: 0,
                ..branch_step(1, "k1", "a", Some("a2"))
            },
            GraphBranchStep {
                created_at: 0,
                ..branch_step(1, "k1", "a", Some("a2"))
            },
            GraphBranchStep {
                output: json!("x".repeat(MAX_OUTPUT_BYTES)),
                ..branch_step(1, "k1", "a", Some("a2"))
            },
        ] {
            assert_eq!(bad.validate().unwrap_err().code, "GRAPH_JOIN_STEP_INVALID");
        }
    }

    #[test]
    fn branch_step_edges_bind_to_pinned_parallel_region() {
        let document = parallel_doc();
        assert!(validate_step_edge(&document, "join-1", "a", "a", Some("a2")).is_ok());
        assert!(validate_step_edge(&document, "join-1", "a", "a2", Some("join-1")).is_ok());
        assert!(validate_step_edge(&document, "join-1", "b", "b", Some("join-1")).is_ok());
        assert!(validate_step_edge(&document, "join-1", "b", "b", None).is_ok());
        for (branch_id, node_id, next) in [
            ("a", "a", Some("join-1")),
            ("a", "a", Some("b")),
            ("a", "b", Some("join-1")),
            ("a", "b", None),
            ("b", "a", Some("a2")),
            ("b", "a2", Some("join-1")),
            ("a", "a2", Some("e")),
            ("a", "join-1", Some("e")),
            ("a", "join-1", None),
            ("a", "p", Some("a")),
            ("a", "s", Some("p")),
            ("a", "e", None),
            ("a", "ghost", None),
            ("a2", "a2", Some("join-1")),
            ("ghost", "a", Some("a2")),
        ] {
            assert_eq!(
                code(validate_step_edge(&document, "join-1", branch_id, node_id, next)),
                "GRAPH_JOIN_STEP_INVALID",
                "{branch_id} {node_id} -> {next:?}"
            );
        }
        assert_eq!(
            code(validate_step_edge(&document, "ghost", "a", "a", Some("a2"))),
            "GRAPH_JOIN_STEP_INVALID"
        );
    }

    #[test]
    fn branch_region_and_chain_root_at_named_branch() {
        let document = parallel_doc();
        let region_a = branch_region(&document, "join-1", "a").unwrap();
        assert!(region_a.contains("a") && region_a.contains("a2"));
        assert!(!region_a.contains("b") && !region_a.contains("join-1") && !region_a.contains("p"));
        let region_b = branch_region(&document, "join-1", "b").unwrap();
        assert!(region_b.contains("b") && !region_b.contains("a") && !region_b.contains("a2"));
        assert!(branch_region(&document, "join-1", "a2").is_none());
        assert!(branch_region(&document, "join-1", "ghost").is_none());
        assert!(branch_region(&document, "join-1", "join-1").is_none());
        let first = branch_step(1, "k1", "a", Some("a2"));
        let second = branch_step(2, "k2", "a2", Some("join-1"));
        assert!(chain_continues(&[], "a", "a"));
        assert!(!chain_continues(&[], "a", "a2"));
        assert!(!chain_continues(&[], "a", "b"));
        assert!(chain_continues(&[first.clone()], "a", "a2"));
        assert!(!chain_continues(&[first.clone()], "a", "b"));
        assert!(!chain_continues(&[first, second], "a", "a"));
        let wrong_root = branch_step(1, "k1", "a2", Some("join-1"));
        assert_eq!(code(steps_coherent(&[wrong_root])), "GRAPH_JOIN_SOURCE_INVALID");
    }

    #[test]
    fn branch_step_disposition_exact_replay_cursor_and_conflict() {
        let existing = vec![branch_step(1, "k1", "a", Some("a2"))];
        let before = existing.clone();
        let output = json!({ "ok": true });
        assert_eq!(
            step_disposition(&existing, "a", 1, "k2", "a2", Some("join-1"), &output),
            StepDisposition::New
        );
        assert_eq!(
            step_disposition(&existing, "a", 0, "k1", "a", Some("a2"), &output),
            StepDisposition::Replay(existing[0].clone())
        );
        assert_eq!(
            step_disposition(&existing, "a", 1, "k1", "a", Some("a2"), &output),
            StepDisposition::CursorConflict
        );
        assert_eq!(
            step_disposition(&existing, "a", 0, "k2", "a2", Some("join-1"), &output),
            StepDisposition::CursorConflict
        );
        assert_eq!(
            step_disposition(&existing, "a", 0, "k1", "a", Some("a2"), &json!({ "ok": false })),
            StepDisposition::Conflict
        );
        assert_eq!(
            step_disposition(&existing, "a", 0, "k1", "b", Some("join-1"), &output),
            StepDisposition::Conflict
        );
        assert_eq!(existing, before);
    }

    #[test]
    fn branch_step_disposition_new_requires_cas_head_continuity() {
        let output = json!({ "ok": true });
        assert_eq!(
            step_disposition(&[], "a", 0, "k1", "a", Some("a2"), &output),
            StepDisposition::New
        );
        assert_eq!(
            step_disposition(&[], "a", 0, "k1", "a2", Some("join-1"), &output),
            StepDisposition::Discontinuous
        );
        let existing = vec![branch_step(1, "k1", "a", Some("a2"))];
        let before = existing.clone();
        assert_eq!(
            step_disposition(&existing, "a", 1, "k2", "a", Some("a2"), &output),
            StepDisposition::Discontinuous
        );
        assert_eq!(
            step_disposition(&existing, "a", 1, "k2", "b", Some("join-1"), &output),
            StepDisposition::Discontinuous
        );
        assert_eq!(
            step_disposition(&existing, "a", 0, "k2", "a", Some("a2"), &output),
            StepDisposition::CursorConflict
        );
        assert_eq!(existing, before);
    }

    #[test]
    fn new_append_requires_running_unreceived_exact_replay_retained() {
        assert!(require_running(&locked_run()).is_ok());
        for status in ["pending", "paused"] {
            let run = LockedRun {
                status: status.to_owned(),
                ..locked_run()
            };
            assert_eq!(code(require_running(&run)), "GRAPH_JOIN_RUN_NOT_RUNNING");
        }
        let pending_state = pending().state;
        assert!(require_unreceived(&pending_state, "a").is_ok());
        let received = pending_state.receive(0, &domain(), "a", "k1").unwrap();
        let received_before = received.clone();
        assert_eq!(
            code(require_unreceived(&received, "a")),
            "GRAPH_JOIN_BRANCH_RECEIVED"
        );
        assert!(require_unreceived(&received, "b").is_ok());
        assert_eq!(received, received_before);
        assert_eq!(
            code(require_unreceived(&joined().state, "a")),
            "GRAPH_JOIN_BRANCH_RECEIVED"
        );
        let existing = vec![branch_step(1, "k1", "a", Some("a2"))];
        let output = json!({ "ok": true });
        assert_eq!(
            step_disposition(&existing, "a", 0, "k1", "a", Some("a2"), &output),
            StepDisposition::Replay(existing[0].clone())
        );
        assert_eq!(
            step_disposition(&existing, "a", 1, "k2", "a2", Some("join-1"), &output),
            StepDisposition::New
        );
    }

    #[test]
    fn branch_steps_coherence_requires_contiguous_chain() {
        let first = branch_step(1, "k1", "a", Some("a2"));
        let second = branch_step(2, "k2", "a2", Some("join-1"));
        assert!(steps_coherent(&[]).is_ok());
        assert!(steps_coherent(&[first.clone(), second.clone()]).is_ok());
        let gap = branch_step(3, "k2", "a2", Some("join-1"));
        assert_eq!(code(steps_coherent(&[first.clone(), gap])), "GRAPH_JOIN_SOURCE_INVALID");
        let broken = branch_step(2, "k2", "b", Some("join-1"));
        assert_eq!(code(steps_coherent(&[first.clone(), broken])), "GRAPH_JOIN_SOURCE_INVALID");
        let dup_key = branch_step(2, "k1", "a2", Some("join-1"));
        assert_eq!(code(steps_coherent(&[first.clone(), dup_key])), "GRAPH_JOIN_SOURCE_INVALID");
        let regressed = GraphBranchStep {
            lease_fence: 0,
            ..branch_step(2, "k2", "a2", Some("join-1"))
        };
        assert_eq!(code(steps_coherent(&[first, regressed])), "GRAPH_JOIN_SOURCE_INVALID");
        assert!(steps_coherent(&[second]).is_err());
    }

    #[test]
    fn stored_branch_step_round_trip_and_scope() {
        let step = branch_step(1, "k1", "a", Some("a2"));
        let rebuilt = step_from_stored(
            &scope(),
            "a",
            step.company.as_str(),
            &step.product,
            &step.workflow,
            &step.run_key,
            &step.join_id,
            0,
            &step.branch_id,
            step.seq,
            &step.step_key,
            &step.node_id,
            step.next_node.as_deref(),
            &step.output,
            step.lease_fence,
            step.created_at,
        )
        .unwrap();
        assert_eq!(rebuilt, step);
        let foreign = step_from_stored(
            &scope(),
            "a",
            step.company.as_str(),
            &step.product,
            &step.workflow,
            &step.run_key,
            "other-join",
            0,
            &step.branch_id,
            step.seq,
            &step.step_key,
            &step.node_id,
            step.next_node.as_deref(),
            &step.output,
            step.lease_fence,
            step.created_at,
        );
        assert_eq!(code(foreign), "GRAPH_JOIN_SOURCE_INVALID");
        let wrong_branch = step_from_stored(
            &scope(),
            "a",
            step.company.as_str(),
            &step.product,
            &step.workflow,
            &step.run_key,
            &step.join_id,
            0,
            "b",
            step.seq,
            &step.step_key,
            &step.node_id,
            step.next_node.as_deref(),
            &step.output,
            step.lease_fence,
            step.created_at,
        );
        assert_eq!(code(wrong_branch), "GRAPH_JOIN_SOURCE_INVALID");
    }

    #[test]
    fn branch_step_sql_is_scoped_ordered_and_pinned() {
        assert!(STEPS_BY_BRANCH.contains("join_id=$5"), "{STEPS_BY_BRANCH}");
        assert!(STEPS_BY_BRANCH.contains("iteration=$6"), "{STEPS_BY_BRANCH}");
        assert!(STEPS_BY_BRANCH.contains("branch_id=$7"), "{STEPS_BY_BRANCH}");
        assert!(STEPS_BY_BRANCH.ends_with("ORDER BY seq"), "{STEPS_BY_BRANCH}");
        assert!(
            INSERT_BRANCH_STEP.contains("workflow_graph_branch_steps(company_id,product,workflow,run_key,join_id,iteration,branch_id,seq,step_key,node_id,next_node,output,lease_fence,created_at)"),
            "{INSERT_BRANCH_STEP}"
        );
        assert!(INSERT_BRANCH_STEP.contains("VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)"), "{INSERT_BRANCH_STEP}");
        assert!(RUN_PIN.contains("version,lease_fence"), "{RUN_PIN}");
        assert!(LOCK_RUN.contains("version,lease_token,lease_fence"), "{LOCK_RUN}");
        assert_eq!(code(Err::<(), Error>(step_invalid().into())), "GRAPH_JOIN_STEP_INVALID");
        assert_eq!(code(Err::<(), Error>(branch_received().into())), "GRAPH_JOIN_BRANCH_RECEIVED");
        assert_eq!(code(Err::<(), Error>(run_not_running().into())), "GRAPH_JOIN_RUN_NOT_RUNNING");
    }

    #[test]
    fn receive_steps_require_complete_pinned_evidence() {
        let document = parallel_doc();
        assert_eq!(
            code(steps_proven(&document, "join-1", "a", &[], 1)),
            "GRAPH_JOIN_STEP_INVALID"
        );
        let partial = [branch_step(1, "k1", "a", Some("a2"))];
        assert_eq!(
            code(steps_proven(&document, "join-1", "a", &partial, 1)),
            "GRAPH_JOIN_STEP_INVALID"
        );
        let complete = [
            branch_step(1, "k1", "a", Some("a2")),
            branch_step(2, "k2", "a2", Some("join-1")),
        ];
        assert!(steps_proven(&document, "join-1", "a", &complete, 1).is_ok());
        let direct = [GraphBranchStep {
            branch_id: "b".into(),
            ..branch_step(1, "k1", "b", Some("join-1"))
        }];
        assert!(steps_proven(&document, "join-1", "b", &direct, 1).is_ok());
        let shortcut = [branch_step(1, "k1", "a", Some("join-1"))];
        assert_eq!(
            code(steps_proven(&document, "join-1", "a", &shortcut, 1)),
            "GRAPH_JOIN_STEP_INVALID"
        );
        let future = [GraphBranchStep {
            lease_fence: 2,
            branch_id: "b".into(),
            ..branch_step(1, "k1", "b", Some("join-1"))
        }];
        assert_eq!(
            code(steps_proven(&document, "join-1", "b", &future, 1)),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
        assert_eq!(
            code(steps_proven(&document, "join-1", "b", &direct, 0)),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
    }

    #[test]
    fn replay_gate_accepts_coherent_and_rejects_forged_status() {
        assert!(require_replayable(&pending()).is_ok());
        assert!(require_replayable(&joined()).is_ok());
        let mut forged = joined();
        forged.status = "pending".to_owned();
        assert_eq!(
            code(require_replayable(&forged)),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
        let mut forged = pending();
        forged.status = "joined".to_owned();
        assert_eq!(
            code(require_replayable(&forged)),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
        let mut forged = joined();
        forged.joined_at = None;
        assert_eq!(
            code(require_replayable(&forged)),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
    }

    #[test]
    fn replay_proof_branches_follow_persisted_receipts() {
        assert!(receipt_branches(&pending().state).is_empty());
        let received = pending()
            .state
            .receive(0, &domain(), "b", "k2")
            .unwrap();
        assert_eq!(receipt_branches(&received), ["b"]);
        assert_eq!(receipt_branches(&joined().state), ["a", "b", "c"]);
    }

    #[test]
    fn legacy_receipt_detector_blocks_only_receipts_without_steps() {
        let steps = [branch_step(1, "k1", "a", Some("a2"))];
        assert!(!legacy_receipt_blocked(&pending(), "a", &[]));
        assert!(!legacy_receipt_blocked(&pending(), "a", &steps));
        let mut legacy = pending();
        legacy.state = pending()
            .state
            .receive(0, &domain(), "a", "k1")
            .unwrap();
        legacy.revision = 1;
        legacy.version = 2;
        legacy.updated_at = 150;
        assert_eq!(legacy.state.receipts().len(), 1);
        assert!(legacy_receipt_blocked(&legacy, "a", &[]));
        assert!(!legacy_receipt_blocked(&legacy, "a", &steps));
        assert!(!legacy_receipt_blocked(&legacy, "b", &[]));
        for branch in ["a", "b", "c"] {
            assert!(legacy_receipt_blocked(&joined(), branch, &[]), "{branch}");
            assert!(!legacy_receipt_blocked(&joined(), branch, &steps), "{branch}");
        }
        let blocked = business(Err::<(), Error>(legacy_receipts_blocked().into()).unwrap_err());
        assert_eq!(blocked.kind, FailureKind::Conflict);
        assert_eq!(blocked.code, "GRAPH_JOIN_LEGACY_RECEIPTS_BLOCKED");
        assert_eq!(
            code(steps_proven(&parallel_doc(), "join-1", "a", &[], 1)),
            "GRAPH_JOIN_STEP_INVALID"
        );
    }

    #[test]
    fn replay_after_branch_received_by_join_winner_is_denied() {
        let received = pending().state.receive(0, &domain(), "a", "k1").unwrap();
        let existing = vec![
            branch_step(1, "k1", "a", Some("a2")),
            branch_step(2, "k2", "a2", Some("join-1")),
        ];
        let output = json!({ "ok": true });
        assert_eq!(
            step_disposition(&existing, "a", 1, "k2", "a2", Some("join-1"), &output),
            StepDisposition::Replay(existing[1].clone())
        );
        assert_eq!(
            code(require_unreceived(&received, "a")),
            "GRAPH_JOIN_BRANCH_RECEIVED"
        );
        assert!(require_unreceived(&received, "b").is_ok());
        for branch in ["a", "b", "c"] {
            assert_eq!(
                code(require_unreceived(&joined().state, branch)),
                "GRAPH_JOIN_BRANCH_RECEIVED",
                "{branch}"
            );
        }
    }

    #[test]
    fn stored_branch_step_rejects_cross_run_and_foreign_scope_rows() {
        let step = branch_step(1, "k1", "a", Some("a2"));
        for (company, product, workflow, run_key) in [
            (
                "company-2",
                step.product.as_str(),
                step.workflow.as_str(),
                step.run_key.as_str(),
            ),
            (
                step.company.as_str(),
                "billing",
                step.workflow.as_str(),
                step.run_key.as_str(),
            ),
            (
                step.company.as_str(),
                step.product.as_str(),
                "ship",
                step.run_key.as_str(),
            ),
            (
                step.company.as_str(),
                step.product.as_str(),
                step.workflow.as_str(),
                "run-key-2",
            ),
        ] {
            let result = step_from_stored(
                &scope(),
                "a",
                company,
                product,
                workflow,
                run_key,
                &step.join_id,
                0,
                &step.branch_id,
                step.seq,
                &step.step_key,
                &step.node_id,
                step.next_node.as_deref(),
                &step.output,
                step.lease_fence,
                step.created_at,
            );
            assert_eq!(
                code(result),
                "GRAPH_JOIN_SOURCE_INVALID",
                "{company} {product} {workflow} {run_key}"
            );
        }
    }

    fn checkpoint(revision: u64) -> CheckpointState {
        use crate::domain::graph_checkpoint::CheckpointScope;
        CheckpointState::for_document(
            CheckpointScope::new("company-1", "run-key-1").unwrap(),
            "approve",
            revision,
            &parallel_doc(),
            "s",
        )
        .unwrap()
    }

    fn checkpoint_output(revision: u64) -> Value {
        serde_json::from_str(&checkpoint(revision).encode().unwrap()).unwrap()
    }

    #[test]
    fn authoritative_revision_follows_migrated_pin_not_record_version() {
        let migrated = SuccessorLink {
            from_version: 1,
            to_version: 2,
            migrated: checkpoint(2),
        };
        assert_eq!(effective_revision(&scope(), 1, &json!({}), &[]).unwrap(), 1);
        assert_eq!(
            code(effective_revision(&scope(), 1, &json!({}), std::slice::from_ref(&migrated))),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
        assert_eq!(
            effective_revision(&scope(), 1, &checkpoint_output(1), &[]).unwrap(),
            1
        );
        assert_eq!(
            effective_revision(&scope(), 1, &checkpoint_output(2), std::slice::from_ref(&migrated)).unwrap(),
            2
        );
        assert_eq!(
            code(effective_revision(&scope(), 1, &checkpoint_output(1), std::slice::from_ref(&migrated))),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
        assert_eq!(
            code(effective_revision(&scope(), 1, &checkpoint_output(3), std::slice::from_ref(&migrated))),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
        let broken = SuccessorLink {
            from_version: 2,
            to_version: 3,
            migrated: checkpoint(3),
        };
        assert_eq!(
            code(effective_revision(&scope(), 1, &checkpoint_output(2), &[broken])),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
        let forged = SuccessorLink {
            from_version: 1,
            to_version: 3,
            migrated: checkpoint(2),
        };
        assert_eq!(
            code(effective_revision(&scope(), 1, &checkpoint_output(2), &[forged])),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
        assert_eq!(
            code(effective_revision(&scope(), 1, &json!({"pin": {}}), &[])),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
        assert_eq!(
            code(effective_revision(&scope(), 0, &json!({}), &[])),
            "GRAPH_JOIN_SOURCE_INVALID"
        );
        assert!(LOCK_RUN.contains("output"), "{LOCK_RUN}");
        assert!(RUN_PIN.contains("output"), "{RUN_PIN}");
        assert!(MIGRATIONS_BY_RUN.contains("workflow_graph_migrations"), "{MIGRATIONS_BY_RUN}");
        assert!(MIGRATIONS_BY_RUN.contains("migrated_output"), "{MIGRATIONS_BY_RUN}");
        let existing = vec![branch_step(1, "k1", "a", Some("join-1"))];
        let output = json!({ "ok": true });
        assert_eq!(
            step_disposition(&existing, "a", 0, "k1", "a", Some("join-1"), &output),
            StepDisposition::Replay(existing[0].clone())
        );
        assert_eq!(
            code(validate_step_edge(&parallel_doc(), "join-1", "a", "a", Some("join-1"))),
            "GRAPH_JOIN_STEP_INVALID"
        );
        assert!(validate_step_edge(&parallel_doc(), "join-1", "a", "a", Some("a2")).is_ok());
        assert_eq!(locked_run().record_version, 1);
        assert_eq!(locked_run().graph_revision, 1);
    }
}

use super::graph_join_postgres::{GraphBranchStep, GraphJoin, GraphJoinScope, PgGraphJoinStore};
use super::graph_revision_postgres::PgGraphRevisionStore;
use super::graph_subflow_postgres::PgGraphSubflowStore;
use crate::domain::default_workflow::MAX_VERSION;
use crate::domain::graph_checkpoint::{
    CheckpointScope, CheckpointState, CheckpointStatus, StepArgs, StepReceipt,
};
use crate::domain::graph_document::{EdgeKind, GraphDocument, NodeKind};
use crate::domain::graph_join::MAX_BRANCHES;
use crate::domain::graph_subflow::{SubflowOperation, SubflowStack};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

const RUN_FOR_UPDATE: &str = "SELECT company_id,product,workflow,run_key,start_node,version,status,cursor_node,cursor_seq,output,lease_token,lease_fence,lease_until,created_at,updated_at \
 FROM workflow_graph_runs WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 FOR UPDATE";
const RUN_SNAPSHOT: &str = "SELECT r.company_id,r.product,r.workflow,r.run_key,r.start_node,r.version,r.status,r.cursor_node,r.cursor_seq,r.output,r.lease_token,r.lease_fence,r.lease_until,r.created_at,r.updated_at,\
 COALESCE((SELECT jsonb_agg(jsonb_build_object('seq',s.seq,'step_key',s.step_key,'node_id',s.node_id,'next_node',s.next_node,'status',s.status,'output',s.output,'lease_fence',s.lease_fence) ORDER BY s.seq) \
 FROM workflow_graph_run_steps s WHERE s.company_id=r.company_id AND s.product=r.product AND s.workflow=r.workflow AND s.run_key=r.run_key),'[]'::jsonb) AS steps_json,\
 COALESCE((SELECT jsonb_agg(jsonb_build_object('seq',s.seq,'step_key',s.step_key,'node_id',s.node_id,'next_node',s.next_node,'status',s.status,'output',s.output,'lease_fence',s.lease_fence) ORDER BY s.seq) \
 FROM workflow_graph_subflow_steps s WHERE s.company_id=r.company_id AND s.product=r.product AND s.workflow=r.workflow AND s.run_key=r.run_key),'[]'::jsonb) AS subflow_steps_json,\
 COALESCE((SELECT jsonb_agg(jsonb_build_object('fromVersion',m.from_version,'toVersion',m.to_version,'migratedOutput',m.migrated_output) ORDER BY m.from_version) \
 FROM workflow_graph_migrations m WHERE m.company_id=r.company_id AND m.product=r.product AND m.workflow=r.workflow AND m.run_key=r.run_key),'[]'::jsonb) AS migrations_json \
 FROM workflow_graph_runs r WHERE r.company_id=$1 AND r.product=$2 AND r.workflow=$3 AND r.run_key=$4";
const MIGRATIONS_BY_RUN: &str = "SELECT from_version,to_version,migrated_output \
 FROM workflow_graph_migrations WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY from_version";
const INSERT_RUN: &str = "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,start_node,version,status,cursor_node,cursor_seq,output,lease_token,lease_fence,lease_until,created_at,updated_at) \
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15) \
 ON CONFLICT(company_id,product,workflow,run_key) DO NOTHING";
const STEPS_BY_RUN: &str = "SELECT seq,step_key,node_id,next_node,status,output,lease_fence,created_at \
 FROM workflow_graph_run_steps WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY seq";
const SUBFLOW_STEPS_BY_RUN: &str = "SELECT seq,step_key,node_id,next_node,status,output,lease_fence,created_at \
 FROM workflow_graph_subflow_steps WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY seq";
const INSERT_STEP: &str = "INSERT INTO workflow_graph_run_steps(company_id,product,workflow,run_key,seq,step_key,node_id,next_node,status,output,lease_fence,created_at) \
 SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12 WHERE EXISTS (SELECT 1 FROM workflow_graph_runs r \
 WHERE r.company_id=$1 AND r.product=$2 AND r.workflow=$3 AND r.run_key=$4 AND r.version=$13 AND r.lease_fence=$14 AND r.cursor_seq=$15 AND r.lease_token IS NOT DISTINCT FROM $16 AND r.status='running' AND r.lease_until>$18 \
 AND NOT EXISTS (SELECT 1 FROM workflow_graph_migrations m WHERE m.company_id=$1 AND m.product=$2 AND m.workflow=$3 AND m.run_key=$4 AND m.from_version=$17))";
const UPDATE_RUN: &str = "UPDATE workflow_graph_runs SET status=$5,cursor_node=$6,cursor_seq=$7,output=$8,lease_token=$9,lease_fence=$10,lease_until=$11,updated_at=$12 \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND version=$13 AND lease_fence=$14 AND cursor_seq=$15 AND updated_at<=$12 AND status NOT IN ('completed','failed','cancelled') AND lease_token IS NOT DISTINCT FROM $16 \
 AND NOT EXISTS (SELECT 1 FROM workflow_graph_migrations m WHERE m.company_id=$1 AND m.product=$2 AND m.workflow=$3 AND m.run_key=$4 AND m.from_version=$17) \
AND ($18 OR lease_until>$12)";
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RUN_INVALID",
        "A scoped graph run with a valid owner, revision, and time is required.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_RUN_NOT_FOUND",
        "The graph run does not exist in this scope.",
    )
}

fn active_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_RUN_ACTIVE_NOT_FOUND",
        "No active graph revision exists in this scope.",
    )
}

fn start_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RUN_START_CONFLICT",
        "The graph run is already pinned to a different revision.",
    )
}

fn lease_held() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RUN_LEASE_HELD",
        "The graph run lease is still held; reload and retry after it expires.",
    )
}

fn lease_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RUN_LEASE_STALE",
        "The caller does not hold the current graph run lease.",
    )
}

fn revision_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RUN_REVISION_CONFLICT",
        "The graph run changed; reload it and retry the transition.",
    )
}

fn step_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RUN_STEP_CONFLICT",
        "A different step receipt already exists for this node or step key.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RUN_TERMINATED",
        "The graph run has already finished.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_RUN_SOURCE_INVALID",
        "The stored graph run is invalid.",
    )
}

fn stale_version() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RUN_STALE_VERSION",
        "The graph run pin is superseded by a migrated successor; reload it before continuing.",
    )
}

fn join_step_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_JOIN_STEP_INVALID",
        "A branch step with a registered branch, pinned edge, step key, and output is required.",
    )
}

const MAX_LEASE_MS: i64 = 3_600_000;

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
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

fn terminal_status(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "cancelled")
}

async fn db_now(connection: &mut PgConnection) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(&mut *connection)
        .await
        .map_err(Error::from)
}

fn lease_live(lease_until: Option<i64>, db_now: i64) -> bool {
    lease_until.is_some_and(|until| until > db_now)
}

fn valid_lease_window(lease_until: i64, db_now: i64) -> bool {
    lease_until
        .checked_sub(db_now)
        .is_some_and(|span| (1..=MAX_LEASE_MS).contains(&span))
}

fn valid_version(version: i64) -> bool {
    (1..=MAX_VERSION).contains(&version)
}

fn valid_status(status: &str) -> bool {
    matches!(
        status,
        "pending" | "running" | "paused" | "completed" | "failed" | "cancelled"
    )
}

fn seq_of(value: u64) -> Result<i64, BusinessError> {
    i64::try_from(value)
        .ok()
        .filter(|seq| *seq >= 0 && *seq <= MAX_VERSION)
        .ok_or_else(invalid)
}

fn next_step_seq(stored_steps: &[StoredStep]) -> Result<i64, BusinessError> {
    let max_seq = stored_steps.iter().map(|step| step.seq).max().unwrap_or(0);
    let next = max_seq.checked_add(1).ok_or_else(invalid)?;
    seq_of(u64::try_from(next).map_err(|_| invalid())?)
}

fn require_transaction(connection: &PgConnection) -> Result<(), Error> {
    if connection.is_in_transaction() {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "GRAPH_RUN_TRANSACTION_REQUIRED",
            "A caller transaction is required.",
        )
        .into())
    }
}

fn encode(state: &CheckpointState) -> Result<Value, BusinessError> {
    serde_json::from_str(&state.encode()?).map_err(|_| invalid())
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphRunScope {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
}

impl GraphRunScope {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if valid_id(self.company.as_str())
            && valid_id(&self.product)
            && valid_id(&self.workflow)
            && valid_id(&self.run_key)
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    fn domain_scope(&self) -> Result<CheckpointScope, BusinessError> {
        CheckpointScope::new(self.company.as_str(), &self.run_key)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphRun {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub start_node: String,
    pub version: i64,
    pub status: String,
    pub cursor_node: Option<String>,
    pub cursor_seq: i64,
    pub lease_token: Option<String>,
    pub lease_fence: i64,
    pub lease_until: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub checkpoint: CheckpointState,
}

impl GraphRun {
    pub fn validate(&self) -> Result<(), BusinessError> {
        let lease_coherent = match (&self.lease_token, self.lease_until) {
            (None, None) => true,
            (Some(token), Some(until)) => valid_token(token) && until > 0,
            _ => false,
        };
        let cursor_coherent =
            self.cursor_node.is_none() || (self.cursor_seq > 0 && self.cursor_seq <= MAX_VERSION);
        if valid_id(self.company.as_str())
            && valid_id(&self.product)
            && valid_id(&self.workflow)
            && valid_id(&self.run_key)
            && valid_id(&self.start_node)
            && valid_version(self.version)
            && valid_status(&self.status)
            && cursor_coherent
            && (0..=MAX_VERSION).contains(&self.lease_fence)
            && self.created_at > 0
            && self.updated_at >= self.created_at
            && lease_coherent
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct StoredStep {
    seq: i64,
    step_key: String,
    node_id: String,
    next_node: Option<String>,
    status: String,
    output: Value,
    lease_fence: i64,
}

#[derive(Clone, Debug, PartialEq)]
struct StoredSuccessor {
    from_version: i64,
    to_version: i64,
    migrated: CheckpointState,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StepDisposition {
    New,
    Replay,
    Conflict,
}

fn step_disposition(
    checkpoint: &CheckpointState,
    stored_steps: &[StoredStep],
    node_id: &str,
    step_key: &str,
    output: &str,
    next_node: Option<&str>,
) -> StepDisposition {
    if let Some(existing) = checkpoint
        .steps()
        .iter()
        .find(|step: &&StepReceipt| step.node_id() == node_id)
    {
        let stored_matches = stored_steps.iter().any(|stored| {
            stored.node_id == node_id
                && stored.step_key == step_key
                && stored.output == Value::String(output.to_owned())
                && stored.next_node.as_deref() == next_node
        });
        return if existing.key() == step_key && existing.output() == output && stored_matches {
            StepDisposition::Replay
        } else {
            StepDisposition::Conflict
        };
    }
    if checkpoint.steps().iter().any(|step| step.key() == step_key)
        || stored_steps
            .iter()
            .any(|stored| stored.step_key == step_key)
    {
        return StepDisposition::Conflict;
    }
    StepDisposition::New
}

fn replay_ok(checkpoint: &CheckpointState, expected_revision: u64) -> bool {
    expected_revision == checkpoint.revision()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StepGate {
    ProceedNew,
    ReplayOk,
    FinishedReplayOk,
    FinishedRevisionConflict,
    RevisionConflict,
    StepConflict,
    Terminated,
}

fn step_gate(run: &GraphRun, disposition: StepDisposition, expected_revision: u64) -> StepGate {
    if run.status == "failed" || run.status == "cancelled" {
        return StepGate::Terminated;
    }
    if run.checkpoint.is_finished() {
        return match disposition {
            StepDisposition::Replay if replay_ok(&run.checkpoint, expected_revision) => {
                StepGate::FinishedReplayOk
            }
            StepDisposition::Replay => StepGate::FinishedRevisionConflict,
            _ => StepGate::Terminated,
        };
    }
    match disposition {
        StepDisposition::Replay if replay_ok(&run.checkpoint, expected_revision) => {
            StepGate::ReplayOk
        }
        StepDisposition::Replay => StepGate::RevisionConflict,
        StepDisposition::Conflict => StepGate::StepConflict,
        StepDisposition::New if run.checkpoint.revision() == expected_revision => {
            StepGate::ProceedNew
        }
        StepDisposition::New => StepGate::RevisionConflict,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FinishGate {
    Proceed,
    ReplayOk,
    FinishedRevisionConflict,
    RevisionConflict,
    Terminated,
}

fn finish_gate(run: &GraphRun, expected_revision: u64, finish_key: &str) -> FinishGate {
    if run.status == "failed" || run.status == "cancelled" {
        return FinishGate::Terminated;
    }
    if run.checkpoint.is_finished() {
        return if run.checkpoint.finish_key() == Some(finish_key) {
            if expected_revision == run.checkpoint.revision() {
                FinishGate::ReplayOk
            } else {
                FinishGate::FinishedRevisionConflict
            }
        } else {
            FinishGate::Terminated
        };
    }
    if run.checkpoint.revision() == expected_revision {
        FinishGate::Proceed
    } else {
        FinishGate::RevisionConflict
    }
}

fn without_token(mut run: GraphRun) -> GraphRun {
    run.lease_token = None;
    run
}

fn finished_receipt(mut run: GraphRun) -> Result<GraphRun, Error> {
    let mut encoded: Value = encode(&run.checkpoint).map_err(|_| source_invalid())?;
    let steps = encoded
        .get_mut("steps")
        .and_then(Value::as_array_mut)
        .ok_or_else(source_invalid)?;
    for step in steps {
        if let Some(output) = step.get_mut("output") {
            *output = Value::String(String::new());
        }
    }
    let text = serde_json::to_string(&encoded).map_err(|_| source_invalid())?;
    run.checkpoint = CheckpointState::parse(&text).map_err(|_| source_invalid())?;
    Ok(without_token(run))
}

fn acquired(checkpoint: &CheckpointState) -> Result<CheckpointState, BusinessError> {
    if checkpoint.status() == CheckpointStatus::Running {
        let released = checkpoint.release_lease(
            checkpoint.revision(),
            checkpoint.scope(),
            checkpoint.lease_generation(),
        )?;
        return released.acquire_lease(released.revision(), released.scope());
    }
    checkpoint.acquire_lease(checkpoint.revision(), checkpoint.scope())
}

fn holding(checkpoint: &CheckpointState) -> Result<CheckpointState, BusinessError> {
    if checkpoint.status() == CheckpointStatus::Running {
        return Ok(checkpoint.clone());
    }
    checkpoint.acquire_lease(checkpoint.revision(), checkpoint.scope())
}

fn released(checkpoint: &CheckpointState) -> Result<CheckpointState, BusinessError> {
    checkpoint.release_lease(
        checkpoint.revision(),
        checkpoint.scope(),
        checkpoint.lease_generation(),
    )
}

fn stepped(
    checkpoint: &CheckpointState,
    node_id: &str,
    step_key: &str,
    output: &str,
    next_node: Option<&str>,
) -> Result<CheckpointState, BusinessError> {
    let running = holding(checkpoint)?;
    running.complete_step(StepArgs {
        expected_revision: running.revision(),
        scope: running.scope(),
        lease_generation: running.lease_generation(),
        node_id,
        key: step_key,
        output,
        next_node,
    })
}

fn apply_finish(
    checkpoint: &CheckpointState,
    finish_key: &str,
) -> Result<CheckpointState, BusinessError> {
    let running = holding(checkpoint)?;
    running.finish(
        running.revision(),
        running.scope(),
        running.lease_generation(),
        finish_key,
    )
}

pub fn branch_key(scope: &GraphRunScope, join_id: &str, iteration: u32, branch: &str) -> String {
    let iteration = iteration.to_string();
    let parts: [&str; 8] = [
        scope.company.as_str(),
        scope.product.as_str(),
        scope.workflow.as_str(),
        scope.run_key.as_str(),
        "branch",
        join_id,
        &iteration,
        branch,
    ];
    let mut bytes: Vec<u8> = Vec::new();
    for part in parts {
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0);
    }
    let mut key = String::from("grb:");
    for byte in Sha256::digest(&bytes).iter() {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

pub fn branch_step_key(
    scope: &GraphRunScope,
    join_id: &str,
    iteration: u32,
    branch_id: &str,
    seq: i64,
    node_id: &str,
) -> String {
    let iteration = iteration.to_string();
    let seq = seq.to_string();
    let parts: [&str; 10] = [
        scope.company.as_str(),
        scope.product.as_str(),
        scope.workflow.as_str(),
        scope.run_key.as_str(),
        "branch-step",
        join_id,
        &iteration,
        branch_id,
        &seq,
        node_id,
    ];
    let mut bytes: Vec<u8> = Vec::new();
    for part in parts {
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0);
    }
    let mut key = String::from("gbs:");
    for byte in Sha256::digest(&bytes).iter() {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

fn declared_edge(document: &GraphDocument, from: &str, to: &str) -> bool {
    document
        .edges
        .iter()
        .any(|edge| edge.from == from && edge.to == to)
}

fn split_branches(document: &GraphDocument, split_id: &str, join_id: &str) -> Option<Vec<String>> {
    let mut branches: Vec<String> = Vec::new();
    for edge in &document.edges {
        if edge.kind == EdgeKind::Next
            && edge.from == split_id
            && edge.to != join_id
            && !branches.contains(&edge.to)
        {
            branches.push(edge.to.clone());
        }
    }
    if branches.len() < 2
        || branches.len() > MAX_BRANCHES
        || branches
            .iter()
            .any(|branch| document.node(branch).is_none())
    {
        return None;
    }
    branches.sort();
    Some(branches)
}

fn split_iteration(output: &str, join_id: &str) -> Option<u32> {
    let iteration: u32 = output
        .strip_prefix("split:")?
        .strip_prefix(join_id)?
        .strip_prefix(':')?
        .parse()
        .ok()?;
    (format!("split:{join_id}:{iteration}") == output).then_some(iteration)
}

fn joined_iteration_revision(output: &str, join_id: &str) -> Option<(u32, u64)> {
    let rest = output
        .strip_prefix("joined:")?
        .strip_prefix(join_id)?
        .strip_prefix(':')?;
    let (iteration, revision) = rest.rsplit_once(':')?;
    let iteration: u32 = iteration.parse().ok()?;
    let revision: u64 = revision.parse().ok()?;
    (format!("joined:{join_id}:{iteration}:{revision}") == output).then_some((iteration, revision))
}

fn sub_proof_ok(
    scope: &GraphRunScope,
    document: &GraphDocument,
    node_id: &str,
    output: &str,
) -> bool {
    let Some(pin) = document.subflow_pin(node_id) else {
        return false;
    };
    let Ok(stack) = SubflowStack::parse(output) else {
        return false;
    };
    let Some(frame) = stack.last_frame() else {
        return false;
    };
    let root_ok = stack
        .frames()
        .first()
        .is_some_and(|root| root.workflow_id() == scope.workflow);
    root_ok
        && stack.tenant_id() == scope.company.as_str()
        && stack.last_operation() == Some(SubflowOperation::Complete)
        && stack.last_outputs().is_some()
        && frame.tenant_id() == scope.company.as_str()
        && frame.workflow_id() == pin.workflow_id.as_str()
        && frame.version() == pin.version
        && frame.digest() == pin.digest.as_str()
}

fn sub_root_ok(stack: &SubflowStack, scope: &GraphRunScope, version: i64) -> bool {
    stack.tenant_id() == scope.company.as_str()
        && stack.frames().first().is_some_and(|root| {
            root.workflow_id() == scope.workflow
                && u64::try_from(version).ok() == Some(u64::from(root.version()))
        })
}

fn subflow_operation(step: &StoredStep) -> Option<SubflowOperation> {
    match step.output.get("kind").and_then(Value::as_str) {
        Some("graphSubflowInvoke") => Some(SubflowOperation::Invoke),
        Some("graphSubflowComplete") => Some(SubflowOperation::Complete),
        _ => None,
    }
}

fn hash_shape(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn subflow_row_ok(scope: &GraphRunScope, step: &StoredStep, operation: SubflowOperation) -> bool {
    let Some(object) = step.output.as_object() else {
        return false;
    };
    if object.len() != 5 || step.status != "completed" || step.next_node.is_some() {
        return false;
    }
    let Some(owner_hash) = object.get("ownerHash").and_then(Value::as_str) else {
        return false;
    };
    let Some(stack_digest) = object.get("stackDigest").and_then(Value::as_str) else {
        return false;
    };
    if !hash_shape(owner_hash) || !hash_shape(stack_digest) {
        return false;
    }
    if object.get("leaseFence").and_then(Value::as_i64) != Some(step.lease_fence) {
        return false;
    }
    let Some(stack_value) = object.get("stack") else {
        return false;
    };
    let Ok(stack) = SubflowStack::parse(&stack_value.to_string()) else {
        return false;
    };
    stack
        .encode()
        .map(|encoded| hash_token(&encoded) == stack_digest)
        .unwrap_or(false)
        && stack.tenant_id() == scope.company.as_str()
        && stack
            .frames()
            .first()
            .is_some_and(|root| root.workflow_id() == scope.workflow)
        && stack.last_operation() == Some(operation)
        && step.node_id == format!("subflow-{}", stack.revision())
        && valid_id(&step.step_key)
        && stack.last_key() == Some(step.step_key.as_str())
}

fn row_stack(step: &StoredStep) -> Option<SubflowStack> {
    SubflowStack::parse(&step.output.get("stack")?.to_string()).ok()
}

fn validate_subflow_steps(
    scope: &GraphRunScope,
    steps: &[StoredStep],
    lease_fence: i64,
) -> Result<(), Error> {
    let mut ordered: Vec<&StoredStep> = steps.iter().collect();
    ordered.sort_by_key(|stored| stored.seq);
    let mut previous_fence = 0_i64;
    let mut seen_nodes: Vec<&str> = Vec::with_capacity(ordered.len());
    let mut seen_keys: Vec<&str> = Vec::with_capacity(ordered.len());
    for (index, stored) in ordered.iter().enumerate() {
        let seq = i64::try_from(index + 1).map_err(|_| source_invalid())?;
        let fence_ok = stored.lease_fence >= previous_fence
            && stored.lease_fence >= 1
            && stored.lease_fence <= lease_fence;
        let operation = subflow_operation(stored);
        if stored.seq != seq
            || !fence_ok
            || seen_nodes.contains(&stored.node_id.as_str())
            || seen_keys.contains(&stored.step_key.as_str())
            || operation.is_none_or(|operation| !subflow_row_ok(scope, stored, operation))
        {
            return Err(source_invalid().into());
        }
        seen_nodes.push(stored.node_id.as_str());
        seen_keys.push(stored.step_key.as_str());
        previous_fence = stored.lease_fence;
    }
    Ok(())
}

struct PendingCall {
    caller: String,
    workflow: String,
    version: u32,
    digest: String,
}

fn pending_call(stack: &SubflowStack) -> Option<PendingCall> {
    let frame = stack.top()?;
    Some(PendingCall {
        caller: frame.caller_node()?.to_owned(),
        workflow: frame.workflow_id().to_owned(),
        version: frame.version(),
        digest: frame.digest().to_owned(),
    })
}

fn durable_completion_ok(
    scope: &GraphRunScope,
    document: &GraphDocument,
    node_id: &str,
    step_key: &str,
    output: &str,
    steps: &[StoredStep],
) -> bool {
    if !sub_proof_ok(scope, document, node_id, output) {
        return false;
    }
    let Ok(stack) = SubflowStack::parse(output) else {
        return false;
    };
    let Ok(encoded) = stack.encode() else {
        return false;
    };
    let mut ordered: Vec<&StoredStep> = steps.iter().collect();
    ordered.sort_by_key(|stored| stored.seq);
    let mut pending: Vec<PendingCall> = Vec::new();
    let mut matched = false;
    for stored in ordered {
        let Some(operation) = subflow_operation(stored) else {
            return false;
        };
        if !subflow_row_ok(scope, stored, operation) {
            return false;
        }
        let Some(row_stack) = row_stack(stored) else {
            return false;
        };
        match operation {
            SubflowOperation::Invoke => {
                let Some(call) = pending_call(&row_stack) else {
                    return false;
                };
                pending.push(call);
            }
            SubflowOperation::Complete => {
                let Some(call) = pending.pop() else {
                    return false;
                };
                let pin_ok = row_stack.last_frame().is_some_and(|frame| {
                    frame.workflow_id() == call.workflow
                        && frame.version() == call.version
                        && frame.digest() == call.digest
                });
                if !pin_ok {
                    return false;
                }
                if call.caller == node_id
                    && stored.step_key == step_key
                    && row_stack.encode().is_ok_and(|text| text == encoded)
                {
                    matched = true;
                }
            }
        }
    }
    matched && !pending.iter().any(|call| call.caller == node_id)
}

fn pending_subflow(
    document: &GraphDocument,
    checkpoint: &CheckpointState,
    steps: &[StoredStep],
) -> bool {
    let at_subflow = checkpoint.current_node().is_some_and(|node_id| {
        document
            .node(node_id)
            .is_some_and(|node| node.kind == NodeKind::Subflow)
    });
    if at_subflow {
        return true;
    }
    let mut ordered: Vec<&StoredStep> = steps.iter().collect();
    ordered.sort_by_key(|stored| stored.seq);
    let mut pending: Vec<String> = Vec::new();
    let mut completed: Vec<String> = Vec::new();
    for stored in ordered {
        let Some(operation) = subflow_operation(stored) else {
            return true;
        };
        let Some(stack) = row_stack(stored) else {
            return true;
        };
        match operation {
            SubflowOperation::Invoke => {
                let Some(caller) = stack.top().and_then(|frame| frame.caller_node()) else {
                    return true;
                };
                pending.push(caller.to_owned());
            }
            SubflowOperation::Complete => {
                let Some(caller) = pending.pop() else {
                    return true;
                };
                completed.push(caller);
            }
        }
    }

    pending.iter().chain(completed.iter()).any(|caller| {
        document
            .node(caller)
            .is_some_and(|node| node.kind == NodeKind::Subflow)
            && !checkpoint.is_completed(caller)
    })
}

#[derive(Clone, Debug, PartialEq)]
struct StoredBranchHistory {
    join_id: String,
    iteration: u32,
    branch_id: String,
    steps: Vec<GraphBranchStep>,
}

fn next_edge(document: &GraphDocument, from: &str, to: &str) -> bool {
    document
        .edges
        .iter()
        .any(|edge| edge.kind == EdgeKind::Next && edge.from == from && edge.to == to)
}

#[allow(clippy::too_many_arguments)]
fn branch_complete(
    document: &GraphDocument,
    scope: &GraphRunScope,
    join_id: &str,
    iteration: u32,
    branch: &str,
    steps: &[GraphBranchStep],
    fence: i64,
) -> bool {
    if steps.is_empty() {
        return branch == join_id
            && document
                .node(branch)
                .is_some_and(|node| node.kind == NodeKind::Join);
    }
    if branch == join_id || fence < 1 {
        return false;
    }
    let mut nodes: Vec<&str> = Vec::with_capacity(steps.len());
    let mut keys: Vec<&str> = Vec::with_capacity(steps.len());
    let mut previous: Option<&str> = None;
    for (index, step) in steps.iter().enumerate() {
        let seq_ok = i64::try_from(index + 1).ok() == Some(step.seq);
        let head_ok = match previous {
            None => step.node_id == branch,
            Some(next) => step.node_id == next,
        };
        let tail_ok = step.next_node.as_deref().is_some_and(|next| {
            next_edge(document, &step.node_id, next)
                && (next == join_id
                    || document
                        .node(next)
                        .is_some_and(|node| node.kind != NodeKind::Join))
        });
        let node_ok = document
            .node(&step.node_id)
            .is_some_and(|node| node.kind != NodeKind::Join);
        let scope_ok = step.company == scope.company
            && step.product == scope.product
            && step.workflow == scope.workflow
            && step.run_key == scope.run_key
            && step.join_id == join_id
            && step.iteration == iteration
            && step.branch_id == branch;
        let sub_ok = document
            .node(&step.node_id)
            .is_some_and(|node| node.kind != NodeKind::Subflow)
            || step
                .output
                .as_str()
                .is_some_and(|text| sub_proof_ok(scope, document, &step.node_id, text));
        if !seq_ok
            || !head_ok
            || !tail_ok
            || !node_ok
            || !scope_ok
            || !sub_ok
            || step.validate().is_err()
            || step.lease_fence < 1
            || step.lease_fence > fence
            || nodes.contains(&step.node_id.as_str())
            || keys.contains(&step.step_key.as_str())
        {
            return false;
        }
        nodes.push(&step.node_id);
        keys.push(&step.step_key);
        previous = step.next_node.as_deref();
    }
    steps.last().and_then(|step| step.next_node.as_deref()) == Some(join_id)
}

fn joined_header_ok(
    scope: &GraphRunScope,
    join: &GraphJoin,
    branches: &[String],
    revision: Option<u64>,
) -> bool {
    if join.validate().is_err()
        || join.company != scope.company
        || join.product != scope.product
        || join.workflow != scope.workflow
        || join.run_key != scope.run_key
        || join.status != "joined"
        || join.joined_at.is_none()
        || !join.state.is_joined()
        || join.state.scope().tenant_id() != scope.company.as_str()
        || join.state.scope().run_id() != scope.run_key
        || join.state.scope().node_id() != join.node_id.as_str()
        || join.state.scope().iteration() != join.iteration
        || join.state.expected() != branches
        || u64::try_from(join.revision).ok() != Some(join.state.revision())
        || revision.is_some_and(|expected| expected != join.state.revision())
    {
        return false;
    }
    join.state.receipts().len() == branches.len()
        && branches.iter().all(|branch| {
            join.state.receipts().iter().any(|receipt| {
                receipt.branch() == branch
                    && receipt.key() == join.state.token(branch)
            })
        })
}

#[allow(clippy::too_many_arguments)]
fn joined_proof_ok(
    scope: &GraphRunScope,
    document: &GraphDocument,
    join: &GraphJoin,
    branches: &[String],
    revision: Option<u64>,
    histories: &[StoredBranchHistory],
    fence: i64,
) -> bool {
    joined_header_ok(scope, join, branches, revision)
        && branches.iter().all(|branch| {
            histories
                .iter()
                .find(|history| {
                    history.join_id == join.node_id
                        && history.iteration == join.iteration
                        && history.branch_id == *branch
                })
                .is_some_and(|history| {
                    branch_complete(
                        document,
                        scope,
                        &join.node_id,
                        join.iteration,
                        branch,
                        &history.steps,
                        fence,
                    )
                })
        })
}

#[allow(clippy::too_many_arguments)]
fn advance_ok(
    scope: &GraphRunScope,
    document: &GraphDocument,
    node_id: &str,
    output: &str,
    next_node: Option<&str>,
    joins: &[GraphJoin],
    histories: &[StoredBranchHistory],
    fence: i64,
) -> bool {
    let Some(node) = document.node(node_id) else {
        return false;
    };
    let Some(next) = next_node else {
        return !matches!(
            node.kind,
            NodeKind::Split | NodeKind::Join | NodeKind::Subflow
        );
    };
    let Some(target) = document.node(next) else {
        return false;
    };
    match node.kind {
        NodeKind::Split => {
            let Some(join_id) = document.join_target(node_id) else {
                return false;
            };
            if next != join_id {
                return false;
            }
            let Some(iteration) = split_iteration(output, join_id) else {
                return false;
            };
            let Some(branches) = split_branches(document, node_id, join_id) else {
                return false;
            };
            joins
                .iter()
                .filter(|join| join.node_id == join_id)
                .any(|join| {
                    join.iteration == iteration
                        && joined_proof_ok(scope, document, join, &branches, None, histories, fence)
                })
        }
        NodeKind::Join => {
            if !declared_edge(document, node_id, next) {
                return false;
            }
            let Some((iteration, revision)) = joined_iteration_revision(output, node_id) else {
                return false;
            };
            let Some(split) = document.nodes.iter().find(|candidate| {
                candidate.kind == NodeKind::Split
                    && document.join_target(&candidate.id) == Some(node_id)
            }) else {
                return false;
            };
            let Some(branches) = split_branches(document, &split.id, node_id) else {
                return false;
            };
            let latest = joins
                .iter()
                .filter(|join| join.node_id == node_id)
                .map(|join| join.iteration)
                .max();
            latest == Some(iteration)
                && joins
                    .iter()
                    .find(|join| join.node_id == node_id && join.iteration == iteration)
                    .is_some_and(|join| {
                        joined_proof_ok(
                            scope,
                            document,
                            join,
                            &branches,
                            Some(revision),
                            histories,
                            fence,
                        )
                    })
        }
        NodeKind::Subflow => {
            target.kind != NodeKind::Join
                && declared_edge(document, node_id, next)
                && sub_proof_ok(scope, document, node_id, output)
        }
        _ => target.kind != NodeKind::Join && declared_edge(document, node_id, next),
    }
}

#[allow(clippy::too_many_arguments)]
fn stale_join_proof(
    scope: &GraphRunScope,
    document: &GraphDocument,
    node_id: &str,
    output: &str,
    next_node: Option<&str>,
    joins: &[GraphJoin],
    histories: &[StoredBranchHistory],
    fence: i64,
) -> bool {
    let Some(node) = document.node(node_id) else {
        return false;
    };
    let Some(next) = next_node else {
        return false;
    };
    if document.node(next).is_none() {
        return false;
    }
    match node.kind {
        NodeKind::Split => {
            let Some(join_id) = document.join_target(node_id) else {
                return false;
            };
            if next != join_id {
                return false;
            }
            let Some(iteration) = split_iteration(output, join_id) else {
                return false;
            };
            let Some(branches) = split_branches(document, node_id, join_id) else {
                return false;
            };
            let Some(join) = joins
                .iter()
                .find(|join| join.node_id == join_id && join.iteration == iteration)
            else {
                return false;
            };
            if !joined_header_ok(scope, join, &branches, None) {
                return false;
            }
            if !branches.iter().all(|branch| {
                histories.iter().any(|history| {
                    history.join_id == join.node_id
                        && history.iteration == join.iteration
                        && history.branch_id == *branch
                })
            }) {
                return false;
            }
            branches.iter().any(|branch| {
                histories
                    .iter()
                    .find(|history| {
                        history.join_id == join.node_id
                            && history.iteration == join.iteration
                            && history.branch_id == *branch
                    })
                    .is_some_and(|history| {
                        !branch_complete(
                            document,
                            scope,
                            &join.node_id,
                            join.iteration,
                            branch,
                            &history.steps,
                            fence,
                        )
                    })
            })
        }
        NodeKind::Join => {
            if !declared_edge(document, node_id, next) {
                return false;
            }
            let Some((iteration, revision)) = joined_iteration_revision(output, node_id) else {
                return false;
            };
            let Some(split) = document.nodes.iter().find(|candidate| {
                candidate.kind == NodeKind::Split
                    && document.join_target(&candidate.id) == Some(node_id)
            }) else {
                return false;
            };
            let Some(branches) = split_branches(document, &split.id, node_id) else {
                return false;
            };
            let latest = joins
                .iter()
                .filter(|join| join.node_id == node_id)
                .map(|join| join.iteration)
                .max();
            if latest != Some(iteration) {
                return false;
            }
            let Some(join) = joins
                .iter()
                .find(|join| join.node_id == node_id && join.iteration == iteration)
            else {
                return false;
            };
            if !joined_header_ok(scope, join, &branches, Some(revision)) {
                return false;
            }
            if !branches.iter().all(|branch| {
                histories.iter().any(|history| {
                    history.join_id == join.node_id
                        && history.iteration == join.iteration
                        && history.branch_id == *branch
                })
            }) {
                return false;
            }
            branches.iter().any(|branch| {
                histories
                    .iter()
                    .find(|history| {
                        history.join_id == join.node_id
                            && history.iteration == join.iteration
                            && history.branch_id == *branch
                    })
                    .is_some_and(|history| {
                        !branch_complete(
                            document,
                            scope,
                            &join.node_id,
                            join.iteration,
                            branch,
                            &history.steps,
                            fence,
                        )
                    })
            })
        }
        _ => false,
    }
}

fn run_from_successors(args: StoredRunArgs<'_>) -> Result<GraphRun, Error> {
    let StoredRunArgs {
        scope,
        version,
        status,
        start_node,
        cursor_node,
        cursor_seq,
        output,
        lease_token,
        lease_fence,
        lease_until,
        created_at,
        updated_at,
        steps,
        subflow_steps,
        successors,
    } = args;
    if !valid_version(version)
        || !valid_status(status)
        || !(0..=MAX_VERSION).contains(&cursor_seq)
        || !(0..=MAX_VERSION).contains(&lease_fence)
        || created_at <= 0
        || updated_at < created_at
    {
        return Err(source_invalid().into());
    }
    let checkpoint = CheckpointState::parse(&output.to_string()).map_err(|_| source_invalid())?;
    let head = successor_head(scope, &checkpoint, version, successors)?;
    let expected_cursor = if checkpoint.revision() == 0 {
        None
    } else {
        checkpoint.current_node()
    };
    let start_valid = start_node.is_some_and(valid_id)
        && (checkpoint.revision() != 0 || checkpoint.current_node() == start_node);
    let lease_shape = match status {
        "running" => {
            lease_token.is_some()
                && lease_until.is_some()
                && checkpoint.revision() > 0
                && checkpoint.lease_generation() > 0
        }
        "pending" => {
            lease_token.is_none()
                && lease_until.is_none()
                && checkpoint.lease_generation() == 0
                && (checkpoint.revision() == 0 || (checkpoint.revision() == 1 && head != version))
        }
        "paused" => {
            lease_token.is_none() && lease_until.is_none() && checkpoint.lease_generation() > 0
        }
        "completed" => lease_token.is_none() && lease_until.is_none(),
        _ => true,
    };
    let coherent = start_valid
        && lease_shape
        && checkpoint.scope().tenant_id() == scope.company.as_str()
        && checkpoint.scope().run_id() == scope.run_key
        && checkpoint.pin().graph_id() == scope.workflow
        && u64::try_from(head).ok() == Some(checkpoint.pin().graph_revision())
        && u64::try_from(cursor_seq).ok() == Some(checkpoint.revision())
        && u64::try_from(lease_fence).ok() == Some(checkpoint.lease_generation())
        && expected_cursor == cursor_node
        && checkpoint.is_finished() == (status == "completed");
    if !coherent {
        return Err(source_invalid().into());
    }
    let mut ordered: Vec<&StoredStep> = steps.iter().collect();
    ordered.sort_by_key(|stored| stored.seq);
    let mut previous_fence = 0_i64;
    let mut seen_nodes: Vec<&str> = Vec::with_capacity(ordered.len());
    let mut seen_keys: Vec<&str> = Vec::with_capacity(ordered.len());
    for (index, stored) in ordered.iter().enumerate() {
        let seq = i64::try_from(index + 1).map_err(|_| source_invalid())?;
        let fence_ok = stored.lease_fence >= previous_fence
            && stored.lease_fence >= 1
            && stored.lease_fence <= lease_fence;
        if stored.seq != seq
            || !fence_ok
            || seen_nodes.contains(&stored.node_id.as_str())
            || seen_keys.contains(&stored.step_key.as_str())
        {
            return Err(source_invalid().into());
        }
        seen_nodes.push(stored.node_id.as_str());
        seen_keys.push(stored.step_key.as_str());
        previous_fence = stored.lease_fence;
    }
    validate_subflow_steps(scope, subflow_steps, lease_fence)?;
    if ordered.len() != checkpoint.steps().len() {
        return Err(source_invalid().into());
    }
    let mut matched: Vec<&str> = Vec::with_capacity(ordered.len());
    for stored in &ordered {
        let receipt = checkpoint
            .steps()
            .iter()
            .find(|step| step.node_id() == stored.node_id.as_str());
        let Some(receipt) = receipt else {
            return Err(source_invalid().into());
        };
        let next_valid = stored.next_node.as_deref().is_none_or(valid_id);
        let matches = stored.step_key == receipt.key()
            && stored.status == "completed"
            && stored.output == Value::String(receipt.output().to_owned())
            && next_valid
            && !matched.contains(&stored.node_id.as_str());
        if !matches {
            return Err(source_invalid().into());
        }
        matched.push(stored.node_id.as_str());
    }
    let chain_valid = ordered
        .windows(2)
        .all(|pair| pair[0].next_node.as_deref() == Some(pair[1].node_id.as_str()));
    let start_provable = match ordered.first() {
        Some(first) => start_node == Some(first.node_id.as_str()),
        None if checkpoint.is_finished() => start_node.is_some_and(valid_id),
        None => checkpoint.current_node() == start_node,
    };
    if !chain_valid || !start_provable {
        return Err(source_invalid().into());
    }
    if !checkpoint.is_finished()
        && let Some(last) = ordered.last()
        && last.next_node.as_deref() != checkpoint.current_node()
    {
        return Err(source_invalid().into());
    }
    let run = GraphRun {
        company: scope.company.clone(),
        product: scope.product.clone(),
        workflow: scope.workflow.clone(),
        run_key: scope.run_key.clone(),
        start_node: start_node.unwrap_or_default().to_owned(),
        version: head,
        status: status.to_owned(),
        cursor_node: cursor_node.map(str::to_owned),
        cursor_seq,
        lease_token: lease_token.map(str::to_owned),
        lease_fence,
        lease_until,
        created_at,
        updated_at,
        checkpoint,
    };
    run.validate().map_err(|_| source_invalid())?;
    Ok(run)
}

fn run_from_row(
    scope: &GraphRunScope,
    row: &PgRow,
    steps: &[StoredStep],
    subflow_steps: &[StoredStep],
    successors: &[StoredSuccessor],
) -> Result<(GraphRun, i64), Error> {
    let stored_company: String = row.try_get("company_id")?;
    let stored_product: String = row.try_get("product")?;
    let stored_workflow: String = row.try_get("workflow")?;
    let stored_run_key: String = row.try_get("run_key")?;
    let start_node: Option<String> = row.try_get("start_node")?;
    let version: i64 = row.try_get("version")?;
    let status: String = row.try_get("status")?;
    let cursor_node: Option<String> = row.try_get("cursor_node")?;
    let cursor_seq: i64 = row.try_get("cursor_seq")?;
    let output: Value = row.try_get("output")?;
    let lease_token: Option<String> = row.try_get("lease_token")?;
    let lease_fence: i64 = row.try_get("lease_fence")?;
    let lease_until: Option<i64> = row.try_get("lease_until")?;
    let created_at: i64 = row.try_get("created_at")?;
    let updated_at: i64 = row.try_get("updated_at")?;
    if stored_company != scope.company.as_str()
        || stored_product != scope.product
        || stored_workflow != scope.workflow
        || stored_run_key != scope.run_key
    {
        return Err(source_invalid().into());
    }
    let run = run_from_successors(StoredRunArgs {
        scope,
        version,
        status: &status,
        start_node: start_node.as_deref(),
        cursor_node: cursor_node.as_deref(),
        cursor_seq,
        output: &output,
        lease_token: lease_token.as_deref(),
        lease_fence,
        lease_until,
        created_at,
        updated_at,
        steps,
        subflow_steps,
        successors,
    })?;
    Ok((run, version))
}

fn step_from_row(row: &PgRow) -> Result<StoredStep, Error> {
    Ok(StoredStep {
        seq: row.try_get("seq")?,
        step_key: row.try_get("step_key")?,
        node_id: row.try_get("node_id")?,
        next_node: row.try_get("next_node")?,
        status: row.try_get("status")?,
        output: row.try_get("output")?,
        lease_fence: row.try_get("lease_fence")?,
    })
}

fn steps_from_json(value: &Value) -> Result<Vec<StoredStep>, Error> {
    let Some(items) = value.as_array() else {
        return Err(source_invalid().into());
    };
    let mut steps = Vec::with_capacity(items.len());
    for item in items {
        let text = |key: &str| -> Result<String, Error> {
            item.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| source_invalid().into())
        };
        let number = |key: &str| -> Result<i64, Error> {
            item.get(key)
                .and_then(Value::as_i64)
                .ok_or_else(|| source_invalid().into())
        };
        let next = match item.get("next_node") {
            Some(Value::Null) | None => None,
            Some(Value::String(text)) => Some(text.clone()),
            Some(_) => return Err(source_invalid().into()),
        };
        steps.push(StoredStep {
            seq: number("seq")?,
            step_key: text("step_key")?,
            node_id: text("node_id")?,
            next_node: next,
            status: text("status")?,
            output: item
                .get("output")
                .cloned()
                .ok_or_else(|| Error::from(source_invalid()))?,
            lease_fence: number("lease_fence")?,
        });
    }
    Ok(steps)
}

fn successors_from_json(value: &Value) -> Result<Vec<StoredSuccessor>, Error> {
    let Some(items) = value.as_array() else {
        return Err(source_invalid().into());
    };
    let mut successors = Vec::with_capacity(items.len());
    for item in items {
        let number = |key: &str| -> Result<i64, Error> {
            item.get(key)
                .and_then(Value::as_i64)
                .ok_or_else(|| source_invalid().into())
        };
        let migrated_json = item
            .get("migratedOutput")
            .cloned()
            .ok_or_else(|| Error::from(source_invalid()))?;
        let migrated =
            CheckpointState::parse(&migrated_json.to_string()).map_err(|_| source_invalid())?;
        successors.push(StoredSuccessor {
            from_version: number("fromVersion")?,
            to_version: number("toVersion")?,
            migrated,
        });
    }
    Ok(successors)
}

async fn fetch_successors(
    connection: &mut PgConnection,
    scope: &GraphRunScope,
) -> Result<Vec<StoredSuccessor>, Error> {
    let rows = sqlx::query(MIGRATIONS_BY_RUN)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_all(&mut *connection)
        .await?;
    let mut successors = Vec::with_capacity(rows.len());
    for row in &rows {
        let migrated_json: Value = row.try_get("migrated_output")?;
        let migrated =
            CheckpointState::parse(&migrated_json.to_string()).map_err(|_| source_invalid())?;
        successors.push(StoredSuccessor {
            from_version: row.try_get("from_version")?,
            to_version: row.try_get("to_version")?,
            migrated,
        });
    }
    Ok(successors)
}

fn successor_head(
    scope: &GraphRunScope,
    checkpoint: &CheckpointState,
    original: i64,
    successors: &[StoredSuccessor],
) -> Result<i64, Error> {
    let pin = checkpoint.pin().graph_revision();
    let original_u64 = u64::try_from(original).ok();
    if successors.is_empty() {
        return if original_u64 == Some(pin) {
            Ok(original)
        } else {
            Err(source_invalid().into())
        };
    }
    let mut current = original;
    let mut previous: Option<&CheckpointState> = None;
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
            && !migrated.is_finished()
            && previous.is_none_or(|prior| {
                prior.revision() < migrated.revision()
                    && Some(prior.pin().graph_revision()) == u64::try_from(link.from_version).ok()
            });
        if !coherent {
            return Err(source_invalid().into());
        }
        if let Some(prior) = previous {
            let exact_migration = migrated.revision() - prior.revision() == 1;
            let history = if exact_migration {
                migrated.steps() == prior.steps()
                    && migrated.loops() == prior.loops()
                    && migrated.current_node() == prior.current_node()
                    && migrated.lease_generation() == prior.lease_generation()
            } else {
                migrated.preserves_history_of(prior)
            };
            if !history {
                return Err(source_invalid().into());
            }
        }
        previous = Some(migrated);
        current = link.to_version;
    }
    let head = current;
    if u64::try_from(head).ok() != Some(pin) {
        let prior = original_u64 == Some(pin)
            || successors
                .iter()
                .any(|link| u64::try_from(link.to_version).ok() == Some(pin));
        return Err(if prior {
            stale_version().into()
        } else {
            source_invalid().into()
        });
    }
    let head_migrated = &successors[successors.len() - 1].migrated;
    let coherent = checkpoint.pin() == head_migrated.pin()
        && checkpoint.revision() >= head_migrated.revision()
        && checkpoint.preserves_history_of(head_migrated);
    if !coherent {
        return Err(source_invalid().into());
    }
    Ok(head)
}

async fn fetch_steps(
    connection: &mut PgConnection,
    scope: &GraphRunScope,
) -> Result<Vec<StoredStep>, Error> {
    let rows = sqlx::query(STEPS_BY_RUN)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_all(&mut *connection)
        .await?;
    rows.iter().map(step_from_row).collect()
}

async fn fetch_subflow_steps(
    connection: &mut PgConnection,
    scope: &GraphRunScope,
) -> Result<Vec<StoredStep>, Error> {
    let rows = sqlx::query(SUBFLOW_STEPS_BY_RUN)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_all(&mut *connection)
        .await?;
    rows.iter().map(step_from_row).collect()
}

async fn fetch_run(
    connection: &mut PgConnection,
    scope: &GraphRunScope,
    lock: bool,
) -> Result<Option<(GraphRun, Vec<StoredStep>, Vec<StoredStep>, i64)>, Error> {
    if lock {
        let row = sqlx::query(RUN_FOR_UPDATE)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let steps = fetch_steps(connection, scope).await?;
        let subflow_steps = fetch_subflow_steps(connection, scope).await?;
        let successors = fetch_successors(connection, scope).await?;
        let (run, stored_version) = run_from_row(scope, &row, &steps, &subflow_steps, &successors)?;
        return Ok(Some((run, steps, subflow_steps, stored_version)));
    }
    let row = sqlx::query(RUN_SNAPSHOT)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let steps_json: Value = row.try_get("steps_json")?;
    let steps = steps_from_json(&steps_json)?;
    let subflow_json: Value = row.try_get("subflow_steps_json")?;
    let subflow_steps = steps_from_json(&subflow_json)?;
    let migrations_json: Value = row.try_get("migrations_json")?;
    let successors = successors_from_json(&migrations_json)?;
    let (run, stored_version) = run_from_row(scope, &row, &steps, &subflow_steps, &successors)?;
    Ok(Some((run, steps, subflow_steps, stored_version)))
}

#[allow(clippy::too_many_arguments)]
async fn update_run(
    connection: &mut PgConnection,
    scope: &GraphRunScope,
    version: i64,
    status: &str,
    cursor_node: Option<&str>,
    cursor_seq: i64,
    output: &Value,
    lease_token: Option<&str>,
    lease_fence: i64,
    lease_until: Option<i64>,
    now: i64,
    expected_fence: i64,
    expected_seq: i64,
    expected_lease_token: Option<&str>,
    expected_pin: i64,
    live_only: bool,
) -> Result<(), Error> {
    let result = sqlx::query(UPDATE_RUN)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(status)
        .bind(cursor_node)
        .bind(cursor_seq)
        .bind(output)
        .bind(lease_token)
        .bind(lease_fence)
        .bind(lease_until)
        .bind(now)
        .bind(version)
        .bind(expected_fence)
        .bind(expected_seq)
        .bind(expected_lease_token)
        .bind(expected_pin)
        .bind(live_only)
        .execute(&mut *connection)
        .await?;
    if result.rows_affected() == 1 {
        Ok(())
    } else {
        Err(revision_conflict().into())
    }
}

fn lease_guard(run: &GraphRun, db_now: i64) -> Result<(), Error> {
    if run.checkpoint.is_finished() || terminal_status(&run.status) {
        return Err(terminated().into());
    }
    if lease_live(run.lease_until, db_now) {
        return Err(lease_held().into());
    }
    Ok(())
}

fn require_owner(run: &GraphRun, owner_token: &str, db_now: i64) -> Result<(), Error> {
    let held = lease_live(run.lease_until, db_now);
    if run.lease_token.as_deref() == Some(hash_token(owner_token).as_str()) && held {
        Ok(())
    } else {
        Err(lease_stale().into())
    }
}

async fn require_owner_fresh(
    connection: &mut PgConnection,
    run: &GraphRun,
    owner_token: &str,
) -> Result<i64, Error> {
    let now = db_now(connection).await?;
    require_owner(run, owner_token, now)?;
    Ok(now)
}

fn same_start(existing: &GraphRun, proposed: &CheckpointState, start_node: &str) -> bool {
    seq_of(proposed.pin().graph_revision()).ok() == Some(existing.version)
        && existing.checkpoint.pin() == proposed.pin()
        && existing.checkpoint.scope() == proposed.scope()
        && existing.start_node == start_node
        && proposed.current_node() == Some(start_node)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphRunStart {
    Started,
    Replayed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgGraphRunStore;

pub struct RunCompleteStepArgs<'a> {
    pub scope: &'a GraphRunScope,
    pub owner_token: &'a str,
    pub expected_revision: u64,
    pub node_id: &'a str,
    pub step_key: &'a str,
    pub output: &'a str,
    pub next_node: Option<&'a str>,
    pub now: i64,
}

struct StoredRunArgs<'a> {
    scope: &'a GraphRunScope,
    version: i64,
    status: &'a str,
    start_node: Option<&'a str>,
    cursor_node: Option<&'a str>,
    cursor_seq: i64,
    output: &'a Value,
    lease_token: Option<&'a str>,
    lease_fence: i64,
    lease_until: Option<i64>,
    created_at: i64,
    updated_at: i64,
    steps: &'a [StoredStep],
    subflow_steps: &'a [StoredStep],
    successors: &'a [StoredSuccessor],
}

impl PgGraphRunStore {
    pub const fn new() -> Self {
        Self
    }

    pub async fn start(
        &self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
        start_node: &str,
        now: i64,
    ) -> Result<(GraphRun, GraphRunStart), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_id(start_node) || now <= 0 {
            return Err(invalid().into());
        }
        let revisions = PgGraphRevisionStore::new();
        let Some(active) = revisions
            .active(connection, &scope.company, &scope.product, &scope.workflow)
            .await?
        else {
            return Err(active_not_found().into());
        };
        let Some(revision) = revisions
            .revision(
                connection,
                &scope.company,
                &scope.product,
                &scope.workflow,
                active.version,
            )
            .await?
        else {
            return Err(source_invalid().into());
        };
        let pinned = u64::try_from(active.version).map_err(|_| invalid())?;
        let checkpoint = CheckpointState::for_document(
            scope.domain_scope()?,
            &scope.workflow,
            pinned,
            &revision.document,
            start_node,
        )?;
        let output = encode(&checkpoint)?;
        let now = db_now(connection).await?;
        let result = sqlx::query(INSERT_RUN)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .bind(start_node)
            .bind(active.version)
            .bind("pending")
            .bind(None::<&str>)
            .bind(0_i64)
            .bind(&output)
            .bind(None::<&str>)
            .bind(0_i64)
            .bind(None::<i64>)
            .bind(now)
            .bind(now)
            .execute(&mut *connection)
            .await?;
        if result.rows_affected() == 1 {
            let run = GraphRun {
                company: scope.company.clone(),
                product: scope.product.clone(),
                workflow: scope.workflow.clone(),
                run_key: scope.run_key.clone(),
                start_node: start_node.to_owned(),
                version: active.version,
                status: "pending".to_owned(),
                cursor_node: None,
                cursor_seq: 0,
                lease_token: None,
                lease_fence: 0,
                lease_until: None,
                created_at: now,
                updated_at: now,
                checkpoint,
            };
            run.validate()?;
            return Ok((run, GraphRunStart::Started));
        }
        let Some((existing, _, _, _)) = fetch_run(connection, scope, true).await? else {
            return Err(source_invalid().into());
        };
        if !same_start(&existing, &checkpoint, start_node) {
            return Err(start_conflict().into());
        }
        Ok((without_token(existing), GraphRunStart::Replayed))
    }

    pub async fn load(
        &self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
    ) -> Result<Option<GraphRun>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        let fetched = fetch_run(connection, scope, false).await?;
        Ok(fetched.map(|(run, _, _, _)| without_token(run)))
    }

    pub async fn acquire_lease(
        &self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
        owner_token: &str,
        now: i64,
        lease_until: i64,
    ) -> Result<GraphRun, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token) || now <= 0 {
            return Err(invalid().into());
        }
        let before = db_now(connection).await?;
        if !valid_lease_window(lease_until, before) {
            return Err(invalid().into());
        }
        let Some((mut run, _, _, stored_version)) = fetch_run(connection, scope, true).await?
        else {
            return Err(not_found().into());
        };
        let after = db_now(connection).await?;
        if !valid_lease_window(lease_until, after) {
            return Err(invalid().into());
        }
        lease_guard(&run, after)?;
        let state = acquired(&run.checkpoint)?;
        let fence = seq_of(state.lease_generation())?;
        let seq = seq_of(state.revision())?;
        let output = encode(&state)?;
        let hashed = hash_token(owner_token);
        let pin = seq_of(state.pin().graph_revision())?;
        update_run(
            connection,
            scope,
            stored_version,
            "running",
            state.current_node(),
            seq,
            &output,
            Some(hashed.as_str()),
            fence,
            Some(lease_until),
            after,
            run.lease_fence,
            run.cursor_seq,
            run.lease_token.as_deref(),
            pin,
            true,
        )
        .await?;
        run.status = "running".to_owned();
        run.cursor_node = state.current_node().map(str::to_owned);
        run.cursor_seq = seq;
        run.lease_token = Some(owner_token.to_owned());
        run.lease_fence = fence;
        run.lease_until = Some(lease_until);
        run.updated_at = after;
        run.checkpoint = state;
        run.validate()?;
        Ok(run)
    }

    pub async fn complete_step(
        &self,
        connection: &mut PgConnection,
        args: RunCompleteStepArgs<'_>,
    ) -> Result<GraphRun, Error> {
        let RunCompleteStepArgs {
            scope,
            owner_token,
            expected_revision,
            node_id,
            step_key,
            output,
            next_node,
            now,
        } = args;
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token)
            || !valid_id(node_id)
            || !valid_id(step_key)
            || now <= 0
            || seq_of(expected_revision).is_err()
        {
            return Err(invalid().into());
        }
        if let Some(next) = next_node
            && !valid_id(next)
        {
            return Err(invalid().into());
        }
        let Some((mut run, stored_steps, subflow_steps, stored_version)) =
            fetch_run(connection, scope, true).await?
        else {
            return Err(not_found().into());
        };
        let disposition = step_disposition(
            &run.checkpoint,
            &stored_steps,
            node_id,
            step_key,
            output,
            next_node,
        );
        let gate = step_gate(&run, disposition, expected_revision);
        if gate == StepGate::Terminated {
            return Err(terminated().into());
        }
        if gate == StepGate::FinishedReplayOk {
            return finished_receipt(run);
        }
        if gate == StepGate::FinishedRevisionConflict {
            return Err(revision_conflict().into());
        }
        require_owner_fresh(connection, &run, owner_token).await?;
        match gate {
            StepGate::ReplayOk => return Ok(without_token(run)),
            StepGate::StepConflict => return Err(step_conflict().into()),
            StepGate::RevisionConflict => return Err(revision_conflict().into()),
            StepGate::ProceedNew => {}
            StepGate::Terminated | StepGate::FinishedReplayOk | StepGate::FinishedRevisionConflict => {
                return Err(revision_conflict().into());
            }
        }
        let revisions = PgGraphRevisionStore::new();
        let Some(revision) = revisions
            .revision(
                connection,
                &scope.company,
                &scope.product,
                &scope.workflow,
                run.version,
            )
            .await?
        else {
            return Err(source_invalid().into());
        };
        if revision.company != scope.company
            || revision.product != scope.product
            || revision.workflow != scope.workflow
            || revision.version != run.version
        {
            return Err(source_invalid().into());
        }
        if run.checkpoint.current_node() != Some(node_id) {
            return Err(invalid().into());
        }
        if revision
            .document
            .node(node_id)
            .is_some_and(|node| node.kind == NodeKind::Subflow)
        {
            let Some(pin) = revision.document.subflow_pin(node_id) else {
                return Err(invalid().into());
            };
            let stack = SubflowStack::parse(output).map_err(|_| invalid())?;
            if !sub_root_ok(&stack, scope, run.version) {
                return Err(invalid().into());
            }
            let Some(child) = revisions
                .revision(
                    connection,
                    &scope.company,
                    &scope.product,
                    &pin.workflow_id,
                    i64::from(pin.version),
                )
                .await?
            else {
                return Err(invalid().into());
            };
            if child.company != scope.company
                || child.product != scope.product
                || child.workflow != pin.workflow_id
                || child.version != i64::from(pin.version)
            {
                return Err(source_invalid().into());
            }
            let digest = PgGraphSubflowStore::pin_digest(&child.document.encode()?)?;
            if digest != pin.digest {
                return Err(invalid().into());
            }
            if !durable_completion_ok(
                scope,
                &revision.document,
                node_id,
                step_key,
                output,
                &subflow_steps,
            ) {
                return Err(invalid().into());
            }
        }
        let kind = revision.document.node(node_id).map(|node| node.kind);
        let (joins, histories) = match kind {
            Some(NodeKind::Split | NodeKind::Join) if next_node.is_some() => {
                let probe = GraphJoinScope {
                    company: scope.company.clone(),
                    product: scope.product.clone(),
                    workflow: scope.workflow.clone(),
                    run_key: scope.run_key.clone(),
                    node_id: node_id.to_owned(),
                    iteration: 0,
                };
                let store = PgGraphJoinStore::new();
                let joins = store.list_for_run(connection, &probe).await?;
                let join_id = match kind {
                    Some(NodeKind::Split) => {
                        revision.document.join_target(node_id).map(str::to_owned)
                    }
                    _ => Some(node_id.to_owned()),
                };
                let iteration = match kind {
                    Some(NodeKind::Split) => join_id
                        .as_deref()
                        .and_then(|join| split_iteration(output, join)),
                    _ => joined_iteration_revision(output, node_id).map(|(found, _)| found),
                };
                let mut histories: Vec<StoredBranchHistory> = Vec::new();
                if let Some(join_id) = join_id {
                    for join in &joins {
                        if join.node_id != join_id || iteration != Some(join.iteration) {
                            continue;
                        }
                        let join_scope = GraphJoinScope {
                            company: scope.company.clone(),
                            product: scope.product.clone(),
                            workflow: scope.workflow.clone(),
                            run_key: scope.run_key.clone(),
                            node_id: join.node_id.clone(),
                            iteration: join.iteration,
                        };
                        for branch in join.state.expected() {
                            let steps = match store
                                .load_branch_steps(connection, &join_scope, branch)
                                .await
                            {
                                Ok(steps) => steps,
                                Err(Error::Business(error))
                                    if error.code == "GRAPH_JOIN_STEP_INVALID" =>
                                {
                                    Vec::new()
                                }
                                Err(error) => return Err(error),
                            };
                            histories.push(StoredBranchHistory {
                                join_id: join.node_id.clone(),
                                iteration: join.iteration,
                                branch_id: branch.to_owned(),
                                steps,
                            });
                        }
                    }
                }
                (joins, histories)
            }
            _ => (Vec::new(), Vec::new()),
        };
        if !advance_ok(
            scope,
            &revision.document,
            node_id,
            output,
            next_node,
            &joins,
            &histories,
            run.lease_fence,
        ) {
            return Err(if stale_join_proof(
                scope,
                &revision.document,
                node_id,
                output,
                next_node,
                &joins,
                &histories,
                run.lease_fence,
            ) {
                join_step_invalid()
            } else {
                invalid()
            }
            .into());
        }
        let state = stepped(&run.checkpoint, node_id, step_key, output, next_node)?;
        let lease_until = run.lease_until;
        let fence = seq_of(state.lease_generation())?;
        let pin = seq_of(state.pin().graph_revision())?;
        let acquired_seq = seq_of(state.revision() - 1)?;
        let running = holding(&run.checkpoint)?;
        let acquired_output = encode(&running)?;
        let write_at = require_owner_fresh(connection, &run, owner_token).await?;
        let hashed = hash_token(owner_token);
        update_run(
            connection,
            scope,
            stored_version,
            "running",
            running.current_node(),
            acquired_seq,
            &acquired_output,
            Some(hashed.as_str()),
            fence,
            lease_until,
            write_at,
            run.lease_fence,
            run.cursor_seq,
            run.lease_token.as_deref(),
            pin,
            false,
        )
        .await?;
        let seq = next_step_seq(&stored_steps)?;
        let write_at = require_owner_fresh(connection, &run, owner_token).await?;
        let inserted = sqlx::query(INSERT_STEP)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .bind(seq)
            .bind(step_key)
            .bind(node_id)
            .bind(next_node)
            .bind("completed")
            .bind(Value::String(output.to_owned()))
            .bind(fence)
            .bind(write_at)
            .bind(stored_version)
            .bind(fence)
            .bind(acquired_seq)
            .bind(hashed.as_str())
            .bind(pin)
            .bind(write_at)
            .execute(&mut *connection)
            .await?;
        if inserted.rows_affected() != 1 {
            return Err(revision_conflict().into());
        }
        let final_seq = seq_of(state.revision())?;
        let final_output = encode(&state)?;
        let write_at = require_owner_fresh(connection, &run, owner_token).await?;
        update_run(
            connection,
            scope,
            stored_version,
            "running",
            state.current_node(),
            final_seq,
            &final_output,
            Some(hashed.as_str()),
            fence,
            lease_until,
            write_at,
            fence,
            acquired_seq,
            Some(hashed.as_str()),
            pin,
            false,
        )
        .await?;
        run.status = "running".to_owned();
        run.cursor_node = state.current_node().map(str::to_owned);
        run.cursor_seq = final_seq;
        run.lease_token = Some(owner_token.to_owned());
        run.lease_fence = fence;
        run.updated_at = write_at;
        run.checkpoint = state;
        run.validate()?;
        Ok(run)
    }

    pub async fn finish(
        &self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
        owner_token: &str,
        expected_revision: u64,
        finish_key: &str,
        now: i64,
    ) -> Result<GraphRun, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token) || !valid_id(finish_key) || now <= 0 {
            return Err(invalid().into());
        }
        let Some((mut run, _, subflow_steps, stored_version)) =
            fetch_run(connection, scope, true).await?
        else {
            return Err(not_found().into());
        };
        let gate = finish_gate(&run, expected_revision, finish_key);
        if gate == FinishGate::Terminated {
            return Err(terminated().into());
        }
        if gate == FinishGate::ReplayOk {
            return finished_receipt(run);
        }
        if gate == FinishGate::FinishedRevisionConflict {
            return Err(revision_conflict().into());
        }
        require_owner_fresh(connection, &run, owner_token).await?;
        if gate == FinishGate::RevisionConflict {
            return Err(revision_conflict().into());
        }
        let revisions = PgGraphRevisionStore::new();
        let Some(revision) = revisions
            .revision(
                connection,
                &scope.company,
                &scope.product,
                &scope.workflow,
                run.version,
            )
            .await?
        else {
            return Err(source_invalid().into());
        };
        if revision.company != scope.company
            || revision.product != scope.product
            || revision.workflow != scope.workflow
            || revision.version != run.version
        {
            return Err(source_invalid().into());
        }
        if pending_subflow(&revision.document, &run.checkpoint, &subflow_steps) {
            return Err(invalid().into());
        }
        let state = apply_finish(&run.checkpoint, finish_key)?;
        let fence = seq_of(state.lease_generation())?;
        let seq = seq_of(state.revision())?;
        let output = encode(&state)?;
        let pin = seq_of(state.pin().graph_revision())?;
        let write_at = require_owner_fresh(connection, &run, owner_token).await?;
        update_run(
            connection,
            scope,
            stored_version,
            "completed",
            None,
            seq,
            &output,
            None,
            fence,
            None,
            write_at,
            run.lease_fence,
            run.cursor_seq,
            run.lease_token.as_deref(),
            pin,
            false,
        )
        .await?;
        run.status = "completed".to_owned();
        run.cursor_node = None;
        run.cursor_seq = seq;
        run.lease_token = None;
        run.lease_fence = fence;
        run.lease_until = None;
        run.updated_at = write_at;
        run.checkpoint = state;
        run.validate()?;
        Ok(run)
    }

    pub async fn release_lease(
        &self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
        owner_token: &str,
        now: i64,
    ) -> Result<GraphRun, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token) || now <= 0 {
            return Err(invalid().into());
        }
        let Some((mut run, _, _, stored_version)) = fetch_run(connection, scope, true).await?
        else {
            return Err(not_found().into());
        };
        if run.checkpoint.is_finished() || terminal_status(&run.status) {
            return Err(terminated().into());
        }
        let state = released(&run.checkpoint)?;
        let fence = seq_of(state.lease_generation())?;
        let seq = seq_of(state.revision())?;
        let output = encode(&state)?;
        let pin = seq_of(state.pin().graph_revision())?;
        let status = if run.lease_fence == 0 {
            "pending"
        } else {
            "paused"
        };
        let write_at = require_owner_fresh(connection, &run, owner_token).await?;
        update_run(
            connection,
            scope,
            stored_version,
            status,
            run.cursor_node.as_deref(),
            seq,
            &output,
            None,
            fence,
            None,
            write_at,
            run.lease_fence,
            run.cursor_seq,
            run.lease_token.as_deref(),
            pin,
            false,
        )
        .await?;
        run.status = status.to_owned();
        run.cursor_seq = seq;
        run.lease_token = None;
        run.lease_fence = fence;
        run.lease_until = None;
        run.updated_at = write_at;
        run.checkpoint = state;
        run.validate()?;
        Ok(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_document::{EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind};
    use crate::domain::graph_subflow::{Privilege, SubflowContract, SubflowInvocation};

    const OWNER_TOKEN: &str = "owner-1-token-0001";
    const OTHER_TOKEN: &str = "owner-2-token-0002";

    fn company() -> CompanyId {
        CompanyId::new("company-1").unwrap()
    }

    fn scope() -> GraphRunScope {
        GraphRunScope {
            company: company(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
        }
    }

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

    fn document() -> GraphDocument {
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("u", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t"),
                edge("e2", "t", "u"),
                edge("e3", "u", "e"),
            ],
        )
        .unwrap()
    }

    fn waiting() -> CheckpointState {
        CheckpointState::for_document(
            scope().domain_scope().unwrap(),
            "approve",
            2,
            &document(),
            "t",
        )
        .unwrap()
    }

    fn running() -> CheckpointState {
        let state = waiting();
        state.acquire_lease(0, state.scope()).unwrap()
    }

    fn stepped() -> CheckpointState {
        let state = running();
        state
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: state.scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap()
    }

    fn output_of(state: &CheckpointState) -> Value {
        serde_json::from_str(&state.encode().unwrap()).unwrap()
    }

    fn steps() -> Vec<StoredStep> {
        vec![StoredStep {
            seq: 1,
            step_key: "k1".into(),
            node_id: "t".into(),
            next_node: Some("u".into()),
            status: "completed".into(),
            output: Value::String("done".into()),
            lease_fence: 1,
        }]
    }

    fn stored() -> Result<GraphRun, Error> {
        run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "running",
            start_node: Some("t"),
            cursor_node: Some("u"),
            cursor_seq: 2,
            output: &output_of(&stepped()),
            lease_token: Some(&hash_token(OWNER_TOKEN)),
            lease_fence: 1,
            lease_until: Some(200),
            created_at: 100,
            updated_at: 120,
            steps: &steps(),
            subflow_steps: &[],
            successors: &[],
        })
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
    fn scope_validation_accepts_scoped_ids() {
        assert_eq!(scope().validate(), Ok(()));
        assert_eq!(scope().domain_scope().unwrap().tenant_id(), "company-1");
        assert_eq!(scope().domain_scope().unwrap().run_id(), "run-key-1");
    }

    #[test]
    fn scope_validation_rejects_bad_fields() {
        for value in [
            GraphRunScope {
                product: String::new(),
                ..scope()
            },
            GraphRunScope {
                workflow: "bad\u{1}id".into(),
                ..scope()
            },
            GraphRunScope {
                run_key: String::new(),
                ..scope()
            },
        ] {
            assert_eq!(value.validate().unwrap_err().code, "GRAPH_RUN_INVALID");
        }
    }

    #[test]
    fn seq_of_bounds_to_max_version() {
        assert_eq!(seq_of(0), Ok(0));
        assert_eq!(seq_of(MAX_VERSION as u64), Ok(MAX_VERSION));
        for value in [MAX_VERSION as u64 + 1, u64::MAX] {
            assert_eq!(seq_of(value).unwrap_err().code, "GRAPH_RUN_INVALID");
        }
    }

    #[test]
    fn stored_run_maps_exactly_after_step() {
        let run = stored().unwrap();
        assert_eq!(run.version, 2);
        assert_eq!(run.status, "running");
        assert_eq!(run.cursor_node.as_deref(), Some("u"));
        assert_eq!(run.cursor_seq, 2);
        assert_eq!(run.lease_token, Some(hash_token(OWNER_TOKEN)));
        assert_eq!(run.lease_fence, 1);
        assert_eq!(run.lease_until, Some(200));
        assert_eq!(run.checkpoint.revision(), 2);
        assert_eq!(run.checkpoint.lease_generation(), 1);
        assert_eq!(run.checkpoint.current_node(), Some("u"));
        assert_eq!(run.checkpoint.steps().len(), 1);
        assert!(run.checkpoint.is_completed("t"));
        assert_eq!(run.checkpoint.step_output("t"), Some("done"));
        assert_eq!(run.validate(), Ok(()));
    }

    #[test]
    fn stored_initial_run_maps_at_revision_zero() {
        let run = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "pending",
            start_node: Some("t"),
            cursor_node: None,
            cursor_seq: 0,
            output: &output_of(&waiting()),
            lease_token: None,
            lease_fence: 0,
            lease_until: None,
            created_at: 100,
            updated_at: 100,
            steps: &[],
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        assert_eq!(run.status, "pending");
        assert_eq!(run.cursor_node, None);
        assert_eq!(run.cursor_seq, 0);
        assert_eq!(run.lease_fence, 0);
        assert_eq!(run.checkpoint.current_node(), Some("t"));
        assert_eq!(run.checkpoint.revision(), 0);
    }

    #[test]
    fn stored_run_rejects_other_scope_pin_and_cursor() {
        let output = output_of(&stepped());
        let foreign = GraphRunScope {
            company: CompanyId::new("company-2").unwrap(),
            ..scope()
        };
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &foreign,
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 2,
                output: &output,
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &[]
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        for (version, cursor_node, cursor_seq, lease_fence) in [
            (3_i64, Some("u"), 2_i64, 1_i64),
            (2, Some("t"), 2, 1),
            (2, Some("u"), 9, 1),
            (2, Some("u"), 2, 2),
            (2, None, 2, 1),
        ] {
            assert_eq!(
                code(run_from_successors(StoredRunArgs {
                    scope: &scope(),
                    version,
                    status: "running",
                    start_node: Some("t"),
                    cursor_node,
                    cursor_seq,
                    output: &output,
                    lease_token: Some(&hash_token(OWNER_TOKEN)),
                    lease_fence,
                    lease_until: Some(200),
                    created_at: 100,
                    updated_at: 120,
                    steps: &steps(),
                    subflow_steps: &[],
                    successors: &[]
                })),
                "GRAPH_RUN_SOURCE_INVALID",
                "{version} {cursor_node:?} {cursor_seq} {lease_fence}"
            );
        }
    }

    #[test]
    fn stored_run_rejects_step_mismatch() {
        let output = output_of(&stepped());
        let mut wrong_output = steps();
        wrong_output[0].output = Value::String("other".into());
        let mut wrong_seq = steps();
        wrong_seq[0].seq = 2;
        let mut wrong_fence = steps();
        wrong_fence[0].lease_fence = 0;
        let mut wrong_status = steps();
        wrong_status[0].status = "failed".into();
        for stored_steps in [
            wrong_output,
            wrong_seq,
            wrong_fence,
            wrong_status,
            Vec::new(),
        ] {
            assert_eq!(
                code(run_from_successors(StoredRunArgs {
                    scope: &scope(),
                    version: 2,
                    status: "running",
                    start_node: Some("t"),
                    cursor_node: Some("u"),
                    cursor_seq: 2,
                    output: &output,
                    lease_token: Some(&hash_token(OWNER_TOKEN)),
                    lease_fence: 1,
                    lease_until: Some(200),
                    created_at: 100,
                    updated_at: 120,
                    steps: &stored_steps,
                    subflow_steps: &[],
                    successors: &[]
                })),
                "GRAPH_RUN_SOURCE_INVALID"
            );
        }
    }

    #[test]
    fn stored_finished_run_requires_completed_status() {
        let parsed = CheckpointState::parse(&stepped().encode().unwrap()).unwrap();
        let done = apply_finish(&parsed, "finish-1").unwrap();
        assert!(done.is_finished());
        assert_eq!(done.revision(), 3);
        assert_eq!(done.lease_generation(), 1);
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: None,
                cursor_seq: seq_of(done.revision()).unwrap(),
                output: &output_of(&done),
                lease_token: None,
                lease_fence: seq_of(done.lease_generation()).unwrap(),
                lease_until: None,
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &[]
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let run = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "completed",
            start_node: Some("t"),
            cursor_node: None,
            cursor_seq: seq_of(done.revision()).unwrap(),
            output: &output_of(&done),
            lease_token: None,
            lease_fence: seq_of(done.lease_generation()).unwrap(),
            lease_until: None,
            created_at: 100,
            updated_at: 120,
            steps: &steps(),
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        assert!(run.checkpoint.is_finished());
        assert_eq!(run.checkpoint.finish_key(), Some("finish-1"));
        assert_eq!(run.cursor_node, None);
    }

    #[test]
    fn stored_run_rejects_status_lease_mismatch() {
        let output = output_of(&stepped());
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 2,
                output: &output,
                lease_token: None,
                lease_fence: 1,
                lease_until: None,
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &[]
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "pending",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 2,
                output: &output,
                lease_token: None,
                lease_fence: 1,
                lease_until: None,
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &[]
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "paused",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 2,
                output: &output,
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &[]
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let paused = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "paused",
            start_node: Some("t"),
            cursor_node: Some("u"),
            cursor_seq: 2,
            output: &output,
            lease_token: None,
            lease_fence: 1,
            lease_until: None,
            created_at: 100,
            updated_at: 120,
            steps: &steps(),
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        assert_eq!(paused.status, "paused");
        assert_eq!(paused.lease_token, None);
        let parsed = CheckpointState::parse(&stepped().encode().unwrap()).unwrap();
        let done = apply_finish(&parsed, "finish-1").unwrap();
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "completed",
                start_node: Some("t"),
                cursor_node: None,
                cursor_seq: seq_of(done.revision()).unwrap(),
                output: &output_of(&done),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: seq_of(done.lease_generation()).unwrap(),
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &[]
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
    }

    #[test]
    fn stored_run_proves_start_from_cursor_or_finished_checkpoint() {
        let acquired_state = acquired(&waiting()).unwrap();
        assert_eq!(acquired_state.revision(), 1);
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("s"),
                cursor_node: Some("t"),
                cursor_seq: 1,
                output: &output_of(&acquired_state),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &[],
                subflow_steps: &[],
                successors: &[]
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let run = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "running",
            start_node: Some("t"),
            cursor_node: Some("t"),
            cursor_seq: 1,
            output: &output_of(&acquired_state),
            lease_token: Some(&hash_token(OWNER_TOKEN)),
            lease_fence: 1,
            lease_until: Some(200),
            created_at: 100,
            updated_at: 120,
            steps: &[],
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        assert_eq!(run.start_node, "t");
        let done = apply_finish(&waiting(), "finish-1").unwrap();
        let run = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "completed",
            start_node: Some("t"),
            cursor_node: None,
            cursor_seq: seq_of(done.revision()).unwrap(),
            output: &output_of(&done),
            lease_token: None,
            lease_fence: seq_of(done.lease_generation()).unwrap(),
            lease_until: None,
            created_at: 100,
            updated_at: 120,
            steps: &[],
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        assert!(run.checkpoint.is_finished());
        assert_eq!(run.start_node, "t");
    }

    #[test]
    fn stored_run_maps_steps_in_durable_seq_not_sorted_order() {
        let start = CheckpointState::for_document(
            scope().domain_scope().unwrap(),
            "approve",
            2,
            &document(),
            "s",
        )
        .unwrap();
        let running = start.acquire_lease(0, start.scope()).unwrap();
        let after_s = running
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: running.scope(),
                lease_generation: 1,
                node_id: "s",
                key: "k1",
                output: "out-s",
                next_node: Some("u"),
            })
            .unwrap();
        let after_u = after_s
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: after_s.scope(),
                lease_generation: 1,
                node_id: "u",
                key: "k2",
                output: "out-u",
                next_node: Some("t"),
            })
            .unwrap();
        let done = after_u
            .complete_step(StepArgs {
                expected_revision: 3,
                scope: after_u.scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k3",
                output: "out-t",
                next_node: Some("e"),
            })
            .unwrap();
        assert_eq!(done.steps()[0].node_id(), "s");
        assert_eq!(done.steps()[1].node_id(), "t");
        assert_eq!(done.steps()[2].node_id(), "u");
        let stored_steps = vec![
            StoredStep {
                seq: 1,
                step_key: "k1".into(),
                node_id: "s".into(),
                next_node: Some("u".into()),
                status: "completed".into(),
                output: Value::String("out-s".into()),
                lease_fence: 1,
            },
            StoredStep {
                seq: 2,
                step_key: "k2".into(),
                node_id: "u".into(),
                next_node: Some("t".into()),
                status: "completed".into(),
                output: Value::String("out-u".into()),
                lease_fence: 1,
            },
            StoredStep {
                seq: 3,
                step_key: "k3".into(),
                node_id: "t".into(),
                next_node: Some("e".into()),
                status: "completed".into(),
                output: Value::String("out-t".into()),
                lease_fence: 1,
            },
        ];
        let run = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "running",
            start_node: Some("s"),
            cursor_node: Some("e"),
            cursor_seq: 4,
            output: &output_of(&done),
            lease_token: Some(&hash_token(OWNER_TOKEN)),
            lease_fence: 1,
            lease_until: Some(200),
            created_at: 100,
            updated_at: 120,
            steps: &stored_steps,
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        assert_eq!(run.start_node, "s");
        assert_eq!(run.checkpoint.step_output("s"), Some("out-s"));
        assert_eq!(run.checkpoint.step_output("u"), Some("out-u"));
        assert_eq!(run.checkpoint.step_output("t"), Some("out-t"));
        let mut wrong_chain = stored_steps.clone();
        wrong_chain[0].next_node = Some("t".into());
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("s"),
                cursor_node: Some("e"),
                cursor_seq: 4,
                output: &output_of(&done),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &wrong_chain,
                subflow_steps: &[],
                successors: &[]
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("u"),
                cursor_node: Some("e"),
                cursor_seq: 4,
                output: &output_of(&done),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &stored_steps,
                subflow_steps: &[],
                successors: &[]
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let mut wrong_next = stored_steps;
        wrong_next[2].next_node = Some("u".into());
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("s"),
                cursor_node: Some("e"),
                cursor_seq: 4,
                output: &output_of(&done),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &wrong_next,
                subflow_steps: &[],
                successors: &[]
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
    }

    #[test]
    fn step_disposition_distinguishes_replay_and_conflict() {
        let state = stepped();
        let stored_steps = steps();
        assert_eq!(
            step_disposition(&state, &stored_steps, "t", "k1", "done", Some("u")),
            StepDisposition::Replay
        );
        assert_eq!(
            step_disposition(&state, &stored_steps, "t", "k1", "done", Some("e")),
            StepDisposition::Conflict
        );
        assert_eq!(
            step_disposition(&state, &stored_steps, "t", "k1", "done", None),
            StepDisposition::Conflict
        );
        assert_eq!(
            step_disposition(&state, &stored_steps, "t", "k1", "other", Some("u")),
            StepDisposition::Conflict
        );
        assert_eq!(
            step_disposition(&state, &stored_steps, "t", "k2", "done", Some("u")),
            StepDisposition::Conflict
        );
        assert_eq!(
            step_disposition(&state, &stored_steps, "u", "k1", "done", None),
            StepDisposition::Conflict
        );
        assert_eq!(
            step_disposition(&state, &stored_steps, "u", "k2", "next", None),
            StepDisposition::New
        );
    }

    #[test]
    fn replay_requires_current_checkpoint_revision() {
        let run = stored().unwrap();
        assert_eq!(
            step_disposition(&run.checkpoint, &steps(), "t", "k1", "done", Some("u")),
            StepDisposition::Replay
        );
        assert!(replay_ok(&run.checkpoint, run.checkpoint.revision()));
        assert!(!replay_ok(&run.checkpoint, run.checkpoint.revision() - 1));
        assert!(!replay_ok(&run.checkpoint, run.checkpoint.revision() + 1));
    }

    #[test]
    fn terminal_gates_reject_stale_and_conflicting_replay() {
        let base = stepped();
        let done = base
            .finish(
                base.revision(),
                base.scope(),
                base.lease_generation(),
                "finish-1",
            )
            .unwrap();
        let finished = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "completed",
            start_node: Some("t"),
            cursor_node: None,
            cursor_seq: seq_of(done.revision()).unwrap(),
            output: &output_of(&done),
            lease_token: None,
            lease_fence: seq_of(done.lease_generation()).unwrap(),
            lease_until: None,
            created_at: 100,
            updated_at: 120,
            steps: &steps(),
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        let failed = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "failed",
            start_node: Some("t"),
            cursor_node: Some("u"),
            cursor_seq: 2,
            output: &output_of(&stepped()),
            lease_token: Some(&hash_token(OWNER_TOKEN)),
            lease_fence: 1,
            lease_until: Some(200),
            created_at: 100,
            updated_at: 120,
            steps: &steps(),
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        let running = stored().unwrap();
        let replay = StepDisposition::Replay;
        let conflict = StepDisposition::Conflict;
        let fresh = StepDisposition::New;
        assert_eq!(step_gate(&failed, replay, 2), StepGate::Terminated);
        assert_eq!(step_gate(&failed, fresh, 2), StepGate::Terminated);
        assert_eq!(step_gate(&finished, replay, 3), StepGate::FinishedReplayOk);
        assert_eq!(
            step_gate(&finished, replay, 2),
            StepGate::FinishedRevisionConflict
        );
        assert_eq!(step_gate(&finished, fresh, 3), StepGate::Terminated);
        assert_eq!(step_gate(&finished, conflict, 3), StepGate::Terminated);
        assert_eq!(step_gate(&running, replay, 2), StepGate::ReplayOk);
        assert_eq!(step_gate(&running, replay, 1), StepGate::RevisionConflict);
        assert_eq!(step_gate(&running, replay, 3), StepGate::RevisionConflict);
        assert_eq!(step_gate(&running, conflict, 2), StepGate::StepConflict);
        assert_eq!(step_gate(&running, fresh, 2), StepGate::ProceedNew);
        assert_eq!(step_gate(&running, fresh, 1), StepGate::RevisionConflict);
        assert_eq!(finish_gate(&failed, 2, "finish-1"), FinishGate::Terminated);
        assert_eq!(finish_gate(&finished, 3, "finish-1"), FinishGate::ReplayOk);
        assert_eq!(
            finish_gate(&finished, 2, "finish-1"),
            FinishGate::FinishedRevisionConflict
        );
        assert_eq!(finish_gate(&finished, 3, "other"), FinishGate::Terminated);
        assert_eq!(finish_gate(&running, 2, "finish-1"), FinishGate::Proceed);
        assert_eq!(
            finish_gate(&running, 1, "finish-1"),
            FinishGate::RevisionConflict
        );
    }

    #[test]
    fn finished_receipt_redacts_step_outputs_but_preserves_terminal_state() {
        let base = stepped();
        let done = base
            .finish(
                base.revision(),
                base.scope(),
                base.lease_generation(),
                "finish-1",
            )
            .unwrap();
        let finished = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "completed",
            start_node: Some("t"),
            cursor_node: None,
            cursor_seq: seq_of(done.revision()).unwrap(),
            output: &output_of(&done),
            lease_token: None,
            lease_fence: seq_of(done.lease_generation()).unwrap(),
            lease_until: None,
            created_at: 100,
            updated_at: 120,
            steps: &steps(),
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        assert_eq!(finished.checkpoint.step_output("t"), Some("done"));
        let receipt = finished_receipt(finished).unwrap();
        assert_eq!(receipt.lease_token, None);
        assert_eq!(receipt.status, "completed");
        assert_eq!(receipt.validate(), Ok(()));
        assert!(receipt.checkpoint.is_finished());
        assert_eq!(receipt.checkpoint.revision(), done.revision());
        assert_eq!(
            receipt.checkpoint.lease_generation(),
            done.lease_generation()
        );
        assert_eq!(receipt.checkpoint.finish_key(), Some("finish-1"));
        assert_eq!(receipt.checkpoint.steps().len(), 1);
        assert_eq!(receipt.checkpoint.steps()[0].node_id(), "t");
        assert_eq!(receipt.checkpoint.steps()[0].key(), "k1");
        assert_eq!(receipt.checkpoint.step_output("t"), Some(""));
        assert!(!receipt.checkpoint.encode().unwrap().contains("done"));
    }

    #[test]
    fn token_rules_require_length_and_hash_at_rest() {
        assert!(valid_token(OWNER_TOKEN));
        assert!(!valid_token("owner-1"));
        assert!(!valid_token(""));
        let hashed = hash_token(OWNER_TOKEN);
        assert_eq!(hashed.len(), 64);
        assert_ne!(hashed, OWNER_TOKEN);
        assert_eq!(hashed, hash_token(OWNER_TOKEN));
        let run = without_token(stored().unwrap());
        assert_eq!(run.lease_token, None);
    }

    #[test]
    fn transitions_bump_revision_and_fence_monotonically() {
        let acquired_state = acquired(&waiting()).unwrap();
        assert_eq!(acquired_state.revision(), 1);
        assert_eq!(acquired_state.lease_generation(), 1);
        let stepped_state = super::stepped(&waiting(), "t", "k1", "done", Some("u")).unwrap();
        assert_eq!(stepped_state.revision(), 2);
        assert_eq!(stepped_state.lease_generation(), 1);
        assert_eq!(stepped_state.current_node(), Some("u"));
        assert_eq!(stepped_state.steps().len(), 1);
    }

    #[test]
    fn persisted_running_steps_finishes_and_reacquires() {
        let parsed = CheckpointState::parse(&stepped().encode().unwrap()).unwrap();
        assert_eq!(parsed.status(), CheckpointStatus::Running);
        assert_eq!(parsed.revision(), 2);
        let next = super::stepped(&parsed, "u", "k2", "next", Some("e")).unwrap();
        assert_eq!(next.revision(), 3);
        assert_eq!(next.lease_generation(), 1);
        assert_eq!(next.steps().len(), 2);
        assert_eq!(next.current_node(), Some("e"));
        let done = apply_finish(&parsed, "finish-1").unwrap();
        assert!(done.is_finished());
        assert_eq!(done.revision(), 3);
        assert_eq!(done.lease_generation(), 1);
        let reacquired = acquired(&parsed).unwrap();
        assert_eq!(reacquired.status(), CheckpointStatus::Running);
        assert_eq!(reacquired.revision(), 4);
        assert_eq!(reacquired.lease_generation(), 2);
    }

    #[test]
    fn same_start_requires_pinned_revision_and_provable_start_node() {
        let pristine = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "pending",
            start_node: Some("t"),
            cursor_node: None,
            cursor_seq: 0,
            output: &output_of(&waiting()),
            lease_token: None,
            lease_fence: 0,
            lease_until: None,
            created_at: 100,
            updated_at: 100,
            steps: &[],
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        let at_t = waiting();
        assert!(same_start(&pristine, &at_t, "t"));
        assert!(!same_start(&pristine, &at_t, "u"));
        let progressed = stored().unwrap();
        assert!(same_start(&progressed, &at_t, "t"));
        assert!(!same_start(&progressed, &at_t, "u"));
        assert!(!same_start(&progressed, &at_t, "s"));
        assert!(!same_start(
            &progressed,
            &CheckpointState::for_document(
                scope().domain_scope().unwrap(),
                "approve",
                3,
                &document(),
                "t",
            )
            .unwrap(),
            "t"
        ));
        assert!(!same_start(
            &progressed,
            &CheckpointState::for_document(
                scope().domain_scope().unwrap(),
                "other-graph",
                2,
                &document(),
                "t",
            )
            .unwrap(),
            "t"
        ));
    }

    #[test]
    fn db_clock_lease_window_rejects_past_and_far_future() {
        assert!(lease_live(Some(201), 200));
        assert!(!lease_live(Some(200), 200));
        assert!(!lease_live(Some(199), 200));
        assert!(!lease_live(None, 200));
        assert!(valid_lease_window(201, 200));
        assert!(valid_lease_window(200 + MAX_LEASE_MS, 200));
        assert!(!valid_lease_window(200, 200));
        assert!(!valid_lease_window(199, 200));
        assert!(!valid_lease_window(200 + MAX_LEASE_MS + 1, 200));
    }

    #[test]
    fn acquire_lease_window_expires_after_lock_wait() {
        assert!(valid_lease_window(300, 200));
        assert!(!valid_lease_window(300, 300));
        assert!(!valid_lease_window(300, 301));
    }

    #[test]
    fn backdated_client_time_cannot_keep_expired_owner_lease() {
        let run = stored().unwrap();
        assert!(lease_live(run.lease_until, 100));
        assert!(require_owner(&run, OWNER_TOKEN, 150).is_ok());
        assert_eq!(
            business(require_owner(&run, OWNER_TOKEN, 200).unwrap_err()).code,
            "GRAPH_RUN_LEASE_STALE"
        );
        assert!(!valid_lease_window(200, 200));
        assert!(lease_guard(&run, 201).is_ok());
    }

    #[test]
    fn require_owner_denies_stale_token_and_expiry() {
        let run = stored().unwrap();
        assert!(require_owner(&run, OWNER_TOKEN, 150).is_ok());
        assert_eq!(
            business(require_owner(&run, OTHER_TOKEN, 150).unwrap_err()).code,
            "GRAPH_RUN_LEASE_STALE"
        );
        assert_eq!(
            business(require_owner(&run, OWNER_TOKEN, 200).unwrap_err()).code,
            "GRAPH_RUN_LEASE_STALE"
        );
    }

    #[test]
    fn takeover_rejects_stale_writer_and_preserves_committed_steps() {
        let committed = steps();
        let takeover = acquired(&stepped()).unwrap();
        assert_eq!(takeover.lease_generation(), 2);
        assert_eq!(takeover.revision(), 4);
        assert_eq!(takeover.step_output("t"), Some("done"));
        assert_eq!(takeover.current_node(), Some("u"));
        let run = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "running",
            start_node: Some("t"),
            cursor_node: Some("u"),
            cursor_seq: 4,
            output: &output_of(&takeover),
            lease_token: Some(&hash_token(OTHER_TOKEN)),
            lease_fence: 2,
            lease_until: Some(300),
            created_at: 100,
            updated_at: 250,
            steps: &committed,
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        assert_eq!(
            business(require_owner(&run, OWNER_TOKEN, 250).unwrap_err()).code,
            "GRAPH_RUN_LEASE_STALE"
        );
        assert!(require_owner(&run, OTHER_TOKEN, 250).is_ok());
        assert_eq!(
            business(require_owner(&run, OTHER_TOKEN, 300).unwrap_err()).code,
            "GRAPH_RUN_LEASE_STALE"
        );
        assert_eq!(
            step_disposition(&run.checkpoint, &committed, "t", "k1", "done", Some("u")),
            StepDisposition::Replay
        );
        assert_eq!(
            step_gate(&run, StepDisposition::Replay, 2),
            StepGate::RevisionConflict
        );
        assert_eq!(
            step_gate(&run, StepDisposition::Replay, 4),
            StepGate::ReplayOk
        );
        assert_eq!(
            step_gate(&run, StepDisposition::New, 2),
            StepGate::RevisionConflict
        );
        assert_eq!(next_step_seq(&committed).unwrap(), 2);
        let continued = super::stepped(&takeover, "u", "k2", "next", Some("e")).unwrap();
        assert_eq!(continued.lease_generation(), 2);
        assert_eq!(continued.revision(), 5);
        assert_eq!(continued.step_output("t"), Some("done"));
        assert_eq!(continued.step_output("u"), Some("next"));
        assert_eq!(continued.steps().len(), 2);
        assert_eq!(continued.current_node(), Some("e"));
    }

    #[test]
    fn stale_duplicate_after_takeover_requires_reconciled_revision() {
        let takeover = acquired(&stepped()).unwrap();
        assert_eq!(takeover.revision(), 4);
        assert_eq!(takeover.lease_generation(), 2);
        let run = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "running",
            start_node: Some("t"),
            cursor_node: Some("u"),
            cursor_seq: 4,
            output: &output_of(&takeover),
            lease_token: Some(&hash_token(OTHER_TOKEN)),
            lease_fence: 2,
            lease_until: Some(300),
            created_at: 100,
            updated_at: 250,
            steps: &steps(),
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        assert_eq!(
            step_disposition(&run.checkpoint, &steps(), "t", "k1", "done", Some("u")),
            StepDisposition::Replay
        );
        assert_eq!(
            step_gate(&run, StepDisposition::Replay, 2),
            StepGate::RevisionConflict
        );
        assert_eq!(
            step_gate(&run, StepDisposition::Replay, 4),
            StepGate::ReplayOk
        );
        assert_eq!(
            step_gate(&run, StepDisposition::New, 2),
            StepGate::RevisionConflict
        );
        assert_eq!(
            step_gate(&run, StepDisposition::New, 4),
            StepGate::ProceedNew
        );
        assert_eq!(
            business(require_owner(&run, OWNER_TOKEN, 250).unwrap_err()).code,
            "GRAPH_RUN_LEASE_STALE"
        );
    }

    #[test]
    fn expired_owner_cannot_advance_cursor_after_step_commit() {
        let run = stored().unwrap();
        assert!(require_owner(&run, OWNER_TOKEN, 199).is_ok());
        for db_now in [200, 201] {
            assert_eq!(
                business(require_owner(&run, OWNER_TOKEN, db_now).unwrap_err()).code,
                "GRAPH_RUN_LEASE_STALE",
                "{db_now}"
            );
        }
        assert!(lease_guard(&run, 201).is_ok());
        assert!(UPDATE_RUN.contains("lease_fence=$14"), "{UPDATE_RUN}");
        assert!(UPDATE_RUN.contains("cursor_seq=$15"), "{UPDATE_RUN}");
        assert!(
            UPDATE_RUN.contains("lease_token IS NOT DISTINCT FROM $16"),
            "{UPDATE_RUN}"
        );
    }

    #[test]
    fn owner_writes_fence_expired_lease_in_sql() {
        assert!(UPDATE_RUN.contains("($18 OR lease_until>$12)"), "{UPDATE_RUN}");
        assert!(INSERT_STEP.contains("r.lease_until>$18"), "{INSERT_STEP}");
        let run = stored().unwrap();
        assert!(!lease_live(run.lease_until, 200));
        assert!(lease_live(run.lease_until, 199));
    }

    #[test]
    fn lease_guard_rejects_terminal_before_stale_recovery() {
        let parsed = CheckpointState::parse(&stepped().encode().unwrap()).unwrap();
        let done = apply_finish(&parsed, "finish-1").unwrap();
        let completed = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "completed",
            start_node: Some("t"),
            cursor_node: None,
            cursor_seq: seq_of(done.revision()).unwrap(),
            output: &output_of(&done),
            lease_token: None,
            lease_fence: seq_of(done.lease_generation()).unwrap(),
            lease_until: None,
            created_at: 100,
            updated_at: 120,
            steps: &steps(),
            subflow_steps: &[],
            successors: &[],
        })
        .unwrap();
        for db_now in [0, 150, 10_000] {
            assert_eq!(
                business(lease_guard(&completed, db_now).unwrap_err()).code,
                "GRAPH_RUN_TERMINATED"
            );
        }
        for status in ["failed", "cancelled"] {
            let run = run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status,
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 2,
                output: &output_of(&stepped()),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &[],
            })
            .unwrap();
            for db_now in [150, 201] {
                assert_eq!(
                    business(lease_guard(&run, db_now).unwrap_err()).code,
                    "GRAPH_RUN_TERMINATED",
                    "{status}@{db_now}"
                );
            }
        }
        assert_eq!(
            business(lease_guard(&stored().unwrap(), 150).unwrap_err()).code,
            "GRAPH_RUN_LEASE_HELD"
        );
        assert!(lease_guard(&stored().unwrap(), 201).is_ok());
        assert!(UPDATE_RUN.contains("status NOT IN ('completed','failed','cancelled')"));
    }

    #[test]
    fn owner_release_moves_settled_running_checkpoint_to_waiting() {
        let settled = stepped();
        assert_eq!(settled.status(), CheckpointStatus::Running);
        assert_eq!(settled.current_node(), Some("u"));
        let released_state = released(&settled).unwrap();
        assert_eq!(released_state.status(), CheckpointStatus::Waiting);
        assert_eq!(released_state.revision(), settled.revision() + 1);
        assert_eq!(
            released_state.lease_generation(),
            settled.lease_generation()
        );
        assert_eq!(released_state.current_node(), Some("u"));
        assert_eq!(released_state.step_output("t"), Some("done"));
        assert_eq!(released_state.resume().unwrap(), released_state);
        assert_eq!(released(&released_state).unwrap(), released_state);
        assert_eq!(
            CheckpointState::parse(&released_state.encode().unwrap()).unwrap(),
            released_state
        );
        let finished = apply_finish(&settled, "finish-1").unwrap();
        assert_eq!(
            released(&finished).unwrap_err().code,
            "GRAPH_CHECKPOINT_TERMINATED"
        );
    }

    #[test]
    fn sql_is_scoped_and_cas_bound() {
        assert!(
            RUN_SNAPSHOT.contains(
                "WHERE r.company_id=$1 AND r.product=$2 AND r.workflow=$3 AND r.run_key=$4"
            ),
            "{RUN_SNAPSHOT}"
        );
        assert!(RUN_SNAPSHOT.contains("steps_json"), "{RUN_SNAPSHOT}");
        assert!(INSERT_RUN.contains("start_node"), "{INSERT_RUN}");
        assert!(RUN_FOR_UPDATE.ends_with("FOR UPDATE"), "{RUN_FOR_UPDATE}");
        assert!(
            INSERT_RUN.contains("ON CONFLICT(company_id,product,workflow,run_key) DO NOTHING"),
            "{INSERT_RUN}"
        );
        assert!(
            STEPS_BY_RUN.contains(
                "WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY seq"
            ),
            "{STEPS_BY_RUN}"
        );
        assert!(
            INSERT_STEP.contains("seq,step_key,node_id,next_node,status,output,lease_fence"),
            "{INSERT_STEP}"
        );
        assert!(UPDATE_RUN.contains("lease_fence=$10"), "{UPDATE_RUN}");
        assert!(UPDATE_RUN.contains("cursor_seq=$15"), "{UPDATE_RUN}");
        assert!(UPDATE_RUN.contains("version=$13"), "{UPDATE_RUN}");
        assert!(UPDATE_RUN.contains("lease_fence=$14"), "{UPDATE_RUN}");
        assert!(
            UPDATE_RUN.contains("lease_token IS NOT DISTINCT FROM $16"),
            "{UPDATE_RUN}"
        );
        assert!(UPDATE_RUN.contains("updated_at<=$12"), "{UPDATE_RUN}");
        assert!(
            SUBFLOW_STEPS_BY_RUN.contains(
                "FROM workflow_graph_subflow_steps WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY seq"
            ),
            "{SUBFLOW_STEPS_BY_RUN}"
        );
        assert!(
            RUN_SNAPSHOT.contains("subflow_steps_json"),
            "{RUN_SNAPSHOT}"
        );
        assert!(
            RUN_SNAPSHOT.contains("FROM workflow_graph_subflow_steps s"),
            "{RUN_SNAPSHOT}"
        );
        assert!(
            INSERT_STEP.contains("INSERT INTO workflow_graph_run_steps("),
            "{INSERT_STEP}"
        );
        assert!(
            !INSERT_STEP.contains("workflow_graph_subflow_steps"),
            "{INSERT_STEP}"
        );
    }

    #[test]
    fn writes_reject_stale_pre_migration_checkpoint_atomically() {
        let stale_guard = "NOT EXISTS (SELECT 1 FROM workflow_graph_migrations m WHERE m.company_id=$1 AND m.product=$2 AND m.workflow=$3 AND m.run_key=$4 AND m.from_version=$17)";
        assert!(UPDATE_RUN.contains(stale_guard), "{UPDATE_RUN}");
        assert!(
            INSERT_STEP.contains("WHERE EXISTS (SELECT 1 FROM workflow_graph_runs r"),
            "{INSERT_STEP}"
        );
        assert!(INSERT_STEP.contains("r.version=$13"), "{INSERT_STEP}");
        assert!(INSERT_STEP.contains("r.lease_fence=$14"), "{INSERT_STEP}");
        assert!(INSERT_STEP.contains("r.cursor_seq=$15"), "{INSERT_STEP}");
        assert!(
            INSERT_STEP.contains("r.lease_token IS NOT DISTINCT FROM $16"),
            "{INSERT_STEP}"
        );
        assert!(INSERT_STEP.contains(stale_guard), "{INSERT_STEP}");
    }

    fn repinned(state: &CheckpointState, to_version: u64, revision: u64) -> CheckpointState {
        let mut value: Value = serde_json::from_str(&state.encode().unwrap()).unwrap();
        value["pin"]["graphRevision"] = Value::from(to_version);
        value["revision"] = Value::from(revision);
        CheckpointState::parse(&value.to_string()).unwrap()
    }

    fn successor(from_version: i64, to_version: i64, migrated: CheckpointState) -> StoredSuccessor {
        StoredSuccessor {
            from_version,
            to_version,
            migrated,
        }
    }

    fn looped_stepped() -> CheckpointState {
        let state = running();
        let state = state.add_loop(1, state.scope(), 1, "loop-1", 3).unwrap();
        let state = state
            .advance_loop(2, state.scope(), 1, "loop-1", "lk1")
            .unwrap();
        state
            .complete_step(StepArgs {
                expected_revision: 3,
                scope: state.scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap()
    }

    fn tampered_state(state: &CheckpointState, edit: impl Fn(&mut Value)) -> CheckpointState {
        let mut value = output_of(state);
        edit(&mut value);
        CheckpointState::parse(&value.to_string()).unwrap()
    }

    #[test]
    fn successor_run_loads_at_effective_version() {
        let migrated = repinned(&stepped(), 3, 3);
        let links = vec![successor(2, 3, migrated)];
        let run = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "running",
            start_node: Some("t"),
            cursor_node: Some("u"),
            cursor_seq: 3,
            output: &output_of(&repinned(&stepped(), 3, 3)),
            lease_token: Some(&hash_token(OWNER_TOKEN)),
            lease_fence: 1,
            lease_until: Some(200),
            created_at: 100,
            updated_at: 120,
            steps: &steps(),
            subflow_steps: &[],
            successors: &links,
        })
        .unwrap();
        assert_eq!(run.version, 3);
        assert_eq!(run.checkpoint.pin().graph_revision(), 3);
        assert_eq!(run.cursor_seq, 3);
        assert_eq!(run.validate(), Ok(()));
    }

    #[test]
    fn successor_continuation_before_migrated_receipt_loads() {
        let running_t = running();
        let stepped_t = running_t
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: running_t.scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("a"),
            })
            .unwrap();
        let released_t = stepped_t
            .release_lease(2, stepped_t.scope(), 1)
            .unwrap();
        let migrated = repinned(&released_t, 3, 3);
        let leased = migrated.acquire_lease(3, migrated.scope()).unwrap();
        let continued = leased
            .complete_step(StepArgs {
                expected_revision: 4,
                scope: leased.scope(),
                lease_generation: 2,
                node_id: "a",
                key: "k2",
                output: "done2",
                next_node: Some("u"),
            })
            .unwrap();
        let links = vec![successor(2, 3, migrated)];
        let stored = vec![
            StoredStep {
                seq: 1,
                step_key: "k1".into(),
                node_id: "t".into(),
                next_node: Some("a".into()),
                status: "completed".into(),
                output: Value::String("done".into()),
                lease_fence: 1,
            },
            StoredStep {
                seq: 2,
                step_key: "k2".into(),
                node_id: "a".into(),
                next_node: Some("u".into()),
                status: "completed".into(),
                output: Value::String("done2".into()),
                lease_fence: 2,
            },
        ];
        let run = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "running",
            start_node: Some("t"),
            cursor_node: Some("u"),
            cursor_seq: 5,
            output: &output_of(&continued),
            lease_token: Some(&hash_token(OWNER_TOKEN)),
            lease_fence: 2,
            lease_until: Some(200),
            created_at: 100,
            updated_at: 120,
            steps: &stored,
            subflow_steps: &[],
            successors: &links,
        })
        .unwrap();
        assert_eq!(run.version, 3);
        assert_eq!(run.checkpoint.revision(), 5);
        assert_eq!(run.checkpoint.steps().len(), 2);
    }

    #[test]
    fn successor_run_loads_migrated_pending_at_revision_one() {
        let migrated = repinned(&waiting(), 3, 1);
        let links = vec![successor(2, 3, migrated.clone())];
        let run = run_from_successors(StoredRunArgs {
            scope: &scope(),
            version: 2,
            status: "pending",
            start_node: Some("t"),
            cursor_node: Some("t"),
            cursor_seq: 1,
            output: &output_of(&migrated),
            lease_token: None,
            lease_fence: 0,
            lease_until: None,
            created_at: 100,
            updated_at: 120,
            steps: &[],
            subflow_steps: &[],
            successors: &links,
        })
        .unwrap();
        assert_eq!(run.version, 3);
        assert_eq!(run.status, "pending");
        assert_eq!(run.checkpoint.revision(), 1);
        assert_eq!(run.checkpoint.lease_generation(), 0);
    }

    #[test]
    fn prior_pin_is_rejected_as_stale_while_successor_remains() {
        let head = repinned(&stepped(), 3, 3);
        let links = vec![successor(2, 3, head.clone())];
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 2,
                output: &output_of(&stepped()),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &links
            })),
            "GRAPH_RUN_STALE_VERSION"
        );
        let chained = vec![
            successor(2, 3, repinned(&stepped(), 3, 3)),
            successor(3, 4, repinned(&stepped(), 4, 4)),
        ];
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 3,
                output: &output_of(&head),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &chained
            })),
            "GRAPH_RUN_STALE_VERSION"
        );
    }

    #[test]
    fn successor_chain_rejects_gaps_cycles_and_audit_tamper() {
        let migrated = repinned(&stepped(), 3, 3);
        let gap = vec![successor(3, 4, repinned(&stepped(), 4, 4))];
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 4,
                output: &output_of(&repinned(&stepped(), 4, 4)),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &gap
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let cycle = vec![successor(2, 2, waiting())];
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 2,
                output: &output_of(&stepped()),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &cycle
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let wrong_pin = vec![successor(2, 3, waiting())];
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 3,
                output: &output_of(&migrated),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &wrong_pin
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let links = vec![successor(2, 3, migrated)];
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: Some("t"),
                cursor_seq: 1,
                output: &output_of(&repinned(&waiting(), 3, 1)),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &[],
                subflow_steps: &[],
                successors: &links
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        assert_eq!(
            code(run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 3,
                output: &output_of(&repinned(&stepped(), 4, 3)),
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: &steps(),
                subflow_steps: &[],
                successors: &links
            })),
            "GRAPH_RUN_SOURCE_INVALID"
        );
    }

    #[test]
    fn successor_chain_rejects_tamper_at_exact_migration_revision() {
        let base = looped_stepped();
        let first = repinned(&base, 3, 5);
        let exact = repinned(&base, 4, 6);
        let links = vec![
            successor(2, 3, first.clone()),
            successor(3, 4, exact.clone()),
        ];
        assert_eq!(successor_head(&scope(), &exact, 2, &links).unwrap(), 4);
        for tampered in [
            tampered_state(&exact, |value| {
                value["loops"] = Value::Array(vec![]);
            }),
            tampered_state(&exact, |value| {
                value["loops"][0]["iteration"] = Value::from(0_u32);
                value["loops"][0]["revision"] = Value::from(0_u64);
            }),
            tampered_state(&exact, |value| {
                value["loops"][0]["iteration"] = Value::from(2_u32);
                value["loops"][0]["revision"] = Value::from(2_u64);
                value["loops"][0]["lastKey"] = Value::String("lk2".into());
            }),
            tampered_state(&exact, |value| {
                value["currentNode"] = Value::String("e".into());
                value["steps"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!({"nodeId": "u", "key": "k2", "output": "done2"}));
            }),
            tampered_state(&exact, |value| {
                value["pin"]["graphId"] = Value::String("other".into());
            }),
        ] {
            let links = vec![successor(2, 3, first.clone()), successor(3, 4, tampered)];
            assert_eq!(
                code(successor_head(&scope(), &exact, 2, &links)),
                "GRAPH_RUN_SOURCE_INVALID"
            );
        }
    }

    #[test]
    fn successor_chain_permits_progress_between_migrations() {
        let base = looped_stepped();
        let released = base.release_lease(4, base.scope(), 1).unwrap();
        let first = repinned(&released, 3, 5);
        let leased = first.acquire_lease(5, first.scope()).unwrap();
        let advanced = leased
            .advance_loop(6, leased.scope(), 2, "loop-1", "lk2")
            .unwrap();
        let released_advanced = advanced
            .release_lease(7, advanced.scope(), 2)
            .unwrap();
        let migrated = repinned(&released_advanced, 4, 9);
        let links = vec![
            successor(2, 3, first.clone()),
            successor(3, 4, migrated.clone()),
        ];
        assert_eq!(successor_head(&scope(), &migrated, 2, &links).unwrap(), 4);
        let stepped_more = leased
            .complete_step(StepArgs {
                expected_revision: 6,
                scope: leased.scope(),
                lease_generation: 2,
                node_id: "u",
                key: "k2",
                output: "done2",
                next_node: Some("e"),
            })
            .unwrap();
        let released_step = stepped_more
            .release_lease(7, stepped_more.scope(), 2)
            .unwrap();
        let migrated = repinned(&released_step, 4, 9);
        let links = vec![successor(2, 3, first), successor(3, 4, migrated.clone())];
        assert_eq!(successor_head(&scope(), &migrated, 2, &links).unwrap(), 4);
    }

    #[test]
    fn successor_head_rejects_loop_tamper_since_migration() {
        let base = looped_stepped();
        let migrated = repinned(&base, 3, 5);
        let links = vec![successor(2, 3, migrated)];
        let advanced = base
            .advance_loop(4, base.scope(), 1, "loop-1", "lk2")
            .unwrap();
        let continued = repinned(&advanced, 3, 6);
        assert_eq!(successor_head(&scope(), &continued, 2, &links).unwrap(), 3);
        for tampered in [
            tampered_state(&continued, |value| {
                value["loops"] = Value::Array(vec![]);
            }),
            tampered_state(&continued, |value| {
                value["loops"][0]["iteration"] = Value::from(0_u32);
            }),
            tampered_state(&continued, |value| {
                value["loops"][0]["limit"] = Value::from(9_u32);
            }),
            tampered_state(&continued, |value| {
                value["steps"][0]["output"] = Value::String("forged".into());
            }),
            tampered_state(&continued, |value| {
                value["currentNode"] = Value::String("e".into());
                value["steps"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!({"nodeId": "u", "key": "k2", "output": "done2"}));
            }),
        ] {
            assert_eq!(
                code(successor_head(&scope(), &tampered, 2, &links)),
                "GRAPH_RUN_SOURCE_INVALID"
            );
        }
    }

    #[test]
    fn snapshot_sql_carries_successor_audit() {
        assert!(RUN_SNAPSHOT.contains("migrations_json"), "{RUN_SNAPSHOT}");
        assert!(
            RUN_SNAPSHOT.contains("workflow_graph_migrations"),
            "{RUN_SNAPSHOT}"
        );
        assert!(
            MIGRATIONS_BY_RUN.contains("workflow_graph_migrations"),
            "{MIGRATIONS_BY_RUN}"
        );
        assert!(
            MIGRATIONS_BY_RUN.contains("ORDER BY from_version"),
            "{MIGRATIONS_BY_RUN}"
        );
    }

    fn parallel_document() -> GraphDocument {
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                GraphNode {
                    id: "sp".into(),
                    kind: NodeKind::Split,
                    label: None,
                    config: Some(serde_json::json!({"join": "j"})),
                },
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sp"),
                edge("e2", "sp", "a"),
                edge("e3", "sp", "b"),
                edge("e4", "a", "j"),
                edge("e5", "b", "j"),
                edge("e6", "j", "e"),
            ],
        )
        .unwrap()
    }

    fn joined_join(iteration: u32, keys: &[&str]) -> GraphJoin {
        use crate::domain::graph_join::{JoinScope, JoinState};
        let domain = JoinScope::new("company-1", "run-key-1", "j", iteration).unwrap();
        let mut state = JoinState::fork(domain.clone(), &["a", "b"]).unwrap();
        for (index, (branch, key)) in ["a", "b"].iter().zip(keys.iter()).enumerate() {
            state = state.receive(index as u64, &domain, branch, key).unwrap();
        }
        GraphJoin {
            company: company(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
            node_id: "j".into(),
            iteration,
            state,
            status: "joined".into(),
            revision: 2,
            version: 3,
            created_at: 100,
            updated_at: 100,
            joined_at: Some(100),
        }
    }

    fn token_key(iteration: u32, branch: &str) -> String {
        use crate::domain::graph_join::{JoinScope, JoinState};
        let domain = JoinScope::new("company-1", "run-key-1", "j", iteration).unwrap();
        JoinState::fork(domain, &["a", "b"]).unwrap().token(branch)
    }

    fn forged_receipts_rejected(run_scope: &GraphRunScope) {
        use crate::domain::graph_join::{JoinScope, JoinState};
        let domain = JoinScope::new("company-1", "run-key-1", "j", 0).unwrap();
        let probe = JoinState::fork(domain.clone(), &["a", "b"]).unwrap();
        assert!(
            probe
                .receive(0, &domain, "a", &branch_key(run_scope, "j", 0, "a"))
                .is_err()
        );
        assert!(probe.receive(0, &domain, "a", "grb:forged").is_err());
        let key_a = token_key(0, "a");
        let key_b = token_key(0, "b");
        let joined = joined_join(0, &[key_a.as_str(), key_b.as_str()]);
        let mut value = serde_json::to_value(&joined.state).unwrap();
        value["receipts"][0]["key"] = Value::String(branch_key(run_scope, "j", 0, "a"));
        assert!(JoinState::parse(&value.to_string()).is_err());
    }

    fn pending_join(iteration: u32) -> GraphJoin {
        use crate::domain::graph_join::{JoinScope, JoinState};
        let domain = JoinScope::new("company-1", "run-key-1", "j", iteration).unwrap();
        GraphJoin {
            company: company(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
            node_id: "j".into(),
            iteration,
            state: JoinState::fork(domain, &["a", "b"]).unwrap(),
            status: "pending".into(),
            revision: 0,
            version: 1,
            created_at: 100,
            updated_at: 100,
            joined_at: None,
        }
    }

    fn branch_step(seq: i64, branch: &str, node_id: &str, next: &str) -> GraphBranchStep {
        GraphBranchStep {
            company: company(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
            join_id: "j".into(),
            iteration: 0,
            branch_id: branch.into(),
            seq,
            step_key: branch_step_key(&scope(), "j", 0, branch, seq, node_id),
            node_id: node_id.into(),
            next_node: Some(next.into()),
            output: Value::String("out".into()),
            lease_fence: 1,
            created_at: 100,
        }
    }

    fn branch_histories() -> Vec<StoredBranchHistory> {
        vec![
            StoredBranchHistory {
                join_id: "j".into(),
                iteration: 0,
                branch_id: "a".into(),
                steps: vec![branch_step(1, "a", "a", "j")],
            },
            StoredBranchHistory {
                join_id: "j".into(),
                iteration: 0,
                branch_id: "b".into(),
                steps: vec![branch_step(1, "b", "b", "j")],
            },
        ]
    }

    #[test]
    fn branch_key_binds_scope_join_iteration_and_branch() {
        assert_eq!(
            branch_key(&scope(), "j", 0, "a"),
            "grb:7ae3037a76685168be1f922c19048b822dd16079ac0c01e1241d42c69052a19d"
        );
        assert_eq!(
            branch_key(&scope(), "j", 0, "b"),
            "grb:e884c72cd1a574572f0eb8bc6c04232499972de8e4c6f1f912e7c8894b4d3c02"
        );
        assert_ne!(
            branch_key(&scope(), "j", 0, "a"),
            branch_key(&scope(), "j", 1, "a")
        );
    }

    #[test]
    fn branch_complete_requires_persisted_chain_to_join() {
        let parallel = parallel_document();
        let run_scope = scope();
        let histories = branch_histories();
        assert!(branch_complete(
            &parallel,
            &run_scope,
            "j",
            0,
            "a",
            &histories[0].steps,
            1
        ));
        assert!(!branch_complete(&parallel, &run_scope, "j", 0, "a", &[], 1));
        assert!(branch_complete(&parallel, &run_scope, "j", 0, "j", &[], 1));
        assert!(!branch_complete(
            &parallel,
            &run_scope,
            "j",
            0,
            "a",
            &histories[0].steps,
            0
        ));
        assert!(!branch_complete(
            &document(),
            &run_scope,
            "j",
            0,
            "a",
            &histories[0].steps,
            1
        ));
        let mut forged = branch_histories();
        forged[0].steps[0].lease_fence = 2;
        assert!(!branch_complete(
            &parallel,
            &run_scope,
            "j",
            0,
            "a",
            &forged[0].steps,
            1
        ));
        let mut partial = branch_histories();
        partial[0].steps[0].next_node = Some("b".into());
        assert!(!branch_complete(
            &parallel,
            &run_scope,
            "j",
            0,
            "a",
            &partial[0].steps,
            1
        ));
        let mut caller_keyed = branch_histories();
        caller_keyed[0].steps[0].step_key = "s-a-1".into();
        assert!(branch_complete(
            &parallel,
            &run_scope,
            "j",
            0,
            "a",
            &caller_keyed[0].steps,
            1
        ));
        let mut invalid_key = branch_histories();
        invalid_key[0].steps[0].step_key = String::new();
        assert!(!branch_complete(
            &parallel,
            &run_scope,
            "j",
            0,
            "a",
            &invalid_key[0].steps,
            1
        ));
    }

    #[test]
    fn branch_step_key_binds_run_instance_join_iteration_branch_seq_and_node() {
        let base = branch_step_key(&scope(), "j", 0, "a", 1, "a");
        assert_eq!(base, branch_step_key(&scope(), "j", 0, "a", 1, "a"));
        assert!(base.starts_with("gbs:"));
        assert_eq!(base.len(), 68);
        assert_ne!(base, branch_step_key(&scope(), "j", 0, "a", 2, "a"));
        assert_ne!(base, branch_step_key(&scope(), "j", 0, "a", 1, "b"));
        assert_ne!(base, branch_step_key(&scope(), "j", 0, "b", 1, "a"));
        assert_ne!(base, branch_step_key(&scope(), "j", 1, "a", 1, "a"));
        assert_ne!(base, branch_key(&scope(), "j", 0, "a"));
        let mut other = scope();
        other.run_key = "run-key-2".into();
        assert_ne!(base, branch_step_key(&other, "j", 0, "a", 1, "a"));
    }

    #[test]
    fn advance_requires_declared_edge_for_normal_steps() {
        let linear = document();
        assert!(advance_ok(
            &scope(),
            &linear,
            "t",
            "out",
            Some("u"),
            &[],
            &[],
            1
        ));
        assert!(advance_ok(&scope(), &linear, "t", "out", None, &[], &[], 1));
        assert!(!advance_ok(
            &scope(),
            &linear,
            "t",
            "out",
            Some("e"),
            &[],
            &[],
            1
        ));
        assert!(!advance_ok(
            &scope(),
            &linear,
            "t",
            "out",
            Some("s"),
            &[],
            &[],
            1
        ));
        assert!(!advance_ok(
            &scope(),
            &linear,
            "missing",
            "out",
            Some("u"),
            &[],
            &[],
            1
        ));
    }

    #[test]
    fn advance_requires_exact_joined_proof_for_split_and_join() {
        let parallel = parallel_document();
        let run_scope = scope();
        let key_a = token_key(0, "a");
        let key_b = token_key(0, "b");
        let joined = joined_join(0, &[key_a.as_str(), key_b.as_str()]);
        forged_receipts_rejected(&run_scope);
        let pending = pending_join(0);
        let histories = branch_histories();
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "sp",
            "split:j:0",
            Some("j"),
            &[],
            &[],
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "sp",
            "split:j:0",
            Some("j"),
            std::slice::from_ref(&joined),
            &[],
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "sp",
            "split:j:0",
            Some("j"),
            std::slice::from_ref(&joined),
            &histories[..1],
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "sp",
            "split:j:0",
            Some("j"),
            std::slice::from_ref(&pending),
            &histories,
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "sp",
            "split:j:1",
            Some("j"),
            std::slice::from_ref(&joined),
            &histories,
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "sp",
            "split:j:00",
            Some("j"),
            std::slice::from_ref(&joined),
            &histories,
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "sp",
            "split:j:0",
            Some("a"),
            std::slice::from_ref(&joined),
            &histories,
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "sp",
            "other",
            None,
            std::slice::from_ref(&joined),
            &histories,
            1
        ));
        assert!(advance_ok(
            &run_scope,
            &parallel,
            "sp",
            "split:j:0",
            Some("j"),
            std::slice::from_ref(&joined),
            &histories,
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "a",
            "out",
            Some("j"),
            std::slice::from_ref(&joined),
            &histories,
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "j",
            "joined:j:0:2",
            Some("e"),
            std::slice::from_ref(&joined),
            &[],
            1
        ));
        assert!(advance_ok(
            &run_scope,
            &parallel,
            "j",
            "joined:j:0:2",
            Some("e"),
            std::slice::from_ref(&joined),
            &histories,
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "j",
            "joined:j:0:1",
            Some("e"),
            std::slice::from_ref(&joined),
            &histories,
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "j",
            "joined:j:0:2",
            Some("e"),
            &[joined.clone(), pending_join(1)],
            &histories,
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &parallel,
            "j",
            "joined:j:0:2",
            Some("a"),
            &[joined],
            &histories,
            1
        ));
    }

    #[test]
    fn stale_join_proof_requires_valid_header_and_complete_histories() {
        let run_scope = scope();
        let key_a = token_key(0, "a");
        let key_b = token_key(0, "b");
        let joined = joined_join(0, &[key_a.as_str(), key_b.as_str()]);
        forged_receipts_rejected(&run_scope);
        let stale_doc = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                GraphNode {
                    id: "sp".into(),
                    kind: NodeKind::Split,
                    label: None,
                    config: Some(serde_json::json!({"join": "j"})),
                },
                node("a", NodeKind::Task),
                node("a2", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sp"),
                edge("e2", "sp", "a"),
                edge("e3", "sp", "b"),
                edge("e4", "a", "a2"),
                edge("e5", "a2", "j"),
                edge("e6", "b", "j"),
                edge("e7", "j", "e"),
            ],
        )
        .unwrap();
        let stale_histories = branch_histories();
        let fresh_histories = vec![
            StoredBranchHistory {
                join_id: "j".into(),
                iteration: 0,
                branch_id: "a".into(),
                steps: vec![
                    branch_step(1, "a", "a", "a2"),
                    branch_step(2, "a", "a2", "j"),
                ],
            },
            StoredBranchHistory {
                join_id: "j".into(),
                iteration: 0,
                branch_id: "b".into(),
                steps: vec![branch_step(1, "b", "b", "j")],
            },
        ];
        assert_eq!(join_step_invalid().code, "GRAPH_JOIN_STEP_INVALID");
        assert_eq!(invalid().code, "GRAPH_RUN_INVALID");
        assert!(!advance_ok(
            &run_scope,
            &stale_doc,
            "sp",
            "split:j:0",
            Some("j"),
            std::slice::from_ref(&joined),
            &stale_histories,
            1
        ));
        assert!(stale_join_proof(
            &run_scope,
            &stale_doc,
            "sp",
            "split:j:0",
            Some("j"),
            std::slice::from_ref(&joined),
            &stale_histories,
            1
        ));
        assert!(stale_join_proof(
            &run_scope,
            &stale_doc,
            "j",
            "joined:j:0:2",
            Some("e"),
            std::slice::from_ref(&joined),
            &stale_histories,
            1
        ));
        assert!(advance_ok(
            &run_scope,
            &stale_doc,
            "sp",
            "split:j:0",
            Some("j"),
            std::slice::from_ref(&joined),
            &fresh_histories,
            1
        ));
        assert!(!stale_join_proof(
            &run_scope,
            &stale_doc,
            "sp",
            "split:j:0",
            Some("j"),
            std::slice::from_ref(&joined),
            &fresh_histories,
            1
        ));
        assert!(!stale_join_proof(
            &run_scope,
            &stale_doc,
            "sp",
            "split:j:0",
            Some("j"),
            &[],
            &stale_histories,
            1
        ));
        assert!(!stale_join_proof(
            &run_scope,
            &stale_doc,
            "sp",
            "split:j:0",
            Some("j"),
            &[pending_join(0)],
            &stale_histories,
            1
        ));
        assert!(!stale_join_proof(
            &run_scope,
            &stale_doc,
            "sp",
            "split:j:00",
            Some("j"),
            std::slice::from_ref(&joined),
            &stale_histories,
            1
        ));
        assert!(!stale_join_proof(
            &run_scope,
            &stale_doc,
            "sp",
            "split:j:0",
            Some("j"),
            std::slice::from_ref(&joined),
            &stale_histories[..1],
            1
        ));
        assert!(!stale_join_proof(
            &run_scope,
            &stale_doc,
            "j",
            "joined:j:0:1",
            Some("e"),
            std::slice::from_ref(&joined),
            &stale_histories,
            1
        ));
        assert!(!stale_join_proof(
            &run_scope,
            &stale_doc,
            "j",
            "joined:j:0:2",
            Some("e"),
            &[joined.clone(), pending_join(1)],
            &stale_histories,
            1
        ));
        assert!(!stale_join_proof(
            &run_scope,
            &stale_doc,
            "a",
            "out",
            Some("j"),
            std::slice::from_ref(&joined),
            &stale_histories,
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &stale_doc,
            "a",
            "out",
            Some("j"),
            std::slice::from_ref(&joined),
            &stale_histories,
            1
        ));
    }

    fn sub_document() -> GraphDocument {
        let mut sub = node("sub", NodeKind::Subflow);
        sub.config = Some(serde_json::json!({
            "workflowId": "w-child",
            "version": 1,
            "digest": "a".repeat(64),
        }));
        GraphDocument::new(
            vec![node("s", NodeKind::Start), sub, node("e", NodeKind::End)],
            vec![edge("e1", "s", "sub"), edge("e2", "sub", "e")],
        )
        .unwrap()
    }

    fn sub_stack(
        tenant: &str,
        root_workflow: &str,
        digest: &str,
        complete_it: bool,
    ) -> SubflowStack {
        let contract = SubflowContract::new(
            "w-child",
            1,
            digest,
            tenant,
            Privilege::Operator,
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        let invocation = SubflowInvocation {
            workflow_id: "w-child".into(),
            version: 1,
            digest: digest.to_owned(),
            tenant_id: tenant.to_owned(),
            privilege: Privilege::Operator,
            caller_node: "sub".into(),
            input_bindings: Vec::new(),
            output_bindings: Vec::new(),
        };
        let root = SubflowStack::new(
            tenant,
            root_workflow,
            2,
            &"0".repeat(64),
            Privilege::Administrator,
        )
        .unwrap();
        let invoked = root
            .invoke(
                0,
                "k-sub-invoke",
                &contract,
                &invocation,
                &std::collections::BTreeMap::new(),
            )
            .unwrap();
        if complete_it {
            invoked
                .complete(
                    1,
                    "k-sub-complete",
                    &contract,
                    &std::collections::BTreeMap::new(),
                )
                .unwrap()
                .0
        } else {
            invoked
        }
    }

    #[test]
    fn advance_subflow_requires_completed_child_proof() {
        let subdoc = sub_document();
        let run_scope = scope();
        let done = sub_stack("company-1", "approve", &"a".repeat(64), true)
            .encode()
            .unwrap();
        let invoked = sub_stack("company-1", "approve", &"a".repeat(64), false)
            .encode()
            .unwrap();
        let wrong_pin = sub_stack("company-1", "approve", &"b".repeat(64), true)
            .encode()
            .unwrap();
        let alien_root = sub_stack("company-1", "other", &"a".repeat(64), true)
            .encode()
            .unwrap();
        let alien_tenant = sub_stack("company-2", "approve", &"a".repeat(64), true)
            .encode()
            .unwrap();
        assert!(advance_ok(
            &run_scope,
            &subdoc,
            "s",
            "out",
            Some("sub"),
            &[],
            &[],
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &subdoc,
            "sub",
            "done",
            Some("e"),
            &[],
            &[],
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &subdoc,
            "sub",
            &invoked,
            Some("e"),
            &[],
            &[],
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &subdoc,
            "sub",
            &wrong_pin,
            Some("e"),
            &[],
            &[],
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &subdoc,
            "sub",
            &alien_root,
            Some("e"),
            &[],
            &[],
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &subdoc,
            "sub",
            &alien_tenant,
            Some("e"),
            &[],
            &[],
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &subdoc,
            "sub",
            &done,
            None,
            &[],
            &[],
            1
        ));
        assert!(!advance_ok(
            &run_scope,
            &subdoc,
            "sub",
            &done,
            Some("s"),
            &[],
            &[],
            1
        ));
        assert!(advance_ok(
            &run_scope,
            &subdoc,
            "sub",
            &done,
            Some("e"),
            &[],
            &[],
            1
        ));
        let parsed = SubflowStack::parse(&done).unwrap();
        assert!(sub_root_ok(&parsed, &run_scope, 2));
        assert!(!sub_root_ok(&parsed, &run_scope, 3));
        assert!(sub_proof_ok(&run_scope, &subdoc, "sub", &done));
        assert!(!sub_proof_ok(&run_scope, &subdoc, "sub", &invoked));
        assert!(!sub_proof_ok(&run_scope, &subdoc, "s", &done));
    }

    #[test]
    fn branch_subflow_requires_completed_child_proof() {
        let mut sub = node("sub", NodeKind::Subflow);
        sub.config = Some(serde_json::json!({
            "workflowId": "w-child",
            "version": 1,
            "digest": "a".repeat(64),
        }));
        let mut split = node("sp", NodeKind::Split);
        split.config = Some(serde_json::json!({"join": "j"}));
        let parallel = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                split,
                sub,
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sp"),
                edge("e2", "sp", "sub"),
                edge("e3", "sp", "b"),
                edge("e4", "sub", "j"),
                edge("e5", "b", "j"),
                edge("e6", "j", "e"),
            ],
        )
        .unwrap();
        let run_scope = scope();
        let plain = vec![branch_step(1, "sub", "sub", "j")];
        assert!(!branch_complete(
            &parallel, &run_scope, "j", 0, "sub", &plain, 1
        ));
        let invoked = sub_stack("company-1", "approve", &"a".repeat(64), false)
            .encode()
            .unwrap();
        let mut pending = plain.clone();
        pending[0].output = Value::String(invoked);
        assert!(!branch_complete(
            &parallel, &run_scope, "j", 0, "sub", &pending, 1
        ));
        let done = sub_stack("company-1", "approve", &"a".repeat(64), true)
            .encode()
            .unwrap();
        let mut proven = plain;
        proven[0].output = Value::String(done);
        assert!(branch_complete(
            &parallel, &run_scope, "j", 0, "sub", &proven, 1
        ));
    }

    fn persisted_subflow_row(stack: &SubflowStack, operation: SubflowOperation) -> StoredStep {
        let encoded = stack.encode().unwrap();
        let kind = match operation {
            SubflowOperation::Invoke => "graphSubflowInvoke",
            SubflowOperation::Complete => "graphSubflowComplete",
        };
        StoredStep {
            seq: 1,
            step_key: stack.last_key().unwrap().to_owned(),
            node_id: format!("subflow-{}", stack.revision()),
            next_node: None,
            status: "completed".into(),
            output: serde_json::json!({
                "kind": kind,
                "ownerHash": hash_token(OWNER_TOKEN),
                "leaseFence": 1,
                "stackDigest": hash_token(&encoded),
                "stack": serde_json::from_str::<Value>(&encoded).unwrap(),
            }),
            lease_fence: 1,
        }
    }

    #[test]
    fn stored_run_accepts_persisted_subflow_rows_without_forging_parent_steps() {
        let output = output_of(&stepped());
        let load = |parent_steps: &[StoredStep], subflow_steps: &[StoredStep]| {
            run_from_successors(StoredRunArgs {
                scope: &scope(),
                version: 2,
                status: "running",
                start_node: Some("t"),
                cursor_node: Some("u"),
                cursor_seq: 2,
                output: &output,
                lease_token: Some(&hash_token(OWNER_TOKEN)),
                lease_fence: 1,
                lease_until: Some(200),
                created_at: 100,
                updated_at: 120,
                steps: parent_steps,
                subflow_steps,
                successors: &[],
            })
        };
        let invoked = sub_stack("company-1", "approve", &"a".repeat(64), false);
        let before = persisted_subflow_row(&invoked, SubflowOperation::Invoke);
        let parent = steps();
        let run = load(&parent, std::slice::from_ref(&before)).unwrap();
        assert_eq!(run.checkpoint.steps().len(), 1);
        assert_eq!(run.checkpoint.step_output("t"), Some("done"));
        assert!(!run.checkpoint.is_completed("subflow-1"));
        let completed = sub_stack("company-1", "approve", &"a".repeat(64), true);
        let after = persisted_subflow_row(&completed, SubflowOperation::Complete);
        assert!(load(&parent, std::slice::from_ref(&after)).is_ok());
        let mut forged_digest = before.clone();
        forged_digest.output["stackDigest"] = Value::String("0".repeat(64));
        let mut wrong_node = before.clone();
        wrong_node.node_id = "subflow-99".into();
        let alien_tenant_stack = sub_stack("company-2", "approve", &"a".repeat(64), false);
        let alien_tenant = persisted_subflow_row(&alien_tenant_stack, SubflowOperation::Invoke);
        let alien_root_stack = sub_stack("company-1", "other", &"a".repeat(64), false);
        let alien_root = persisted_subflow_row(&alien_root_stack, SubflowOperation::Invoke);
        let mut wrong_next = before.clone();
        wrong_next.next_node = Some("u".into());
        let mut wrong_fence = before.clone();
        wrong_fence.output["leaseFence"] = Value::from(2);
        let mut wrong_key = before.clone();
        wrong_key.step_key = "k-other".into();
        let mut gap = after.clone();
        gap.seq = 2;
        for (parent_steps, subflow_steps) in [
            (parent.clone(), vec![forged_digest]),
            (parent.clone(), vec![wrong_node]),
            (parent.clone(), vec![alien_tenant]),
            (parent.clone(), vec![alien_root]),
            (parent.clone(), vec![wrong_next]),
            (parent.clone(), vec![wrong_fence]),
            (parent.clone(), vec![wrong_key]),
            (parent.clone(), vec![gap]),
            (Vec::new(), vec![before]),
        ] {
            assert_eq!(
                code(load(&parent_steps, &subflow_steps)),
                "GRAPH_RUN_SOURCE_INVALID"
            );
        }
    }

    #[test]
    fn next_step_seq_counts_parent_steps_only() {
        assert_eq!(next_step_seq(&[]), Ok(1));
        let parent = steps().into_iter().next().unwrap();
        assert_eq!(next_step_seq(std::slice::from_ref(&parent)), Ok(2));
        let mut forged = parent;
        forged.seq = i64::MAX;
        assert_eq!(
            next_step_seq(&[forged]).unwrap_err().code,
            "GRAPH_RUN_INVALID"
        );
    }

    #[test]
    fn step_disposition_uses_parent_steps_only() {
        let state = running();
        let parent = steps();
        assert_eq!(
            step_disposition(&state, &parent, "t", "k-sub-invoke", "x", Some("u")),
            StepDisposition::New
        );
        assert_eq!(
            step_disposition(&state, &parent, "t", "k1", "x", Some("u")),
            StepDisposition::Conflict
        );
        assert_eq!(
            step_disposition(&state, &parent, "u", "k-new", "x", None),
            StepDisposition::New
        );
    }

    #[test]
    fn durable_completion_requires_exact_stack_caller_and_key() {
        let doc = sub_document();
        let run_scope = scope();
        let invoked = sub_stack("company-1", "approve", &"a".repeat(64), false);
        let completed = sub_stack("company-1", "approve", &"a".repeat(64), true);
        let output = completed.encode().unwrap();
        let invoke_row = persisted_subflow_row(&invoked, SubflowOperation::Invoke);
        let mut complete_row = persisted_subflow_row(&completed, SubflowOperation::Complete);
        complete_row.seq = 2;
        let rows = vec![invoke_row.clone(), complete_row.clone()];
        assert!(durable_completion_ok(
            &run_scope,
            &doc,
            "sub",
            "k-sub-complete",
            &output,
            &rows
        ));
        assert!(!durable_completion_ok(
            &run_scope, &doc, "sub", "k-other", &output, &rows
        ));
        assert!(!durable_completion_ok(
            &run_scope,
            &doc,
            "s",
            "k-sub-complete",
            &output,
            &rows
        ));
        assert!(!durable_completion_ok(
            &run_scope,
            &doc,
            "sub",
            "k-sub-complete",
            &output,
            std::slice::from_ref(&invoke_row)
        ));
        assert!(!durable_completion_ok(
            &run_scope,
            &doc,
            "sub",
            "k-sub-complete",
            &output,
            &[]
        ));
        let mut tampered = complete_row.clone();
        tampered.output["stackDigest"] = Value::String("0".repeat(64));
        assert!(!durable_completion_ok(
            &run_scope,
            &doc,
            "sub",
            "k-sub-complete",
            &output,
            &[invoke_row.clone(), tampered]
        ));
        let contract = SubflowContract::new(
            "w-child",
            1,
            &"a".repeat(64),
            "company-1",
            Privilege::Operator,
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        let invocation = SubflowInvocation {
            workflow_id: "w-child".into(),
            version: 1,
            digest: "a".repeat(64),
            tenant_id: "company-1".into(),
            privilege: Privilege::Operator,
            caller_node: "other".into(),
            input_bindings: Vec::new(),
            output_bindings: Vec::new(),
        };
        let root = SubflowStack::new(
            "company-1",
            "approve",
            2,
            &"0".repeat(64),
            Privilege::Administrator,
        )
        .unwrap();
        let alien = root
            .invoke(
                0,
                "k-sub-invoke",
                &contract,
                &invocation,
                &std::collections::BTreeMap::new(),
            )
            .unwrap();
        let alien_row = persisted_subflow_row(&alien, SubflowOperation::Invoke);
        assert!(!durable_completion_ok(
            &run_scope,
            &doc,
            "sub",
            "k-sub-complete",
            &output,
            &[alien_row, complete_row]
        ));
    }

    #[test]
    fn finish_denied_while_subflow_pending() {
        let doc = sub_document();
        let at_sub = CheckpointState::for_document(
            scope().domain_scope().unwrap(),
            "approve",
            2,
            &doc,
            "sub",
        )
        .unwrap();
        assert!(pending_subflow(&doc, &at_sub, &[]));
        let invoked = sub_stack("company-1", "approve", &"a".repeat(64), false);
        let invoke_row = persisted_subflow_row(&invoked, SubflowOperation::Invoke);
        assert!(pending_subflow(
            &doc,
            &at_sub,
            std::slice::from_ref(&invoke_row)
        ));
        let at_start =
            CheckpointState::for_document(scope().domain_scope().unwrap(), "approve", 2, &doc, "s")
                .unwrap();
        assert!(pending_subflow(
            &doc,
            &at_start,
            std::slice::from_ref(&invoke_row)
        ));
        let completed = sub_stack("company-1", "approve", &"a".repeat(64), true);
        let output = completed.encode().unwrap();
        let running_sub = at_sub.acquire_lease(0, at_sub.scope()).unwrap();
        let progressed = running_sub
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: running_sub.scope(),
                lease_generation: 1,
                node_id: "sub",
                key: "k-sub-complete",
                output: &output,
                next_node: Some("e"),
            })
            .unwrap();
        let mut complete_row = persisted_subflow_row(&completed, SubflowOperation::Complete);
        complete_row.seq = 2;
        assert!(!pending_subflow(
            &doc,
            &progressed,
            &[invoke_row, complete_row]
        ));
        assert!(pending_subflow(
            &doc,
            &at_start,
            &[persisted_subflow_row(
                &completed,
                SubflowOperation::Complete
            )]
        ));
        assert!(!pending_subflow(&document(), &waiting(), &[]));
    }

    #[test]
    fn store_constructs_as_default() {
        assert_eq!(PgGraphRunStore::new(), PgGraphRunStore);
    }
}

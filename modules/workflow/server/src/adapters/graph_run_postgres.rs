use super::graph_revision_postgres::PgGraphRevisionStore;
use crate::domain::default_workflow::MAX_VERSION;
use crate::domain::graph_checkpoint::{CheckpointScope, CheckpointState, StepReceipt};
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
const INSERT_STEP: &str = "INSERT INTO workflow_graph_run_steps(company_id,product,workflow,run_key,seq,step_key,node_id,next_node,status,output,lease_fence,created_at) \
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)";
const UPDATE_RUN: &str = "UPDATE workflow_graph_runs SET status=$5,cursor_node=$6,cursor_seq=$7,output=$8,lease_token=$9,lease_fence=$10,lease_until=$11,updated_at=$12 \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND version=$13 AND lease_fence=$14 AND cursor_seq=$15 AND updated_at<=$12 AND status NOT IN ('completed','failed','cancelled')";
const RUN_OUTPUT: &str = "SELECT output FROM workflow_graph_runs \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4";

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
            .any(|stored| stored.node_id == node_id || stored.step_key == step_key)
    {
        return StepDisposition::Conflict;
    }
    StepDisposition::New
}

fn without_token(mut run: GraphRun) -> GraphRun {
    run.lease_token = None;
    run
}

fn acquired(checkpoint: &CheckpointState) -> Result<CheckpointState, BusinessError> {
    checkpoint.acquire_lease(checkpoint.revision(), checkpoint.scope())
}

fn stepped(
    checkpoint: &CheckpointState,
    node_id: &str,
    step_key: &str,
    output: &str,
    next_node: Option<&str>,
) -> Result<CheckpointState, BusinessError> {
    let running = acquired(checkpoint)?;
    running.complete_step(
        running.revision(),
        running.scope(),
        running.lease_generation(),
        node_id,
        step_key,
        output,
        next_node,
    )
}

fn apply_finish(
    checkpoint: &CheckpointState,
    finish_key: &str,
) -> Result<CheckpointState, BusinessError> {
    let running = acquired(checkpoint)?;
    running.finish(
        running.revision(),
        running.scope(),
        running.lease_generation(),
        finish_key,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_from_stored(
    scope: &GraphRunScope,
    version: i64,
    status: &str,
    start_node: Option<&str>,
    cursor_node: Option<&str>,
    cursor_seq: i64,
    output: &Value,
    lease_token: Option<&str>,
    lease_fence: i64,
    lease_until: Option<i64>,
    created_at: i64,
    updated_at: i64,
    steps: &[StoredStep],
) -> Result<GraphRun, Error> {
    run_from_successors(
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
        &[],
    )
}

#[allow(clippy::too_many_arguments)]
fn run_from_successors(
    scope: &GraphRunScope,
    version: i64,
    status: &str,
    start_node: Option<&str>,
    cursor_node: Option<&str>,
    cursor_seq: i64,
    output: &Value,
    lease_token: Option<&str>,
    lease_fence: i64,
    lease_until: Option<i64>,
    created_at: i64,
    updated_at: i64,
    steps: &[StoredStep],
    successors: &[StoredSuccessor],
) -> Result<GraphRun, Error> {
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
    if !coherent || steps.len() != checkpoint.steps().len() {
        return Err(source_invalid().into());
    }
    let mut ordered: Vec<&StoredStep> = steps.iter().collect();
    ordered.sort_by_key(|stored| stored.seq);
    let mut previous_fence = 0_i64;
    let mut matched: Vec<&str> = Vec::with_capacity(ordered.len());
    for (index, stored) in ordered.iter().enumerate() {
        let seq = i64::try_from(index + 1).map_err(|_| source_invalid())?;
        let receipt = checkpoint
            .steps()
            .iter()
            .find(|step| step.node_id() == stored.node_id.as_str());
        let Some(receipt) = receipt else {
            return Err(source_invalid().into());
        };
        let next_valid = stored
            .next_node
            .as_deref()
            .is_none_or(|next| valid_id(next));
        let matches = stored.seq == seq
            && stored.step_key == receipt.key()
            && stored.status == "completed"
            && stored.output == Value::String(receipt.output().to_owned())
            && next_valid
            && !matched.contains(&stored.node_id.as_str())
            && stored.lease_fence >= previous_fence
            && stored.lease_fence >= 1
            && stored.lease_fence <= lease_fence;
        if !matches {
            return Err(source_invalid().into());
        }
        matched.push(stored.node_id.as_str());
        previous_fence = stored.lease_fence;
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
    if !checkpoint.is_finished() {
        if let Some(last) = ordered.last() {
            if last.next_node.as_deref() != checkpoint.current_node() {
                return Err(source_invalid().into());
            }
        }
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
    let run = run_from_successors(
        scope,
        version,
        &status,
        start_node.as_deref(),
        cursor_node.as_deref(),
        cursor_seq,
        &output,
        lease_token.as_deref(),
        lease_fence,
        lease_until,
        created_at,
        updated_at,
        steps,
        successors,
    )?;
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

fn steps_prefix(prefix: &[StepReceipt], steps: &[StepReceipt]) -> bool {
    prefix.len() <= steps.len()
        && prefix
            .iter()
            .zip(steps.iter())
            .all(|(expected, actual)| expected == actual)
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
    let mut previous_revision: Option<u64> = None;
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
            && previous_revision.is_none_or(|revision| revision < migrated.revision());
        if !coherent {
            return Err(source_invalid().into());
        }
        if let Some(previous) = successors
            .iter()
            .find(|candidate| candidate.to_version == link.from_version)
        {
            if !steps_prefix(previous.migrated.steps(), migrated.steps()) {
                return Err(source_invalid().into());
            }
        }
        previous_revision = Some(migrated.revision());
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
        && steps_prefix(head_migrated.steps(), checkpoint.steps());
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

async fn fetch_run(
    connection: &mut PgConnection,
    scope: &GraphRunScope,
    lock: bool,
) -> Result<Option<(GraphRun, Vec<StoredStep>, i64)>, Error> {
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
        let successors = fetch_successors(connection, scope).await?;
        let (run, stored_version) = run_from_row(scope, &row, &steps, &successors)?;
        return Ok(Some((run, steps, stored_version)));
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
    let migrations_json: Value = row.try_get("migrations_json")?;
    let successors = successors_from_json(&migrations_json)?;
    let (run, stored_version) = run_from_row(scope, &row, &steps, &successors)?;
    Ok(Some((run, steps, stored_version)))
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
        let Some((existing, _, _)) = fetch_run(connection, scope, true).await? else {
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
        Ok(fetched.map(|(run, _, _)| without_token(run)))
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
        let duration = lease_until.checked_sub(now);
        if !valid_token(owner_token)
            || now <= 0
            || !duration.is_some_and(|span| (1..=MAX_LEASE_MS).contains(&span))
        {
            return Err(invalid().into());
        }
        let before = db_now(connection).await?;
        if !valid_lease_window(lease_until, before) {
            return Err(invalid().into());
        }
        let Some((mut run, _, stored_version)) = fetch_run(connection, scope, true).await? else {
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
            now,
            run.lease_fence,
            run.cursor_seq,
        )
        .await?;
        run.status = "running".to_owned();
        run.cursor_node = state.current_node().map(str::to_owned);
        run.cursor_seq = seq;
        run.lease_token = Some(owner_token.to_owned());
        run.lease_fence = fence;
        run.lease_until = Some(lease_until);
        run.updated_at = now;
        run.checkpoint = state;
        run.validate()?;
        Ok(run)
    }

    pub async fn complete_step(
        &self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
        owner_token: &str,
        expected_revision: u64,
        node_id: &str,
        step_key: &str,
        output: &str,
        next_node: Option<&str>,
        now: i64,
    ) -> Result<GraphRun, Error> {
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
        if let Some(next) = next_node {
            if !valid_id(next) {
                return Err(invalid().into());
            }
        }
        let Some((mut run, stored_steps, stored_version)) =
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
        if run.status == "failed" || run.status == "cancelled" {
            return Err(terminated().into());
        }
        if run.checkpoint.is_finished() {
            return if disposition == StepDisposition::Replay {
                if expected_revision == run.checkpoint.revision() {
                    Ok(without_token(run))
                } else {
                    Err(revision_conflict().into())
                }
            } else {
                Err(terminated().into())
            };
        }
        require_owner(&run, owner_token, db_now(connection).await?)?;
        match disposition {
            StepDisposition::Replay => return Ok(without_token(run)),
            StepDisposition::Conflict => return Err(step_conflict().into()),
            StepDisposition::New => {}
        }
        if run.checkpoint.revision() != expected_revision {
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
        if run.checkpoint.current_node() != Some(node_id)
            || revision.document.node(node_id).is_none()
            || next_node.is_some_and(|next| revision.document.node(next).is_none())
        {
            return Err(invalid().into());
        }
        let state = stepped(&run.checkpoint, node_id, step_key, output, next_node)?;
        let lease_until = run.lease_until;
        let fence = seq_of(state.lease_generation())?;
        let acquired_seq = seq_of(state.revision() - 1)?;
        let running = acquired(&run.checkpoint)?;
        let acquired_output = encode(&running)?;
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
            now,
            run.lease_fence,
            run.cursor_seq,
        )
        .await?;
        let seq = seq_of(u64::try_from(run.checkpoint.steps().len()).map_err(|_| invalid())? + 1)?;
        sqlx::query(INSERT_STEP)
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
            .bind(now)
            .execute(&mut *connection)
            .await?;
        let final_seq = seq_of(state.revision())?;
        let final_output = encode(&state)?;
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
            now,
            fence,
            acquired_seq,
        )
        .await?;
        run.status = "running".to_owned();
        run.cursor_node = state.current_node().map(str::to_owned);
        run.cursor_seq = final_seq;
        run.lease_token = Some(owner_token.to_owned());
        run.lease_fence = fence;
        run.updated_at = now;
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
        let Some((mut run, _, stored_version)) = fetch_run(connection, scope, true).await? else {
            return Err(not_found().into());
        };
        if run.status == "failed" || run.status == "cancelled" {
            return Err(terminated().into());
        }
        if run.checkpoint.is_finished() {
            return if run.checkpoint.finish_key() == Some(finish_key) {
                if expected_revision == run.checkpoint.revision() {
                    Ok(without_token(run))
                } else {
                    Err(revision_conflict().into())
                }
            } else {
                Err(terminated().into())
            };
        }
        require_owner(&run, owner_token, db_now(connection).await?)?;
        if run.checkpoint.revision() != expected_revision {
            return Err(revision_conflict().into());
        }
        let state = apply_finish(&run.checkpoint, finish_key)?;
        let fence = seq_of(state.lease_generation())?;
        let seq = seq_of(state.revision())?;
        let output = encode(&state)?;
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
            now,
            run.lease_fence,
            run.cursor_seq,
        )
        .await?;
        run.status = "completed".to_owned();
        run.cursor_node = None;
        run.cursor_seq = seq;
        run.lease_token = None;
        run.lease_fence = fence;
        run.lease_until = None;
        run.updated_at = now;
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
        let Some((mut run, _, stored_version)) = fetch_run(connection, scope, true).await? else {
            return Err(not_found().into());
        };
        if run.checkpoint.is_finished() || terminal_status(&run.status) {
            return Err(terminated().into());
        }
        require_owner(&run, owner_token, db_now(connection).await?)?;
        let output: Value = sqlx::query_scalar(RUN_OUTPUT)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .fetch_one(&mut *connection)
            .await?;
        let status = if run.lease_fence == 0 {
            "pending"
        } else {
            "paused"
        };
        update_run(
            connection,
            scope,
            stored_version,
            status,
            run.cursor_node.as_deref(),
            run.cursor_seq,
            &output,
            None,
            run.lease_fence,
            None,
            now,
            run.lease_fence,
            run.cursor_seq,
        )
        .await?;
        run.status = status.to_owned();
        run.lease_token = None;
        run.lease_until = None;
        run.updated_at = now;
        run.validate()?;
        Ok(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_document::{EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind};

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
            .complete_step(1, state.scope(), 1, "t", "k1", "done", Some("u"))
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
        run_from_stored(
            &scope(),
            2,
            "running",
            Some("t"),
            Some("u"),
            2,
            &output_of(&stepped()),
            Some(&hash_token(OWNER_TOKEN)),
            1,
            Some(200),
            100,
            120,
            &steps(),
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
        let run = run_from_stored(
            &scope(),
            2,
            "pending",
            Some("t"),
            None,
            0,
            &output_of(&waiting()),
            None,
            0,
            None,
            100,
            100,
            &[],
        )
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
            code(run_from_stored(
                &foreign,
                2,
                "running",
                Some("t"),
                Some("u"),
                2,
                &output,
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &steps(),
            )),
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
                code(run_from_stored(
                    &scope(),
                    version,
                    "running",
                    Some("t"),
                    cursor_node,
                    cursor_seq,
                    &output,
                    Some(&hash_token(OWNER_TOKEN)),
                    lease_fence,
                    Some(200),
                    100,
                    120,
                    &steps(),
                )),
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
                code(run_from_stored(
                    &scope(),
                    2,
                    "running",
                    Some("t"),
                    Some("u"),
                    2,
                    &output,
                    Some(&hash_token(OWNER_TOKEN)),
                    1,
                    Some(200),
                    100,
                    120,
                    &stored_steps,
                )),
                "GRAPH_RUN_SOURCE_INVALID"
            );
        }
    }

    #[test]
    fn stored_finished_run_requires_completed_status() {
        let parsed = CheckpointState::parse(&stepped().encode().unwrap()).unwrap();
        let done = apply_finish(&parsed, "finish-1").unwrap();
        assert!(done.is_finished());
        assert_eq!(done.revision(), 4);
        assert_eq!(done.lease_generation(), 2);
        assert_eq!(
            code(run_from_stored(
                &scope(),
                2,
                "running",
                Some("t"),
                None,
                4,
                &output_of(&done),
                None,
                2,
                None,
                100,
                120,
                &steps(),
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let run = run_from_stored(
            &scope(),
            2,
            "completed",
            Some("t"),
            None,
            4,
            &output_of(&done),
            None,
            2,
            None,
            100,
            120,
            &steps(),
        )
        .unwrap();
        assert!(run.checkpoint.is_finished());
        assert_eq!(run.checkpoint.finish_key(), Some("finish-1"));
        assert_eq!(run.cursor_node, None);
    }

    #[test]
    fn stored_run_rejects_status_lease_mismatch() {
        let output = output_of(&stepped());
        assert_eq!(
            code(run_from_stored(
                &scope(),
                2,
                "running",
                Some("t"),
                Some("u"),
                2,
                &output,
                None,
                1,
                None,
                100,
                120,
                &steps(),
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        assert_eq!(
            code(run_from_stored(
                &scope(),
                2,
                "pending",
                Some("t"),
                Some("u"),
                2,
                &output,
                None,
                1,
                None,
                100,
                120,
                &steps(),
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        assert_eq!(
            code(run_from_stored(
                &scope(),
                2,
                "paused",
                Some("t"),
                Some("u"),
                2,
                &output,
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &steps(),
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let paused = run_from_stored(
            &scope(),
            2,
            "paused",
            Some("t"),
            Some("u"),
            2,
            &output,
            None,
            1,
            None,
            100,
            120,
            &steps(),
        )
        .unwrap();
        assert_eq!(paused.status, "paused");
        assert_eq!(paused.lease_token, None);
        let parsed = CheckpointState::parse(&stepped().encode().unwrap()).unwrap();
        let done = apply_finish(&parsed, "finish-1").unwrap();
        assert_eq!(
            code(run_from_stored(
                &scope(),
                2,
                "completed",
                Some("t"),
                None,
                seq_of(done.revision()).unwrap(),
                &output_of(&done),
                Some(&hash_token(OWNER_TOKEN)),
                seq_of(done.lease_generation()).unwrap(),
                Some(200),
                100,
                120,
                &steps(),
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
    }

    #[test]
    fn stored_run_proves_start_from_cursor_or_finished_checkpoint() {
        let acquired_state = acquired(&waiting()).unwrap();
        assert_eq!(acquired_state.revision(), 1);
        assert_eq!(
            code(run_from_stored(
                &scope(),
                2,
                "running",
                Some("s"),
                Some("t"),
                1,
                &output_of(&acquired_state),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &[],
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let run = run_from_stored(
            &scope(),
            2,
            "running",
            Some("t"),
            Some("t"),
            1,
            &output_of(&acquired_state),
            Some(&hash_token(OWNER_TOKEN)),
            1,
            Some(200),
            100,
            120,
            &[],
        )
        .unwrap();
        assert_eq!(run.start_node, "t");
        let done = apply_finish(&waiting(), "finish-1").unwrap();
        let run = run_from_stored(
            &scope(),
            2,
            "completed",
            Some("t"),
            None,
            seq_of(done.revision()).unwrap(),
            &output_of(&done),
            None,
            seq_of(done.lease_generation()).unwrap(),
            None,
            100,
            120,
            &[],
        )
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
            .complete_step(1, running.scope(), 1, "s", "k1", "out-s", Some("u"))
            .unwrap();
        let after_u = after_s
            .complete_step(2, after_s.scope(), 1, "u", "k2", "out-u", Some("t"))
            .unwrap();
        let done = after_u
            .complete_step(3, after_u.scope(), 1, "t", "k3", "out-t", Some("e"))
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
        let run = run_from_stored(
            &scope(),
            2,
            "running",
            Some("s"),
            Some("e"),
            4,
            &output_of(&done),
            Some(&hash_token(OWNER_TOKEN)),
            1,
            Some(200),
            100,
            120,
            &stored_steps,
        )
        .unwrap();
        assert_eq!(run.start_node, "s");
        assert_eq!(run.checkpoint.step_output("s"), Some("out-s"));
        assert_eq!(run.checkpoint.step_output("u"), Some("out-u"));
        assert_eq!(run.checkpoint.step_output("t"), Some("out-t"));
        let mut wrong_chain = stored_steps.clone();
        wrong_chain[0].next_node = Some("t".into());
        assert_eq!(
            code(run_from_stored(
                &scope(),
                2,
                "running",
                Some("s"),
                Some("e"),
                4,
                &output_of(&done),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &wrong_chain,
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        assert_eq!(
            code(run_from_stored(
                &scope(),
                2,
                "running",
                Some("u"),
                Some("e"),
                4,
                &output_of(&done),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &stored_steps,
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let mut wrong_next = stored_steps;
        wrong_next[2].next_node = Some("u".into());
        assert_eq!(
            code(run_from_stored(
                &scope(),
                2,
                "running",
                Some("s"),
                Some("e"),
                4,
                &output_of(&done),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &wrong_next,
            )),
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
    fn same_start_requires_pinned_revision_and_provable_start_node() {
        let pristine = run_from_stored(
            &scope(),
            2,
            "pending",
            Some("t"),
            None,
            0,
            &output_of(&waiting()),
            None,
            0,
            None,
            100,
            100,
            &[],
        )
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
    fn lease_guard_rejects_terminal_before_stale_recovery() {
        let parsed = CheckpointState::parse(&stepped().encode().unwrap()).unwrap();
        let done = apply_finish(&parsed, "finish-1").unwrap();
        let completed = run_from_stored(
            &scope(),
            2,
            "completed",
            Some("t"),
            None,
            seq_of(done.revision()).unwrap(),
            &output_of(&done),
            None,
            seq_of(done.lease_generation()).unwrap(),
            None,
            100,
            120,
            &steps(),
        )
        .unwrap();
        for db_now in [0, 150, 10_000] {
            assert_eq!(
                business(lease_guard(&completed, db_now).unwrap_err()).code,
                "GRAPH_RUN_TERMINATED"
            );
        }
        for status in ["failed", "cancelled"] {
            let run = run_from_stored(
                &scope(),
                2,
                status,
                Some("t"),
                Some("u"),
                2,
                &output_of(&stepped()),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &steps(),
            )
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
        assert!(UPDATE_RUN.contains("updated_at<=$12"), "{UPDATE_RUN}");
        assert!(
            RUN_OUTPUT.contains(
                "WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4"
            ),
            "{RUN_OUTPUT}"
        );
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

    #[test]
    fn successor_run_loads_at_effective_version() {
        let migrated = repinned(&stepped(), 3, 3);
        let links = vec![successor(2, 3, migrated)];
        let run = run_from_successors(
            &scope(),
            2,
            "running",
            Some("t"),
            Some("u"),
            3,
            &output_of(&repinned(&stepped(), 3, 3)),
            Some(&hash_token(OWNER_TOKEN)),
            1,
            Some(200),
            100,
            120,
            &steps(),
            &links,
        )
        .unwrap();
        assert_eq!(run.version, 3);
        assert_eq!(run.checkpoint.pin().graph_revision(), 3);
        assert_eq!(run.cursor_seq, 3);
        assert_eq!(run.validate(), Ok(()));
    }

    #[test]
    fn successor_run_loads_migrated_pending_at_revision_one() {
        let migrated = repinned(&waiting(), 3, 1);
        let links = vec![successor(2, 3, migrated.clone())];
        let run = run_from_successors(
            &scope(),
            2,
            "pending",
            Some("t"),
            Some("t"),
            1,
            &output_of(&migrated),
            None,
            0,
            None,
            100,
            120,
            &[],
            &links,
        )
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
            code(run_from_successors(
                &scope(),
                2,
                "running",
                Some("t"),
                Some("u"),
                2,
                &output_of(&stepped()),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &steps(),
                &links,
            )),
            "GRAPH_RUN_STALE_VERSION"
        );
        let chained = vec![
            successor(2, 3, repinned(&stepped(), 3, 3)),
            successor(3, 4, repinned(&stepped(), 4, 4)),
        ];
        assert_eq!(
            code(run_from_successors(
                &scope(),
                2,
                "running",
                Some("t"),
                Some("u"),
                3,
                &output_of(&head),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &steps(),
                &chained,
            )),
            "GRAPH_RUN_STALE_VERSION"
        );
    }

    #[test]
    fn successor_chain_rejects_gaps_cycles_and_audit_tamper() {
        let migrated = repinned(&stepped(), 3, 3);
        let gap = vec![successor(3, 4, repinned(&stepped(), 4, 4))];
        assert_eq!(
            code(run_from_successors(
                &scope(),
                2,
                "running",
                Some("t"),
                Some("u"),
                4,
                &output_of(&repinned(&stepped(), 4, 4)),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &steps(),
                &gap,
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let cycle = vec![successor(2, 2, waiting())];
        assert_eq!(
            code(run_from_successors(
                &scope(),
                2,
                "running",
                Some("t"),
                Some("u"),
                2,
                &output_of(&stepped()),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &steps(),
                &cycle,
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let wrong_pin = vec![successor(2, 3, waiting())];
        assert_eq!(
            code(run_from_successors(
                &scope(),
                2,
                "running",
                Some("t"),
                Some("u"),
                3,
                &output_of(&migrated),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &steps(),
                &wrong_pin,
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        let links = vec![successor(2, 3, migrated)];
        assert_eq!(
            code(run_from_successors(
                &scope(),
                2,
                "running",
                Some("t"),
                Some("t"),
                1,
                &output_of(&repinned(&waiting(), 3, 1)),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &[],
                &links,
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
        assert_eq!(
            code(run_from_successors(
                &scope(),
                2,
                "running",
                Some("t"),
                Some("u"),
                3,
                &output_of(&repinned(&stepped(), 4, 3)),
                Some(&hash_token(OWNER_TOKEN)),
                1,
                Some(200),
                100,
                120,
                &steps(),
                &links,
            )),
            "GRAPH_RUN_SOURCE_INVALID"
        );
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

    #[test]
    fn store_constructs_as_default() {
        assert_eq!(PgGraphRunStore::new(), PgGraphRunStore::default());
    }
}

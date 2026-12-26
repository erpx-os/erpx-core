use crate::domain::graph_checkpoint::CheckpointState;
use crate::domain::graph_document::GraphDocument;
use crate::domain::graph_subflow::{
    SubflowContract, SubflowInvocation, SubflowOperation, SubflowStack, ValueKind,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;

const RUN_FOR_UPDATE: &str = "SELECT version,status,output,lease_token,lease_fence,lease_until \
 FROM workflow_graph_runs WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 FOR UPDATE";
const CHILD_REVISION_FOR_SHARE: &str = "SELECT version,graph_doc::text AS graph_doc FROM workflow_graph_revisions \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND version=$4 FOR SHARE";
const STEP_BY_KEY: &str = "SELECT output,lease_fence FROM workflow_graph_subflow_steps \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND step_key=$5";
const STEP_MAX_SEQ: &str = "SELECT COALESCE(MAX(seq),0) FROM workflow_graph_subflow_steps \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4";
const LATEST_STEP: &str = "SELECT step_key,output,lease_fence FROM workflow_graph_subflow_steps \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 \
 AND output->>'kind' IN ('graphSubflowInvoke','graphSubflowComplete') ORDER BY seq DESC LIMIT 1";
const INVOKE_STEPS: &str = "SELECT output,lease_fence FROM workflow_graph_subflow_steps \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 \
 AND output->>'kind'='graphSubflowInvoke' ORDER BY seq DESC";
const INSERT_STEP: &str = "INSERT INTO workflow_graph_subflow_steps(company_id,product,workflow,run_key,seq,step_key,node_id,next_node,status,output,lease_fence,created_at) \
 VALUES($1,$2,$3,$4,$5,$6,$7,NULL,'completed',$8,$9,$10)";
const MAX_SEQ: i64 = 9_007_199_254_740_991;
const MAX_TEXT_CHARS: usize = 1024;
const MAX_JSON_DEPTH: usize = 4;
const MAX_JSON_NODES: usize = 128;
const MAX_JSON_TEXT_CHARS: usize = 1024;
const MAX_JSON_KEY_CHARS: usize = 128;
const SCRIPT_KEYS: [&str; 4] = ["script", "expression", "eval", "code"];

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_INVALID",
        "A scoped graph subflow transition with a valid stack, key, contract, and lease is required.",
    )
}

fn run_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_SUBFLOW_RUN_NOT_FOUND",
        "The graph run does not exist in this scope.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_RUN_TERMINATED",
        "The graph run has already finished and cannot accept a subflow transition.",
    )
}

fn lease_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_SUBFLOW_LEASE_STALE",
        "The caller does not hold the current graph run lease.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_SUBFLOW_REVISION_CONFLICT",
        "Reload the subflow stack and retry the transition.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_SUBFLOW_SOURCE_INVALID",
        "The stored graph subflow stack is invalid.",
    )
}

fn state_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_STATE_INVALID",
        "Provide a valid persisted subflow stack.",
    )
}

fn pin_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_PIN_MISMATCH",
        "Provide the exact pinned workflow id, version, and digest of the subflow.",
    )
}

fn privilege_increase() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_PRIVILEGE_INCREASE",
        "A subflow cannot run with more privilege than its caller or its contract allows.",
    )
}

fn tenant_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_TENANT_MISMATCH",
        "Provide a subflow whose tenant matches the calling stack tenant.",
    )
}

fn invalid_output() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_OUTPUT_INVALID",
        "Provide subflow outputs that match the pinned output contract.",
    )
}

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

fn active_status(status: &str) -> bool {
    matches!(status, "pending" | "running" | "paused")
}

async fn db_now(connection: &mut PgConnection) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(&mut *connection)
        .await
        .map_err(Error::from)
}

fn require_transaction(connection: &PgConnection) -> Result<(), Error> {
    if connection.is_in_transaction() {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "GRAPH_SUBFLOW_TRANSACTION_REQUIRED",
            "A caller transaction is required.",
        )
        .into())
    }
}

fn check_json_value(value: &Value, depth: usize, budget: &mut usize) -> bool {
    if depth > MAX_JSON_DEPTH || *budget == 0 {
        return false;
    }
    *budget -= 1;
    match value {
        Value::Null | Value::Bool(_) => true,
        Value::Number(number) => number.as_f64().is_some_and(|v| v.is_finite()),
        Value::String(text) => text.chars().count() <= MAX_JSON_TEXT_CHARS && !text.contains('\0'),
        Value::Array(items) => items
            .iter()
            .all(|item| check_json_value(item, depth + 1, budget)),
        Value::Object(fields) => fields.iter().all(|(key, item)| {
            !key.is_empty()
                && key.chars().count() <= MAX_JSON_KEY_CHARS
                && !SCRIPT_KEYS
                    .iter()
                    .any(|blocked| key.trim().eq_ignore_ascii_case(blocked))
                && check_json_value(item, depth + 1, budget)
        }),
    }
}

fn typed_local(value: &Value, kind: ValueKind) -> bool {
    match kind {
        ValueKind::Text => value.as_str().is_some_and(|text| {
            text.chars().count() <= MAX_TEXT_CHARS && !text.chars().any(char::is_control)
        }),
        ValueKind::Integer => value
            .as_number()
            .is_some_and(|number| number.as_i64().is_some() || number.as_u64().is_some()),
        ValueKind::Number => value
            .as_number()
            .is_some_and(|number| number.as_f64().is_some_and(|v| v.is_finite())),
        ValueKind::Boolean => value.is_boolean(),
        ValueKind::Json => {
            let mut budget = MAX_JSON_NODES;
            check_json_value(value, 0, &mut budget)
        }
    }
}

fn sort_value(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(sort_value),
        Value::Object(fields) => {
            let mut pairs: Vec<(String, Value)> =
                std::mem::replace(fields, Map::new()).into_iter().collect();
            pairs.iter_mut().for_each(|(_, item)| sort_value(item));
            pairs.sort_by(|left, right| left.0.cmp(&right.0));
            for (key, item) in pairs {
                fields.insert(key, item);
            }
        }
        _ => {}
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphSubflowScope {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
}

impl GraphSubflowScope {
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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphSubflowTransition {
    Applied,
    Replayed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgGraphSubflowStore;

pub struct SubflowCompleteArgs<'a> {
    pub scope: &'a GraphSubflowScope,
    pub owner_token: &'a str,
    pub root_contract: &'a SubflowContract,
    pub encoded_stack: &'a str,
    pub key: &'a str,
    pub contract: &'a SubflowContract,
    pub outputs: &'a BTreeMap<String, Value>,
}

impl PgGraphSubflowStore {
    pub const fn new() -> Self {
        Self
    }

    pub fn pin_digest(text: &str) -> Result<String, BusinessError> {
        let mut document = GraphDocument::parse(text)?;
        for node in &mut document.nodes {
            if let Some(config) = &mut node.config {
                sort_value(config);
            }
        }
        for edge in &mut document.edges {
            if let Some(config) = &mut edge.config {
                sort_value(config);
            }
        }
        let encoded = document.encode()?;
        Ok(hash_token(&encoded))
    }
}

#[derive(Clone, PartialEq)]
struct StoredRun {
    version: i64,
    status: String,
    output: Value,
    lease_token: Option<String>,
    lease_fence: i64,
    lease_until: Option<i64>,
}

impl std::fmt::Debug for StoredRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredRun")
            .field("version", &self.version)
            .field("status", &self.status)
            .field("output", &"<redacted>")
            .field(
                "lease_token",
                &self.lease_token.as_ref().map(|_| "<redacted>"),
            )
            .field("lease_fence", &self.lease_fence)
            .field("lease_until", &self.lease_until)
            .finish()
    }
}

fn require_owner(run: &StoredRun, owner_token: &str, now: i64) -> Result<(), Error> {
    let held = run.lease_until.is_some_and(|until| until > now);
    if held && run.lease_token.as_deref() == Some(hash_token(owner_token).as_str()) {
        Ok(())
    } else {
        Err(lease_stale().into())
    }
}

fn checkpoint_of(run: &StoredRun, scope: &GraphSubflowScope) -> Result<CheckpointState, Error> {
    let checkpoint =
        CheckpointState::parse(&run.output.to_string()).map_err(|_| source_invalid())?;
    let coherent = checkpoint.scope().tenant_id() == scope.company.as_str()
        && checkpoint.scope().run_id() == scope.run_key
        && checkpoint.pin().graph_id() == scope.workflow
        && i64::try_from(checkpoint.pin().graph_revision()).ok() == Some(run.version)
        && i64::try_from(checkpoint.lease_generation()).ok() == Some(run.lease_fence);
    if !coherent {
        return Err(source_invalid().into());
    }
    Ok(checkpoint)
}

fn stack_coherent(
    stack: &SubflowStack,
    scope: &GraphSubflowScope,
    run_version: i64,
) -> Result<(), Error> {
    if stack.tenant_id() != scope.company.as_str() {
        return Err(tenant_mismatch().into());
    }
    let root = stack.frames().first().ok_or_else(source_invalid)?;
    let version_ok = i64::from(root.version()) == run_version;
    if root.workflow_id() != scope.workflow || !version_ok {
        return Err(source_invalid().into());
    }
    let mut parent = None;
    for frame in stack.frames() {
        if parent.is_some_and(|prior| frame.privilege() > prior) {
            return Err(source_invalid().into());
        }
        parent = Some(frame.privilege());
    }
    Ok(())
}

fn require_active_owner(
    run: &StoredRun,
    scope: &GraphSubflowScope,
    owner_token: &str,
    now: i64,
) -> Result<CheckpointState, Error> {
    if terminal_status(&run.status) {
        return Err(terminated().into());
    }
    let parsed = CheckpointState::parse(&run.output.to_string()).map_err(|_| source_invalid())?;
    if parsed.is_finished() {
        return Err(terminated().into());
    }
    if !active_status(&run.status) {
        return Err(source_invalid().into());
    }
    require_owner(run, owner_token, now)?;
    let checkpoint = checkpoint_of(run, scope)?;
    if run.output.get("status").and_then(Value::as_str) != Some("running") {
        return Err(source_invalid().into());
    }
    Ok(checkpoint)
}

fn guard_parent(
    run: &StoredRun,
    stack: &SubflowStack,
    scope: &GraphSubflowScope,
    owner_token: &str,
    now: i64,
) -> Result<CheckpointState, Error> {
    let checkpoint = require_active_owner(run, scope, owner_token, now)?;
    stack_coherent(stack, scope, run.version)?;
    Ok(checkpoint)
}

fn require_replay_parent(
    checkpoint: &CheckpointState,
    stack: &SubflowStack,
) -> Result<(), Error> {
    let caller = stack.top().and_then(|frame| frame.caller_node());
    if checkpoint.current_node() == caller {
        Ok(())
    } else {
        Err(invalid().into())
    }
}

fn require_parent_node(checkpoint: &CheckpointState, caller: &str) -> Result<(), Error> {
    if checkpoint.current_node() == Some(caller) {
        Ok(())
    } else {
        Err(invalid().into())
    }
}

fn require_persisted_caller(
    checkpoint: &CheckpointState,
    caller: Option<&str>,
) -> Result<(), Error> {
    let Some(caller) = caller else {
        return Err(conflict().into());
    };
    require_parent_node(checkpoint, caller)
}

fn invoke_caller(invoke: &SubflowStack, done: &SubflowStack) -> Option<String> {
    let popped = done.last_frame()?;
    let top = invoke.top()?;
    if invoke.depth() < 2 || &invoke.frames()[..invoke.depth() - 1] != done.frames() {
        return None;
    }
    let same = top.workflow_id() == popped.workflow_id()
        && top.version() == popped.version()
        && top.digest() == popped.digest()
        && top.tenant_id() == popped.tenant_id()
        && Some(top.privilege()) == popped.privilege()
        && top.output_bindings() == popped.output_bindings()
        && top.output_kinds() == popped.output_kinds();
    if same {
        top.caller_node().map(str::to_owned)
    } else {
        None
    }
}

fn has_exact_invoke(stacks: &[SubflowStack], resumed: &SubflowStack) -> bool {
    stacks.iter().any(|stack| stack == resumed)
}

fn bound_child_pin(step: &PersistedStep) -> Option<(String, u32, String)> {
    if step.operation == SubflowOperation::Complete {
        let popped = step.stack.last_frame()?;
        Some((
            popped.workflow_id().to_owned(),
            popped.version(),
            popped.digest().to_owned(),
        ))
    } else {
        let top = step.stack.top()?;
        Some((
            top.workflow_id().to_owned(),
            top.version(),
            top.digest().to_owned(),
        ))
    }
}

fn require_persisted_pin_bound(
    step: &PersistedStep,
    contract: &SubflowContract,
) -> Result<(), Error> {
    let Some((workflow, version, digest)) = bound_child_pin(step) else {
        return Err(pin_mismatch().into());
    };
    let bound = workflow == contract.workflow_id()
        && version == contract.version()
        && digest == contract.digest();
    if bound {
        Ok(())
    } else {
        Err(pin_mismatch().into())
    }
}

fn require_complete_pin_bound(
    existing: Option<&PersistedStep>,
    latest: Option<&PersistedStep>,
    contract: &SubflowContract,
) -> Result<(), Error> {
    if let Some(step) = existing.or(latest) {
        require_persisted_pin_bound(step, contract)
    } else {
        Ok(())
    }
}

fn require_replay_latest(latest: Option<&str>, key: &str) -> Result<(), Error> {
    if latest == Some(key) {
        Ok(())
    } else {
        Err(conflict().into())
    }
}

fn require_latest_lineage(
    latest: Option<&PersistedStep>,
    resumed: &SubflowStack,
    next: &SubflowStack,
    lease_fence: i64,
) -> Result<(), Error> {
    let Some(step) = latest else {
        return Ok(());
    };
    require_resumable_step_fence(step.lease_fence, lease_fence)?;
    if step.stack == *resumed || (step.stack == *next && step.lease_fence == lease_fence) {
        Ok(())
    } else {
        Err(conflict().into())
    }
}

fn require_resumable_step_fence(step_fence: i64, current_fence: i64) -> Result<(), Error> {
    if step_fence >= 1 && step_fence <= current_fence {
        Ok(())
    } else {
        Err(source_invalid().into())
    }
}

fn pinned_contract_version(contract: &SubflowContract) -> Result<i64, BusinessError> {
    if contract.version() == 0 {
        return Err(pin_mismatch());
    }
    Ok(i64::from(contract.version()))
}

fn trusted_digest(text: &str) -> Option<String> {
    PgGraphSubflowStore::pin_digest(text).ok()
}

fn frame_digest_bound(reported: &str, stored: Option<&str>) -> bool {
    stored.and_then(trusted_digest).as_deref() == Some(reported)
}

fn stored_contract_matches(
    scope: &GraphSubflowScope,
    contract: &SubflowContract,
    stored: Option<(i64, String)>,
) -> Result<(), BusinessError> {
    if contract.tenant_id() != scope.company.as_str() {
        return Err(tenant_mismatch());
    }
    let Some((version, graph_doc)) = stored else {
        return Err(pin_mismatch());
    };
    if version == pinned_contract_version(contract)?
        && trusted_digest(&graph_doc).as_deref() == Some(contract.digest())
    {
        Ok(())
    } else {
        Err(pin_mismatch())
    }
}

async fn fetch_stored_revision(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
    workflow: &str,
    version: i64,
) -> Result<Option<(i64, String)>, Error> {
    let row = sqlx::query(CHILD_REVISION_FOR_SHARE)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(workflow)
        .bind(version)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(Some((
            row.try_get::<i64, _>("version")?,
            row.try_get::<String, _>("graph_doc")?,
        ))),
        None => Ok(None),
    }
}

async fn require_pinned_contract(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
    contract: &SubflowContract,
) -> Result<(), Error> {
    if contract.version() == 0 {
        return Err(pin_mismatch().into());
    }
    let stored = fetch_stored_revision(
        &mut *connection,
        scope,
        contract.workflow_id(),
        i64::from(contract.version()),
    )
    .await?;
    stored_contract_matches(scope, contract, stored)?;
    Ok(())
}

async fn require_frame_digests(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
    stack: &SubflowStack,
) -> Result<(), Error> {
    for frame in stack.frames() {
        let stored = fetch_stored_revision(
            &mut *connection,
            scope,
            frame.workflow_id(),
            i64::from(frame.version()),
        )
        .await?;
        let text = stored.as_ref().map(|(_, text)| text.as_str());
        if !frame_digest_bound(frame.digest(), text) {
            return Err(source_invalid().into());
        }
    }
    if let Some(popped) = stack.last_frame() {
        let stored = fetch_stored_revision(
            &mut *connection,
            scope,
            popped.workflow_id(),
            i64::from(popped.version()),
        )
        .await?;
        let text = stored.as_ref().map(|(_, text)| text.as_str());
        if !frame_digest_bound(popped.digest(), text) {
            return Err(source_invalid().into());
        }
    }
    Ok(())
}

fn require_root_privilege_bound(
    stack: &SubflowStack,
    root_contract: &SubflowContract,
    scope: &GraphSubflowScope,
) -> Result<(), BusinessError> {
    if root_contract.tenant_id() != scope.company.as_str()
        || root_contract.tenant_id() != stack.tenant_id()
    {
        return Err(tenant_mismatch());
    }
    let root = stack.frames().first().ok_or_else(source_invalid)?;
    if root.workflow_id() != root_contract.workflow_id()
        || root.workflow_id() != scope.workflow
        || root.version() != root_contract.version()
        || root.digest() != root_contract.digest()
    {
        return Err(pin_mismatch());
    }
    if root.tenant_id() != root_contract.tenant_id() {
        return Err(tenant_mismatch());
    }
    if root.privilege() > root_contract.max_privilege() {
        return Err(privilege_increase());
    }
    Ok(())
}

async fn require_trusted_root(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
    stack: &SubflowStack,
    root_contract: &SubflowContract,
) -> Result<(), Error> {
    require_root_privilege_bound(stack, root_contract, scope)?;
    require_pinned_contract(connection, scope, root_contract).await?;
    Ok(())
}

async fn fetch_run_for_update(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
) -> Result<StoredRun, Error> {
    let row = sqlx::query(RUN_FOR_UPDATE)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(run_not_found().into());
    };
    Ok(StoredRun {
        version: row.try_get("version")?,
        status: row.try_get("status")?,
        output: row.try_get("output")?,
        lease_token: row.try_get("lease_token")?,
        lease_fence: row.try_get("lease_fence")?,
        lease_until: row.try_get("lease_until")?,
    })
}

async fn require_write_active(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
    owner_token: &str,
    stack: &SubflowStack,
    lease_fence: i64,
) -> Result<(i64, i64), Error> {
    let run = fetch_run_for_update(connection, scope).await?;
    let now = db_now(connection).await?;
    guard_parent(&run, stack, scope, owner_token, now)?;
    if run.lease_fence != lease_fence {
        return Err(lease_stale().into());
    }
    Ok((run.lease_fence, now))
}

fn revalidate_invoke_replay(
    stack: &SubflowStack,
    contract: &SubflowContract,
    invocation: &SubflowInvocation,
    values: &BTreeMap<String, Value>,
) -> Result<(), BusinessError> {
    if stack.depth() < 2 {
        return Err(state_invalid());
    }
    let top = &stack.frames()[stack.depth() - 1];
    if contract.workflow_id() != top.workflow_id()
        || contract.version() != top.version()
        || contract.digest() != top.digest()
        || invocation.workflow_id != top.workflow_id()
        || invocation.version != top.version()
        || invocation.digest != top.digest()
    {
        return Err(pin_mismatch());
    }
    if contract.tenant_id() != stack.tenant_id()
        || invocation.tenant_id != stack.tenant_id()
        || top.tenant_id() != stack.tenant_id()
    {
        return Err(tenant_mismatch());
    }
    if top.privilege() > contract.max_privilege() {
        return Err(privilege_increase());
    }
    let below = &stack.frames()[stack.depth() - 2];
    let probe = SubflowStack::new(
        stack.tenant_id(),
        below.workflow_id(),
        below.version(),
        below.digest(),
        below.privilege(),
    )?;
    let key = stack.last_key().ok_or_else(state_invalid)?;
    let next = probe.invoke(0, key, contract, invocation, values)?;
    let probe_top = next.top().ok_or_else(state_invalid)?;
    let same = probe_top.workflow_id() == top.workflow_id()
        && probe_top.version() == top.version()
        && probe_top.digest() == top.digest()
        && probe_top.tenant_id() == top.tenant_id()
        && probe_top.privilege() == top.privilege()
        && probe_top.caller_node() == top.caller_node()
        && probe_top.output_kinds() == top.output_kinds()
        && probe_top.inputs() == top.inputs()
        && probe_top.output_bindings() == top.output_bindings();
    if !same {
        return Err(conflict());
    }
    Ok(())
}

fn revalidate_complete_replay(
    stack: &SubflowStack,
    contract: &SubflowContract,
    outputs: &BTreeMap<String, Value>,
) -> Result<BTreeMap<String, Value>, BusinessError> {
    if contract.tenant_id() != stack.tenant_id() {
        return Err(tenant_mismatch());
    }
    if stack
        .frames()
        .iter()
        .any(|frame| frame.workflow_id() == contract.workflow_id())
    {
        return Err(pin_mismatch());
    }
    let popped = stack.last_frame().ok_or_else(state_invalid)?;
    if contract.workflow_id() != popped.workflow_id()
        || contract.version() != popped.version()
        || contract.digest() != popped.digest()
    {
        return Err(pin_mismatch());
    }
    if popped.tenant_id() != stack.tenant_id() || contract.tenant_id() != popped.tenant_id() {
        return Err(tenant_mismatch());
    }
    let privilege = popped.privilege().ok_or_else(state_invalid)?;
    if privilege > contract.max_privilege() {
        return Err(privilege_increase());
    }
    for binding in popped.output_bindings() {
        let Some(kind) = popped.output_kinds().get(&binding.from) else {
            return Err(invalid_output());
        };
        let Some(port) = contract
            .outputs()
            .iter()
            .find(|port| port.name() == binding.from)
        else {
            return Err(invalid_output());
        };
        if port.kind() != *kind {
            return Err(invalid_output());
        }
    }
    for (name, value) in outputs {
        let Some(port) = contract.outputs().iter().find(|port| port.name() == name) else {
            return Err(invalid_output());
        };
        if !typed_local(value, port.kind()) {
            return Err(invalid_output());
        }
    }
    if contract
        .outputs()
        .iter()
        .any(|port| port.required() && !outputs.contains_key(port.name()))
    {
        return Err(invalid_output());
    }
    let mapped = stack.last_outputs().ok_or_else(state_invalid)?;
    let mut recomputed: BTreeMap<String, Value> = BTreeMap::new();
    for binding in popped.output_bindings() {
        let Some(port) = contract
            .outputs()
            .iter()
            .find(|port| port.name() == binding.from)
        else {
            return Err(invalid_output());
        };
        let Some(value) = outputs.get(&binding.from) else {
            return Err(invalid_output());
        };
        if !typed_local(value, port.kind()) {
            return Err(invalid_output());
        }
        recomputed.insert(binding.to.clone(), value.clone());
    }
    if contract.outputs().iter().any(|port| {
        port.required()
            && !popped
                .output_bindings()
                .iter()
                .any(|binding| binding.from == port.name())
    }) {
        return Err(invalid_output());
    }
    if &recomputed != mapped {
        return Err(invalid_output());
    }
    Ok(mapped.clone())
}

#[derive(Clone, PartialEq)]
struct PersistedStep {
    operation: SubflowOperation,
    owner_hash: String,
    lease_fence: i64,
    stack_digest: String,
    stack: SubflowStack,
}

impl std::fmt::Debug for PersistedStep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PersistedStep")
            .field("operation", &self.operation)
            .field("owner_hash", &"<redacted>")
            .field("lease_fence", &self.lease_fence)
            .field("stack_digest", &"<redacted>")
            .field("stack", &"<redacted>")
            .finish()
    }
}

fn step_output(
    operation: SubflowOperation,
    owner_token: &str,
    lease_fence: i64,
    stack: &SubflowStack,
) -> Result<Value, Error> {
    let encoded = stack.encode().map_err(Error::from)?;
    let value: Value = serde_json::from_str(&encoded).map_err(|_| Error::from(source_invalid()))?;
    let kind = match operation {
        SubflowOperation::Invoke => "graphSubflowInvoke",
        SubflowOperation::Complete => "graphSubflowComplete",
    };
    Ok(serde_json::json!({
        "kind": kind,
        "ownerHash": hash_token(owner_token),
        "leaseFence": lease_fence,
        "stackDigest": hash_token(&encoded),
        "stack": value,
    }))
}

fn parse_step(output: &Value, lease_fence: i64) -> Result<PersistedStep, Error> {
    let bad = || Error::from(source_invalid());
    let operation = match output.get("kind").and_then(Value::as_str) {
        Some("graphSubflowInvoke") => SubflowOperation::Invoke,
        Some("graphSubflowComplete") => SubflowOperation::Complete,
        _ => return Err(bad()),
    };
    let owner_hash = output
        .get("ownerHash")
        .and_then(Value::as_str)
        .ok_or_else(bad)?
        .to_owned();
    let fence = output
        .get("leaseFence")
        .and_then(Value::as_i64)
        .ok_or_else(bad)?;
    if fence != lease_fence {
        return Err(bad());
    }
    let stack_digest = output
        .get("stackDigest")
        .and_then(Value::as_str)
        .ok_or_else(bad)?
        .to_owned();
    let stack_value = output.get("stack").ok_or_else(bad)?;
    let stack = SubflowStack::parse(&stack_value.to_string()).map_err(|_| bad())?;
    if hash_token(&stack.encode().map_err(|_| bad())?) != stack_digest {
        return Err(bad());
    }
    if stack.last_operation() != Some(operation) {
        return Err(bad());
    }
    Ok(PersistedStep {
        operation,
        owner_hash,
        lease_fence: fence,
        stack_digest,
        stack,
    })
}

fn step_matches(
    step: &PersistedStep,
    operation: SubflowOperation,
    owner_token: &str,
    lease_fence: i64,
    stack: &SubflowStack,
) -> bool {
    step.operation == operation
        && require_resumable_step_fence(step.lease_fence, lease_fence).is_ok()
        && (step.lease_fence < lease_fence || step.owner_hash == hash_token(owner_token))
        && step.stack == *stack
        && stack
            .encode()
            .map(|encoded| hash_token(&encoded) == step.stack_digest)
            .unwrap_or(false)
}

async fn fetch_step(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
    key: &str,
) -> Result<Option<PersistedStep>, Error> {
    let row = sqlx::query(STEP_BY_KEY)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(key)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(Some(parse_step(
            &row.try_get::<Value, _>("output")?,
            row.try_get::<i64, _>("lease_fence")?,
        )?)),
        None => Ok(None),
    }
}

async fn fetch_latest_step(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
) -> Result<Option<PersistedStep>, Error> {
    let row = sqlx::query(LATEST_STEP)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(Some(parse_step(
            &row.try_get::<Value, _>("output")?,
            row.try_get::<i64, _>("lease_fence")?,
        )?)),
        None => Ok(None),
    }
}

async fn invoke_steps_exist(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
) -> Result<bool, Error> {
    let row = sqlx::query(INVOKE_STEPS)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row.is_some())
}

async fn persisted_caller(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
    done: &SubflowStack,
) -> Result<Option<String>, Error> {
    let rows = sqlx::query(INVOKE_STEPS)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_all(&mut *connection)
        .await?;
    for row in rows {
        let step = parse_step(
            &row.try_get::<Value, _>("output")?,
            row.try_get::<i64, _>("lease_fence")?,
        )?;
        if let Some(caller) = invoke_caller(&step.stack, done) {
            return Ok(Some(caller));
        }
    }
    Ok(None)
}

async fn persisted_exact_invoke_step(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
    resumed: &SubflowStack,
) -> Result<PersistedStep, Error> {
    let rows = sqlx::query(INVOKE_STEPS)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_all(&mut *connection)
        .await?;
    let mut steps = Vec::with_capacity(rows.len());
    for row in rows {
        let step = parse_step(
            &row.try_get::<Value, _>("output")?,
            row.try_get::<i64, _>("lease_fence")?,
        )?;
        steps.push(step);
    }
    let stacks: Vec<SubflowStack> = steps.iter().map(|step| step.stack.clone()).collect();
    if !has_exact_invoke(&stacks, resumed) {
        return Err(conflict().into());
    }
    steps
        .iter()
        .find(|step| step.stack == *resumed)
        .cloned()
        .ok_or_else(|| conflict().into())
}

async fn require_latest_replay(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
    key: &str,
) -> Result<(), Error> {
    let row = sqlx::query(LATEST_STEP)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_optional(&mut *connection)
        .await?;
    let latest = match row {
        Some(row) => Some(row.try_get::<String, _>("step_key")?),
        None => None,
    };
    require_replay_latest(latest.as_deref(), key)
}

async fn insert_step(
    connection: &mut PgConnection,
    scope: &GraphSubflowScope,
    key: &str,
    revision: u64,
    lease_fence: i64,
    output: &Value,
    now: i64,
) -> Result<(), Error> {
    let max_seq: i64 = sqlx::query_scalar(STEP_MAX_SEQ)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_one(&mut *connection)
        .await?;
    let seq = max_seq.checked_add(1).filter(|seq| *seq <= MAX_SEQ);
    let Some(seq) = seq else {
        return Err(source_invalid().into());
    };
    let node_id = format!("subflow-{revision}");
    let result = sqlx::query(INSERT_STEP)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(seq)
        .bind(key)
        .bind(node_id)
        .bind(output)
        .bind(lease_fence)
        .bind(now)
        .execute(&mut *connection)
        .await?;
    if result.rows_affected() == 1 {
        Ok(())
    } else {
        Err(conflict().into())
    }
}

enum StepGate {
    Replay,
    Insert(Value),
}

fn gate_step(
    existing: Option<PersistedStep>,
    transition: GraphSubflowTransition,
    operation: SubflowOperation,
    owner_token: &str,
    lease_fence: i64,
    stack: &SubflowStack,
) -> Result<StepGate, Error> {
    if let Some(step) = existing {
        return if step_matches(&step, operation, owner_token, lease_fence, stack) {
            Ok(StepGate::Replay)
        } else {
            Err(conflict().into())
        };
    }
    if transition == GraphSubflowTransition::Replayed {
        return Err(conflict().into());
    }
    Ok(StepGate::Insert(step_output(
        operation,
        owner_token,
        lease_fence,
        stack,
    )?))
}

impl PgGraphSubflowStore {
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke(
        &self,
        connection: &mut PgConnection,
        scope: &GraphSubflowScope,
        owner_token: &str,
        root_contract: &SubflowContract,
        encoded_stack: &str,
        key: &str,
        contract: &SubflowContract,
        invocation: &SubflowInvocation,
        values: &BTreeMap<String, Value>,
    ) -> Result<(SubflowStack, GraphSubflowTransition), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token) || !valid_id(key) {
            return Err(invalid().into());
        }
        let stack = SubflowStack::parse(encoded_stack)?;
        let resumed = stack.resume()?;
        let run = fetch_run_for_update(connection, scope).await?;
        let now = db_now(connection).await?;
        let checkpoint = guard_parent(&run, &resumed, scope, owner_token, now)?;
        require_frame_digests(connection, scope, &resumed).await?;
        require_pinned_contract(connection, scope, contract).await?;
        require_trusted_root(connection, scope, &resumed, root_contract).await?;
        if resumed.last_key() == Some(key) {
            if resumed.last_operation() != Some(SubflowOperation::Invoke) {
                return Err(conflict().into());
            }
            revalidate_invoke_replay(&resumed, contract, invocation, values)?;
            require_replay_parent(&checkpoint, &resumed)?;
            return Ok((resumed, GraphSubflowTransition::Replayed));
        }
        if checkpoint.current_node() != Some(invocation.caller_node.as_str()) {
            return Err(invalid().into());
        }
        if invocation.privilege > contract.max_privilege() {
            return Err(privilege_increase().into());
        }
        let next = resumed.invoke(resumed.revision(), key, contract, invocation, values)?;
        Ok((next, GraphSubflowTransition::Applied))
    }

    pub async fn complete(
        &self,
        connection: &mut PgConnection,
        args: SubflowCompleteArgs<'_>,
    ) -> Result<
        (
            SubflowStack,
            BTreeMap<String, Value>,
            GraphSubflowTransition,
        ),
        Error,
    > {
        let SubflowCompleteArgs {
            scope,
            owner_token,
            root_contract,
            encoded_stack,
            key,
            contract,
            outputs,
        } = args;
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token) || !valid_id(key) {
            return Err(invalid().into());
        }
        let stack = SubflowStack::parse(encoded_stack)?;
        let resumed = stack.resume()?;
        let run = fetch_run_for_update(connection, scope).await?;
        let now = db_now(connection).await?;
        let checkpoint = guard_parent(&run, &resumed, scope, owner_token, now)?;
        require_frame_digests(connection, scope, &resumed).await?;
        require_pinned_contract(connection, scope, contract).await?;
        require_trusted_root(connection, scope, &resumed, root_contract).await?;
        if resumed.last_key() == Some(key) {
            if resumed.last_operation() != Some(SubflowOperation::Complete) {
                return Err(conflict().into());
            }
            let mapped = revalidate_complete_replay(&resumed, contract, outputs)?;
            if invoke_steps_exist(connection, scope).await? {
                let caller = persisted_caller(connection, scope, &resumed).await?;
                require_persisted_caller(&checkpoint, caller.as_deref())?;
            }
            return Ok((resumed, mapped, GraphSubflowTransition::Replayed));
        }
        if resumed.depth() >= 2 {
            let caller = resumed.frames()[resumed.depth() - 1]
                .caller_node()
                .map(str::to_owned);
            if checkpoint.current_node().map(str::to_owned) != caller {
                return Err(invalid().into());
            }
        }
        let (next, mapped) = resumed.complete(resumed.revision(), key, contract, outputs)?;
        if invoke_steps_exist(connection, scope).await? {
            persisted_exact_invoke_step(connection, scope, &resumed).await?;
            let caller = persisted_caller(connection, scope, &next).await?;
            require_persisted_caller(&checkpoint, caller.as_deref())?;
        }
        Ok((next, mapped, GraphSubflowTransition::Applied))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn invoke_persisted(
        &self,
        connection: &mut PgConnection,
        scope: &GraphSubflowScope,
        owner_token: &str,
        root_contract: &SubflowContract,
        encoded_stack: &str,
        key: &str,
        contract: &SubflowContract,
        invocation: &SubflowInvocation,
        values: &BTreeMap<String, Value>,
        now: i64,
    ) -> Result<(SubflowStack, GraphSubflowTransition), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token) || !valid_id(key) || now <= 0 {
            return Err(invalid().into());
        }
        let run = fetch_run_for_update(connection, scope).await?;
        let existing = fetch_step(connection, scope, key).await?;
        if let Some(step) = &existing {
            require_persisted_pin_bound(step, contract)?;
        }
        let (next, transition) = self
            .invoke(
                connection,
                scope,
                owner_token,
                root_contract,
                encoded_stack,
                key,
                contract,
                invocation,
                values,
            )
            .await?;
        let (lease_fence, write_now) =
            require_write_active(connection, scope, owner_token, &next, run.lease_fence).await?;
        let resumed = SubflowStack::parse(encoded_stack)?.resume()?;
        let latest = fetch_latest_step(connection, scope).await?;
        require_latest_lineage(latest.as_ref(), &resumed, &next, lease_fence)?;
        match gate_step(
            existing,
            transition,
            SubflowOperation::Invoke,
            owner_token,
            lease_fence,
            &next,
        )? {
            StepGate::Replay => {
                require_latest_replay(connection, scope, key).await?;
                Ok((next, GraphSubflowTransition::Replayed))
            }
            StepGate::Insert(output) => {
                insert_step(
                    connection,
                    scope,
                    key,
                    next.revision(),
                    lease_fence,
                    &output,
                    write_now,
                )
                .await?;
                Ok((next, GraphSubflowTransition::Applied))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn complete_persisted(
        &self,
        connection: &mut PgConnection,
        scope: &GraphSubflowScope,
        owner_token: &str,
        root_contract: &SubflowContract,
        encoded_stack: &str,
        key: &str,
        contract: &SubflowContract,
        outputs: &BTreeMap<String, Value>,
        now: i64,
    ) -> Result<
        (
            SubflowStack,
            BTreeMap<String, Value>,
            GraphSubflowTransition,
        ),
        Error,
    > {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token) || !valid_id(key) || now <= 0 {
            return Err(invalid().into());
        }
        let run = fetch_run_for_update(connection, scope).await?;
        let existing = fetch_step(connection, scope, key).await?;
        let latest = fetch_latest_step(connection, scope).await?;
        require_complete_pin_bound(existing.as_ref(), latest.as_ref(), contract)?;
        let (next, mapped, transition) = self
            .complete(
                connection,
                SubflowCompleteArgs {
                    scope,
                    owner_token,
                    root_contract,
                    encoded_stack,
                    key,
                    contract,
                    outputs,
                },
            )
            .await?;
        let (lease_fence, write_now) =
            require_write_active(connection, scope, owner_token, &next, run.lease_fence).await?;
        let resumed = SubflowStack::parse(encoded_stack)?.resume()?;
        require_latest_lineage(latest.as_ref(), &resumed, &next, lease_fence)?;
        match gate_step(
            existing,
            transition,
            SubflowOperation::Complete,
            owner_token,
            lease_fence,
            &next,
        )? {
            StepGate::Replay => {
                require_latest_replay(connection, scope, key).await?;
                let checkpoint = checkpoint_of(&run, scope)?;
                let caller = persisted_caller(connection, scope, &next).await?;
                require_persisted_caller(&checkpoint, caller.as_deref())?;
                Ok((next, mapped, GraphSubflowTransition::Replayed))
            }
            StepGate::Insert(output) => {
                let checkpoint = checkpoint_of(&run, scope)?;
                let resumed = SubflowStack::parse(encoded_stack)?.resume()?;
                persisted_exact_invoke_step(connection, scope, &resumed).await?;
                let caller = persisted_caller(connection, scope, &next).await?;
                require_persisted_caller(&checkpoint, caller.as_deref())?;
                insert_step(
                    connection,
                    scope,
                    key,
                    next.revision(),
                    lease_fence,
                    &output,
                    write_now,
                )
                .await?;
                Ok((next, mapped, GraphSubflowTransition::Applied))
            }
        }
    }

    pub async fn load_persisted_stack(
        &self,
        connection: &mut PgConnection,
        scope: &GraphSubflowScope,
        owner_token: &str,
        root_contract: &SubflowContract,
        now: i64,
    ) -> Result<Option<SubflowStack>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token) || now <= 0 {
            return Err(invalid().into());
        }
        let run = fetch_run_for_update(connection, scope).await?;
        let now = db_now(connection).await?;
        require_active_owner(&run, scope, owner_token, now)?;
        let Some(step) = fetch_latest_step(connection, scope).await? else {
            return Ok(None);
        };
        require_resumable_step_fence(step.lease_fence, run.lease_fence)?;
        stack_coherent(&step.stack, scope, run.version)?;
        require_frame_digests(connection, scope, &step.stack).await?;
        require_trusted_root(connection, scope, &step.stack, root_contract).await?;
        Ok(Some(step.stack))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_subflow::{
        InputBinding, OutputBinding, Port, Privilege, SubflowContract, SubflowInvocation,
    };
    use serde_json::json;

    const TOKEN: &str = "owner-1-token-0001";

    fn dig(c: char) -> String {
        c.to_string().repeat(64)
    }

    fn scope() -> GraphSubflowScope {
        GraphSubflowScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "w-root".into(),
            run_key: "run-key-1".into(),
        }
    }

    fn port(name: &str, kind: ValueKind, required: bool) -> Port {
        Port::new(name, kind, required).unwrap()
    }

    fn contract(workflow_id: &str) -> SubflowContract {
        SubflowContract::new(
            workflow_id,
            3,
            &dig('a'),
            "company-1",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap()
    }

    fn invocation() -> SubflowInvocation {
        SubflowInvocation {
            workflow_id: "w-sub".into(),
            version: 3,
            digest: dig('a'),
            tenant_id: "company-1".into(),
            privilege: Privilege::Operator,
            caller_node: "node-1".into(),
            input_bindings: vec![
                InputBinding {
                    from: "title".into(),
                    to: "title".into(),
                },
                InputBinding {
                    from: "count".into(),
                    to: "count".into(),
                },
            ],
            output_bindings: vec![
                OutputBinding {
                    from: "result".into(),
                    to: "outcome".into(),
                },
                OutputBinding {
                    from: "done".into(),
                    to: "finished".into(),
                },
            ],
        }
    }

    fn values() -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("title".to_owned(), json!("hello")),
            ("count".to_owned(), json!(2)),
        ])
    }

    fn outputs() -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("result".to_owned(), json!("ok")),
            ("done".to_owned(), json!(true)),
        ])
    }

    fn root() -> SubflowStack {
        SubflowStack::new(
            "company-1",
            "w-root",
            1,
            &dig('0'),
            Privilege::Administrator,
        )
        .unwrap()
    }

    fn root_contract(
        workflow_id: &str,
        version: u32,
        digest: &str,
        tenant_id: &str,
        privilege: Privilege,
    ) -> SubflowContract {
        SubflowContract::new(
            workflow_id,
            version,
            digest,
            tenant_id,
            privilege,
            Vec::new(),
            Vec::new(),
        )
        .unwrap()
    }

    fn trusted_root() -> SubflowContract {
        root_contract(
            "w-root",
            1,
            &dig('0'),
            "company-1",
            Privilege::Administrator,
        )
    }

    fn invoked() -> SubflowStack {
        root()
            .invoke(0, "k-invoke", &contract("w-sub"), &invocation(), &values())
            .unwrap()
    }

    fn completed() -> (SubflowStack, BTreeMap<String, Value>) {
        invoked()
            .complete(1, "k-complete", &contract("w-sub"), &outputs())
            .unwrap()
    }

    fn business(error: Error) -> BusinessError {
        match error {
            Error::Business(error) => error,
            Error::Persistence(error) => panic!("expected business error, got {error:?}"),
        }
    }

    fn checkpoint_value(pin_revision: u64) -> Value {
        json!({
            "version": 1,
            "scope": {"tenantId": "company-1", "runId": "run-key-1"},
            "pin": {"graphId": "w-root", "graphRevision": pin_revision, "graphSchemaVersion": 1},
            "status": "running",
            "revision": 1,
            "leaseGeneration": 1,
            "currentNode": "node-1",
            "steps": [],
            "loops": [],
            "finishKey": null
        })
    }

    fn stored_run(pin_revision: u64) -> StoredRun {
        StoredRun {
            version: 1,
            status: "running".into(),
            output: checkpoint_value(pin_revision),
            lease_token: Some(hash_token(TOKEN)),
            lease_fence: 1,
            lease_until: Some(9999),
        }
    }

    #[test]
    fn scope_and_token_validation() {
        assert_eq!(scope().validate(), Ok(()));
        let bad = GraphSubflowScope {
            product: String::new(),
            ..scope()
        };
        assert_eq!(bad.validate().unwrap_err().code, "GRAPH_SUBFLOW_INVALID");
        assert!(valid_token(TOKEN));
        assert!(!valid_token("short"));
        assert!(!valid_token(&"x".repeat(201)));
        assert_eq!(hash_token(TOKEN).len(), 64);
        assert_eq!(hash_token(TOKEN), hash_token(TOKEN));
        assert_ne!(hash_token(TOKEN), hash_token("owner-2-token-0002"));
        assert_eq!(PgGraphSubflowStore::new(), PgGraphSubflowStore);
    }

    #[test]
    fn require_owner_rejects_wrong_token_and_expired_lease() {
        let run = stored_run(1);
        assert!(require_owner(&run, TOKEN, 100).is_ok());
        let wrong = require_owner(&run, "owner-2-token-0002", 100).unwrap_err();
        assert_eq!(business(wrong).code, "GRAPH_SUBFLOW_LEASE_STALE");
        let expired = require_owner(&run, TOKEN, 9999).unwrap_err();
        assert_eq!(business(expired).code, "GRAPH_SUBFLOW_LEASE_STALE");
    }

    #[test]
    fn checkpoint_of_checks_scope_workflow_and_fence() {
        let run = stored_run(1);
        let checkpoint = checkpoint_of(&run, &scope()).unwrap();
        assert_eq!(checkpoint.current_node(), Some("node-1"));
        assert_eq!(checkpoint.pin().graph_revision(), 1);
        let skewed = StoredRun {
            lease_fence: 2,
            ..stored_run(1)
        };
        let err = checkpoint_of(&skewed, &scope()).unwrap_err();
        assert_eq!(business(err).code, "GRAPH_SUBFLOW_SOURCE_INVALID");
        let repinned = stored_run(2);
        let err = checkpoint_of(&repinned, &scope()).unwrap_err();
        assert_eq!(business(err).code, "GRAPH_SUBFLOW_SOURCE_INVALID");
        let corrupt = StoredRun {
            output: json!({"bogus": true}),
            ..stored_run(1)
        };
        let err = checkpoint_of(&corrupt, &scope()).unwrap_err();
        assert_eq!(business(err).code, "GRAPH_SUBFLOW_SOURCE_INVALID");
    }

    #[test]
    fn stack_coherent_requires_root_version_to_equal_run_version() {
        assert!(stack_coherent(&root(), &scope(), 1).is_ok());
        assert!(stack_coherent(&invoked(), &scope(), 1).is_ok());
        let alien = SubflowStack::new(
            "company-2",
            "w-root",
            1,
            &dig('0'),
            Privilege::Administrator,
        )
        .unwrap();
        let err = stack_coherent(&alien, &scope(), 1).unwrap_err();
        assert_eq!(business(err).code, "GRAPH_SUBFLOW_TENANT_MISMATCH");
        let future = SubflowStack::new(
            "company-1",
            "w-root",
            3,
            &dig('0'),
            Privilege::Administrator,
        )
        .unwrap();
        let err = stack_coherent(&future, &scope(), 1).unwrap_err();
        assert_eq!(business(err).code, "GRAPH_SUBFLOW_SOURCE_INVALID");
        let err = stack_coherent(&root(), &scope(), 3).unwrap_err();
        assert_eq!(business(err).code, "GRAPH_SUBFLOW_SOURCE_INVALID");
        let other = SubflowStack::new(
            "company-1",
            "w-other",
            1,
            &dig('0'),
            Privilege::Administrator,
        )
        .unwrap();
        let err = stack_coherent(&other, &scope(), 1).unwrap_err();
        assert_eq!(business(err).code, "GRAPH_SUBFLOW_SOURCE_INVALID");
    }

    #[test]
    fn encoded_stack_round_trips_through_parse_and_resume() {
        let pushed = invoked();
        let restored = SubflowStack::parse(&pushed.encode().unwrap()).unwrap();
        assert_eq!(restored, pushed);
        assert_eq!(restored.resume().unwrap(), pushed);
        let (done, _) = completed();
        let restored_done = SubflowStack::parse(&done.encode().unwrap()).unwrap();
        assert_eq!(restored_done, done);
        assert_eq!(
            SubflowStack::parse("not json").unwrap_err().code,
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
    }

    #[test]
    fn invoke_replay_revalidates_instead_of_silently_returning_prior_state() {
        let pushed = invoked();
        assert_eq!(
            revalidate_invoke_replay(&pushed, &contract("w-sub"), &invocation(), &values()),
            Ok(())
        );
        let mut wrong_digest = invocation();
        wrong_digest.digest = dig('b');
        assert_eq!(
            revalidate_invoke_replay(&pushed, &contract("w-sub"), &wrong_digest, &values())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let mut wrong_tenant = invocation();
        wrong_tenant.tenant_id = "company-2".into();
        assert_eq!(
            revalidate_invoke_replay(&pushed, &contract("w-sub"), &wrong_tenant, &values())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_TENANT_MISMATCH"
        );
        let mut escalated = invocation();
        escalated.privilege = Privilege::Administrator;
        assert_eq!(
            revalidate_invoke_replay(&pushed, &contract("w-sub"), &escalated, &values())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
        );
        let mut wrong_typed = values();
        wrong_typed.insert("count".to_owned(), json!("two"));
        assert_eq!(
            revalidate_invoke_replay(&pushed, &contract("w-sub"), &invocation(), &wrong_typed)
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        let mut wrong_value = values();
        wrong_value.insert("title".to_owned(), json!("changed"));
        assert_eq!(
            revalidate_invoke_replay(&pushed, &contract("w-sub"), &invocation(), &wrong_value)
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let mut wrong_caller = invocation();
        wrong_caller.caller_node = "node-9".into();
        assert_eq!(
            revalidate_invoke_replay(&pushed, &contract("w-sub"), &wrong_caller, &values())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        assert_eq!(
            revalidate_invoke_replay(&root(), &contract("w-sub"), &invocation(), &values())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let mut kind_value = serde_json::from_str::<Value>(&pushed.encode().unwrap()).unwrap();
        kind_value["frames"][1]["outputKinds"]["result"] = json!("json");
        let widened = SubflowStack::parse(&kind_value.to_string()).unwrap();
        assert_eq!(
            revalidate_invoke_replay(&widened, &contract("w-sub"), &invocation(), &values())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
    }

    #[test]
    fn invoke_replay_requires_parent_checkpoint_at_caller_node() {
        let at_caller = CheckpointState::parse(&checkpoint_value(1).to_string()).unwrap();
        assert!(require_replay_parent(&at_caller, &invoked()).is_ok());
        let mut moved_value = checkpoint_value(1);
        moved_value["currentNode"] = json!("node-9");
        let moved = CheckpointState::parse(&moved_value.to_string()).unwrap();
        assert_eq!(
            business(require_replay_parent(&moved, &invoked()).unwrap_err()).code,
            "GRAPH_SUBFLOW_INVALID"
        );
        assert_eq!(
            business(require_replay_parent(&at_caller, &root()).unwrap_err()).code,
            "GRAPH_SUBFLOW_INVALID"
        );
    }

    #[test]
    fn complete_replay_recovers_caller_from_matching_invoke_and_requires_parent() {
        let (done, _) = completed();
        assert_eq!(
            invoke_caller(&invoked(), &done),
            Some("node-1".to_owned())
        );
        assert_eq!(invoke_caller(&root(), &done), None);
        let mut parent_value = serde_json::from_str::<Value>(&done.encode().unwrap()).unwrap();
        parent_value["frames"][0]["digest"] = json!(dig('b'));
        let wrong_parent = SubflowStack::parse(&parent_value.to_string()).unwrap();
        assert_eq!(invoke_caller(&invoked(), &wrong_parent), None);
        let mut privilege_value =
            serde_json::from_str::<Value>(&done.encode().unwrap()).unwrap();
        privilege_value["lastFrame"]["privilege"] = json!("viewer");
        let wrong_privilege = SubflowStack::parse(&privilege_value.to_string()).unwrap();
        assert_eq!(invoke_caller(&invoked(), &wrong_privilege), None);
        let at_caller = CheckpointState::parse(&checkpoint_value(1).to_string()).unwrap();
        assert!(require_parent_node(&at_caller, "node-1").is_ok());
        assert_eq!(
            business(require_parent_node(&at_caller, "node-9").unwrap_err()).code,
            "GRAPH_SUBFLOW_INVALID"
        );
    }

    #[test]
    fn persisted_complete_replay_fails_closed_without_matching_invoke() {
        let at_caller = CheckpointState::parse(&checkpoint_value(1).to_string()).unwrap();
        assert!(require_persisted_caller(&at_caller, Some("node-1")).is_ok());
        assert_eq!(
            business(require_persisted_caller(&at_caller, None).unwrap_err()).code,
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        assert_eq!(
            business(require_persisted_caller(&at_caller, Some("node-9")).unwrap_err()).code,
            "GRAPH_SUBFLOW_INVALID"
        );
        let mut moved_value = checkpoint_value(1);
        moved_value["currentNode"] = json!("node-9");
        let moved = CheckpointState::parse(&moved_value.to_string()).unwrap();
        assert_eq!(
            business(require_persisted_caller(&moved, None).unwrap_err()).code,
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        assert_eq!(
            business(require_persisted_caller(&moved, Some("node-1")).unwrap_err()).code,
            "GRAPH_SUBFLOW_INVALID"
        );
    }

    #[test]
    fn exact_invoke_binds_child_inputs_caller_and_frame() {
        let pushed = invoked();
        assert!(has_exact_invoke(
            std::slice::from_ref(&pushed),
            &SubflowStack::parse(&pushed.encode().unwrap()).unwrap()
        ));
        assert!(!has_exact_invoke(std::slice::from_ref(&pushed), &root()));
        assert!(!has_exact_invoke(&[], &pushed));
        for index in 0..4 {
            let mut value = serde_json::from_str::<Value>(&pushed.encode().unwrap()).unwrap();
            match index {
                0 => value["frames"][1]["inputs"]["title"] = json!("changed"),
                1 => value["frames"][1]["callerNode"] = json!("node-9"),
                2 => value["frames"][1]["privilege"] = json!("viewer"),
                _ => value["frames"][1]["outputBindings"][0]["to"] = json!("elsewhere"),
            }
            let altered = SubflowStack::parse(&value.to_string()).unwrap();
            assert!(!has_exact_invoke(std::slice::from_ref(&pushed), &altered));
            assert!(!has_exact_invoke(std::slice::from_ref(&altered), &pushed));
        }
    }

    #[test]
    fn persisted_replay_requires_step_to_still_be_latest() {
        assert!(require_replay_latest(Some("k-invoke"), "k-invoke").is_ok());
        assert_eq!(
            business(require_replay_latest(Some("k-complete"), "k-invoke").unwrap_err()).code,
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        assert_eq!(
            business(require_replay_latest(None, "k-invoke").unwrap_err()).code,
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
    }

    #[test]
    fn latest_lineage_requires_current_or_exact_parent_stack() {
        let step = |stack: &SubflowStack, lease_fence: i64| PersistedStep {
            operation: stack.last_operation().unwrap(),
            owner_hash: hash_token(TOKEN),
            lease_fence,
            stack_digest: hash_token(&stack.encode().unwrap()),
            stack: stack.clone(),
        };
        let pushed = invoked();
        let (done, _) = completed();
        assert!(require_latest_lineage(None, &root(), &pushed, 1).is_ok());
        let latest = step(&pushed, 1);
        assert!(
            require_latest_lineage(Some(&latest), &root(), &pushed, 1).is_ok()
        );
        assert_eq!(
            business(require_latest_lineage(Some(&latest), &root(), &pushed, 2).unwrap_err()).code,
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        assert!(
            require_latest_lineage(Some(&latest), &pushed, &pushed, 2).is_ok()
        );
        assert!(
            require_latest_lineage(Some(&latest), &pushed, &done, 2).is_ok()
        );
        let mut sibling_invocation = invocation();
        sibling_invocation.caller_node = "node-2".into();
        let mut sibling_values = values();
        sibling_values.insert("title".to_owned(), json!("sibling"));
        let sibling_pushed = root()
            .invoke(
                0,
                "k-invoke-b",
                &contract("w-sub"),
                &sibling_invocation,
                &sibling_values,
            )
            .unwrap();
        let (sibling_done, _) = pushed
            .complete(1, "k-complete-b", &contract("w-sub"), &outputs())
            .unwrap();
        let sibling_latest = step(&sibling_pushed, 1);
        assert_eq!(
            business(
                require_latest_lineage(Some(&sibling_latest), &pushed, &sibling_done, 1)
                    .unwrap_err()
            )
            .code,
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let done_latest = step(&done, 1);
        assert_eq!(
            business(
                require_latest_lineage(Some(&done_latest), &root(), &sibling_pushed, 1)
                    .unwrap_err()
            )
            .code,
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let future_latest = step(&pushed, 3);
        assert_eq!(
            business(
                require_latest_lineage(Some(&future_latest), &pushed, &pushed, 2).unwrap_err()
            )
            .code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
    }

    #[test]
    fn complete_replay_revalidates_outputs_against_contract_and_recorded_mapping() {
        let (done, mapped) = completed();
        let expected = BTreeMap::from([
            ("outcome".to_owned(), json!("ok")),
            ("finished".to_owned(), json!(true)),
        ]);
        assert_eq!(mapped, expected);
        assert_eq!(
            revalidate_complete_replay(&done, &contract("w-sub"), &outputs()),
            Ok(expected.clone())
        );
        let alien = SubflowContract::new(
            "w-sub",
            3,
            &dig('a'),
            "company-2",
            Privilege::Operator,
            Vec::new(),
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        assert_eq!(
            revalidate_complete_replay(&done, &alien, &outputs())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_TENANT_MISMATCH"
        );
        assert_eq!(
            revalidate_complete_replay(&invoked(), &contract("w-root"), &outputs())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let mut unknown = outputs();
        unknown.insert("bogus".to_owned(), json!(1));
        assert_eq!(
            revalidate_complete_replay(&done, &contract("w-sub"), &unknown)
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut wrong_typed = outputs();
        wrong_typed.insert("result".to_owned(), json!(2));
        assert_eq!(
            revalidate_complete_replay(&done, &contract("w-sub"), &wrong_typed)
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut wrong_value = outputs();
        wrong_value.insert("result".to_owned(), json!("changed"));
        assert_eq!(
            revalidate_complete_replay(&done, &contract("w-sub"), &wrong_value)
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut missing = outputs();
        missing.remove("done");
        assert_eq!(
            revalidate_complete_replay(&done, &contract("w-sub"), &missing)
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let lowered = SubflowContract::new(
            "w-sub",
            3,
            &dig('a'),
            "company-1",
            Privilege::Viewer,
            Vec::new(),
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        assert_eq!(
            revalidate_complete_replay(&done, &lowered, &outputs())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
        );
        let widened = SubflowContract::new(
            "w-sub",
            3,
            &dig('a'),
            "company-1",
            Privilege::Operator,
            Vec::new(),
            vec![
                port("result", ValueKind::Json, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        assert_eq!(
            revalidate_complete_replay(&done, &widened, &outputs())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut stripped_value = serde_json::from_str::<Value>(&done.encode().unwrap()).unwrap();
        stripped_value
            .as_object_mut()
            .unwrap()
            .get_mut("lastFrame")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("outputKinds");
        let unpinned = SubflowStack::parse(&stripped_value.to_string()).unwrap();
        assert_eq!(
            revalidate_complete_replay(&unpinned, &contract("w-sub"), &outputs())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut stripped_value = serde_json::from_str::<Value>(&done.encode().unwrap()).unwrap();
        stripped_value
            .as_object_mut()
            .unwrap()
            .get_mut("lastFrame")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("privilege");
        let unprivileged = SubflowStack::parse(&stripped_value.to_string()).unwrap();
        assert_eq!(
            revalidate_complete_replay(&unprivileged, &contract("w-sub"), &outputs())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
    }

    #[test]
    fn complete_replay_rejects_substituted_pin_and_missing_snapshot() {
        let (done, _) = completed();
        let popped = done.last_frame().unwrap();
        assert_eq!(popped.workflow_id(), "w-sub");
        assert_eq!(popped.version(), 3);
        assert_eq!(popped.digest(), dig('a'));
        assert_eq!(popped.tenant_id(), "company-1");
        let make = |workflow_id: &str, version: u32, digest: &str| {
            SubflowContract::new(
                workflow_id,
                version,
                digest,
                "company-1",
                Privilege::Operator,
                Vec::new(),
                vec![
                    port("result", ValueKind::Text, true),
                    port("done", ValueKind::Boolean, true),
                ],
            )
            .unwrap()
        };
        for substituted in [
            make("w-other", 3, &dig('a')),
            make("w-sub", 4, &dig('a')),
            make("w-sub", 3, &dig('b')),
        ] {
            assert_eq!(
                revalidate_complete_replay(&done, &substituted, &outputs())
                    .unwrap_err()
                    .code,
                "GRAPH_SUBFLOW_PIN_MISMATCH"
            );
        }
        let mut legacy_value = serde_json::from_str::<Value>(&done.encode().unwrap()).unwrap();
        legacy_value.as_object_mut().unwrap().remove("lastFrame");
        let legacy = SubflowStack::parse(&legacy_value.to_string()).unwrap();
        assert_eq!(legacy.last_frame(), None);
        assert_eq!(
            revalidate_complete_replay(&legacy, &contract("w-sub"), &outputs())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
    }

    #[test]
    fn typed_local_mirrors_domain_value_rules() {
        assert!(typed_local(&json!("text"), ValueKind::Text));
        assert!(!typed_local(&json!("bad\u{1}text"), ValueKind::Text));
        assert!(typed_local(&json!(2), ValueKind::Integer));
        assert!(!typed_local(&json!(2.5), ValueKind::Integer));
        assert!(typed_local(&json!(2.5), ValueKind::Number));
        assert!(typed_local(&json!(true), ValueKind::Boolean));
        assert!(typed_local(&json!({"nested": [1, "x"]}), ValueKind::Json));
        assert!(!typed_local(&json!({"script": "run()"}), ValueKind::Json));
        assert!(!typed_local(
            &json!({"a": {"b": {"c": {"d": {"e": 1}}}}}),
            ValueKind::Json
        ));
        assert!(!typed_local(&json!(null), ValueKind::Text));
    }

    #[test]
    fn pinned_child_lookup_rejects_cross_scope_and_stale_pins() {
        const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
        let pinned = SubflowContract::new(
            "w-sub",
            3,
            &PgGraphSubflowStore::pin_digest(DOC).unwrap(),
            "company-1",
            Privilege::Operator,
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(
            stored_contract_matches(&scope(), &pinned, Some((3, DOC.to_owned()))),
            Ok(())
        );
        assert_eq!(pinned_contract_version(&pinned), Ok(3));
        let child = contract("w-sub");
        assert_eq!(
            stored_contract_matches(&scope(), &child, Some((3, DOC.to_owned())))
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            stored_contract_matches(&scope(), &pinned, Some((2, DOC.to_owned())))
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            stored_contract_matches(&scope(), &pinned, None)
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let alien = SubflowContract::new(
            "w-sub",
            3,
            &dig('a'),
            "company-2",
            Privilege::Operator,
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(
            stored_contract_matches(&scope(), &alien, Some((3, DOC.to_owned())))
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_TENANT_MISMATCH"
        );
    }

    #[test]
    fn restart_guard_rejects_terminated_version_changed_and_fenced_parent() {
        let run = stored_run(1);
        let live = guard_parent(&run, &invoked(), &scope(), TOKEN, 100).unwrap();
        assert_eq!(live.current_node(), Some("node-1"));
        for status in ["completed", "failed", "cancelled"] {
            let ended = StoredRun {
                status: status.into(),
                ..stored_run(1)
            };
            assert_eq!(
                business(guard_parent(&ended, &invoked(), &scope(), TOKEN, 100).unwrap_err()).code,
                "GRAPH_SUBFLOW_RUN_TERMINATED"
            );
        }
        let mut finished_out = checkpoint_value(1);
        finished_out["status"] = json!("finished");
        finished_out["finishKey"] = json!("k-finish");
        finished_out["currentNode"] = Value::Null;
        let finished = StoredRun {
            output: finished_out,
            ..stored_run(1)
        };
        assert_eq!(
            business(guard_parent(&finished, &invoked(), &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_RUN_TERMINATED"
        );
        let mut waiting_out = checkpoint_value(1);
        waiting_out["status"] = json!("waiting");
        let waiting = StoredRun {
            output: waiting_out,
            ..stored_run(1)
        };
        assert_eq!(
            business(guard_parent(&waiting, &invoked(), &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        let unknown = StoredRun {
            status: "waiting".into(),
            ..stored_run(1)
        };
        assert_eq!(
            business(guard_parent(&unknown, &invoked(), &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        let bumped = StoredRun {
            version: 3,
            ..stored_run(1)
        };
        assert_eq!(
            business(guard_parent(&bumped, &invoked(), &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        assert_eq!(
            business(guard_parent(&stored_run(2), &invoked(), &scope(), TOKEN, 100).unwrap_err())
                .code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        let future = SubflowStack::new(
            "company-1",
            "w-root",
            3,
            &dig('0'),
            Privilege::Administrator,
        )
        .unwrap();
        assert_eq!(
            business(guard_parent(&run, &future, &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        let fenced = StoredRun {
            lease_fence: 2,
            ..stored_run(1)
        };
        assert_eq!(
            business(guard_parent(&fenced, &invoked(), &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        let mut rotated_out = checkpoint_value(1);
        rotated_out["leaseGeneration"] = json!(2);
        let rotated = StoredRun {
            output: rotated_out,
            lease_token: Some(hash_token("owner-2-token-0002")),
            lease_fence: 2,
            ..stored_run(1)
        };
        assert_eq!(
            business(guard_parent(&rotated, &invoked(), &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_LEASE_STALE"
        );
        let expired = StoredRun {
            lease_until: Some(100),
            ..stored_run(1)
        };
        assert_eq!(
            business(guard_parent(&expired, &invoked(), &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_LEASE_STALE"
        );
        assert_eq!(
            business(
                guard_parent(&run, &invoked(), &scope(), "owner-2-token-0002", 100).unwrap_err()
            )
            .code,
            "GRAPH_SUBFLOW_LEASE_STALE"
        );
        let alien = SubflowStack::new(
            "company-2",
            "w-root",
            1,
            &dig('0'),
            Privilege::Administrator,
        )
        .unwrap();
        assert_eq!(
            business(guard_parent(&run, &alien, &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_TENANT_MISMATCH"
        );
        let mut alien_out = checkpoint_value(1);
        alien_out["scope"]["tenantId"] = json!("company-2");
        let alien_run = StoredRun {
            output: alien_out,
            ..stored_run(1)
        };
        assert_eq!(
            business(guard_parent(&alien_run, &invoked(), &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
    }

    #[test]
    fn trusted_digest_rejects_corrupt_stored_doc_and_tampered_frame_digest() {
        const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
        let canonical = PgGraphSubflowStore::pin_digest(DOC).unwrap();
        assert_eq!(canonical, hash_token(DOC));
        assert_eq!(
            canonical,
            hash_token(&GraphDocument::parse(DOC).unwrap().encode().unwrap())
        );
        assert_eq!(trusted_digest(DOC), Some(canonical.clone()));
        assert!(frame_digest_bound(&canonical, Some(DOC)));
        assert!(!frame_digest_bound(&dig('b'), Some(DOC)));
        assert!(!frame_digest_bound(&canonical, None));
        assert_eq!(trusted_digest("not json"), None);
        assert_eq!(
            PgGraphSubflowStore::pin_digest("not json")
                .unwrap_err()
                .code,
            "GRAPH_DOCUMENT_INVALID"
        );
        let corrupt = "{\"schemaVersion\":1,\"nodes\":[],\"edges\":[]}";
        assert_eq!(trusted_digest(corrupt), None);
        assert_eq!(
            PgGraphSubflowStore::pin_digest(corrupt).unwrap_err().code,
            "GRAPH_DOCUMENT_INVALID"
        );
        assert!(!frame_digest_bound(&hash_token(corrupt), Some(corrupt)));
    }

    #[test]
    fn pin_digest_agrees_on_compact_pretty_reordered_and_jsonb_text_and_rejects_semantic_change() {
        const COMPACT: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
        const PRETTY_REORDERED: &str = r#"{
            "edges": [
                {"kind": "next", "to": "a", "from": "s", "id": "e1"},
                {"kind": "next", "to": "e", "from": "a", "id": "e2"}
            ],
            "nodes": [
                {"kind": "start", "id": "s"},
                {"kind": "task", "id": "a"},
                {"kind": "end", "id": "e"}
            ],
            "schemaVersion": 1
        }"#;
        const CHANGED: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
        let canonical = PgGraphSubflowStore::pin_digest(COMPACT).unwrap();
        assert_eq!(
            PgGraphSubflowStore::pin_digest(PRETTY_REORDERED).unwrap(),
            canonical
        );
        assert_eq!(trusted_digest(PRETTY_REORDERED), Some(canonical.clone()));
        assert!(frame_digest_bound(&canonical, Some(PRETTY_REORDERED)));
        let pinned = SubflowContract::new(
            "w-sub",
            3,
            &canonical,
            "company-1",
            Privilege::Operator,
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(
            stored_contract_matches(&scope(), &pinned, Some((3, PRETTY_REORDERED.to_owned()))),
            Ok(())
        );
        assert_eq!(
            stored_contract_matches(&scope(), &pinned, Some((3, COMPACT.to_owned()))),
            Ok(())
        );
        let changed = PgGraphSubflowStore::pin_digest(CHANGED).unwrap();
        assert_ne!(changed, canonical);
        assert!(!frame_digest_bound(&canonical, Some(CHANGED)));
        assert_eq!(
            stored_contract_matches(&scope(), &pinned, Some((3, CHANGED.to_owned())))
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
    }

    #[test]
    fn pin_digest_agrees_on_nested_reordered_config_and_rejects_semantic_change() {
        const SORTED: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\",\"config\":{\"alpha\":1,\"mid\":{\"deep\":{\"x\":1,\"y\":2},\"list\":[{\"p\":1,\"q\":2},{\"r\":3}]},\"zeta\":\"last\"}},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\",\"config\":{\"branch\":{\"left\":true,\"right\":false},\"weight\":2}},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
        const REORDERED: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\",\"config\":{\"zeta\":\"last\",\"mid\":{\"list\":[{\"q\":2,\"p\":1},{\"r\":3}],\"deep\":{\"y\":2,\"x\":1}},\"alpha\":1}},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\",\"config\":{\"weight\":2,\"branch\":{\"right\":false,\"left\":true}}},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
        const CHANGED: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\",\"config\":{\"zeta\":\"last\",\"mid\":{\"list\":[{\"q\":2,\"p\":1},{\"r\":3}],\"deep\":{\"y\":2,\"x\":9}},\"alpha\":1}},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\",\"config\":{\"weight\":2,\"branch\":{\"right\":false,\"left\":true}}},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
        const ARRAY_SWAPPED: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\",\"config\":{\"alpha\":1,\"mid\":{\"deep\":{\"x\":1,\"y\":2},\"list\":[{\"r\":3},{\"p\":1,\"q\":2}]},\"zeta\":\"last\"}},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\",\"config\":{\"branch\":{\"left\":true,\"right\":false},\"weight\":2}},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
        let canonical = PgGraphSubflowStore::pin_digest(SORTED).unwrap();
        assert_eq!(canonical, hash_token(SORTED));
        assert_eq!(
            PgGraphSubflowStore::pin_digest(REORDERED).unwrap(),
            canonical
        );
        assert_eq!(trusted_digest(REORDERED), Some(canonical.clone()));
        assert!(frame_digest_bound(&canonical, Some(REORDERED)));
        let pinned = SubflowContract::new(
            "w-sub",
            3,
            &canonical,
            "company-1",
            Privilege::Operator,
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(
            stored_contract_matches(&scope(), &pinned, Some((3, SORTED.to_owned()))),
            Ok(())
        );
        assert_eq!(
            stored_contract_matches(&scope(), &pinned, Some((3, REORDERED.to_owned()))),
            Ok(())
        );
        let changed = PgGraphSubflowStore::pin_digest(CHANGED).unwrap();
        assert_ne!(changed, canonical);
        assert!(!frame_digest_bound(&canonical, Some(CHANGED)));
        assert_eq!(
            stored_contract_matches(&scope(), &pinned, Some((3, CHANGED.to_owned())))
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_ne!(
            PgGraphSubflowStore::pin_digest(ARRAY_SWAPPED).unwrap(),
            canonical
        );
        let mut nested: Value =
            serde_json::from_str("{\"b\":{\"d\":4,\"c\":3},\"a\":[{\"y\":2,\"x\":1}]}").unwrap();
        sort_value(&mut nested);
        assert_eq!(
            nested.to_string(),
            "{\"a\":[{\"x\":1,\"y\":2}],\"b\":{\"c\":3,\"d\":4}}"
        );
    }

    #[test]
    fn tampered_stack_digest_and_privilege_rejected_on_restart() {
        let mut value = serde_json::from_str::<Value>(&invoked().encode().unwrap()).unwrap();
        value["frames"][0]["digest"] = json!(dig('b'));
        let tampered = SubflowStack::parse(&value.to_string()).unwrap();
        assert!(!frame_digest_bound(
            tampered.frames()[0].digest(),
            Some(
                "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}"
            )
        ));
        let mut lowered = serde_json::from_str::<Value>(&invoked().encode().unwrap()).unwrap();
        lowered["frames"][0]["privilege"] = json!("viewer");
        assert_eq!(
            SubflowStack::parse(&lowered.to_string()).unwrap_err().code,
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
    }

    #[test]
    fn invoke_replay_rejects_top_privilege_above_contract_ceiling() {
        let low_contract = SubflowContract::new(
            "w-sub",
            3,
            &dig('a'),
            "company-1",
            Privilege::Viewer,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        let mut low_invocation = invocation();
        low_invocation.privilege = Privilege::Viewer;
        assert_eq!(
            revalidate_invoke_replay(&invoked(), &low_contract, &low_invocation, &values())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
        );
    }

    #[test]
    fn root_privilege_bound_to_trusted_root_not_child() {
        let child = contract("w-sub");
        assert_eq!(child.max_privilege(), Privilege::Operator);
        assert_eq!(
            require_root_privilege_bound(&root(), &trusted_root(), &scope()),
            Ok(())
        );
        assert_eq!(
            require_root_privilege_bound(&invoked(), &trusted_root(), &scope()),
            Ok(())
        );
        let viewer_root =
            SubflowStack::new("company-1", "w-root", 1, &dig('0'), Privilege::Viewer).unwrap();
        let viewer_root_contract =
            root_contract("w-root", 1, &dig('0'), "company-1", Privilege::Viewer);
        assert_eq!(
            require_root_privilege_bound(&viewer_root, &viewer_root_contract, &scope()),
            Ok(())
        );
        assert_eq!(
            require_root_privilege_bound(&root(), &child, &scope())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            require_root_privilege_bound(&invoked(), &child, &scope())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
    }

    #[test]
    fn forged_root_authority_rejected_against_trusted_root() {
        let viewer_root =
            SubflowStack::new("company-1", "w-root", 1, &dig('0'), Privilege::Viewer).unwrap();
        let viewer_root_contract =
            root_contract("w-root", 1, &dig('0'), "company-1", Privilege::Viewer);
        let mut tampered = serde_json::from_str::<Value>(&viewer_root.encode().unwrap()).unwrap();
        tampered["frames"][0]["privilege"] = json!("administrator");
        let elevated = SubflowStack::parse(&tampered.to_string()).unwrap();
        assert_eq!(
            require_root_privilege_bound(&elevated, &viewer_root_contract, &scope())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
        );
        let alien_root = root_contract(
            "w-root",
            1,
            &dig('0'),
            "company-2",
            Privilege::Administrator,
        );
        assert_eq!(
            require_root_privilege_bound(&root(), &alien_root, &scope())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_TENANT_MISMATCH"
        );
        for forged in [
            root_contract(
                "w-other",
                1,
                &dig('0'),
                "company-1",
                Privilege::Administrator,
            ),
            root_contract(
                "w-root",
                2,
                &dig('0'),
                "company-1",
                Privilege::Administrator,
            ),
            root_contract(
                "w-root",
                1,
                &dig('b'),
                "company-1",
                Privilege::Administrator,
            ),
        ] {
            assert_eq!(
                require_root_privilege_bound(&root(), &forged, &scope())
                    .unwrap_err()
                    .code,
                "GRAPH_SUBFLOW_PIN_MISMATCH"
            );
        }
        let mut digest_value = serde_json::from_str::<Value>(&invoked().encode().unwrap()).unwrap();
        digest_value["frames"][0]["digest"] = json!(dig('b'));
        let forged_digest = SubflowStack::parse(&digest_value.to_string()).unwrap();
        assert_eq!(
            require_root_privilege_bound(&forged_digest, &trusted_root(), &scope())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let mut version_value = serde_json::from_str::<Value>(&root().encode().unwrap()).unwrap();
        version_value["frames"][0]["version"] = json!(2);
        let forged_version = SubflowStack::parse(&version_value.to_string()).unwrap();
        assert_eq!(
            require_root_privilege_bound(&forged_version, &trusted_root(), &scope())
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
        let pinned_root = root_contract(
            "w-root",
            1,
            &PgGraphSubflowStore::pin_digest(DOC).unwrap(),
            "company-1",
            Privilege::Administrator,
        );
        assert_eq!(
            stored_contract_matches(&scope(), &pinned_root, Some((1, DOC.to_owned()))),
            Ok(())
        );
        assert_eq!(
            stored_contract_matches(&scope(), &pinned_root, Some((2, DOC.to_owned())))
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            stored_contract_matches(&scope(), &pinned_root, None)
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            stored_contract_matches(&scope(), &trusted_root(), Some((1, DOC.to_owned())))
                .unwrap_err()
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
    }

    #[test]
    fn active_owner_gate_admits_rotated_lease_and_rejects_stale_expired_and_repinned() {
        assert!(require_active_owner(&stored_run(1), &scope(), TOKEN, 100).is_ok());
        let mut rotated_out = checkpoint_value(1);
        rotated_out["leaseGeneration"] = json!(2);
        let rotated = StoredRun {
            output: rotated_out,
            lease_token: Some(hash_token("owner-2-token-0002")),
            lease_fence: 2,
            ..stored_run(1)
        };
        assert!(require_active_owner(&rotated, &scope(), "owner-2-token-0002", 100).is_ok());
        assert_eq!(
            business(require_active_owner(&rotated, &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_LEASE_STALE"
        );
        assert_eq!(
            business(require_active_owner(&stored_run(1), &scope(), TOKEN, 9999).unwrap_err()).code,
            "GRAPH_SUBFLOW_LEASE_STALE"
        );
        let ended = StoredRun {
            status: "completed".into(),
            ..stored_run(1)
        };
        assert_eq!(
            business(require_active_owner(&ended, &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_RUN_TERMINATED"
        );
        assert_eq!(
            business(require_active_owner(&stored_run(2), &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        assert!(matches!(require_resumable_step_fence(1, 2), Ok(())));
        assert!(matches!(require_resumable_step_fence(2, 2), Ok(())));
        assert_eq!(
            business(require_resumable_step_fence(3, 2).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        assert_eq!(
            business(require_resumable_step_fence(0, 2).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
    }

    #[test]
    fn finished_checkpoint_is_terminal_even_when_generation_pin_or_owner_drifted() {
        let mut drifted_out = checkpoint_value(1);
        drifted_out["status"] = json!("finished");
        drifted_out["finishKey"] = json!("k-finish");
        drifted_out["currentNode"] = Value::Null;
        drifted_out["leaseGeneration"] = json!(7);
        drifted_out["pin"]["graphRevision"] = json!(9);
        let drifted = StoredRun {
            output: drifted_out,
            lease_fence: 3,
            lease_token: Some(hash_token("owner-2-token-0002")),
            lease_until: Some(50),
            ..stored_run(1)
        };
        assert_eq!(
            business(require_active_owner(&drifted, &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_RUN_TERMINATED"
        );
        assert_eq!(
            business(guard_parent(&drifted, &invoked(), &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_RUN_TERMINATED"
        );
        let mut unknown_out = checkpoint_value(1);
        unknown_out["status"] = json!("finished");
        unknown_out["finishKey"] = json!("k-finish");
        unknown_out["currentNode"] = Value::Null;
        let unknown_status = StoredRun {
            status: "waiting".into(),
            output: unknown_out,
            ..stored_run(1)
        };
        assert_eq!(
            business(require_active_owner(&unknown_status, &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_RUN_TERMINATED"
        );
        let mut coherent_out = checkpoint_value(1);
        coherent_out["status"] = json!("finished");
        coherent_out["finishKey"] = json!("k-finish");
        coherent_out["currentNode"] = Value::Null;
        let coherent = StoredRun {
            output: coherent_out,
            lease_token: Some(hash_token("owner-2-token-0002")),
            lease_until: Some(50),
            ..stored_run(1)
        };
        assert_eq!(
            business(require_active_owner(&coherent, &scope(), TOKEN, 100).unwrap_err()).code,
            "GRAPH_SUBFLOW_RUN_TERMINATED"
        );
    }

    #[test]
    fn persisted_step_round_trips_and_replays_at_resumable_fence_after_reacquire() {
        let pushed = invoked();
        let output = step_output(SubflowOperation::Invoke, TOKEN, 1, &pushed).unwrap();
        let step = parse_step(&output, 1).unwrap();
        assert_eq!(step.operation, SubflowOperation::Invoke);
        assert_eq!(step.owner_hash, hash_token(TOKEN));
        assert_eq!(step.lease_fence, 1);
        assert_eq!(step.stack, pushed);
        assert!(step_matches(&step, SubflowOperation::Invoke, TOKEN, 1, &pushed));
        assert!(step_matches(
            &step,
            SubflowOperation::Invoke,
            "owner-2-token-0002",
            2,
            &pushed
        ));
        assert!(!step_matches(
            &step,
            SubflowOperation::Invoke,
            "owner-2-token-0002",
            1,
            &pushed
        ));
        assert!(!step_matches(&step, SubflowOperation::Invoke, TOKEN, 0, &pushed));
        assert!(!step_matches(
            &step,
            SubflowOperation::Complete,
            TOKEN,
            2,
            &pushed
        ));
        let future = parse_step(
            &step_output(SubflowOperation::Invoke, TOKEN, 3, &pushed).unwrap(),
            3,
        )
        .unwrap();
        assert!(!step_matches(
            &future,
            SubflowOperation::Invoke,
            TOKEN,
            2,
            &pushed
        ));
        let unfenced = parse_step(
            &step_output(SubflowOperation::Invoke, TOKEN, 0, &pushed).unwrap(),
            0,
        )
        .unwrap();
        assert!(!step_matches(
            &unfenced,
            SubflowOperation::Invoke,
            TOKEN,
            2,
            &pushed
        ));
        let (done, _) = completed();
        assert!(!step_matches(
            &step,
            SubflowOperation::Invoke,
            TOKEN,
            2,
            &done
        ));
        assert_eq!(
            business(parse_step(&output, 2).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        let mut tampered = output.clone();
        tampered["stackDigest"] = json!("0".repeat(64));
        assert_eq!(
            business(parse_step(&tampered, 1).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        let mut foreign = output.clone();
        foreign["kind"] = json!("other");
        assert_eq!(
            business(parse_step(&foreign, 1).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
    }

    #[test]
    fn persisted_step_rejects_envelope_kind_mismatched_to_stack_operation() {
        let invoked_output = step_output(SubflowOperation::Invoke, TOKEN, 1, &invoked()).unwrap();
        assert!(parse_step(&invoked_output, 1).is_ok());
        let mut flipped = invoked_output.clone();
        flipped["kind"] = json!("graphSubflowComplete");
        assert_eq!(
            business(parse_step(&flipped, 1).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
        let (done, _) = completed();
        let completed_output = step_output(SubflowOperation::Complete, TOKEN, 1, &done).unwrap();
        assert!(parse_step(&completed_output, 1).is_ok());
        let mut flipped = completed_output;
        flipped["kind"] = json!("graphSubflowInvoke");
        assert_eq!(
            business(parse_step(&flipped, 1).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
    }

    #[test]
    fn persisted_gate_replays_only_matching_durable_row() {
        let pushed = invoked();
        let step = parse_step(
            &step_output(SubflowOperation::Invoke, TOKEN, 1, &pushed).unwrap(),
            1,
        )
        .unwrap();
        assert!(matches!(
            gate_step(
                Some(step.clone()),
                GraphSubflowTransition::Applied,
                SubflowOperation::Invoke,
                TOKEN,
                1,
                &pushed,
            )
            .unwrap(),
            StepGate::Replay
        ));
        match gate_step(
            Some(step.clone()),
            GraphSubflowTransition::Applied,
            SubflowOperation::Invoke,
            "owner-2-token-0002",
            1,
            &pushed,
        ) {
            Err(error) => assert_eq!(business(error).code, "GRAPH_SUBFLOW_REVISION_CONFLICT"),
            Ok(_) => panic!("expected GRAPH_SUBFLOW_REVISION_CONFLICT"),
        }
        assert!(matches!(
            gate_step(
                Some(step.clone()),
                GraphSubflowTransition::Applied,
                SubflowOperation::Invoke,
                "owner-2-token-0002",
                2,
                &pushed,
            )
            .unwrap(),
            StepGate::Replay
        ));
        let (done, _) = completed();
        let done_step = parse_step(
            &step_output(SubflowOperation::Complete, TOKEN, 1, &done).unwrap(),
            1,
        )
        .unwrap();
        for transition in [
            GraphSubflowTransition::Replayed,
            GraphSubflowTransition::Applied,
        ] {
            assert!(matches!(
                gate_step(
                    Some(done_step.clone()),
                    transition,
                    SubflowOperation::Complete,
                    "owner-2-token-0002",
                    2,
                    &done,
                )
                .unwrap(),
                StepGate::Replay
            ));
        }
        let future = parse_step(
            &step_output(SubflowOperation::Invoke, TOKEN, 3, &pushed).unwrap(),
            3,
        )
        .unwrap();
        match gate_step(
            Some(future),
            GraphSubflowTransition::Replayed,
            SubflowOperation::Invoke,
            "owner-2-token-0002",
            2,
            &pushed,
        ) {
            Err(error) => assert_eq!(business(error).code, "GRAPH_SUBFLOW_REVISION_CONFLICT"),
            Ok(_) => panic!("expected GRAPH_SUBFLOW_REVISION_CONFLICT"),
        }
        match gate_step(
            None,
            GraphSubflowTransition::Replayed,
            SubflowOperation::Invoke,
            TOKEN,
            1,
            &pushed,
        ) {
            Err(error) => assert_eq!(business(error).code, "GRAPH_SUBFLOW_REVISION_CONFLICT"),
            Ok(_) => panic!("expected GRAPH_SUBFLOW_REVISION_CONFLICT"),
        }
        assert!(matches!(
            gate_step(
                None,
                GraphSubflowTransition::Applied,
                SubflowOperation::Invoke,
                TOKEN,
                1,
                &pushed,
            )
            .unwrap(),
            StepGate::Insert(_)
        ));
    }

    #[test]
    fn fresh_complete_allows_invoke_from_prior_lease_owner_after_transfer() {
        let pushed = invoked();
        let step = parse_step(
            &step_output(SubflowOperation::Invoke, TOKEN, 1, &pushed).unwrap(),
            1,
        )
        .unwrap();
        assert!(has_exact_invoke(std::slice::from_ref(&step.stack), &pushed));
        assert!(require_resumable_step_fence(step.lease_fence, 2).is_ok());
        assert!(!step_matches(
            &step,
            SubflowOperation::Invoke,
            "owner-2-token-0002",
            1,
            &pushed
        ));
        let (done, _) = completed();
        assert!(matches!(
            gate_step(
                None,
                GraphSubflowTransition::Applied,
                SubflowOperation::Complete,
                "owner-2-token-0002",
                2,
                &done,
            )
            .unwrap(),
            StepGate::Insert(_)
        ));
        assert!(!has_exact_invoke(std::slice::from_ref(&step.stack), &done));
        assert_eq!(
            business(require_resumable_step_fence(3, 2).unwrap_err()).code,
            "GRAPH_SUBFLOW_SOURCE_INVALID"
        );
    }

    #[test]
    fn subflow_step_sql_uses_isolated_table_and_debug_redacts_persisted_data() {
        for sql in [STEP_BY_KEY, STEP_MAX_SEQ, LATEST_STEP, INVOKE_STEPS, INSERT_STEP] {
            assert!(sql.contains("workflow_graph_subflow_steps"));
            assert!(!sql.contains("workflow_graph_run_steps"));
        }
        let run_debug = format!("{:?}", stored_run(1));
        assert!(!run_debug.contains(&hash_token(TOKEN)));
        assert!(!run_debug.contains("company-1"));
        let pushed = invoked();
        let step = parse_step(
            &step_output(SubflowOperation::Invoke, TOKEN, 1, &pushed).unwrap(),
            1,
        )
        .unwrap();
        let step_debug = format!("{:?}", step);
        assert!(!step_debug.contains(&hash_token(TOKEN)));
        assert!(!step_debug.contains("hello"));
        assert!(!step_debug.contains(&pushed.encode().unwrap()));
    }

    #[test]
    fn persisted_invoke_retry_stays_bound_to_original_child_pin_after_upgrade() {
        let step = parse_step(
            &step_output(SubflowOperation::Invoke, TOKEN, 1, &invoked()).unwrap(),
            1,
        )
        .unwrap();
        assert!(require_persisted_pin_bound(&step, &contract("w-sub")).is_ok());
        let upgraded = SubflowContract::new(
            "w-sub",
            4,
            &dig('b'),
            "company-1",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        assert_eq!(
            business(require_persisted_pin_bound(&step, &upgraded).unwrap_err()).code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let substituted = SubflowContract::new(
            "w-sub",
            3,
            &dig('b'),
            "company-1",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        assert_eq!(
            business(require_persisted_pin_bound(&step, &substituted).unwrap_err()).code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let (done, _) = completed();
        let done_step = parse_step(
            &step_output(SubflowOperation::Complete, TOKEN, 1, &done).unwrap(),
            1,
        )
        .unwrap();
        assert!(require_persisted_pin_bound(&done_step, &contract("w-sub")).is_ok());
        assert_eq!(
            business(require_persisted_pin_bound(&done_step, &upgraded).unwrap_err()).code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let mut legacy_value = serde_json::from_str::<Value>(&done.encode().unwrap()).unwrap();
        legacy_value.as_object_mut().unwrap().remove("lastFrame");
        let legacy = SubflowStack::parse(&legacy_value.to_string()).unwrap();
        let legacy_step = parse_step(
            &step_output(SubflowOperation::Complete, TOKEN, 1, &legacy).unwrap(),
            1,
        )
        .unwrap();
        assert_eq!(
            business(require_persisted_pin_bound(&legacy_step, &upgraded).unwrap_err()).code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            business(require_persisted_pin_bound(&legacy_step, &contract("w-sub")).unwrap_err())
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
    }

    #[test]
    fn persisted_restart_rejects_reduced_parent_privilege_and_superseded_root_pin() {
        let step = parse_step(
            &step_output(SubflowOperation::Invoke, TOKEN, 1, &invoked()).unwrap(),
            1,
        )
        .unwrap();
        assert_eq!(step.stack, invoked());
        assert_eq!(
            require_root_privilege_bound(&step.stack, &trusted_root(), &scope()),
            Ok(())
        );
        for ceiling in [Privilege::Viewer, Privilege::Operator] {
            let reduced = root_contract("w-root", 1, &dig('0'), "company-1", ceiling);
            assert_eq!(
                require_root_privilege_bound(&step.stack, &reduced, &scope())
                    .unwrap_err()
                    .code,
                "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
            );
        }
        for superseded in [
            root_contract(
                "w-root",
                2,
                &dig('0'),
                "company-1",
                Privilege::Administrator,
            ),
            root_contract(
                "w-root",
                1,
                &dig('b'),
                "company-1",
                Privilege::Administrator,
            ),
        ] {
            assert_eq!(
                require_root_privilege_bound(&step.stack, &superseded, &scope())
                    .unwrap_err()
                    .code,
                "GRAPH_SUBFLOW_PIN_MISMATCH"
            );
        }
    }

    #[test]
    fn complete_stays_bound_to_pinned_child_on_retry_and_after_upgrade() {
        let invoke_step = parse_step(
            &step_output(SubflowOperation::Invoke, TOKEN, 1, &invoked()).unwrap(),
            1,
        )
        .unwrap();
        let (done, _) = completed();
        let done_step = parse_step(
            &step_output(SubflowOperation::Complete, TOKEN, 1, &done).unwrap(),
            1,
        )
        .unwrap();
        let upgraded = SubflowContract::new(
            "w-sub",
            4,
            &dig('b'),
            "company-1",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        assert_eq!(
            business(
                require_complete_pin_bound(Some(&done_step), Some(&done_step), &upgraded)
                    .unwrap_err()
            )
            .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            business(require_complete_pin_bound(None, Some(&invoke_step), &upgraded).unwrap_err())
                .code,
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert!(
            require_complete_pin_bound(Some(&done_step), Some(&invoke_step), &contract("w-sub")).is_ok()
        );
        assert!(
            require_complete_pin_bound(None, Some(&invoke_step), &contract("w-sub")).is_ok()
        );
        assert!(require_complete_pin_bound(None, None, &upgraded).is_ok());
    }
}

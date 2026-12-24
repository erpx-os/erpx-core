use crate::agent_supplementary_menu::ApprovedByScope;
use crate::graph_approval::grant_approved_vip_reward;
use crate::graph_subflow::{
    CompleteSubflowCommand, CompleteSubflowResult, InvokeSubflowCommand, PgGraphSubflowCommands,
    SubflowLease,
};
use crate::pos_events::SettledSaleEvent;
use erpx_crm_server::public::vip_reward::RewardError;
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::graph::{EdgeKind, GraphDocument, NodeKind};
use erpx_workflow_server::public::graph_approval::{
    ApprovalScope, ApprovalState, PgGraphApprovalStore,
};
use erpx_workflow_server::public::graph_inbox::{EnterArgs, suspend};

use erpx_workflow_server::public::graph_join::{GraphJoin, GraphJoinScope, PgGraphJoinStore};
use erpx_workflow_server::public::graph_migration::{GraphMigrationScope, PgGraphMigrationStore};
use erpx_workflow_server::public::graph_revision::{GraphRevision, PgGraphRevisionStore};
use erpx_workflow_server::public::default_workflow::{
    Catalogue, PgDefaultWorkflowSelectionStore, Plan as SelectionPlan, Selection,
    SelectionStore, plan as selection_plan,
};
use erpx_workflow_server::public::graph_run::RunCompleteStepArgs;
use erpx_workflow_server::public::graph_run::{
    CheckpointState, CheckpointStatus, GraphRun, GraphRunScope, PgGraphRunStore,
};
use erpx_workflow_server::public::graph_subflow::{
    GraphSubflowScope, InputBinding, OutputBinding, PgGraphSubflowStore, SubflowContract,
    SubflowInvocation, SubflowStack,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool, Row};
use std::{collections::BTreeMap, future::Future, pin::Pin};

type Error = PgTransactionError<BusinessError>;

const MAX_SPAN_MS: i64 = 3_600_000;
const MAX_CLOCK: i64 = 9_007_199_254_740_991;
const MAX_STEPS_PER_RUN: usize = 512;
const MAX_SCOPES: usize = 512;
const MAX_BRANCH_OUTPUT_BYTES: usize = 524_288;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RESUME_INVALID",
        "A resume worker with a valid owner token, lease span, step budget, and scope limit is required.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_RESUME_SOURCE_INVALID",
        "The stored graph run does not match its pinned graph revision.",
    )
}

pub const EXECUTE_PERMISSION: &str = "workflow.graph.execute";

fn expired() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_RESUME_CONTEXT_EXPIRED",
        "The trusted execution authority is no longer current.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_RESUME_SCOPE_MISMATCH",
        "The graph run is outside the trusted execution authority scope.",
    )
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_RESUME_PERMISSION_REQUIRED",
        "The trusted execution authority does not grant graph run execution.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn ok_token(value: &str) -> bool {
    (16..=200).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResumeConfig {
    pub owner_token: String,
    pub lease_span_ms: i64,
    pub max_steps_per_run: usize,
    pub limit: usize,
}

impl ResumeConfig {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_token(&self.owner_token)
            && (1..=MAX_SPAN_MS).contains(&self.lease_span_ms)
            && (1..=MAX_STEPS_PER_RUN).contains(&self.max_steps_per_run)
            && (1..=MAX_SCOPES).contains(&self.limit)
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    fn lease_until(&self, now: i64) -> Result<i64, BusinessError> {
        now.checked_add(self.lease_span_ms)
            .filter(|deadline| *deadline <= MAX_CLOCK)
            .ok_or_else(invalid)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExecutionAuthority {
    pub actor: String,
    pub company: CompanyId,
    pub product: String,
    pub workflows: Vec<String>,
    pub permissions: Vec<String>,
    pub expires_at: i64,
}

impl ExecutionAuthority {
    pub fn from_work(
        current: &AuthorizedWorkContext,
        product: String,
        workflows: Vec<String>,
    ) -> Self {
        Self {
            actor: current.user_id().as_str().to_owned(),
            company: current.selection().workspace().company_id.clone(),
            product,
            workflows,
            permissions: current.command_iam_metadata().permissions.clone(),
            expires_at: current.expires_at(),
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(&self.actor)
            && ok_id(self.company.as_str())
            && ok_id(&self.product)
            && self.expires_at > 0
            && self.workflows.iter().all(|workflow| ok_id(workflow))
            && self.permissions.iter().all(|permission| ok_id(permission))
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

pub fn authorize_execution(
    authority: &ExecutionAuthority,
    scope: &GraphRunScope,
    now: i64,
) -> Result<(), BusinessError> {
    scope.validate()?;
    authority.validate()?;
    if now <= 0 {
        return Err(invalid());
    }
    if authority.expires_at <= now {
        return Err(expired());
    }
    if authority.company != scope.company || authority.product != scope.product {
        return Err(scope_mismatch());
    }
    if !authority.workflows.iter().any(|w| w == &scope.workflow) {
        return Err(scope_mismatch());
    }
    if !authority
        .permissions
        .iter()
        .any(|permission| permission == EXECUTE_PERMISSION)
    {
        return Err(permission_required());
    }
    Ok(())
}

fn execution_current(authority: &ExecutionAuthority, scope: &GraphRunScope, now: i64) -> bool {
    authorize_execution(authority, scope, now).is_ok()
}

fn lease_fresh(run: &GraphRun, config: &ResumeConfig, now: i64) -> bool {
    now > 0
        && run.lease_until.is_some_and(|until| until > now)
        && run
            .lease_token
            .as_ref()
            .is_some_and(|token| token == &config.owner_token)
}

fn leased(mut run: GraphRun, config: &ResumeConfig) -> GraphRun {
    if run.lease_token.is_none() && run.lease_until.is_some() {
        run.lease_token = Some(config.owner_token.clone());
    }
    run
}

fn token_digest(token: &str) -> String {
    let mut key = String::with_capacity(64);
    for byte in Sha256::digest(token.as_bytes()).iter() {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

fn owned_live_lease(run: &GraphRun, config: &ResumeConfig, now: i64) -> bool {
    let digest = token_digest(&config.owner_token);
    now > 0
        && run.checkpoint.status() == CheckpointStatus::Running
        && run.lease_until.is_some_and(|until| until > now)
        && run
            .lease_token
            .as_deref()
            .is_some_and(|token| token == digest.as_str() || token == config.owner_token)
}

fn renewed(
    run: &GraphRun,
    stored_token: Option<&str>,
    config: &ResumeConfig,
    now: i64,
    lease_until: i64,
) -> Option<GraphRun> {
    let mut candidate = run.clone();
    candidate.lease_token = stored_token.map(str::to_owned);
    if !owned_live_lease(&candidate, config, now) {
        return None;
    }
    candidate.lease_token = Some(config.owner_token.clone());
    candidate.lease_until = Some(lease_until);
    candidate.updated_at = now;
    Some(candidate)
}

fn snapshot_current(run: &GraphRun, stored: &GraphRun) -> bool {
    stored.status == "running"
        && run.company == stored.company
        && run.product == stored.product
        && run.workflow == stored.workflow
        && run.run_key == stored.run_key
        && run.version == stored.version
        && run.lease_fence == stored.lease_fence
        && run.checkpoint == stored.checkpoint
}

fn pinned(run: &GraphRun, revision: &GraphRevision) -> bool {
    revision.company == run.company
        && revision.product == run.product
        && revision.workflow == run.workflow
        && revision.version == run.version
        && run.checkpoint.scope().tenant_id() == run.company.as_str()
        && run.checkpoint.scope().run_id() == run.run_key
        && run.checkpoint.pin().graph_id() == run.workflow
        && u64::try_from(run.version).ok() == Some(run.checkpoint.pin().graph_revision())
}

async fn snapshot_unchanged(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    scope: &GraphRunScope,
    run: &GraphRun,
) -> Result<bool, Error> {
    let mut tx = pool.begin().await?;
    let stored = runs.load(&mut *tx, scope).await?;
    let now = db_now_conn(&mut *tx).await?;
    tx.rollback().await?;
    Ok(stored.is_some_and(|stored| {
        snapshot_current(run, &stored) && stored.lease_until.is_some_and(|until| until > now)
    }))
}

fn installation_current(
    run: &GraphRun,
    selection: Option<&Selection>,
    catalogue: &Catalogue,
) -> bool {
    let Some(selection) = selection else {
        return false;
    };
    if selection.validate().is_err()
        || selection.product != run.product
        || selection.workflow != run.workflow
        || selection.version != run.version
    {
        return false;
    }
    matches!(
        selection_plan(&run.product, catalogue, Some(selection)),
        Ok(SelectionPlan::Keep(_)) | Ok(SelectionPlan::Current(_))
    )
}

async fn installation_unchanged(
    pool: &PgPool,
    scope: &GraphRunScope,
    run: &GraphRun,
    catalogue: &Catalogue,
) -> Result<bool, Error> {
    let mut tx = pool.begin().await?;
    let mut store = PgDefaultWorkflowSelectionStore::new();
    let selection = store
        .current(&mut *tx, &scope.company, &scope.product)
        .await?;
    tx.rollback().await?;
    Ok(installation_current(run, selection.as_ref(), catalogue))
}

fn digest(parts: &[&str]) -> String {
    let mut bytes: Vec<u8> = Vec::new();
    for part in parts {
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0);
    }
    let mut key = String::with_capacity(68);
    for byte in Sha256::digest(&bytes).iter() {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

fn scope_parts(scope: &GraphRunScope) -> [&str; 4] {
    [
        scope.company.as_str(),
        scope.product.as_str(),
        scope.workflow.as_str(),
        scope.run_key.as_str(),
    ]
}

pub fn step_key(scope: &GraphRunScope, node_id: &str, completed_steps: usize) -> String {
    let count = completed_steps.to_string();
    let mut parts = scope_parts(scope).to_vec();
    parts.push(node_id);
    parts.push(&count);
    format!("grs:{}", digest(&parts))
}

pub fn finish_key(scope: &GraphRunScope, completed_steps: usize) -> String {
    let count = completed_steps.to_string();
    let mut parts = scope_parts(scope).to_vec();
    parts.push("finish");
    parts.push(&count);
    format!("grf:{}", digest(&parts))
}

pub use erpx_workflow_server::public::graph_run::branch_key;

pub fn branch_step_key(
    scope: &GraphRunScope,
    join_id: &str,
    iteration: u32,
    branch_id: &str,
    step_seq: i64,
    node_id: &str,
) -> String {
    let iteration = iteration.to_string();
    let seq = step_seq.to_string();
    let mut parts = scope_parts(scope).to_vec();
    parts.push("branch-step");
    parts.push(join_id);
    parts.push(&iteration);
    parts.push(branch_id);
    parts.push(&seq);
    parts.push(node_id);
    format!("gbs:{}", digest(&parts))
}

pub fn subflow_step_key(scope: &GraphRunScope, node_id: &str, completed_steps: usize) -> String {
    let count = completed_steps.to_string();
    let mut parts = scope_parts(scope).to_vec();
    parts.push("subflow-step");
    parts.push(node_id);
    parts.push(&count);
    format!("gsf:{}", digest(&parts))
}

pub fn subflow_complete_key(
    scope: &GraphRunScope,
    node_id: &str,
    completed_steps: usize,
) -> String {
    let count = completed_steps.to_string();
    let mut parts = scope_parts(scope).to_vec();
    parts.push("subflow-complete");
    parts.push(node_id);
    parts.push(&count);
    format!("gsc:{}", digest(&parts))
}

fn same_scope(run: &GraphRun, scope: &GraphRunScope) -> bool {
    run.company == scope.company
        && run.product == scope.product
        && run.workflow == scope.workflow
        && run.run_key == scope.run_key
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Plan {
    Terminal,
    Finish,
    Execute(String),
    Split(String),
    Join(String),
    Subflow(String),
}

fn plan(run: &GraphRun, document: &GraphDocument) -> Result<Plan, BusinessError> {
    run.validate().map_err(|_| source_invalid())?;
    let checkpoint = &run.checkpoint;
    checkpoint
        .verify_document(document)
        .map_err(|_| source_invalid())?;
    let version = u64::try_from(run.version).map_err(|_| source_invalid())?;
    let revision = u64::try_from(run.cursor_seq).map_err(|_| source_invalid())?;
    let cursor_coherent = if checkpoint.revision() == 0 {
        run.cursor_node.is_none() || run.cursor_node.as_deref() == checkpoint.current_node()
    } else {
        run.cursor_node.as_deref() == checkpoint.current_node()
    };
    let coherent = checkpoint.scope().tenant_id() == run.company.as_str()
        && checkpoint.scope().run_id() == run.run_key
        && checkpoint.pin().graph_id() == run.workflow
        && checkpoint.pin().graph_revision() == version
        && checkpoint.revision() == revision
        && cursor_coherent
        && u64::try_from(run.lease_fence).ok() == Some(checkpoint.lease_generation());
    if !coherent {
        return Err(source_invalid());
    }
    if checkpoint.is_finished()
        || matches!(run.status.as_str(), "completed" | "failed" | "cancelled")
    {
        return Ok(Plan::Terminal);
    }
    let Some(current) = checkpoint.current_node() else {
        return Ok(Plan::Finish);
    };
    if checkpoint.is_completed(current) {
        return Ok(Plan::Terminal);
    }
    let node = document.node(current).ok_or_else(source_invalid)?;
    if node.kind == NodeKind::End {
        return Ok(Plan::Finish);
    }
    if node.kind == NodeKind::Split {
        return Ok(Plan::Split(current.to_owned()));
    }
    if node.kind == NodeKind::Join {
        return Ok(Plan::Join(current.to_owned()));
    }
    if node.kind == NodeKind::Subflow {
        return Ok(Plan::Subflow(current.to_owned()));
    }
    Ok(Plan::Execute(current.to_owned()))
}

fn edge_ok(document: &GraphDocument, from: &str, to: &str) -> bool {
    document
        .edges
        .iter()
        .any(|edge| edge.from == from && edge.to == to)
}

fn ok_branch(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn next_targets(document: &GraphDocument, from: &str) -> Vec<String> {
    let mut targets: Vec<String> = Vec::new();
    for edge in &document.edges {
        if edge.kind == EdgeKind::Next && edge.from == from && !targets.contains(&edge.to) {
            targets.push(edge.to.clone());
        }
    }
    targets
}

fn split_spec(
    document: &GraphDocument,
    node_id: &str,
) -> Result<(String, Vec<String>), BusinessError> {
    let node = document.node(node_id).ok_or_else(source_invalid)?;
    if node.kind != NodeKind::Split {
        return Err(source_invalid());
    }
    let join_id = node
        .config
        .as_ref()
        .and_then(|config| config.get("join"))
        .and_then(|join| join.as_str())
        .filter(|join| ok_branch(join))
        .ok_or_else(source_invalid)?;
    let join = document.node(join_id).ok_or_else(source_invalid)?;
    if join.kind != NodeKind::Join {
        return Err(source_invalid());
    }
    let branches = next_targets(document, node_id);
    if branches.len() < 2
        || branches.len() > 512
        || branches.iter().any(|branch| {
            !ok_branch(branch) || branch == join_id || document.node(branch).is_none()
        })
    {
        return Err(source_invalid());
    }
    Ok((join_id.to_owned(), branches))
}

fn join_next(document: &GraphDocument, node_id: &str) -> Result<String, BusinessError> {
    let node = document.node(node_id).ok_or_else(source_invalid)?;
    if node.kind != NodeKind::Join {
        return Err(source_invalid());
    }
    let targets = next_targets(document, node_id);
    if targets.len() != 1 || document.node(&targets[0]).is_none() {
        return Err(source_invalid());
    }
    Ok(targets.into_iter().next().unwrap())
}

pub use erpx_workflow_server::public::graph::SubflowPin;

pub fn subflow_pin(document: &GraphDocument, node_id: &str) -> Result<SubflowPin, BusinessError> {
    document.subflow_pin(node_id).ok_or_else(source_invalid)
}

fn verify_child_revision(
    scope: &GraphRunScope,
    stored: Option<&GraphRevision>,
    pin: &SubflowPin,
) -> Result<(), BusinessError> {
    let stored = stored.ok_or_else(source_invalid)?;
    if stored.company != scope.company
        || stored.product != scope.product
        || stored.workflow != pin.workflow_id
        || stored.version != i64::from(pin.version)
    {
        return Err(source_invalid());
    }
    stored.validate().map_err(|_| source_invalid())?;
    let text = stored.document.encode().map_err(|_| source_invalid())?;
    let digest = PgGraphSubflowStore::pin_digest(&text).map_err(|_| source_invalid())?;
    if digest != pin.digest {
        return Err(source_invalid());
    }
    Ok(())
}

async fn verify_stored_child(
    pool: &PgPool,
    revisions: &PgGraphRevisionStore,
    scope: &GraphRunScope,
    pin: &SubflowPin,
) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    let stored = revisions
        .revision(
            &mut *tx,
            &scope.company,
            &scope.product,
            &pin.workflow_id,
            i64::from(pin.version),
        )
        .await?;
    let verified = verify_child_revision(scope, stored.as_ref(), pin);
    tx.rollback().await?;
    verified.map_err(|error| Error::from(error))
}

fn branch_shape_ok(document: &GraphDocument, branch_id: &str, join_id: &str) -> bool {
    let Some(node) = document.node(branch_id) else {
        return false;
    };
    if !matches!(node.kind, NodeKind::Task | NodeKind::Approval) {
        return false;
    }
    let targets = next_targets(document, branch_id);
    targets.len() == 1 && targets[0] == join_id
}

fn branch_shapes_supported(document: &GraphDocument, branches: &[String], join_id: &str) -> bool {
    !branches.is_empty()
        && branches
            .iter()
            .all(|branch| branch_shape_ok(document, branch, join_id))
}

fn branch_path(
    document: &GraphDocument,
    split_id: &str,
    branch_id: &str,
    join_id: &str,
) -> Option<Vec<String>> {
    if !next_targets(document, split_id)
        .iter()
        .any(|target| target == branch_id)
    {
        return None;
    }
    let mut path: Vec<String> = Vec::new();
    let mut current = branch_id.to_owned();
    loop {
        if path.len() >= MAX_STEPS_PER_RUN || path.contains(&current) {
            return None;
        }
        let node = document.node(&current)?;
        if !matches!(node.kind, NodeKind::Task | NodeKind::Approval) {
            return None;
        }
        path.push(current.clone());
        let targets = next_targets(document, &current);
        if targets.len() != 1 {
            return None;
        }
        if targets[0] == join_id {
            return Some(path);
        }
        current = targets[0].clone();
    }
}

fn branch_paths_supported(
    document: &GraphDocument,
    split_id: &str,
    branches: &[String],
    join_id: &str,
) -> bool {
    !branches.is_empty()
        && branches
            .iter()
            .all(|branch| branch_path(document, split_id, branch, join_id).is_some())
}

#[derive(Clone, Debug, PartialEq)]
struct BranchHistory {
    company: String,
    product: String,
    workflow: String,
    run_key: String,
    join_id: String,
    iteration: u32,
    branch_id: String,
    seq: i64,
    step_key: String,
    node_id: String,
    next_node: Option<String>,
    output: String,
}

fn output_storable(output: &str) -> bool {
    serde_json::to_string(&Value::String(output.to_owned()))
        .is_ok_and(|text| text.len() <= MAX_BRANCH_OUTPUT_BYTES)
}

fn branch_history_ok(
    document: &GraphDocument,
    scope: &GraphRunScope,
    join_id: &str,
    iteration: u32,
    branch_id: &str,
    path: &[String],
    history: &[BranchHistory],
) -> bool {
    if history.len() > path.len() {
        return false;
    }
    history.iter().enumerate().all(|(index, step)| {
        let expected_next = if index + 1 < path.len() {
            path[index + 1].as_str()
        } else {
            join_id
        };
        step.company == scope.company.as_str()
            && step.product == scope.product
            && step.workflow == scope.workflow
            && step.run_key == scope.run_key
            && step.join_id == join_id
            && step.iteration == iteration
            && step.branch_id == branch_id
            && step.seq == index as i64 + 1
            && step.node_id == path[index]
            && step.step_key
                == branch_step_key(scope, join_id, iteration, branch_id, step.seq, &path[index])
            && step.next_node.as_deref() == Some(expected_next)
            && next_targets(document, &step.node_id)
                .iter()
                .any(|target| target.as_str() == expected_next)
            && output_storable(&step.output)
    })
}

fn receipt_key<'a>(join: &'a GraphJoin, branch_id: &str) -> Option<&'a str> {
    join.state
        .receipts()
        .iter()
        .find(|receipt| receipt.branch() == branch_id)
        .map(|receipt| receipt.key())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BranchGate {
    Skip,
    Execute,
    Conflict,
}

fn branch_gate(existing: Option<&str>, expected_key: &str) -> BranchGate {
    match existing {
        Some(key) if key == expected_key => BranchGate::Skip,
        Some(_) => BranchGate::Conflict,
        None => BranchGate::Execute,
    }
}

fn skip_complete(gate: BranchGate, history_len: usize, path_len: usize) -> bool {
    gate == BranchGate::Skip && path_len > 0 && history_len == path_len
}

fn done_confirmed(next_matches: bool, edge_ok: bool, storable: bool) -> bool {
    next_matches && edge_ok && storable
}

fn pick_iteration(
    joins: &[(String, u32, Vec<String>)],
    join_id: &str,
    branches: &[String],
) -> Option<u32> {
    let mut sorted = branches.to_vec();
    sorted.sort();
    let mut latest: Option<u32> = None;
    for (node_id, iteration, expected) in joins {
        if node_id != join_id {
            continue;
        }
        if expected == &sorted {
            return Some(*iteration);
        }
        latest = Some(latest.map_or(*iteration, |current| current.max(*iteration)));
    }
    latest
        .map(|iteration| iteration.checked_add(1))
        .unwrap_or(Some(0))
}

fn latest_iteration(joins: &[(String, u32, Vec<String>)], join_id: &str) -> Option<u32> {
    joins
        .iter()
        .filter(|(node_id, _, _)| node_id == join_id)
        .map(|(_, iteration, _)| *iteration)
        .max()
}

fn matching_iterations(
    joins: &[(String, u32, Vec<String>)],
    join_id: &str,
    branches: &[String],
) -> Vec<u32> {
    let mut sorted = branches.to_vec();
    sorted.sort();
    let mut matching: Vec<u32> = joins
        .iter()
        .filter(|(node_id, _, expected)| node_id == join_id && expected == &sorted)
        .map(|(_, iteration, _)| *iteration)
        .collect();
    matching.sort_unstable();
    matching.dedup();
    matching
}

fn epoch_fork_iteration(
    joins: &[(String, u32, Vec<String>)],
    join_id: &str,
    branches: &[String],
    highest_matching_stale: bool,
) -> Option<u32> {
    match matching_iterations(joins, join_id, branches).last() {
        Some(highest) if !highest_matching_stale => Some(*highest),
        Some(_) => latest_iteration(joins, join_id).and_then(|iteration| iteration.checked_add(1)),
        None => pick_iteration(joins, join_id, branches),
    }
}

fn join_scope_of(scope: &GraphRunScope, join_id: &str, iteration: u32) -> GraphJoinScope {
    GraphJoinScope {
        company: scope.company.clone(),
        product: scope.product.clone(),
        workflow: scope.workflow.clone(),
        run_key: scope.run_key.clone(),
        node_id: join_id.to_owned(),
        iteration,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PersistErr {
    LeaseHeld,
    Stale,
    EpochStale,
    StepConflict,
    Terminated,
    Denied,
    Missing,
    Invalid,
    Propagate,
}

fn isolated_code(code: &str) -> bool {
    matches!(
        code,
        "GRAPH_RUN_INVALID"
            | "GRAPH_RUN_SOURCE_INVALID"
            | "GRAPH_REVISION_INVALID"
            | "GRAPH_REVISION_SOURCE_INVALID"
            | "GRAPH_CHECKPOINT_PIN_MISMATCH"
            | "GRAPH_CHECKPOINT_STATE_INVALID"
            | "GRAPH_RESUME_SOURCE_INVALID"
            | "GRAPH_JOIN_SOURCE_INVALID"
    )
}

fn persist_err(error: &Error) -> PersistErr {
    match error {
        Error::Business(error) => match error.code {
            "GRAPH_RUN_LEASE_HELD" | "GRAPH_CHECKPOINT_LEASE_HELD" => PersistErr::LeaseHeld,
            "GRAPH_RUN_NOT_FOUND" => PersistErr::Missing,
            "GRAPH_CHECKPOINT_SCOPE_MISMATCH" => PersistErr::Denied,
            "GRAPH_RUN_STEP_CONFLICT"
            | "GRAPH_JOIN_STEP_CONFLICT"
            | "GRAPH_CHECKPOINT_OUTPUT_INVALID" => PersistErr::StepConflict,
            "GRAPH_RUN_TERMINATED"
            | "GRAPH_CHECKPOINT_TERMINATED"
            | "GRAPH_JOIN_RUN_TERMINATED" => PersistErr::Terminated,
            "GRAPH_JOIN_LEASE_STALE"
            | "GRAPH_JOIN_REVISION_CONFLICT"
            | "GRAPH_JOIN_RUN_NOT_RUNNING"
            | "GRAPH_JOIN_STEP_CURSOR_CONFLICT" => PersistErr::Stale,
            "GRAPH_JOIN_EPOCH_STALE" => PersistErr::EpochStale,
            "GRAPH_JOIN_RUN_NOT_FOUND" | "GRAPH_MIGRATION_RUN_NOT_FOUND" => PersistErr::Missing,
            "GRAPH_JOIN_NOT_FOUND"
            | "GRAPH_JOIN_CONFLICT"
            | "GRAPH_JOIN_INPUT_INVALID"
            | "GRAPH_JOIN_LIMIT_INVALID"
            | "GRAPH_JOIN_BRANCH_UNKNOWN"
            | "GRAPH_JOIN_SCOPE_MISMATCH"
            | "GRAPH_JOIN_STATE_INVALID"
            | "GRAPH_JOIN_TERMINATED"
            | "GRAPH_JOIN_STEP_INVALID"
            | "GRAPH_JOIN_ALREADY_JOINED"
            | "GRAPH_JOIN_INVALID"
            | "GRAPH_JOIN_BRANCH_RECEIVED"
            | "GRAPH_JOIN_LEGACY_RECEIPTS_BLOCKED"
            | "GRAPH_MIGRATION_SOURCE_INVALID"
            | "GRAPH_JOIN_SOURCE_INVALID" => PersistErr::Invalid,
            "GRAPH_RUN_LEASE_STALE"
            | "GRAPH_RUN_REVISION_CONFLICT"
            | "GRAPH_RUN_STALE_VERSION"
            | "GRAPH_CHECKPOINT_REVISION_CONFLICT"
            | "GRAPH_CHECKPOINT_LEASE_FENCED" => PersistErr::Stale,
            code if isolated_code(code) => PersistErr::Invalid,
            _ => PersistErr::Propagate,
        },
        Error::Persistence(_) => PersistErr::Propagate,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BranchContext {
    pub join_id: String,
    pub iteration: u32,
    pub branch_id: String,
    pub seq: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NodeStep {
    pub scope: GraphRunScope,
    pub node_id: String,
    pub step_key: String,
    pub revision: u64,
    pub prior_outputs: Vec<(String, String)>,
    pub branch: Option<BranchContext>,
}

fn node_step(run: &GraphRun, scope: &GraphRunScope, node_id: &str) -> NodeStep {
    NodeStep {
        scope: scope.clone(),
        node_id: node_id.to_owned(),
        step_key: step_key(scope, node_id, run.checkpoint.steps().len()),
        revision: run.checkpoint.revision(),
        prior_outputs: run
            .checkpoint
            .steps()
            .iter()
            .map(|step| (step.node_id().to_owned(), step.output().to_owned()))
            .collect(),
        branch: None,
    }
}

fn branch_step(
    run: &GraphRun,
    scope: &GraphRunScope,
    join_id: &str,
    iteration: u32,
    branch_id: &str,
) -> NodeStep {
    NodeStep {
        scope: scope.clone(),
        node_id: branch_id.to_owned(),
        step_key: branch_step_key(scope, join_id, iteration, branch_id, 1, branch_id),
        revision: run.checkpoint.revision(),
        prior_outputs: run
            .checkpoint
            .steps()
            .iter()
            .map(|step| (step.node_id().to_owned(), step.output().to_owned()))
            .collect(),
        branch: Some(BranchContext {
            join_id: join_id.to_owned(),
            iteration,
            branch_id: branch_id.to_owned(),
            seq: 1,
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn branch_resume_step(
    run: &GraphRun,
    scope: &GraphRunScope,
    join_id: &str,
    iteration: u32,
    branch_id: &str,
    index: usize,
    node_id: &str,
    branch_prior: &[(String, String)],
) -> NodeStep {
    let seq = i64::try_from(index + 1).unwrap_or(i64::MAX);
    let mut prior_outputs: Vec<(String, String)> = run
        .checkpoint
        .steps()
        .iter()
        .map(|step| (step.node_id().to_owned(), step.output().to_owned()))
        .collect();
    prior_outputs.extend(branch_prior.iter().cloned());
    NodeStep {
        scope: scope.clone(),
        node_id: node_id.to_owned(),
        step_key: branch_step_key(scope, join_id, iteration, branch_id, seq, node_id),
        revision: run.checkpoint.revision(),
        prior_outputs,
        branch: Some(BranchContext {
            join_id: join_id.to_owned(),
            iteration,
            branch_id: branch_id.to_owned(),
            seq,
        }),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApprovalSuspension {
    pub approver_user_id: String,
    pub approver_pool: Vec<String>,
    pub requester_user_id: String,
    pub assignee_user_id: Option<String>,
    pub phase: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StepEffect {
    Done {
        output: String,
        next_node: Option<String>,
    },
    Waiting,
    SuspendApproval(ApprovalSuspension),
    Unknown,
}

pub type StepFuture<'a> =
    Pin<Box<dyn Future<Output = Result<StepEffect, BusinessError>> + Send + 'a>>;

pub trait NodeExecutor: Send {
    fn execute<'a>(&'a mut self, step: &'a NodeStep) -> StepFuture<'a>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubflowStep {
    pub scope: GraphRunScope,
    pub node_id: String,
    pub step_key: String,
    pub revision: u64,
    pub prior_outputs: Vec<(String, String)>,
    pub workflow_id: String,
    pub version: u32,
    pub digest: String,
    pub lease_fence: i64,
    pub pinned_version: i64,
    pub completed_steps: usize,
}

fn subflow_step(
    run: &GraphRun,
    scope: &GraphRunScope,
    node_id: &str,
    pin: &SubflowPin,
) -> SubflowStep {
    SubflowStep {
        scope: scope.clone(),
        node_id: node_id.to_owned(),
        step_key: subflow_step_key(scope, node_id, run.checkpoint.steps().len()),
        revision: run.checkpoint.revision(),
        prior_outputs: run
            .checkpoint
            .steps()
            .iter()
            .map(|step| (step.node_id().to_owned(), step.output().to_owned()))
            .collect(),
        workflow_id: pin.workflow_id.clone(),
        version: pin.version,
        digest: pin.digest.clone(),
        lease_fence: run.lease_fence,
        pinned_version: run.version,
        completed_steps: run.checkpoint.steps().len(),
    }
}

pub type SubflowFuture<'a> =
    Pin<Box<dyn Future<Output = Result<StepEffect, BusinessError>> + Send + 'a>>;

pub trait SubflowExecutor: Send {
    fn invoke<'a>(&'a mut self, step: &'a SubflowStep) -> SubflowFuture<'a>;
}

pub const SUBFLOW_DENIED_CODE: &str = "GRAPH_RESUME_SUBFLOW_NOT_CONFIGURED";

fn subflow_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        SUBFLOW_DENIED_CODE,
        "No explicit subflow executor is configured for this graph resume.",
    )
}

fn is_subflow_denied(error: &BusinessError) -> bool {
    error.code == SUBFLOW_DENIED_CODE
}

fn executor_denied(error: &BusinessError) -> bool {
    error.kind == FailureKind::Forbidden
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenySubflowExecutor;

impl SubflowExecutor for DenySubflowExecutor {
    fn invoke<'a>(&'a mut self, _step: &'a SubflowStep) -> SubflowFuture<'a> {
        Box::pin(async move { Err(subflow_denied()) })
    }
}

pub const APPROVED_VIP_ACTION: &str = "apply_vip_reward";

fn vip_action_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_RESUME_VIP_ACTION_UNSUPPORTED",
        "Only the approved VIP reward action is supported.",
    )
}

fn vip_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_RESUME_VIP_DENIED",
        "The approved VIP reward scope does not match this step.",
    )
}

fn vip_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_RESUME_VIP_UNAVAILABLE",
        "The approved VIP reward could not be applied.",
    )
}

fn vip_action_supported(action: &str) -> bool {
    action == APPROVED_VIP_ACTION
}

fn vip_reward_error(error: RewardError) -> BusinessError {
    match error {
        RewardError::Unavailable => vip_unavailable(),
        RewardError::Invalid | RewardError::Denied | RewardError::Conflict => vip_denied(),
    }
}

fn vip_step_matches(step: &NodeStep, approval: &ApprovalState) -> bool {
    let scope = approval.scope();
    if step.scope.company.as_str() != scope.tenant_id()
        || step.scope.run_key != scope.run_id()
        || step.node_id != scope.node_id()
    {
        return false;
    }
    match &step.branch {
        None => step.step_key == step_key(&step.scope, &step.node_id, step.prior_outputs.len()),
        Some(branch) => {
            step.step_key
                == branch_step_key(
                    &step.scope,
                    &branch.join_id,
                    branch.iteration,
                    &branch.branch_id,
                    branch.seq,
                    &step.node_id,
                )
        }
    }
}

fn vip_successor(
    document: &GraphDocument,
    node_id: &str,
) -> Result<Option<String>, BusinessError> {
    if document.node(node_id).is_none() {
        return Err(vip_denied());
    }
    let targets = next_targets(document, node_id);
    match targets.len() {
        0 => Ok(None),
        1 => {
            let target = targets.into_iter().next().unwrap();
            if document.node(&target).is_none() {
                Err(vip_denied())
            } else {
                Ok(Some(target))
            }
        }
        _ => Err(vip_denied()),
    }
}

pub struct ApprovedVipNodeExecutor {
    current: AuthorizedWorkContext,
    pool: DatabasePool,
    holding_slug: String,
    menu_id: String,
    workspace_id: String,
    approved: ApprovedByScope,
    rule_branch_id: Option<String>,
    rule_id: String,
    rule_revision: i64,
    min_total_minor: i64,
    settled: SettledSaleEvent,
    approval: ApprovalState,
    action: String,
    next_node: Option<String>,
}

impl ApprovedVipNodeExecutor {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        current: AuthorizedWorkContext,
        pool: DatabasePool,
        holding_slug: String,
        menu_id: String,
        workspace_id: String,
        approved: ApprovedByScope,
        rule_branch_id: Option<String>,
        rule_id: String,
        rule_revision: i64,
        min_total_minor: i64,
        settled: SettledSaleEvent,
        approval: ApprovalState,
        action: String,
        document: &GraphDocument,
    ) -> Result<Self, BusinessError> {
        if !vip_action_supported(&action) {
            return Err(vip_action_denied());
        }
        if approval.scope().tenant_id() != settled.company_id {
            return Err(vip_denied());
        }
        let next_node = vip_successor(document, approval.scope().node_id())?;
        Ok(Self {
            current,
            pool,
            holding_slug,
            menu_id,
            workspace_id,
            approved,
            rule_branch_id,
            rule_id,
            rule_revision,
            min_total_minor,
            settled,
            approval,
            action,
            next_node,
        })
    }
}

fn vip_grant_matches_scope(scope: &GraphRunScope, approval: &ApprovalState) -> bool {
    let grant = approval.scope();
    grant.tenant_id() == scope.company.as_str() && grant.run_id() == scope.run_key
}

fn vip_terminal(run: &GraphRun) -> bool {
    run.checkpoint.is_finished()
        || matches!(run.status.as_str(), "completed" | "failed" | "cancelled")
}

fn vip_document_mismatch(
    scope: &GraphRunScope,
    loaded: Option<&GraphRun>,
    revision: Option<&GraphRevision>,
    document: &GraphDocument,
) -> bool {
    let Some(run) = loaded else {
        return false;
    };
    if !same_scope(run, scope) || vip_terminal(run) {
        return false;
    }
    let Some(revision) = revision else {
        return true;
    };
    revision.validate().is_err()
        || !pinned(run, revision)
        || run.checkpoint.verify_document(&revision.document).is_err()
        || &revision.document != document
}

async fn vip_document_is_mismatched(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    revisions: &PgGraphRevisionStore,
    scope: &GraphRunScope,
    document: &GraphDocument,
) -> Result<bool, Error> {
    let mut tx = pool.begin().await?;
    let loaded = runs.load(&mut *tx, scope).await?;
    let live = loaded
        .as_ref()
        .filter(|run| same_scope(run, scope) && !vip_terminal(run));
    let revision = match live {
        Some(run) => revisions
            .revision(
                &mut *tx,
                &scope.company,
                &scope.product,
                &scope.workflow,
                run.version,
            )
            .await?,
        None => None,
    };
    tx.rollback().await?;
    Ok(vip_document_mismatch(
        scope,
        loaded.as_ref(),
        revision.as_ref(),
        document,
    ))
}

fn vip_pinned_successor(
    run: &GraphRun,
    revision: Option<&GraphRevision>,
    node_id: &str,
) -> Result<Option<String>, BusinessError> {
    let Some(revision) = revision else {
        return Err(vip_denied());
    };
    if revision.validate().is_err()
        || !pinned(run, revision)
        || run.checkpoint.verify_document(&revision.document).is_err()
    {
        return Err(vip_denied());
    }
    vip_successor(&revision.document, node_id)
}

async fn vip_pinned_next(
    pool: &PgPool,
    step: &NodeStep,
) -> Result<Option<String>, BusinessError> {
    let mut tx = pool.begin().await.map_err(|_| vip_unavailable())?;
    let runs = PgGraphRunStore::new();
    let loaded = runs.load(&mut *tx, &step.scope).await.map_err(biz)?;
    let Some(run) = loaded else {
        let _ = tx.rollback().await;
        return Err(vip_denied());
    };
    let revisions = PgGraphRevisionStore::new();
    let revision = revisions
        .revision(
            &mut *tx,
            &step.scope.company,
            &step.scope.product,
            &step.scope.workflow,
            run.version,
        )
        .await
        .map_err(biz)?;
    let _ = tx.rollback().await;
    if !same_scope(&run, &step.scope) {
        return Err(vip_denied());
    }
    vip_pinned_successor(&run, revision.as_ref(), &step.node_id)
}

impl NodeExecutor for ApprovedVipNodeExecutor {
    fn execute<'a>(&'a mut self, step: &'a NodeStep) -> StepFuture<'a> {
        Box::pin(async move {
            if !vip_action_supported(&self.action) || !vip_step_matches(step, &self.approval) {
                return Err(vip_denied());
            }
            if vip_pinned_next(self.pool.raw(), step).await? != self.next_node {
                return Err(vip_denied());
            }
            let now = db_now(self.pool.raw()).await.map_err(biz)?;
            let mut connection = self
                .pool
                .raw()
                .acquire()
                .await
                .map_err(|_| vip_unavailable())?;
            let granted = grant_approved_vip_reward(
                &mut connection,
                &self.current,
                self.pool.clone(),
                self.holding_slug.clone(),
                self.menu_id.clone(),
                self.workspace_id.clone(),
                self.approved.clone(),
                self.rule_branch_id.clone(),
                &self.rule_id,
                self.rule_revision,
                self.min_total_minor,
                self.settled.clone(),
                &self.approval,
                now,
            )
            .await
            .map_err(vip_reward_error)?;
            Ok(StepEffect::Done {
                output: format!("approved_vip_reward:{granted}"),
                next_node: self.next_node.clone(),
            })
        })
    }
}

fn vip_routes(step: &NodeStep, approval: &ApprovalState) -> bool {
    let scope = approval.scope();
    step.scope.company.as_str() == scope.tenant_id()
        && step.scope.run_key == scope.run_id()
        && step.node_id == scope.node_id()
}

impl<E: NodeExecutor + ?Sized> NodeExecutor for &mut E {
    fn execute<'a>(&'a mut self, step: &'a NodeStep) -> StepFuture<'a> {
        (**self).execute(step)
    }
}

pub struct DispatchNodeExecutor<E: NodeExecutor> {
    delegated: E,
    vip: Option<ApprovedVipNodeExecutor>,
}

impl<E: NodeExecutor> DispatchNodeExecutor<E> {
    pub fn new(delegated: E, vip: Option<ApprovedVipNodeExecutor>) -> Self {
        Self { delegated, vip }
    }
}

impl<E: NodeExecutor> NodeExecutor for DispatchNodeExecutor<E> {
    fn execute<'a>(&'a mut self, step: &'a NodeStep) -> StepFuture<'a> {
        if let Some(vip) = &mut self.vip {
            if vip_routes(step, &vip.approval) {
                return vip.execute(step);
            }
            if step.node_id == vip.approval.scope().node_id() {
                return Box::pin(async move { Err(vip_denied()) });
            }
        }
        self.delegated.execute(step)
    }
}

fn biz(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => invalid(),
    }
}

fn approval_node(document: &GraphDocument, node_id: &str) -> bool {
    document
        .node(node_id)
        .is_some_and(|node| node.kind == NodeKind::Approval)
}

fn approval_candidate(
    run: &GraphRun,
    node_id: &str,
    iteration: u32,
    suspension: &ApprovalSuspension,
    now: i64,
) -> Result<ApprovalState, BusinessError> {
    let pool: Vec<&str> = suspension
        .approver_pool
        .iter()
        .map(String::as_str)
        .collect();
    suspend(EnterArgs {
        scope: ApprovalScope::new(run.company.as_str(), &run.run_key, node_id, iteration)?,
        checkpoint: &run.checkpoint,
        approver_user_id: &suspension.approver_user_id,
        approver_pool: &pool,
        requester_user_id: &suspension.requester_user_id,
        assignee_user_id: suspension.assignee_user_id.as_deref(),
        phase: &suspension.phase,
        suspended_at: now,
        expires_at: suspension.expires_at,
    })
}

fn approval_replay(
    stored: &ApprovalState,
    candidate: &ApprovalState,
    checkpoint: &CheckpointState,
) -> bool {
    stored.is_pending()
        && stored.scope() == candidate.scope()
        && stored.pin() == candidate.pin()
        && stored.approver_user_id() == candidate.approver_user_id()
        && stored.approver_pool() == candidate.approver_pool()
        && stored.requester_user_id() == candidate.requester_user_id()
        && stored.assignee_user_id() == candidate.assignee_user_id()
        && stored.phase() == candidate.phase()
        && stored.verify_checkpoint(checkpoint).is_ok()
}

async fn suspend_approval(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    authority: &ExecutionAuthority,
    scope: &GraphRunScope,
    config: &ResumeConfig,
    run: &GraphRun,
    node_id: &str,
    iteration: u32,
    suspension: &ApprovalSuspension,
    executed: usize,
) -> Result<ResumeReport, Error> {
    let node = node_id.to_owned();
    let now = db_now(pool).await?;
    if !execution_current(authority, scope, now) {
        release(pool, runs, scope, config).await?;
        return Ok(report(
            scope,
            ResumeKind::Denied,
            Some(node),
            Some(run),
            executed,
        ));
    }
    if !lease_fresh(run, config, now) {
        return Ok(report(
            scope,
            ResumeKind::Stale,
            Some(node),
            Some(run),
            executed,
        ));
    }
    let candidate = match approval_candidate(run, node_id, iteration, suspension, now) {
        Ok(candidate) => candidate,
        Err(_) => {
            release(pool, runs, scope, config).await?;
            return Ok(report(
                scope,
                ResumeKind::Invalid,
                Some(node),
                Some(run),
                executed,
            ));
        }
    };
    let approvals = PgGraphApprovalStore::new();
    let mut tx = pool.begin().await?;
    let now_tx = db_now_conn(&mut *tx).await?;
    if !execution_current(authority, scope, now_tx) {
        tx.rollback().await?;
        release(pool, runs, scope, config).await?;
        return Ok(report(
            scope,
            ResumeKind::Denied,
            Some(node),
            Some(run),
            executed,
        ));
    }
    let stored_run = match runs.load(&mut *tx, scope).await {
        Ok(Some(stored)) => stored,
        Ok(None) => {
            tx.rollback().await?;
            return Ok(report(
                scope,
                ResumeKind::Missing,
                Some(node),
                Some(run),
                executed,
            ));
        }
        Err(error) => {
            tx.rollback().await?;
            if persist_err(&error) == PersistErr::Invalid {
                release(pool, runs, scope, config).await?;
                return Ok(report(
                    scope,
                    ResumeKind::Invalid,
                    Some(node),
                    Some(run),
                    executed,
                ));
            }
            return Err(error);
        }
    };
    if !same_scope(&stored_run, scope)
        || stored_run.version != run.version
        || stored_run.lease_fence != run.lease_fence
        || stored_run.cursor_seq != run.cursor_seq
        || stored_run.checkpoint != run.checkpoint
        || !owned_live_lease(&stored_run, config, now_tx)
    {
        tx.rollback().await?;
        return Ok(report(
            scope,
            ResumeKind::Stale,
            Some(node),
            Some(run),
            executed,
        ));
    }
    match approvals
        .load_locked(&mut *tx, scope, node_id, iteration)
        .await
    {
        Ok(Some(stored)) if approval_replay(&stored, &candidate, &run.checkpoint) => {
            tx.rollback().await?;
            release(pool, runs, scope, config).await?;
            return Ok(report(
                scope,
                ResumeKind::Waiting,
                Some(node),
                Some(run),
                executed,
            ));
        }
        Ok(Some(_)) => {
            tx.rollback().await?;
            release(pool, runs, scope, config).await?;
            return Ok(report(
                scope,
                ResumeKind::Uncertain,
                Some(node),
                Some(run),
                executed,
            ));
        }
        Ok(None) => {}
        Err(Error::Business(error))
            if error.code == "GRAPH_APPROVAL_REVISION_CONFLICT" =>
        {
            tx.rollback().await?;
            release(pool, runs, scope, config).await?;
            return Ok(report(
                scope,
                ResumeKind::Uncertain,
                Some(node),
                Some(run),
                executed,
            ));
        }
        Err(Error::Business(error))
            if matches!(
                error.code,
                "GRAPH_APPROVAL_INVALID"
                    | "GRAPH_APPROVAL_SCOPE_MISMATCH"
                    | "GRAPH_APPROVAL_SOURCE_INVALID"
                    | "GRAPH_APPROVAL_RUN_TERMINATED"
            ) =>
        {
            tx.rollback().await?;
            if error.code == "GRAPH_APPROVAL_RUN_TERMINATED" {
                return Ok(report(
                    scope,
                    ResumeKind::Terminal,
                    Some(node),
                    Some(run),
                    executed,
                ));
            }
            release(pool, runs, scope, config).await?;
            return Ok(report(
                scope,
                ResumeKind::Invalid,
                Some(node),
                Some(run),
                executed,
            ));
        }
        Err(error) => {
            tx.rollback().await?;
            return Err(error);
        }
    }
    match approvals.insert_pending(&mut *tx, scope, &candidate).await {
        Ok(()) => {
            tx.commit().await?;
            release(pool, runs, scope, config).await?;
            Ok(report(
                scope,
                ResumeKind::Waiting,
                Some(node),
                Some(run),
                executed,
            ))
        }
        Err(error) => {
            tx.rollback().await?;
            match &error {
                Error::Business(business)
                    if business.code == "GRAPH_APPROVAL_REVISION_CONFLICT" =>
                {
                    release(pool, runs, scope, config).await?;
                    Ok(report(
                        scope,
                        ResumeKind::Uncertain,
                        Some(node),
                        Some(run),
                        executed,
                    ))
                }
                Error::Business(business)
                    if business.code == "GRAPH_APPROVAL_RUN_NOT_FOUND" =>
                {
                    Ok(report(
                        scope,
                        ResumeKind::Missing,
                        Some(node),
                        Some(run),
                        executed,
                    ))
                }
                Error::Business(business)
                    if business.code == "GRAPH_APPROVAL_RUN_TERMINATED" =>
                {
                    Ok(report(
                        scope,
                        ResumeKind::Terminal,
                        Some(node),
                        Some(run),
                        executed,
                    ))
                }
                Error::Business(business)
                    if matches!(
                        business.code,
                        "GRAPH_APPROVAL_INVALID"
                            | "GRAPH_APPROVAL_SCOPE_MISMATCH"
                            | "GRAPH_APPROVAL_SOURCE_INVALID"
                            | "GRAPH_APPROVAL_PIN_MISMATCH"
                            | "GRAPH_APPROVAL_INPUT_INVALID"
                    ) =>
                {
                    release(pool, runs, scope, config).await?;
                    Ok(report(
                        scope,
                        ResumeKind::Invalid,
                        Some(node),
                        Some(run),
                        executed,
                    ))
                }
                _ => {
                    let _ = release(pool, runs, scope, config).await;
                    Err(error)
                }
            }
        }
    }
}

fn stack_key(scope: &GraphRunScope) -> String {
    format!(
        "{}\u{0}{}\u{0}{}\u{0}{}",
        scope.company.as_str(),
        scope.product,
        scope.workflow,
        scope.run_key
    )
}

fn seed_stack(root: &SubflowContract) -> Result<String, BusinessError> {
    SubflowStack::new(
        root.tenant_id(),
        root.workflow_id(),
        root.version(),
        root.digest(),
        root.max_privilege(),
    )?
    .encode()
}

fn resolve_stack(
    loaded: Result<Option<SubflowStack>, BusinessError>,
    scope: &GraphRunScope,
    root: &SubflowContract,
) -> Result<String, BusinessError> {
    let Some(stack) = loaded? else {
        if root.tenant_id() != scope.company.as_str() || root.workflow_id() != scope.workflow {
            return Err(source_invalid());
        }
        return seed_stack(root);
    };
    stack.resume().map_err(|_| source_invalid())?;
    let first = stack.frames().first().ok_or_else(source_invalid)?;
    if stack.tenant_id() != scope.company.as_str()
        || root.tenant_id() != stack.tenant_id()
        || first.workflow_id() != scope.workflow
        || first.workflow_id() != root.workflow_id()
        || first.version() != root.version()
        || first.digest() != root.digest()
        || first.tenant_id() != stack.tenant_id()
        || first.privilege() > root.max_privilege()
    {
        return Err(source_invalid());
    }
    stack.encode().map_err(|_| source_invalid())
}

fn step_contract<'a>(
    contracts: &'a [SubflowContract],
    step: &SubflowStep,
) -> Result<&'a SubflowContract, BusinessError> {
    if step.scope.validate().is_err()
        || step.step_key != subflow_step_key(&step.scope, &step.node_id, step.completed_steps)
        || step.lease_fence < 1
        || step.pinned_version < 1
    {
        return Err(source_invalid());
    }
    contracts
        .iter()
        .find(|contract| {
            contract.workflow_id() == step.workflow_id
                && contract.version() == step.version
                && contract.digest() == step.digest
                && contract.tenant_id() == step.scope.company.as_str()
        })
        .ok_or_else(source_invalid)
}

#[allow(clippy::too_many_arguments)]
fn pg_invoke_command(
    authority: &ExecutionAuthority,
    root_contract: &SubflowContract,
    contract: &SubflowContract,
    owner_token: &str,
    encoded_stack: &str,
    values: &BTreeMap<String, Value>,
    step: &SubflowStep,
) -> Result<InvokeSubflowCommand, BusinessError> {
    if !ok_token(owner_token) {
        return Err(invalid());
    }
    Ok(InvokeSubflowCommand {
        scope: step.scope.clone(),
        lease: SubflowLease {
            owner_token: owner_token.to_owned(),
            lease_fence: step.lease_fence,
        },
        pinned_version: step.pinned_version,
        authority: authority.clone(),
        root_contract: root_contract.clone(),
        encoded_stack: encoded_stack.to_owned(),
        key: step.step_key.clone(),
        contract: contract.clone(),
        invocation: SubflowInvocation {
            workflow_id: step.workflow_id.clone(),
            version: step.version,
            digest: step.digest.clone(),
            tenant_id: step.scope.company.as_str().to_owned(),
            privilege: contract.max_privilege(),
            caller_node: step.node_id.clone(),
            input_bindings: contract
                .inputs()
                .iter()
                .map(|port| InputBinding {
                    from: port.name().to_owned(),
                    to: port.name().to_owned(),
                })
                .collect(),
            output_bindings: contract
                .outputs()
                .iter()
                .map(|port| OutputBinding {
                    from: port.name().to_owned(),
                    to: port.name().to_owned(),
                })
                .collect(),
        },
        values: values.clone(),
    })
}

#[allow(clippy::too_many_arguments)]
fn pg_complete_command(
    authority: &ExecutionAuthority,
    root_contract: &SubflowContract,
    contract: &SubflowContract,
    owner_token: &str,
    encoded_stack: &str,
    outputs: BTreeMap<String, Value>,
    step: &SubflowStep,
) -> Result<CompleteSubflowCommand, BusinessError> {
    if !ok_token(owner_token) {
        return Err(invalid());
    }
    Ok(CompleteSubflowCommand {
        scope: step.scope.clone(),
        lease: SubflowLease {
            owner_token: owner_token.to_owned(),
            lease_fence: step.lease_fence,
        },
        pinned_version: step.pinned_version,
        authority: authority.clone(),
        root_contract: root_contract.clone(),
        encoded_stack: encoded_stack.to_owned(),
        key: subflow_complete_key(&step.scope, &step.node_id, step.completed_steps),
        contract: contract.clone(),
        outputs,
    })
}

pub struct PgSubflowExecutor {
    commands: PgGraphSubflowCommands,
    pool: PgPool,
    authority: ExecutionAuthority,
    root_contract: SubflowContract,
    contracts: Vec<SubflowContract>,
    owner_token: String,
    values: BTreeMap<String, Value>,
    stacks: BTreeMap<String, String>,
}

impl PgSubflowExecutor {
    pub fn new(
        commands: PgGraphSubflowCommands,
        pool: PgPool,
        authority: ExecutionAuthority,
        root_contract: SubflowContract,
        contracts: Vec<SubflowContract>,
        owner_token: String,
        values: BTreeMap<String, Value>,
    ) -> Result<Self, BusinessError> {
        if !ok_token(&owner_token) || contracts.is_empty() {
            return Err(invalid());
        }
        authority.validate()?;
        Ok(Self {
            commands,
            pool,
            authority,
            root_contract,
            contracts,
            owner_token,
            values,
            stacks: BTreeMap::new(),
        })
    }

    async fn encoded_stack(&mut self, scope: &GraphRunScope) -> Result<String, BusinessError> {
        let key = stack_key(scope);
        if let Some(encoded) = self.stacks.get(&key) {
            return Ok(encoded.clone());
        }
        let sub_scope = GraphSubflowScope {
            company: scope.company.clone(),
            product: scope.product.clone(),
            workflow: scope.workflow.clone(),
            run_key: scope.run_key.clone(),
        };
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| biz(Error::from(error)))?;
        let now = db_now_conn(&mut *tx).await.map_err(biz)?;
        let loaded = PgGraphSubflowStore::new()
            .load_persisted_stack(
                &mut *tx,
                &sub_scope,
                &self.owner_token,
                &self.root_contract,
                now,
            )
            .await
            .map_err(biz);
        match &loaded {
            Ok(_) => tx.commit().await.map_err(|error| biz(Error::from(error)))?,
            Err(_) => {
                let _ = tx.rollback().await;
            }
        }
        let encoded = resolve_stack(loaded, scope, &self.root_contract)?;
        self.stacks.insert(key, encoded.clone());
        Ok(encoded)
    }

    fn store_stack(
        &mut self,
        scope: &GraphRunScope,
        stack: &SubflowStack,
    ) -> Result<(), BusinessError> {
        let encoded = stack.encode()?;
        self.stacks.insert(stack_key(scope), encoded);
        Ok(())
    }

    pub async fn complete(
        &mut self,
        step: &SubflowStep,
        outputs: BTreeMap<String, Value>,
    ) -> Result<CompleteSubflowResult, Error> {
        let contract = step_contract(&self.contracts, step)?.clone();
        let encoded_stack = self.encoded_stack(&step.scope).await?;
        let command = pg_complete_command(
            &self.authority,
            &self.root_contract,
            &contract,
            &self.owner_token,
            &encoded_stack,
            outputs,
            step,
        )?;
        let now = db_now(&self.pool).await?;
        let result = self.commands.complete(command, now).await?;
        self.store_stack(&step.scope, &result.stack)?;
        Ok(result)
    }
}

impl SubflowExecutor for PgSubflowExecutor {
    fn invoke<'a>(&'a mut self, step: &'a SubflowStep) -> SubflowFuture<'a> {
        Box::pin(async move {
            let contract = step_contract(&self.contracts, step)?.clone();
            let encoded_stack = self.encoded_stack(&step.scope).await?;
            let command = pg_invoke_command(
                &self.authority,
                &self.root_contract,
                &contract,
                &self.owner_token,
                &encoded_stack,
                &self.values,
                step,
            )?;
            let now = db_now(&self.pool).await.map_err(biz)?;
            let result = self.commands.invoke(command, now).await.map_err(biz)?;
            self.store_stack(&step.scope, &result.stack)?;
            Ok(StepEffect::Waiting)
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResumeKind {
    Completed,
    Advanced,
    Waiting,
    Uncertain,
    LeaseHeld,
    Terminal,
    Missing,
    Denied,
    Stale,
    Invalid,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResumeReport {
    pub company: String,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub kind: ResumeKind,
    pub node_id: Option<String>,
    pub lease_fence: Option<i64>,
    pub steps_executed: usize,
    pub cursor_node: Option<String>,
}

fn report(
    scope: &GraphRunScope,
    kind: ResumeKind,
    node_id: Option<String>,
    run: Option<&GraphRun>,
    steps_executed: usize,
) -> ResumeReport {
    ResumeReport {
        company: scope.company.as_str().to_owned(),
        product: scope.product.clone(),
        workflow: scope.workflow.clone(),
        run_key: scope.run_key.clone(),
        kind,
        node_id,
        lease_fence: run.map(|run| run.lease_fence),
        steps_executed,
        cursor_node: run.and_then(|run| run.cursor_node.clone()),
    }
}

enum Acquired {
    Leased(GraphRun, GraphDocument),
    Missing,
    Terminal,
    LeaseHeld,
    Stale,
    Denied,
    Invalid,
}

async fn db_now(pool: &PgPool) -> Result<i64, Error> {
    let now: i64 =
        sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
            .fetch_one(pool)
            .await
            .map_err(Error::from)?;
    if now <= 0 {
        return Err(invalid().into());
    }
    Ok(now)
}

async fn db_now_conn(connection: &mut PgConnection) -> Result<i64, Error> {
    let now: i64 =
        sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
            .fetch_one(&mut *connection)
            .await
            .map_err(Error::from)?;
    if now <= 0 {
        return Err(invalid().into());
    }
    Ok(now)
}

async fn renew_owned_lease(
    pool: &PgPool,
    scope: &GraphRunScope,
    loaded: &GraphRun,
    config: &ResumeConfig,
) -> Result<Option<GraphRun>, Error> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query(
        "SELECT lease_token,lease_until,lease_fence,cursor_seq,version,status,updated_at \
         FROM workflow_graph_runs WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 FOR UPDATE",
    )
    .bind(scope.company.as_str())
    .bind(&scope.product)
    .bind(&scope.workflow)
    .bind(&scope.run_key)
    .fetch_optional(&mut *tx)
    .await
    .map_err(Error::from)?;
    let Some(row) = row else {
        tx.rollback().await?;
        return Ok(None);
    };
    let stored_token: Option<String> = row.try_get("lease_token").map_err(Error::from)?;
    let stored_until: Option<i64> = row.try_get("lease_until").map_err(Error::from)?;
    let fence: i64 = row.try_get("lease_fence").map_err(Error::from)?;
    let seq: i64 = row.try_get("cursor_seq").map_err(Error::from)?;
    let version: i64 = row.try_get("version").map_err(Error::from)?;
    let status: String = row.try_get("status").map_err(Error::from)?;
    let updated_at: i64 = row.try_get("updated_at").map_err(Error::from)?;
    if stored_until != loaded.lease_until
        || fence != loaded.lease_fence
        || seq != loaded.cursor_seq
        || version != loaded.version
        || status != loaded.status
        || updated_at != loaded.updated_at
    {
        tx.rollback().await?;
        return Ok(None);
    }
    let now = db_now_conn(&mut *tx).await?;
    let lease_until = config.lease_until(now)?;
    let Some(run) = renewed(loaded, stored_token.as_deref(), config, now, lease_until) else {
        tx.rollback().await?;
        return Ok(None);
    };
    let hashed = token_digest(&config.owner_token);
    let result = sqlx::query(
        "UPDATE workflow_graph_runs SET lease_until=$5,updated_at=$6 \
         WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 \
         AND lease_token=$7 AND lease_until=$8 AND lease_fence=$9 AND cursor_seq=$10 AND version=$11 \
         AND status='running' AND lease_until>$6",
    )
    .bind(scope.company.as_str())
    .bind(&scope.product)
    .bind(&scope.workflow)
    .bind(&scope.run_key)
    .bind(lease_until)
    .bind(now)
    .bind(&hashed)
    .bind(stored_until)
    .bind(fence)
    .bind(seq)
    .bind(version)
    .execute(&mut *tx)
    .await
    .map_err(Error::from)?;
    if result.rows_affected() != 1 {
        tx.rollback().await?;
        return Ok(None);
    }
    tx.commit().await?;
    Ok(Some(run))
}

async fn acquire(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    revisions: &PgGraphRevisionStore,
    scope: &GraphRunScope,
    config: &ResumeConfig,
) -> Result<Acquired, Error> {
    let mut tx = pool.begin().await?;
    let loaded = match runs.load(&mut *tx, scope).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => {
            tx.rollback().await?;
            return Ok(Acquired::Missing);
        }
        Err(error) if persist_err(&error) == PersistErr::Invalid => {
            return Ok(Acquired::Invalid);
        }
        Err(error) => return Err(error),
    };
    if !same_scope(&loaded, scope) {
        return Ok(Acquired::Invalid);
    }
    if loaded.checkpoint.is_finished()
        || matches!(loaded.status.as_str(), "completed" | "failed" | "cancelled")
    {
        tx.rollback().await?;
        return Ok(Acquired::Terminal);
    }
    let revision = match revisions
        .revision(
            &mut *tx,
            &scope.company,
            &scope.product,
            &scope.workflow,
            loaded.version,
        )
        .await
    {
        Ok(Some(revision)) => revision,
        Ok(None) => return Ok(Acquired::Invalid),
        Err(error) if persist_err(&error) == PersistErr::Invalid => {
            return Ok(Acquired::Invalid);
        }
        Err(error) => return Err(error),
    };
    if revision.validate().is_err() {
        return Ok(Acquired::Invalid);
    }
    if !pinned(&loaded, &revision) {
        tx.rollback().await?;
        return Ok(Acquired::Invalid);
    }
    if loaded
        .checkpoint
        .verify_document(&revision.document)
        .is_err()
    {
        return Ok(Acquired::Invalid);
    }
    let now = db_now_conn(&mut *tx).await?;
    let lease_until = config.lease_until(now)?;
    match runs
        .acquire_lease(&mut *tx, scope, &config.owner_token, now, lease_until)
        .await
    {
        Ok(run) => {
            tx.commit().await?;
            Ok(Acquired::Leased(run, revision.document))
        }
        Err(error) if persist_err(&error) == PersistErr::LeaseHeld => {
            tx.rollback().await?;
            match renew_owned_lease(pool, scope, &loaded, config).await? {
                Some(run) => Ok(Acquired::Leased(run, revision.document)),
                None => Ok(Acquired::LeaseHeld),
            }
        }
        Err(error) => {
            let acquired = match persist_err(&error) {
                PersistErr::LeaseHeld => Acquired::LeaseHeld,
                PersistErr::Terminated => Acquired::Terminal,
                PersistErr::Stale => Acquired::Stale,
                PersistErr::Denied => Acquired::Denied,
                PersistErr::Missing => Acquired::Missing,
                PersistErr::Invalid => Acquired::Invalid,
                _ => return Err(error),
            };
            tx.rollback().await?;
            Ok(acquired)
        }
    }
}

async fn release(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    scope: &GraphRunScope,
    config: &ResumeConfig,
) -> Result<(), Error> {
    let now = db_now(pool).await?;
    let mut tx = pool.begin().await?;
    match runs
        .release_lease(&mut *tx, scope, &config.owner_token, now)
        .await
    {
        Ok(_) => {
            tx.commit().await?;
            Ok(())
        }
        Err(Error::Business(_)) => {
            let _ = tx.rollback().await;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

async fn require_join_cutover(pool: &PgPool, scope: &GraphRunScope) -> Result<(), Error> {
    let joins = PgGraphJoinStore::new();
    let mut tx = pool.begin().await?;
    let checked = joins
        .require_cutover_ready(&mut *tx, &join_scope_of(scope, "migration", 0))
        .await;
    let _ = tx.rollback().await;
    checked
}

async fn probe_join_epoch_stale(
    pool: &PgPool,
    scope: &GraphRunScope,
    join_id: &str,
    scratch_iteration: u32,
    branches: &[String],
    owner_token: &str,
    candidate_created_at: i64,
) -> Result<bool, Error> {
    let joins = PgGraphJoinStore::new();
    let mut tx = pool.begin().await?;
    let refs: Vec<&str> = branches.iter().map(String::as_str).collect();
    let probed = joins
        .fork(
            &mut *tx,
            &join_scope_of(scope, join_id, scratch_iteration),
            owner_token,
            &refs,
            candidate_created_at,
        )
        .await;
    let _ = tx.rollback().await;
    match probed {
        Ok(_) => Ok(false),
        Err(error) if persist_err(&error) == PersistErr::EpochStale => Ok(true),
        Err(error) => Err(error),
    }
}

#[allow(clippy::too_many_arguments)]
async fn fail_join(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    scope: &GraphRunScope,
    config: &ResumeConfig,
    run: &GraphRun,
    node_id: Option<String>,
    executed: usize,
    error: Error,
) -> Result<ResumeReport, Error> {
    match persist_err(&error) {
        PersistErr::Terminated => Ok(report(
            scope,
            ResumeKind::Terminal,
            node_id,
            Some(run),
            executed,
        )),
        PersistErr::LeaseHeld | PersistErr::Stale => Ok(report(
            scope,
            ResumeKind::Stale,
            node_id,
            Some(run),
            executed,
        )),
        PersistErr::Missing => Ok(report(
            scope,
            ResumeKind::Missing,
            node_id,
            Some(run),
            executed,
        )),
        PersistErr::StepConflict => {
            release(pool, runs, scope, config).await?;
            Ok(report(
                scope,
                ResumeKind::Uncertain,
                node_id,
                Some(run),
                executed,
            ))
        }
        PersistErr::Invalid => {
            release(pool, runs, scope, config).await?;
            Ok(report(
                scope,
                ResumeKind::Uncertain,
                node_id,
                Some(run),
                executed,
            ))
        }
        PersistErr::Denied => {
            release(pool, runs, scope, config).await?;
            Ok(report(
                scope,
                ResumeKind::Uncertain,
                node_id,
                Some(run),
                executed,
            ))
        }
        PersistErr::EpochStale => {
            release(pool, runs, scope, config).await?;
            Ok(report(
                scope,
                ResumeKind::Stale,
                node_id,
                Some(run),
                executed,
            ))
        }
        _ => {
            release(pool, runs, scope, config).await?;
            Err(error)
        }
    }
}

pub async fn resume_run<E: NodeExecutor>(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    revisions: &PgGraphRevisionStore,
    catalogue: &Catalogue,
    authority: &ExecutionAuthority,
    scope: &GraphRunScope,
    config: &ResumeConfig,
    executor: &mut E,
) -> Result<ResumeReport, Error> {
    let mut subflow = DenySubflowExecutor;
    resume_run_with_subflow(
        pool,
        runs,
        revisions,
        catalogue,
        authority,
        scope,
        config,
        executor,
        &mut subflow,
    )
    .await
}

pub async fn resume_run_with_subflow<E: NodeExecutor, S: SubflowExecutor>(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    revisions: &PgGraphRevisionStore,
    catalogue: &Catalogue,
    authority: &ExecutionAuthority,
    scope: &GraphRunScope,
    config: &ResumeConfig,
    executor: &mut E,
    subflow: &mut S,
) -> Result<ResumeReport, Error> {
    config.validate()?;
    scope.validate()?;
    let mut now = db_now(pool).await?;
    if !execution_current(authority, scope, now) {
        return Ok(report(scope, ResumeKind::Denied, None, None, 0));
    }
    let (mut run, document) = match acquire(pool, runs, revisions, scope, config).await? {
        Acquired::Leased(run, document) => (run, document),
        Acquired::Missing => return Ok(report(scope, ResumeKind::Missing, None, None, 0)),
        Acquired::Terminal => return Ok(report(scope, ResumeKind::Terminal, None, None, 0)),
        Acquired::LeaseHeld => return Ok(report(scope, ResumeKind::LeaseHeld, None, None, 0)),
        Acquired::Stale => return Ok(report(scope, ResumeKind::Stale, None, None, 0)),
        Acquired::Denied => return Ok(report(scope, ResumeKind::Denied, None, None, 0)),
        Acquired::Invalid => return Ok(report(scope, ResumeKind::Invalid, None, None, 0)),
    };
    if let Err(error) = require_join_cutover(pool, scope).await {
        return Ok(match persist_err(&error) {
            PersistErr::Terminated => report(scope, ResumeKind::Terminal, None, Some(&run), 0),
            PersistErr::LeaseHeld | PersistErr::Stale | PersistErr::EpochStale => {
                report(scope, ResumeKind::Stale, None, Some(&run), 0)
            }
            PersistErr::Missing => report(scope, ResumeKind::Missing, None, Some(&run), 0),
            PersistErr::Invalid => {
                let _ = release(pool, runs, scope, config).await;
                report(scope, ResumeKind::Invalid, None, Some(&run), 0)
            }
            PersistErr::Denied => {
                let _ = release(pool, runs, scope, config).await;
                report(scope, ResumeKind::Denied, None, Some(&run), 0)
            }
            _ => {
                let _ = release(pool, runs, scope, config).await;
                return Err(error);
            }
        });
    }
    let mut executed = 0usize;
    loop {
        let planned = match plan(&run, &document) {
            Ok(planned) => planned,
            Err(error) => {
                release(pool, runs, scope, config).await?;
                if isolated_code(error.code) {
                    return Ok(report(
                        scope,
                        ResumeKind::Invalid,
                        None,
                        Some(&run),
                        executed,
                    ));
                }
                return Err(error.into());
            }
        };
        match planned {
            Plan::Terminal => {
                release(pool, runs, scope, config).await?;
                return Ok(report(
                    scope,
                    ResumeKind::Terminal,
                    None,
                    Some(&run),
                    executed,
                ));
            }
            Plan::Finish => {
                now = db_now(pool).await?;
                if !execution_current(authority, scope, now) {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Denied,
                        None,
                        Some(&run),
                        executed,
                    ));
                }
                if !lease_fresh(&run, config, now) {
                    return Ok(report(scope, ResumeKind::Stale, None, Some(&run), executed));
                }
                let key = finish_key(scope, run.checkpoint.steps().len());
                let mut tx = pool.begin().await?;
                match runs
                    .finish(
                        &mut *tx,
                        scope,
                        &config.owner_token,
                        run.checkpoint.revision(),
                        &key,
                        now,
                    )
                    .await
                {
                    Ok(finished) => {
                        tx.commit().await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Completed,
                            None,
                            Some(&finished),
                            executed,
                        ));
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        return Ok(match persist_err(&error) {
                            PersistErr::Terminated => {
                                report(scope, ResumeKind::Terminal, None, Some(&run), executed)
                            }
                            PersistErr::LeaseHeld | PersistErr::Stale => {
                                report(scope, ResumeKind::Stale, None, Some(&run), executed)
                            }
                            PersistErr::Missing => {
                                report(scope, ResumeKind::Missing, None, Some(&run), executed)
                            }
                            PersistErr::Invalid => {
                                let _ = release(pool, runs, scope, config).await;
                                report(scope, ResumeKind::Invalid, None, Some(&run), executed)
                            }
                            PersistErr::Denied => {
                                let _ = release(pool, runs, scope, config).await;
                                report(scope, ResumeKind::Denied, None, Some(&run), executed)
                            }
                            _ => {
                                let _ = release(pool, runs, scope, config).await;
                                return Err(error);
                            }
                        });
                    }
                }
            }
            Plan::Split(node_id) => {
                if executed >= config.max_steps_per_run {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Advanced,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                now = db_now(pool).await?;
                if !execution_current(authority, scope, now) {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Denied,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !lease_fresh(&run, config, now) {
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                let (join_id, branches) = match split_spec(&document, &node_id) {
                    Ok(spec) => spec,
                    Err(_) => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Invalid,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                };
                if !branch_paths_supported(&document, &node_id, &branches, &join_id) {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Invalid,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                let joins = PgGraphJoinStore::new();
                let mut tx = pool.begin().await?;
                let now_tx = db_now_conn(&mut *tx).await?;
                if !execution_current(authority, scope, now_tx) {
                    tx.rollback().await?;
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Denied,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !lease_fresh(&run, config, now_tx) {
                    tx.rollback().await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                let probe = join_scope_of(scope, &join_id, 0);
                let existing = match joins.list_for_run(&mut *tx, &probe).await {
                    Ok(existing) => existing,
                    Err(error) => {
                        let _ = tx.rollback().await;
                        return Ok(match persist_err(&error) {
                            PersistErr::Terminated => report(
                                scope,
                                ResumeKind::Terminal,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ),
                            PersistErr::LeaseHeld | PersistErr::Stale => report(
                                scope,
                                ResumeKind::Stale,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ),
                            PersistErr::Missing => report(
                                scope,
                                ResumeKind::Missing,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ),
                            PersistErr::Invalid => {
                                let _ = release(pool, runs, scope, config).await;
                                report(
                                    scope,
                                    ResumeKind::Invalid,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                )
                            }
                            PersistErr::Denied => {
                                let _ = release(pool, runs, scope, config).await;
                                report(
                                    scope,
                                    ResumeKind::Denied,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                )
                            }
                            _ => {
                                let _ = release(pool, runs, scope, config).await;
                                return Err(error);
                            }
                        });
                    }
                };
                let projected: Vec<(String, u32, Vec<String>)> = existing
                    .iter()
                    .map(|join| {
                        (
                            join.node_id.clone(),
                            join.iteration,
                            join.state.expected().to_vec(),
                        )
                    })
                    .collect();
                let mut highest_matching_stale = false;
                if let Some(highest) = matching_iterations(&projected, &join_id, &branches).last()
                {
                    let candidate =
                        existing
                            .iter()
                            .find(|join| join.node_id == join_id && join.iteration == *highest);
                    let scratch = latest_iteration(&projected, &join_id)
                        .and_then(|iteration| iteration.checked_add(1));
                    match (candidate, scratch) {
                        (Some(candidate), Some(scratch)) => {
                            highest_matching_stale = probe_join_epoch_stale(
                                pool,
                                scope,
                                &join_id,
                                scratch,
                                &branches,
                                &config.owner_token,
                                candidate.created_at,
                            )
                            .await
                            .unwrap_or(false);
                        }
                        _ => {
                            tx.rollback().await?;
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Invalid,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ));
                        }
                    }
                }
                let Some(iteration) =
                    epoch_fork_iteration(&projected, &join_id, &branches, highest_matching_stale)
                else {
                    tx.rollback().await?;
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Invalid,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                };
                let now_tx = db_now_conn(&mut *tx).await?;
                if !execution_current(authority, scope, now_tx) {
                    tx.rollback().await?;
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Denied,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !lease_fresh(&run, config, now_tx) {
                    tx.rollback().await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                let migrations = PgGraphMigrationStore::new();
                let migration_scope = GraphMigrationScope {
                    company: scope.company.clone(),
                    product: scope.product.clone(),
                    workflow: scope.workflow.clone(),
                    run_key: scope.run_key.clone(),
                };
                match migrations.effective_version(&mut *tx, &migration_scope).await {
                    Ok(effective) if effective == run.version => {}
                    Ok(_) => {
                        tx.rollback().await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Stale,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        return Ok(fail_join(
                            pool,
                            runs,
                            scope,
                            config,
                            &run,
                            Some(node_id.clone()),
                            executed,
                            error,
                        )
                        .await?);
                    }
                }
                let refs: Vec<&str> = branches.iter().map(String::as_str).collect();
                let mut forked = match joins
                    .fork(
                        &mut *tx,
                        &join_scope_of(scope, &join_id, iteration),
                        &config.owner_token,
                        &refs,
                        now_tx,
                    )
                    .await
                {
                    Ok((forked, _)) => {
                        tx.commit().await?;
                        forked
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        return Ok(match persist_err(&error) {
                            PersistErr::Terminated => report(
                                scope,
                                ResumeKind::Terminal,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ),
                            PersistErr::LeaseHeld | PersistErr::Stale => report(
                                scope,
                                ResumeKind::Stale,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ),
                            PersistErr::Missing => report(
                                scope,
                                ResumeKind::Missing,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ),
                            PersistErr::Invalid => {
                                let _ = release(pool, runs, scope, config).await;
                                report(
                                    scope,
                                    ResumeKind::Invalid,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                )
                            }
                            PersistErr::Denied => {
                                let _ = release(pool, runs, scope, config).await;
                                report(
                                    scope,
                                    ResumeKind::Denied,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                )
                            }
                            PersistErr::EpochStale => {
                                let _ = release(pool, runs, scope, config).await;
                                report(
                                    scope,
                                    ResumeKind::Stale,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                )
                            }
                            _ => {
                                let _ = release(pool, runs, scope, config).await;
                                return Err(error);
                            }
                        });
                    }
                };
                let mut expected = branches.clone();
                expected.sort();
                if forked.state.expected() != expected.as_slice()
                    || !branch_paths_supported(
                        &document,
                        &node_id,
                        forked.state.expected(),
                        &join_id,
                    )
                {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Invalid,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                for branch_id in forked.state.expected().to_vec() {
                    let key = forked.state.token(&branch_id);
                    let gate = branch_gate(receipt_key(&forked, &branch_id), &key);
                    if gate == BranchGate::Conflict {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Invalid,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    let path = match branch_path(&document, &node_id, &branch_id, &join_id) {
                        Some(path) => path,
                        None => {
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Invalid,
                                Some(branch_id),
                                Some(&run),
                                executed,
                            ));
                        }
                    };
                    let mut tx = pool.begin().await?;
                    let now_tx = db_now_conn(&mut *tx).await?;
                    if !execution_current(authority, scope, now_tx) {
                        tx.rollback().await?;
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Denied,
                            Some(branch_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    if !lease_fresh(&run, config, now_tx) {
                        tx.rollback().await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Stale,
                            Some(branch_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    let stored = match joins
                        .load_branch_steps(
                            &mut *tx,
                            &join_scope_of(scope, &join_id, iteration),
                            &branch_id,
                        )
                        .await
                    {
                        Ok(stored) => stored,
                        Err(error) => {
                            let _ = tx.rollback().await;
                            return Ok(fail_join(
                                pool,
                                runs,
                                scope,
                                config,
                                &run,
                                Some(branch_id),
                                executed,
                                error,
                            )
                            .await?);
                        }
                    };
                    tx.rollback().await?;
                    let history: Vec<BranchHistory> = stored
                        .iter()
                        .map(|step| BranchHistory {
                            company: step.company.as_str().to_owned(),
                            product: step.product.clone(),
                            workflow: step.workflow.clone(),
                            run_key: step.run_key.clone(),
                            join_id: step.join_id.clone(),
                            iteration: step.iteration,
                            branch_id: step.branch_id.clone(),
                            seq: step.seq,
                            step_key: step.step_key.clone(),
                            node_id: step.node_id.clone(),
                            next_node: step.next_node.clone(),
                            output: match &step.output {
                                Value::String(text) => text.clone(),
                                other => other.to_string(),
                            },
                        })
                        .collect();
                    if !branch_history_ok(
                        &document, scope, &join_id, iteration, &branch_id, &path, &history,
                    ) {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Invalid,
                            Some(branch_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    if gate == BranchGate::Skip {
                        if skip_complete(gate, history.len(), path.len()) {
                            continue;
                        }
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Invalid,
                            Some(branch_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    if history.len() == path.len() {
                        if executed >= config.max_steps_per_run {
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Advanced,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ));
                        }
                        now = db_now(pool).await?;
                        if !execution_current(authority, scope, now) {
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Denied,
                                Some(branch_id.clone()),
                                Some(&run),
                                executed,
                            ));
                        }
                        if !lease_fresh(&run, config, now) {
                            return Ok(report(
                                scope,
                                ResumeKind::Stale,
                                Some(branch_id.clone()),
                                Some(&run),
                                executed,
                            ));
                        }
                        let expected_revision = match u64::try_from(forked.revision) {
                            Ok(revision) => revision,
                            Err(_) => {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Invalid,
                                    Some(branch_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                        };
                        let mut tx = pool.begin().await?;
                        let now_tx = db_now_conn(&mut *tx).await?;
                        if !execution_current(authority, scope, now_tx) {
                            tx.rollback().await?;
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Denied,
                                Some(branch_id.clone()),
                                Some(&run),
                                executed,
                            ));
                        }
                        if !lease_fresh(&run, config, now_tx) {
                            tx.rollback().await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Stale,
                                Some(branch_id.clone()),
                                Some(&run),
                                executed,
                            ));
                        }
                        match joins
                            .receive(
                                &mut *tx,
                                &join_scope_of(scope, &join_id, iteration),
                                &config.owner_token,
                                expected_revision,
                                &branch_id,
                                &key,
                                now_tx,
                            )
                            .await
                        {
                            Ok((received, _)) => {
                                tx.commit().await?;
                                forked = received;
                                executed += 1;
                            }
                            Err(error) => {
                                let _ = tx.rollback().await;
                                return Ok(fail_join(
                                    pool,
                                    runs,
                                    scope,
                                    config,
                                    &run,
                                    Some(branch_id.clone()),
                                    executed,
                                    error,
                                )
                                .await?);
                            }
                        }
                        continue;
                    }
                    let mut prior_branch: Vec<(String, String)> = history
                        .iter()
                        .map(|step| (step.node_id.clone(), step.output.clone()))
                        .collect();
                    let mut cursor = history.len();
                    while cursor < path.len() {
                        let current = path[cursor].clone();
                        if executed >= config.max_steps_per_run {
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Advanced,
                                Some(current),
                                Some(&run),
                                executed,
                            ));
                        }
                        now = db_now(pool).await?;
                        if !execution_current(authority, scope, now) {
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Denied,
                                Some(current.clone()),
                                Some(&run),
                                executed,
                            ));
                        }
                        if !lease_fresh(&run, config, now) {
                            return Ok(report(
                                scope,
                                ResumeKind::Stale,
                                Some(current.clone()),
                                Some(&run),
                                executed,
                            ));
                        }
                        if !snapshot_unchanged(pool, runs, scope, &run).await? {
                            return Ok(report(
                                scope,
                                ResumeKind::Stale,
                                Some(current.clone()),
                                Some(&run),
                                executed,
                            ));
                        }
                        if !installation_unchanged(pool, scope, &run, catalogue).await? {
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Stale,
                                Some(current.clone()),
                                Some(&run),
                                executed,
                            ));
                        }
                        let step = branch_resume_step(
                            &run,
                            scope,
                            &join_id,
                            iteration,
                            &branch_id,
                            cursor,
                            &current,
                            &prior_branch,
                        );
                        let effect = match executor.execute(&step).await {
                            Ok(effect) => effect,
                            Err(error) if executor_denied(&error) => {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Denied,
                                    Some(current.clone()),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            Err(_) => StepEffect::Unknown,
                        };
                        match effect {
                            StepEffect::SuspendApproval(suspension) => {
                                return suspend_approval(
                                    pool,
                                    runs,
                                    authority,
                                    scope,
                                    config,
                                    &run,
                                    &current,
                                    iteration,
                                    &suspension,
                                    executed,
                                )
                                .await;
                            }
                            StepEffect::Waiting => {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Waiting,
                                    Some(current.clone()),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            StepEffect::Unknown => {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Uncertain,
                                    Some(current.clone()),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            StepEffect::Done { output, next_node } => {
                                let expected_next = if cursor + 1 < path.len() {
                                    path[cursor + 1].clone()
                                } else {
                                    join_id.clone()
                                };
                                let next_matches = next_node
                                    .as_deref()
                                    .is_none_or(|next| next == expected_next);
                                let has_edge = next_targets(&document, &current)
                                    .iter()
                                    .any(|target| target.as_str() == expected_next.as_str());
                                if !done_confirmed(next_matches, has_edge, output_storable(&output))
                                {
                                    release(pool, runs, scope, config).await?;
                                    return Ok(report(
                                        scope,
                                        ResumeKind::Uncertain,
                                        Some(current),
                                        Some(&run),
                                        executed,
                                    ));
                                }
                                let expected_revision = match u64::try_from(forked.revision) {
                                    Ok(revision) => revision,
                                    Err(_) => {
                                        release(pool, runs, scope, config).await?;
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Uncertain,
                                            Some(current),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                };
                                let value = Value::String(output.clone());
                                let mut tx = pool.begin().await?;
                                let now_tx = db_now_conn(&mut *tx).await?;
                                if !execution_current(authority, scope, now_tx) {
                                    tx.rollback().await?;
                                    release(pool, runs, scope, config).await?;
                                    return Ok(report(
                                        scope,
                                        ResumeKind::Uncertain,
                                        Some(current),
                                        Some(&run),
                                        executed,
                                    ));
                                }
                                if !lease_fresh(&run, config, now_tx) {
                                    tx.rollback().await?;
                                    return Ok(report(
                                        scope,
                                        ResumeKind::Uncertain,
                                        Some(current),
                                        Some(&run),
                                        executed,
                                    ));
                                }
                                let appended = match joins
                                    .append_branch_step(
                                        &mut *tx,
                                        &join_scope_of(scope, &join_id, iteration),
                                        &config.owner_token,
                                        &branch_id,
                                        cursor as i64,
                                        &step.step_key,
                                        &current,
                                        Some(&expected_next),
                                        &value,
                                        now_tx,
                                    )
                                    .await
                                {
                                    Ok((appended, _)) => appended,
                                    Err(error) => {
                                        let _ = tx.rollback().await;
                                        return Ok(fail_join(
                                            pool,
                                            runs,
                                            scope,
                                            config,
                                            &run,
                                            Some(current.clone()),
                                            executed,
                                            error,
                                        )
                                        .await?);
                                    }
                                };
                                if appended.seq != cursor as i64 + 1
                                    || appended.step_key != step.step_key
                                    || appended.node_id != current
                                    || appended.next_node.as_deref() != Some(expected_next.as_str())
                                    || appended.output != value
                                {
                                    tx.rollback().await?;
                                    release(pool, runs, scope, config).await?;
                                    return Ok(report(
                                        scope,
                                        ResumeKind::Uncertain,
                                        Some(current),
                                        Some(&run),
                                        executed,
                                    ));
                                }
                                if cursor + 1 == path.len() {
                                    match joins
                                        .receive(
                                            &mut *tx,
                                            &join_scope_of(scope, &join_id, iteration),
                                            &config.owner_token,
                                            expected_revision,
                                            &branch_id,
                                            &key,
                                            now_tx,
                                        )
                                        .await
                                    {
                                        Ok((received, _)) => {
                                            forked = received;
                                        }
                                        Err(error) => {
                                            let _ = tx.rollback().await;
                                            return Ok(fail_join(
                                                pool,
                                                runs,
                                                scope,
                                                config,
                                                &run,
                                                Some(current.clone()),
                                                executed,
                                                error,
                                            )
                                            .await?);
                                        }
                                    }
                                }
                                tx.commit().await?;
                                executed += 1;
                                prior_branch.push((current.clone(), output.clone()));
                                cursor += 1;
                            }
                        }
                    }
                }
                if !forked.state.is_joined() {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Waiting,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if executed >= config.max_steps_per_run {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Advanced,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                now = db_now(pool).await?;
                if !execution_current(authority, scope, now) {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Denied,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !lease_fresh(&run, config, now) {
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                let split_key = step_key(scope, &node_id, run.checkpoint.steps().len());
                let split_output = format!("split:{join_id}:{iteration}");
                let mut tx = pool.begin().await?;
                let now_tx = db_now_conn(&mut *tx).await?;
                if !execution_current(authority, scope, now_tx) {
                    tx.rollback().await?;
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Denied,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !lease_fresh(&run, config, now_tx) {
                    tx.rollback().await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                match runs
                    .complete_step(
                        &mut *tx,
                        RunCompleteStepArgs {
                            scope,
                            owner_token: &config.owner_token,
                            expected_revision: run.checkpoint.revision(),
                            node_id: &node_id,
                            step_key: &split_key,
                            output: &split_output,
                            next_node: Some(&join_id),
                            now: now_tx,
                        },
                    )
                    .await
                {
                    Ok(next_run) => {
                        tx.commit().await?;
                        run = leased(next_run, config);
                        executed += 1;
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        match persist_err(&error) {
                            PersistErr::StepConflict => {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Uncertain,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::LeaseHeld | PersistErr::Stale => {
                                return Ok(report(
                                    scope,
                                    ResumeKind::Stale,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::Terminated => {
                                return Ok(report(
                                    scope,
                                    ResumeKind::Terminal,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::Denied => {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Denied,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::Missing => {
                                return Ok(report(
                                    scope,
                                    ResumeKind::Missing,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::Invalid => {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Invalid,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::Propagate | PersistErr::EpochStale => {
                                let _ = release(pool, runs, scope, config).await;
                                return Err(error);
                            }
                        }
                    }
                }
            }
            Plan::Join(node_id) => {
                if executed >= config.max_steps_per_run {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Advanced,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                now = db_now(pool).await?;
                if !execution_current(authority, scope, now) {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Denied,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !lease_fresh(&run, config, now) {
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                let next = match join_next(&document, &node_id) {
                    Ok(next) => next,
                    Err(_) => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Invalid,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                };
                let joins = PgGraphJoinStore::new();
                let mut tx = pool.begin().await?;
                let now_tx = db_now_conn(&mut *tx).await?;
                if !execution_current(authority, scope, now_tx) {
                    tx.rollback().await?;
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Denied,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !lease_fresh(&run, config, now_tx) {
                    tx.rollback().await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                let probe = join_scope_of(scope, &node_id, 0);
                let existing = match joins.list_for_run(&mut *tx, &probe).await {
                    Ok(existing) => existing,
                    Err(error) => {
                        let _ = tx.rollback().await;
                        return Ok(match persist_err(&error) {
                            PersistErr::Terminated => report(
                                scope,
                                ResumeKind::Terminal,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ),
                            PersistErr::LeaseHeld | PersistErr::Stale => report(
                                scope,
                                ResumeKind::Stale,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ),
                            PersistErr::Missing => report(
                                scope,
                                ResumeKind::Missing,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ),
                            PersistErr::Invalid => {
                                let _ = release(pool, runs, scope, config).await;
                                report(
                                    scope,
                                    ResumeKind::Invalid,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                )
                            }
                            PersistErr::Denied => {
                                let _ = release(pool, runs, scope, config).await;
                                report(
                                    scope,
                                    ResumeKind::Denied,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                )
                            }
                            _ => {
                                let _ = release(pool, runs, scope, config).await;
                                return Err(error);
                            }
                        });
                    }
                };
                let projected: Vec<(String, u32, Vec<String>)> = existing
                    .iter()
                    .map(|join| {
                        (
                            join.node_id.clone(),
                            join.iteration,
                            join.state.expected().to_vec(),
                        )
                    })
                    .collect();
                let joined = match latest_iteration(&projected, &node_id) {
                    Some(iteration) => existing
                        .iter()
                        .find(|join| join.node_id == node_id && join.iteration == iteration)
                        .filter(|join| join.state.is_joined())
                        .map(|join| (iteration, join.revision)),
                    None => None,
                };
                let Some((iteration, revision)) = joined else {
                    let kind = if latest_iteration(&projected, &node_id).is_some() {
                        ResumeKind::Waiting
                    } else {
                        ResumeKind::Invalid
                    };
                    tx.rollback().await?;
                    release(pool, runs, scope, config).await?;
                    return Ok(report(scope, kind, Some(node_id), Some(&run), executed));
                };
                if let Some(candidate) = existing
                    .iter()
                    .find(|join| join.node_id == node_id && join.iteration == iteration)
                {
                    let branches: Vec<String> = candidate.state.expected().to_vec();
                    let created_at = candidate.created_at;
                    if let Some(scratch) = latest_iteration(&projected, &node_id)
                        .and_then(|iteration| iteration.checked_add(1))
                    {
                        let stale = probe_join_epoch_stale(
                            pool,
                            scope,
                            &node_id,
                            scratch,
                            &branches,
                            &config.owner_token,
                            created_at,
                        )
                        .await
                        .unwrap_or(false);
                        if stale {
                            tx.rollback().await?;
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Stale,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ));
                        }
                    }
                }
                let output = format!("joined:{node_id}:{iteration}:{revision}");
                let key = step_key(scope, &node_id, run.checkpoint.steps().len());
                match runs
                    .complete_step(
                        &mut *tx,
                        RunCompleteStepArgs {
                            scope,
                            owner_token: &config.owner_token,
                            expected_revision: run.checkpoint.revision(),
                            node_id: &node_id,
                            step_key: &key,
                            output: &output,
                            next_node: Some(&next),
                            now: now_tx,
                        },
                    )
                    .await
                {
                    Ok(next_run) => {
                        tx.commit().await?;
                        run = leased(next_run, config);
                        executed += 1;
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        match persist_err(&error) {
                            PersistErr::StepConflict => {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Uncertain,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::LeaseHeld | PersistErr::Stale => {
                                return Ok(report(
                                    scope,
                                    ResumeKind::Stale,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::Terminated => {
                                return Ok(report(
                                    scope,
                                    ResumeKind::Terminal,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::Denied => {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Denied,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::Missing => {
                                return Ok(report(
                                    scope,
                                    ResumeKind::Missing,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::Invalid => {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Invalid,
                                    Some(node_id),
                                    Some(&run),
                                    executed,
                                ));
                            }
                            PersistErr::Propagate | PersistErr::EpochStale => {
                                let _ = release(pool, runs, scope, config).await;
                                return Err(error);
                            }
                        }
                    }
                }
            }
            Plan::Subflow(node_id) => {
                if executed >= config.max_steps_per_run {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Advanced,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                now = db_now(pool).await?;
                if !execution_current(authority, scope, now) {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Denied,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !lease_fresh(&run, config, now) {
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                let pin = match subflow_pin(&document, &node_id) {
                    Ok(pin) => pin,
                    Err(_) => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Invalid,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                };
                match verify_stored_child(pool, revisions, scope, &pin).await {
                    Ok(()) => {}
                    Err(Error::Business(error)) if isolated_code(error.code) => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Invalid,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    Err(error) => {
                        release(pool, runs, scope, config).await?;
                        return Err(error);
                    }
                }
                if !snapshot_unchanged(pool, runs, scope, &run).await? {
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !installation_unchanged(pool, scope, &run, catalogue).await? {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                let step = subflow_step(&run, scope, &node_id, &pin);
                let effect = match subflow.invoke(&step).await {
                    Ok(effect) => effect,
                    Err(error) if is_subflow_denied(&error) => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Denied,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    Err(_) => StepEffect::Unknown,
                };
                match effect {
                    StepEffect::SuspendApproval(_) => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Uncertain,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    StepEffect::Waiting => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Waiting,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    StepEffect::Unknown => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Uncertain,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    StepEffect::Done { output, next_node } => {
                        if let Some(next) = &next_node {
                            if !edge_ok(&document, &node_id, next) {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Uncertain,
                                    Some(node_id.clone()),
                                    Some(&run),
                                    executed,
                                ));
                            }
                        }
                        now = db_now(pool).await?;
                        if !execution_current(authority, scope, now) {
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Denied,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ));
                        }
                        if !lease_fresh(&run, config, now) {
                            return Ok(report(
                                scope,
                                ResumeKind::Stale,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ));
                        }
                        let mut tx = pool.begin().await?;
                        match runs
                            .complete_step(
                                &mut *tx,
                                RunCompleteStepArgs {
                                    scope,
                                    owner_token: &config.owner_token,
                                    expected_revision: step.revision,
                                    node_id: &node_id,
                                    step_key: &step.step_key,
                                    output: &output,
                                    next_node: next_node.as_deref(),
                                    now,
                                },
                            )
                            .await
                        {
                            Ok(next_run) => {
                                tx.commit().await?;
                                run = leased(next_run, config);
                                executed += 1;
                            }
                            Err(error) => {
                                let _ = tx.rollback().await;
                                match persist_err(&error) {
                                    PersistErr::StepConflict => {
                                        release(pool, runs, scope, config).await?;
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Uncertain,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::LeaseHeld | PersistErr::Stale => {
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Stale,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::Terminated => {
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Terminal,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::Denied => {
                                        release(pool, runs, scope, config).await?;
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Denied,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::Missing => {
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Missing,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::Invalid => {
                                        release(pool, runs, scope, config).await?;
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Invalid,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::Propagate | PersistErr::EpochStale => {
                                        let _ = release(pool, runs, scope, config).await;
                                        return Err(error);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Plan::Execute(node_id) => {
                if executed >= config.max_steps_per_run {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Advanced,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                now = db_now(pool).await?;
                if !execution_current(authority, scope, now) {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Denied,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !lease_fresh(&run, config, now) {
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id),
                        Some(&run),
                        executed,
                    ));
                }
                if !snapshot_unchanged(pool, runs, scope, &run).await? {
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id.clone()),
                        Some(&run),
                        executed,
                    ));
                }
                if !installation_unchanged(pool, scope, &run, catalogue).await? {
                    release(pool, runs, scope, config).await?;
                    return Ok(report(
                        scope,
                        ResumeKind::Stale,
                        Some(node_id.clone()),
                        Some(&run),
                        executed,
                    ));
                }
                let step = node_step(&run, scope, &node_id);
                let effect = match executor.execute(&step).await {
                    Ok(effect) => effect,
                    Err(error) if executor_denied(&error) => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Denied,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    Err(_) => StepEffect::Unknown,
                };
                match effect {
                    StepEffect::SuspendApproval(suspension) => {
                        if !approval_node(&document, &node_id) {
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Invalid,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ));
                        }
                        return suspend_approval(
                            pool,
                            runs,
                            authority,
                            scope,
                            config,
                            &run,
                            &node_id,
                            0,
                            &suspension,
                            executed,
                        )
                        .await;
                    }
                    StepEffect::Waiting => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Waiting,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    StepEffect::Unknown => {
                        release(pool, runs, scope, config).await?;
                        return Ok(report(
                            scope,
                            ResumeKind::Uncertain,
                            Some(node_id),
                            Some(&run),
                            executed,
                        ));
                    }
                    StepEffect::Done { output, next_node } => {
                        if let Some(next) = &next_node {
                            if !edge_ok(&document, &node_id, next) {
                                release(pool, runs, scope, config).await?;
                                return Ok(report(
                                    scope,
                                    ResumeKind::Uncertain,
                                    Some(node_id.clone()),
                                    Some(&run),
                                    executed,
                                ));
                            }
                        }
                        now = db_now(pool).await?;
                        if !execution_current(authority, scope, now) {
                            release(pool, runs, scope, config).await?;
                            return Ok(report(
                                scope,
                                ResumeKind::Denied,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ));
                        }
                        if !lease_fresh(&run, config, now) {
                            return Ok(report(
                                scope,
                                ResumeKind::Stale,
                                Some(node_id),
                                Some(&run),
                                executed,
                            ));
                        }
                        let mut tx = pool.begin().await?;
                        match runs
                            .complete_step(
                                &mut *tx,
                                RunCompleteStepArgs {
                                    scope,
                                    owner_token: &config.owner_token,
                                    expected_revision: step.revision,
                                    node_id: &node_id,
                                    step_key: &step.step_key,
                                    output: &output,
                                    next_node: next_node.as_deref(),
                                    now,
                                },
                            )
                            .await
                        {
                            Ok(next_run) => {
                                tx.commit().await?;
                                run = leased(next_run, config);
                                executed += 1;
                            }
                            Err(error) => {
                                let _ = tx.rollback().await;
                                match persist_err(&error) {
                                    PersistErr::StepConflict => {
                                        release(pool, runs, scope, config).await?;
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Uncertain,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::LeaseHeld | PersistErr::Stale => {
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Stale,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::Terminated => {
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Terminal,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::Denied => {
                                        release(pool, runs, scope, config).await?;
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Denied,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::Missing => {
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Missing,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::Invalid => {
                                        release(pool, runs, scope, config).await?;
                                        return Ok(report(
                                            scope,
                                            ResumeKind::Invalid,
                                            Some(node_id),
                                            Some(&run),
                                            executed,
                                        ));
                                    }
                                    PersistErr::Propagate | PersistErr::EpochStale => {
                                        let _ = release(pool, runs, scope, config).await;
                                        return Err(error);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub async fn resume_runs<E: NodeExecutor>(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    revisions: &PgGraphRevisionStore,
    catalogue: &Catalogue,
    authority: &ExecutionAuthority,
    scopes: &[GraphRunScope],
    config: &ResumeConfig,
    executor: &mut E,
) -> Result<Vec<ResumeReport>, Error> {
    config.validate()?;
    let mut subflow = DenySubflowExecutor;
    let mut reports = Vec::new();
    for scope in scopes.iter().take(config.limit) {
        reports.push(
            resume_run_with_subflow(
                pool,
                runs,
                revisions,
                catalogue,
                authority,
                scope,
                config,
                executor,
                &mut subflow,
            )
            .await?,
        );
    }
    Ok(reports)
}

pub async fn resume_runs_with_subflow<E: NodeExecutor, S: SubflowExecutor>(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    revisions: &PgGraphRevisionStore,
    catalogue: &Catalogue,
    authority: &ExecutionAuthority,
    scopes: &[GraphRunScope],
    config: &ResumeConfig,
    executor: &mut E,
    subflow: &mut S,
) -> Result<Vec<ResumeReport>, Error> {
    config.validate()?;
    let mut reports = Vec::new();
    for scope in scopes.iter().take(config.limit) {
        reports.push(
            resume_run_with_subflow(
                pool,
                runs,
                revisions,
                catalogue,
                authority,
                scope,
                config,
                executor,
                subflow,
            )
            .await?,
        );
    }
    Ok(reports)
}

pub async fn resume_run_pg_subflow<E: NodeExecutor>(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    revisions: &PgGraphRevisionStore,
    catalogue: &Catalogue,
    scope: &GraphRunScope,
    config: &ResumeConfig,
    executor: &mut E,
    subflow: &mut PgSubflowExecutor,
) -> Result<ResumeReport, Error> {
    let authority = subflow.authority.clone();
    resume_run_with_subflow(
        pool,
        runs,
        revisions,
        catalogue,
        &authority,
        scope,
        config,
        executor,
        subflow,
    )
    .await
}

pub async fn resume_runs_pg_subflow<E: NodeExecutor>(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    revisions: &PgGraphRevisionStore,
    catalogue: &Catalogue,
    scopes: &[GraphRunScope],
    config: &ResumeConfig,
    executor: &mut E,
    subflow: &mut PgSubflowExecutor,
) -> Result<Vec<ResumeReport>, Error> {
    config.validate()?;
    let authority = subflow.authority.clone();
    let mut reports = Vec::new();
    for scope in scopes.iter().take(config.limit) {
        reports.push(
            resume_run_with_subflow(
                pool,
                runs,
                revisions,
                catalogue,
                &authority,
                scope,
                config,
                executor,
                subflow,
            )
            .await?,
        );
    }
    Ok(reports)
}

pub struct VipGrant {
    pub current: AuthorizedWorkContext,
    pub pool: DatabasePool,
    pub holding_slug: String,
    pub menu_id: String,
    pub workspace_id: String,
    pub approved: ApprovedByScope,
    pub rule_branch_id: Option<String>,
    pub rule_id: String,
    pub rule_revision: i64,
    pub min_total_minor: i64,
    pub settled: SettledSaleEvent,
    pub approval: ApprovalState,
}

impl VipGrant {
    pub fn into_executor(
        self,
        action: String,
        document: &GraphDocument,
    ) -> Result<ApprovedVipNodeExecutor, BusinessError> {
        ApprovedVipNodeExecutor::new(
            self.current,
            self.pool,
            self.holding_slug,
            self.menu_id,
            self.workspace_id,
            self.approved,
            self.rule_branch_id,
            self.rule_id,
            self.rule_revision,
            self.min_total_minor,
            self.settled,
            self.approval,
            action,
            document,
        )
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn resume_run_approved_vip<E: NodeExecutor>(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    revisions: &PgGraphRevisionStore,
    catalogue: &Catalogue,
    authority: &ExecutionAuthority,
    scope: &GraphRunScope,
    config: &ResumeConfig,
    delegated: &mut E,
    grant: VipGrant,
    action: String,
    document: &GraphDocument,
) -> Result<ResumeReport, Error> {
    if !vip_grant_matches_scope(scope, &grant.approval) {
        return Err(vip_denied().into());
    }
    if vip_document_is_mismatched(pool, runs, revisions, scope, document).await? {
        return Err(vip_denied().into());
    }
    let vip = grant.into_executor(action, document)?;
    let mut dispatch = DispatchNodeExecutor::new(delegated, Some(vip));
    resume_run(pool, runs, revisions, catalogue, authority, scope, config, &mut dispatch).await
}

#[allow(clippy::too_many_arguments)]
pub async fn resume_runs_approved_vip<E: NodeExecutor>(
    pool: &PgPool,
    runs: &PgGraphRunStore,
    revisions: &PgGraphRevisionStore,
    catalogue: &Catalogue,
    authority: &ExecutionAuthority,
    scopes: &[GraphRunScope],
    config: &ResumeConfig,
    delegated: &mut E,
    mut grant: impl FnMut(usize, &GraphRunScope) -> VipGrant,
    action: &str,
    mut documents: impl FnMut(usize, &GraphRunScope) -> GraphDocument,
) -> Result<Vec<ResumeReport>, Error> {
    config.validate()?;
    let mut reports = Vec::new();
    for (index, scope) in scopes.iter().take(config.limit).enumerate() {
        let document = documents(index, scope);
        reports.push(
            resume_run_approved_vip(
                pool,
                runs,
                revisions,
                catalogue,
                authority,
                scope,
                config,
                delegated,
                grant(index, scope),
                action.to_owned(),
                &document,
            )
            .await?,
        );
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;
    use erpx_workflow_server::public::graph::{EdgeKind, GraphEdge, GraphNode, NodeKind};
    use erpx_workflow_server::public::graph_run::{CheckpointScope, CheckpointState, StepArgs};
    use std::collections::VecDeque;

    fn scope() -> GraphRunScope {
        GraphRunScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
        }
    }

    fn config() -> ResumeConfig {
        ResumeConfig {
            owner_token: "owner-1-token-0001".into(),
            lease_span_ms: 600_000,
            max_steps_per_run: 16,
            limit: 10,
        }
    }

    fn authority() -> ExecutionAuthority {
        ExecutionAuthority {
            actor: "user-1".into(),
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflows: vec!["approve".into()],
            permissions: vec![EXECUTE_PERMISSION.into()],
            expires_at: 2_000,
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

    fn document() -> GraphDocument {
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                GraphEdge {
                    id: "e1".into(),
                    from: "s".into(),
                    to: "t".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
                GraphEdge {
                    id: "e2".into(),
                    from: "t".into(),
                    to: "e".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
            ],
        )
        .unwrap()
    }

    fn run_of(checkpoint: CheckpointState) -> GraphRun {
        GraphRun {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
            start_node: "s".into(),
            version: 1,
            status: "running".into(),
            cursor_node: checkpoint.current_node().map(str::to_owned),
            cursor_seq: checkpoint.revision() as i64,
            lease_token: None,
            lease_fence: checkpoint.lease_generation() as i64,
            lease_until: None,
            created_at: 900,
            updated_at: 950,
            checkpoint,
        }
    }

    fn crashed() -> CheckpointState {
        let document = document();
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let running = CheckpointState::for_document(cscope.clone(), "approve", 1, &document, "s")
            .unwrap()
            .acquire_lease(0, &cscope)
            .unwrap();
        let key = step_key(&scope(), "s", 0);
        let completed = running
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &cscope,
                lease_generation: 1,
                node_id: "s",
                key: &key,
                output: "out-s",
                next_node: Some("t"),
            })
            .unwrap();
        completed
            .release_lease(
                completed.revision(),
                &cscope,
                completed.lease_generation(),
            )
            .unwrap()
            .resume()
            .unwrap()
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    #[test]
    fn approved_vip_executor_rejects_unsupported_actions_and_foreign_steps() {
        use erpx_workflow_server::public::graph_approval::ApprovalScope;
        use erpx_workflow_server::public::graph_inbox::{EnterArgs, suspend};

        assert!(vip_action_supported(APPROVED_VIP_ACTION));
        assert!(!vip_action_supported("none"));
        assert!(!vip_action_supported(""));
        assert_eq!(vip_action_denied().code, "GRAPH_RESUME_VIP_ACTION_UNSUPPORTED");

        let checkpoint = crashed();
        let approval = suspend(EnterArgs {
            scope: ApprovalScope::new("company-1", "run-1", "t", 0).unwrap(),
            checkpoint: &checkpoint,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let run = run_of(crashed());
        let step = node_step(&run, &scope(), "t");
        assert!(vip_step_matches(&step, &approval));

        let mut foreign_node = step.clone();
        foreign_node.node_id = "e".to_owned();
        assert!(!vip_step_matches(&foreign_node, &approval));

        let mut foreign_run = step.clone();
        foreign_run.scope.run_key = "run-2".to_owned();
        assert!(!vip_step_matches(&foreign_run, &approval));

        let mut foreign_tenant = step.clone();
        foreign_tenant.scope.company = CompanyId::new("company-2").unwrap();
        assert!(!vip_step_matches(&foreign_tenant, &approval));

        let mut foreign_key = step;
        foreign_key.step_key = "grs:forged".to_owned();
        assert!(!vip_step_matches(&foreign_key, &approval));

        let branch = branch_resume_step(
            &run,
            &scope(),
            "j",
            0,
            "a",
            1,
            "t",
            &[("a".to_owned(), "out-a".to_owned())],
        );
        assert_eq!(branch.branch.as_ref().unwrap().seq, 2);
        assert!(vip_step_matches(&branch, &approval));

        let mut foreign_branch = branch.clone();
        foreign_branch.branch.as_mut().unwrap().seq = 1;
        assert!(!vip_step_matches(&foreign_branch, &approval));

        let mut foreign_join = branch.clone();
        foreign_join.branch.as_mut().unwrap().join_id = "k".to_owned();
        assert!(!vip_step_matches(&foreign_join, &approval));

        let mut foreign_branch_tenant = branch;
        foreign_branch_tenant.scope.company = CompanyId::new("company-2").unwrap();
        assert!(!vip_step_matches(&foreign_branch_tenant, &approval));

        assert_eq!(vip_successor(&document(), "t").unwrap(), Some("e".to_owned()));
        assert_eq!(vip_successor(&document(), "e").unwrap(), None);
        assert!(vip_successor(&document(), "missing").is_err());
        assert!(vip_successor(&split_document(), "sp").is_err());

        assert!(executor_denied(&vip_denied()));
        assert!(!executor_denied(&vip_unavailable()));
    }

    #[test]
    fn dispatch_routes_only_the_approved_vip_node() {
        use erpx_workflow_server::public::graph_approval::ApprovalScope;
        use erpx_workflow_server::public::graph_inbox::{EnterArgs, suspend};

        let checkpoint = crashed();
        let approval = suspend(EnterArgs {
            scope: ApprovalScope::new("company-1", "run-1", "t", 0).unwrap(),
            checkpoint: &checkpoint,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let run = run_of(crashed());
        let step = node_step(&run, &scope(), "t");
        assert!(vip_routes(&step, &approval));

        let mut forged_key = step.clone();
        forged_key.step_key = "grs:forged".to_owned();
        assert!(vip_routes(&forged_key, &approval));

        let mut foreign_node = step.clone();
        foreign_node.node_id = "e".to_owned();
        assert!(!vip_routes(&foreign_node, &approval));

        let mut foreign_run = step.clone();
        foreign_run.scope.run_key = "run-2".to_owned();
        assert!(!vip_routes(&foreign_run, &approval));

        let mut foreign_tenant = step;
        foreign_tenant.scope.company = CompanyId::new("company-2").unwrap();
        assert!(!vip_routes(&foreign_tenant, &approval));
    }

    #[test]
    fn approved_vip_grant_must_match_the_resume_scope() {
        use erpx_workflow_server::public::graph_approval::ApprovalScope;
        use erpx_workflow_server::public::graph_inbox::{EnterArgs, suspend};

        let checkpoint = crashed();
        let approval = suspend(EnterArgs {
            scope: ApprovalScope::new("company-1", "run-1", "t", 0).unwrap(),
            checkpoint: &checkpoint,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        assert!(vip_grant_matches_scope(&scope(), &approval));
        let mut foreign_tenant = scope();
        foreign_tenant.company = CompanyId::new("company-2").unwrap();
        assert!(!vip_grant_matches_scope(&foreign_tenant, &approval));
        let mut foreign_run = scope();
        foreign_run.run_key = "run-2".into();
        assert!(!vip_grant_matches_scope(&foreign_run, &approval));
    }

    #[test]
    fn approved_vip_document_must_equal_the_pinned_revision() {
        use erpx_platform_shared_server::public::UserId;

        let run = run_of(crashed());
        let pinned_doc = document();
        let revision = GraphRevision {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            version: 1,
            document: pinned_doc.clone(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 1,
        };
        assert!(!vip_document_mismatch(
            &scope(),
            Some(&run),
            Some(&revision),
            &pinned_doc
        ));

        let mut caller = document();
        caller
            .edges
            .iter_mut()
            .find(|entry| entry.id == "e2")
            .unwrap()
            .to = "s".into();
        assert_eq!(vip_successor(&caller, "t").unwrap(), Some("s".to_owned()));
        assert!(vip_document_mismatch(
            &scope(),
            Some(&run),
            Some(&revision),
            &caller
        ));
        assert_eq!(
            vip_pinned_successor(&run, Some(&revision), "t").unwrap(),
            Some("e".to_owned())
        );
        assert!(vip_pinned_successor(&run, None, "t").is_err());

        assert!(vip_document_mismatch(
            &scope(),
            Some(&run),
            None,
            &pinned_doc
        ));
        assert!(!vip_document_mismatch(
            &scope(),
            None,
            None,
            &pinned_doc
        ));
        let mut terminal = run.clone();
        terminal.status = "completed".into();
        assert!(!vip_document_mismatch(
            &scope(),
            Some(&terminal),
            None,
            &pinned_doc
        ));
    }

    #[tokio::test]
    async fn dispatch_without_grant_delegates_to_inner_executor() {
        let run = run_of(crashed());
        let scripted = ScriptedExecutor {
            effects: VecDeque::from(vec![Ok(StepEffect::Done {
                output: "out-t".into(),
                next_node: Some("e".into()),
            })]),
            seen: Vec::new(),
        };
        let mut dispatch = DispatchNodeExecutor::new(scripted, None);
        let step = node_step(&run, &scope(), "t");
        let effect = dispatch.execute(&step).await.unwrap();
        assert_eq!(
            effect,
            StepEffect::Done {
                output: "out-t".to_owned(),
                next_node: Some("e".to_owned()),
            }
        );
        assert_eq!(dispatch.delegated.seen.len(), 1);
        assert_eq!(dispatch.delegated.seen[0].node_id, "t");
    }

    #[test]
    fn config_bounds_token_span_budget_and_limit() {
        assert!(config().validate().is_ok());
        assert_eq!(config().lease_until(1_000).unwrap(), 601_000);
        let mut weak = config();
        weak.owner_token = "short".into();
        assert_eq!(code(weak.validate()), "GRAPH_RESUME_INVALID");
        let mut bad = config();
        bad.lease_span_ms = 0;
        assert_eq!(code(bad.validate()), "GRAPH_RESUME_INVALID");
        let mut bad = config();
        bad.lease_span_ms = MAX_SPAN_MS + 1;
        assert_eq!(code(bad.validate()), "GRAPH_RESUME_INVALID");
        let mut bad = config();
        bad.max_steps_per_run = 0;
        assert_eq!(code(bad.validate()), "GRAPH_RESUME_INVALID");
        let mut bad = config();
        bad.max_steps_per_run = MAX_STEPS_PER_RUN + 1;
        assert_eq!(code(bad.validate()), "GRAPH_RESUME_INVALID");
        let mut bad = config();
        bad.limit = 0;
        assert_eq!(code(bad.validate()), "GRAPH_RESUME_INVALID");
        let mut bad = config();
        bad.limit = MAX_SCOPES + 1;
        assert_eq!(code(bad.validate()), "GRAPH_RESUME_INVALID");
        assert_eq!(
            config().lease_until(MAX_CLOCK).unwrap_err().code,
            "GRAPH_RESUME_INVALID"
        );
    }

    #[test]
    fn step_and_finish_keys_are_deterministic_and_scope_bound() {
        let base = step_key(&scope(), "t", 1);
        assert_eq!(base, step_key(&scope(), "t", 1));
        assert!(base.starts_with("grs:"));
        assert_eq!(base.len(), 68);
        assert_ne!(base, step_key(&scope(), "s", 1));
        assert_ne!(base, step_key(&scope(), "t", 2));
        let mut other = scope();
        other.company = CompanyId::new("company-2").unwrap();
        assert_ne!(base, step_key(&other, "t", 1));
        let mut other = scope();
        other.product = "crm".into();
        assert_ne!(base, step_key(&other, "t", 1));
        let mut other = scope();
        other.workflow = "settle".into();
        assert_ne!(base, step_key(&other, "t", 1));
        let mut other = scope();
        other.run_key = "run-2".into();
        assert_ne!(base, step_key(&other, "t", 1));
        let finish = finish_key(&scope(), 2);
        assert_eq!(finish, finish_key(&scope(), 2));
        assert!(finish.starts_with("grf:"));
        assert_ne!(finish, base);
        assert_ne!(finish, finish_key(&scope(), 3));
    }

    #[test]
    fn execution_authorization_rechecks_expiry_scope_workflow_and_permission() {
        assert!(execution_current(&authority(), &scope(), 1_000));
        assert!(authorize_execution(&authority(), &scope(), 1_999).is_ok());
        assert_eq!(
            code(authorize_execution(&authority(), &scope(), 2_000)),
            "GRAPH_RESUME_CONTEXT_EXPIRED"
        );
        assert_eq!(
            authorize_execution(&authority(), &scope(), 2_000)
                .unwrap_err()
                .kind,
            FailureKind::Forbidden
        );
        assert!(!execution_current(&authority(), &scope(), 0));
        let mut foreign = scope();
        foreign.company = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(authorize_execution(&authority(), &foreign, 1_000)),
            "GRAPH_RESUME_SCOPE_MISMATCH"
        );
        let mut foreign = scope();
        foreign.product = "crm".into();
        assert_eq!(
            code(authorize_execution(&authority(), &foreign, 1_000)),
            "GRAPH_RESUME_SCOPE_MISMATCH"
        );
        let mut scoped = authority();
        scoped.workflows = vec!["settle".into()];
        assert_eq!(
            code(authorize_execution(&scoped, &scope(), 1_000)),
            "GRAPH_RESUME_SCOPE_MISMATCH"
        );
        let mut unscoped = authority();
        unscoped.workflows = vec![];
        assert_eq!(
            code(authorize_execution(&unscoped, &scope(), 1_000)),
            "GRAPH_RESUME_SCOPE_MISMATCH"
        );
        assert!(!execution_current(&unscoped, &scope(), 1_000));
    }

    #[test]
    fn execution_authorization_denies_read_only_viewers_and_stale_actors() {
        let mut viewer = authority();
        viewer.permissions = vec!["workflow.graph.read".into()];
        assert_eq!(
            code(authorize_execution(&viewer, &scope(), 1_000)),
            "GRAPH_RESUME_PERMISSION_REQUIRED"
        );
        assert!(!execution_current(&viewer, &scope(), 1_000));
        let mut viewer = authority();
        viewer.permissions = vec!["workflow.graph.read".into(), "workflow.graph.start".into()];
        assert_eq!(
            code(authorize_execution(&viewer, &scope(), 1_000)),
            "GRAPH_RESUME_PERMISSION_REQUIRED"
        );
        let mut executor = authority();
        executor.permissions = vec!["workflow.graph.read".into(), EXECUTE_PERMISSION.into()];
        assert!(authorize_execution(&executor, &scope(), 1_000).is_ok());
        let mut no_grant = authority();
        no_grant.permissions = vec![];
        assert_eq!(
            code(authorize_execution(&no_grant, &scope(), 1_000)),
            "GRAPH_RESUME_PERMISSION_REQUIRED"
        );
        let mut stale = authority();
        stale.actor = String::new();
        assert_eq!(
            code(authorize_execution(&stale, &scope(), 1_000)),
            "GRAPH_RESUME_INVALID"
        );
        assert!(!execution_current(&stale, &scope(), 1_000));
        let mut stale = authority();
        stale.actor = "bad\tactor".into();
        assert_eq!(
            code(authorize_execution(&stale, &scope(), 1_000)),
            "GRAPH_RESUME_INVALID"
        );
        let mut stale = authority();
        stale.expires_at = 0;
        assert_eq!(
            code(authorize_execution(&stale, &scope(), 1_000)),
            "GRAPH_RESUME_INVALID"
        );
        let mut bad_scope = scope();
        bad_scope.run_key = String::new();
        assert_eq!(
            code(authorize_execution(&authority(), &bad_scope, 1_000)),
            "GRAPH_RUN_INVALID"
        );
    }

    #[test]
    fn installation_rejects_stale_default_and_superseded_runs() {
        use erpx_workflow_server::public::default_workflow::{Origin, WorkflowDefault};
        let catalogue =
            Catalogue::new([WorkflowDefault::new("finance", "approve", 3).unwrap()]).unwrap();
        let run = |workflow: &str, version: i64| {
            let mut run = run_of(crashed());
            run.workflow = workflow.into();
            run.version = version;
            run
        };
        let selection = |workflow: &str, version: i64, origin: Origin| Selection {
            product: "finance".into(),
            workflow: workflow.into(),
            version,
            origin,
        };
        assert!(installation_current(
            &run("approve", 3),
            Some(&selection("approve", 3, Origin::Default)),
            &catalogue
        ));
        assert!(!installation_current(
            &run("approve", 2),
            Some(&selection("approve", 2, Origin::Default)),
            &catalogue
        ));
        assert!(!installation_current(
            &run("approve", 2),
            Some(&selection("approve", 3, Origin::Default)),
            &catalogue
        ));
        assert!(!installation_current(
            &run("approve", 3),
            None,
            &catalogue
        ));
        let published = selection("custom", 2, Origin::Published);
        assert!(installation_current(
            &run("custom", 2),
            Some(&published),
            &catalogue
        ));
        assert!(installation_current(
            &run("custom", 2),
            Some(&published),
            &Catalogue::default()
        ));
        assert!(!installation_current(
            &run("approve", 3),
            Some(&published),
            &catalogue
        ));
        let mut foreign = selection("approve", 3, Origin::Default);
        foreign.product = "crm".into();
        assert!(!installation_current(
            &run("approve", 3),
            Some(&foreign),
            &catalogue
        ));
    }

    #[test]
    fn restart_plan_resumes_at_cursor_without_replaying_the_committed_step() {
        let document = document();
        let resumed = crashed();
        let run = run_of(resumed.clone());
        assert_eq!(
            plan(&run, &document).unwrap(),
            Plan::Execute("t".to_owned())
        );
        let step = node_step(&run, &scope(), "t");
        assert_eq!(
            step.prior_outputs,
            vec![("s".to_owned(), "out-s".to_owned())]
        );
        assert_eq!(step.revision, resumed.revision());
        assert_eq!(step.step_key, step_key(&scope(), "t", 1));
        assert_eq!(step_key(&scope(), "s", 0), step_key(&scope(), "s", 0));
        assert_ne!(step.step_key, step_key(&scope(), "s", 0));
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let running = resumed.acquire_lease(resumed.revision(), &cscope).unwrap();
        let done_t = running
            .complete_step(StepArgs {
                expected_revision: running.revision(),
                scope: &cscope,
                lease_generation: running.lease_generation(),
                node_id: "t",
                key: &step_key(&scope(), "t", 1),
                output: "out-t",
                next_node: Some("e"),
            })
            .unwrap();
        let run2 = run_of(done_t);
        assert_eq!(plan(&run2, &document).unwrap(), Plan::Finish);
    }

    #[test]
    fn plan_is_terminal_for_a_finished_checkpoint() {
        let document = document();
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let running = CheckpointState::for_document(cscope.clone(), "approve", 1, &document, "s")
            .unwrap()
            .acquire_lease(0, &cscope)
            .unwrap();
        let finished = running
            .finish(1, &cscope, 1, &finish_key(&scope(), 0))
            .unwrap();
        let mut run = run_of(finished);
        run.status = "completed".into();
        assert_eq!(plan(&run, &document).unwrap(), Plan::Terminal);
    }

    #[test]
    fn plan_rejects_a_checkpoint_outside_the_run_scope() {
        let document = document();
        let mut run = run_of(crashed());
        run.run_key = "run-2".into();
        assert_eq!(code(plan(&run, &document)), "GRAPH_RESUME_SOURCE_INVALID");
    }

    #[test]
    fn plan_rehydrates_after_lease_expiry_and_preserves_the_single_applied_receipt() {
        let document = document();
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let running = CheckpointState::for_document(cscope.clone(), "approve", 1, &document, "s")
            .unwrap()
            .acquire_lease(0, &cscope)
            .unwrap();
        let key = step_key(&scope(), "s", 0);
        let stopped = running
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &cscope,
                lease_generation: 1,
                node_id: "s",
                key: &key,
                output: "out-s",
                next_node: Some("t"),
            })
            .unwrap();
        let mut run = run_of(stopped.clone());
        run.lease_token = Some("owner-2-token-0002".into());
        run.lease_until = Some(1_000);
        assert!(!lease_fresh(&run, &config(), 2_000));
        let rehydrated = stopped
            .release_lease(stopped.revision(), &cscope, stopped.lease_generation())
            .unwrap()
            .resume_for(&document)
            .unwrap();
        assert_eq!(rehydrated.steps(), stopped.steps());
        assert_eq!(rehydrated.steps().len(), 1);
        assert_eq!(
            plan(&run, &document).unwrap(),
            Plan::Execute("t".to_owned())
        );
        let step = node_step(&run, &scope(), "t");
        assert_eq!(
            step.prior_outputs,
            vec![("s".to_owned(), "out-s".to_owned())]
        );
        assert_eq!(step.step_key, step_key(&scope(), "t", 1));
        let mut other = document.clone();
        other.schema_version = document.schema_version + 1;
        assert_eq!(code(plan(&run, &other)), "GRAPH_RESUME_SOURCE_INVALID");
        let mut drifted = run_of(crashed());
        drifted.cursor_node = Some("s".into());
        assert_eq!(
            code(plan(&drifted, &document)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        drifted.cursor_node = Some("t".into());
        drifted.lease_fence = 99;
        assert_eq!(
            code(plan(&drifted, &document)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
    }

    #[test]
    fn fresh_lease_running_pending_plans_execute_and_domain_guard_stays_closed() {
        let document = document();
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let running = CheckpointState::for_document(cscope.clone(), "approve", 1, &document, "s")
            .unwrap()
            .acquire_lease(0, &cscope)
            .unwrap();
        let key = step_key(&scope(), "s", 0);
        let pending = running
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &cscope,
                lease_generation: 1,
                node_id: "s",
                key: &key,
                output: "out-s",
                next_node: Some("t"),
            })
            .unwrap();
        assert_eq!(
            code(pending.resume()),
            "GRAPH_CHECKPOINT_RECONCILIATION_REQUIRED"
        );
        assert_eq!(
            code(pending.resume_for(&document)),
            "GRAPH_CHECKPOINT_RECONCILIATION_REQUIRED"
        );
        let mut run = run_of(pending);
        run.lease_token = Some(config().owner_token.clone());
        run.lease_until = Some(601_000);
        assert!(lease_fresh(&run, &config(), 1_000));
        assert!(execution_current(&authority(), &scope(), 1_000));
        assert!(!execution_current(&authority(), &scope(), 2_000));
        assert_eq!(
            plan(&run, &document).unwrap(),
            Plan::Execute("t".to_owned())
        );
        run.lease_fence = 99;
        assert_eq!(code(plan(&run, &document)), "GRAPH_RESUME_SOURCE_INVALID");
    }

    #[test]
    fn edge_must_be_declared_in_the_pinned_document() {
        let document = document();
        assert!(edge_ok(&document, "s", "t"));
        assert!(edge_ok(&document, "t", "e"));
        assert!(!edge_ok(&document, "t", "s"));
        assert!(!edge_ok(&document, "s", "e"));
        assert!(!edge_ok(&document, "s", "s"));
    }

    #[test]
    fn persist_errors_map_to_fenced_outcomes() {
        let err = |code: &'static str| {
            persist_err(&BusinessError::new(FailureKind::Conflict, code, "x").into())
        };
        assert_eq!(err("GRAPH_RUN_LEASE_HELD"), PersistErr::LeaseHeld);
        assert_eq!(err("GRAPH_CHECKPOINT_LEASE_HELD"), PersistErr::LeaseHeld);
        assert_eq!(err("GRAPH_CHECKPOINT_SCOPE_MISMATCH"), PersistErr::Denied);
        assert_eq!(err("GRAPH_RUN_NOT_FOUND"), PersistErr::Missing);
        assert_eq!(err("GRAPH_CHECKPOINT_NOT_RUNNING"), PersistErr::Propagate);
        assert_eq!(err("GRAPH_CHECKPOINT_STATE_INVALID"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_RUN_LEASE_STALE"), PersistErr::Stale);
        assert_eq!(err("GRAPH_RUN_REVISION_CONFLICT"), PersistErr::Stale);
        assert_eq!(err("GRAPH_CHECKPOINT_LEASE_FENCED"), PersistErr::Stale);
        assert_eq!(err("GRAPH_RUN_STEP_CONFLICT"), PersistErr::StepConflict);
        assert_eq!(err("GRAPH_RUN_TERMINATED"), PersistErr::Terminated);
        assert_eq!(err("GRAPH_RUN_INVALID"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_RESUME_INVALID"), PersistErr::Propagate);
        assert_eq!(err("GRAPH_RUN_SOURCE_INVALID"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_REVISION_SOURCE_INVALID"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_REVISION_INVALID"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_CHECKPOINT_PIN_MISMATCH"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_RESUME_SOURCE_INVALID"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_REVISION_CONFLICT"), PersistErr::Propagate);
    }

    #[test]
    fn replayed_step_restores_verified_lease_and_resumes_at_the_next_node() {
        let mut run = run_of(crashed());
        run.lease_token = None;
        run.lease_until = Some(3_000);
        assert!(!lease_fresh(&run, &config(), 1_000));
        let restored = leased(run.clone(), &config());
        assert!(lease_fresh(&restored, &config(), 1_000));
        assert!(!lease_fresh(&restored, &config(), 3_000));
        assert_eq!(
            plan(&restored, &document()).unwrap(),
            Plan::Execute("t".to_owned())
        );
        let mut released = run.clone();
        released.lease_until = None;
        assert!(leased(released, &config()).lease_token.is_none());
        let mut other = run;
        other.lease_token = Some("owner-2-token-0002".to_owned());
        assert_eq!(
            leased(other, &config()).lease_token.as_deref(),
            Some("owner-2-token-0002")
        );
    }

    #[test]
    fn repeated_resume_reuses_owned_live_lease_without_advancing_checkpoint() {
        let document = document();
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let running = CheckpointState::for_document(cscope.clone(), "approve", 1, &document, "s")
            .unwrap()
            .acquire_lease(0, &cscope)
            .unwrap();
        let key = step_key(&scope(), "s", 0);
        let pending = running
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &cscope,
                lease_generation: 1,
                node_id: "s",
                key: &key,
                output: "out-s",
                next_node: Some("t"),
            })
            .unwrap();
        let checkpoint_before = pending.clone();
        let mut run = run_of(pending);
        run.lease_token = Some(token_digest(&config().owner_token));
        run.lease_until = Some(3_000);
        assert_eq!(token_digest(&config().owner_token).len(), 64);
        assert_ne!(token_digest(&config().owner_token), config().owner_token);
        assert!(owned_live_lease(&run, &config(), 1_000));
        assert_eq!(run.checkpoint, checkpoint_before);
        assert!(!owned_live_lease(&run, &config(), 3_000));
        let mut other = run.clone();
        other.lease_token = Some(token_digest("owner-2-token-0002"));
        assert!(!owned_live_lease(&other, &config(), 1_000));
        let mut waiting = run_of(crashed());
        waiting.lease_token = Some(token_digest(&config().owner_token));
        waiting.lease_until = Some(3_000);
        assert!(!owned_live_lease(&waiting, &config(), 1_000));
        let renewed_run =
            renewed(&run, run.lease_token.as_deref(), &config(), 1_000, 601_000).unwrap();
        assert_eq!(
            renewed_run.lease_token.as_deref(),
            Some(config().owner_token.as_str())
        );
        assert_eq!(renewed_run.lease_until, Some(601_000));
        assert_eq!(renewed_run.updated_at, 1_000);
        assert_eq!(renewed_run.checkpoint, checkpoint_before);
        assert_eq!(renewed_run.lease_fence, run.lease_fence);
        assert_eq!(renewed_run.cursor_seq, run.cursor_seq);
        assert!(lease_fresh(&renewed_run, &config(), 3_000));
        assert!(
            renewed(&other, other.lease_token.as_deref(), &config(), 1_000, 601_000).is_none()
        );
        assert!(renewed(&run, run.lease_token.as_deref(), &config(), 3_000, 603_000).is_none());
        assert!(renewed(&run, None, &config(), 1_000, 601_000).is_none());
    }

    #[test]
    fn snapshot_current_rejects_takeover_fence_revision_and_progress_drift() {
        let run = run_of(crashed());
        assert!(snapshot_current(&run, &run.clone()));
        let mut taken_over = run.clone();
        taken_over.lease_fence += 1;
        assert!(!snapshot_current(&run, &taken_over));
        let mut released = run.clone();
        released.status = "paused".into();
        assert!(!snapshot_current(&run, &released));
        let mut foreign = run.clone();
        foreign.run_key = "run-2".into();
        assert!(!snapshot_current(&run, &foreign));
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let running = run
            .checkpoint
            .resume()
            .unwrap()
            .acquire_lease(run.checkpoint.revision(), &cscope)
            .unwrap();
        let done_t = running
            .complete_step(StepArgs {
                expected_revision: running.revision(),
                scope: &cscope,
                lease_generation: running.lease_generation(),
                node_id: "t",
                key: &step_key(&scope(), "t", 1),
                output: "out-t",
                next_node: Some("e"),
            })
            .unwrap();
        let progressed = run_of(done_t);
        assert!(!snapshot_current(&run, &progressed));
        assert!(!snapshot_current(&progressed, &run));
    }

    #[test]
    fn snapshot_current_rejects_same_length_foreign_step_output() {
        let base = run_of(crashed());
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let running = CheckpointState::for_document(cscope.clone(), "approve", 1, &document(), "s")
            .unwrap()
            .acquire_lease(0, &cscope)
            .unwrap();
        let completed = running
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &cscope,
                lease_generation: 1,
                node_id: "s",
                key: &step_key(&scope(), "s", 0),
                output: "foreign-out",
                next_node: Some("t"),
            })
            .unwrap();
        let foreign = completed
            .release_lease(
                completed.revision(),
                &cscope,
                completed.lease_generation(),
            )
            .unwrap()
            .resume()
            .unwrap();
        let foreign = run_of(foreign);
        assert_eq!(foreign.checkpoint.revision(), base.checkpoint.revision());
        assert_eq!(foreign.checkpoint.steps().len(), base.checkpoint.steps().len());
        assert_eq!(
            foreign.checkpoint.current_node(),
            base.checkpoint.current_node()
        );
        assert!(!snapshot_current(&base, &foreign));
        assert!(!snapshot_current(&foreign, &base));
    }

    #[test]
    fn pinned_rejects_stale_revision_and_cross_run_checkpoint() {
        use erpx_platform_shared_server::public::UserId;

        let run = run_of(crashed());
        let revision = GraphRevision {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            version: 1,
            document: document(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 1_000,
        };
        assert!(pinned(&run, &revision));
        let mut stale = revision.clone();
        stale.version = 2;
        assert!(!pinned(&run, &stale));
        let mut foreign = revision.clone();
        foreign.workflow = "settle".into();
        assert!(!pinned(&run, &foreign));
        foreign = revision;
        foreign.company = CompanyId::new("company-2").unwrap();
        assert!(!pinned(&run, &foreign));
        let other_scope = CheckpointScope::new("company-1", "run-2").unwrap();
        let future_pin =
            CheckpointState::for_document(other_scope, "approve", 2, &document(), "s").unwrap();
        assert!(!pinned(&run_of(future_pin), &GraphRevision {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            version: 1,
            document: document(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 1_000,
        }));
    }

    fn approval_document() -> GraphDocument {
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                GraphEdge {
                    id: "e1".into(),
                    from: "s".into(),
                    to: "a".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
                GraphEdge {
                    id: "e2".into(),
                    from: "a".into(),
                    to: "e".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
            ],
        )
        .unwrap()
    }

    fn approval_checkpoint() -> CheckpointState {
        let document = approval_document();
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let running = CheckpointState::for_document(cscope.clone(), "approve", 1, &document, "s")
            .unwrap()
            .acquire_lease(0, &cscope)
            .unwrap();
        let key = step_key(&scope(), "s", 0);
        let completed = running
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &cscope,
                lease_generation: 1,
                node_id: "s",
                key: &key,
                output: "out-s",
                next_node: Some("a"),
            })
            .unwrap();
        completed
            .release_lease(
                completed.revision(),
                &cscope,
                completed.lease_generation(),
            )
            .unwrap()
            .resume()
            .unwrap()
    }

    fn suspension() -> ApprovalSuspension {
        ApprovalSuspension {
            approver_user_id: "approver-1".into(),
            approver_pool: vec!["pool-1".into()],
            requester_user_id: "requester-1".into(),
            assignee_user_id: None,
            phase: "start".into(),
            expires_at: 2_000,
        }
    }

    #[test]
    fn approval_candidate_anchors_the_exact_pinned_checkpoint() {
        let checkpoint = approval_checkpoint();
        assert_eq!(checkpoint.current_node(), Some("a"));
        let run = run_of(checkpoint.clone());
        let candidate = approval_candidate(&run, "a", 0, &suspension(), 1_000).unwrap();
        assert_eq!(candidate.scope().tenant_id(), "company-1");
        assert_eq!(candidate.scope().run_id(), "run-1");
        assert_eq!(candidate.scope().node_id(), "a");
        assert_eq!(candidate.scope().iteration(), 0);
        assert_eq!(candidate.pin(), checkpoint.pin());
        assert_eq!(candidate.suspended_at(), 1_000);
        assert_eq!(candidate.expires_at(), 2_000);
        assert!(candidate.is_pending());
        assert_eq!(candidate.approver_user_id(), "approver-1");
        assert_eq!(candidate.approver_pool(), ["pool-1"]);
        assert_eq!(candidate.requester_user_id(), "requester-1");
        assert!(candidate.verify_checkpoint(&checkpoint).is_ok());
    }

    #[test]
    fn approval_candidate_rejects_wrong_anchor_and_routing() {
        let run = run_of(approval_checkpoint());
        assert!(approval_candidate(&run, "e", 0, &suspension(), 1_000).is_err());
        let mut expired = suspension();
        expired.expires_at = 1_000;
        assert!(approval_candidate(&run, "a", 0, &expired, 1_000).is_err());
        let mut phase = suspension();
        phase.phase = "bogus".into();
        assert!(approval_candidate(&run, "a", 0, &phase, 1_000).is_err());
        let mut pool = suspension();
        pool.approver_pool = vec!["pool-1".into(), "pool-1".into()];
        assert!(approval_candidate(&run, "a", 0, &pool, 1_000).is_err());
        let mut approver = suspension();
        approver.approver_user_id = String::new();
        assert!(approval_candidate(&run, "a", 0, &approver, 1_000).is_err());
    }

    #[test]
    fn approval_replay_matches_same_routing_and_rejects_decided_or_foreign() {
        use erpx_workflow_server::public::graph_approval::{
            ApprovalDecideArgs, ApprovalDecision, named_authority,
        };

        let checkpoint = approval_checkpoint();
        let run = run_of(checkpoint.clone());
        let stored = approval_candidate(&run, "a", 0, &suspension(), 1_000).unwrap();
        let retry = approval_candidate(&run, "a", 0, &suspension(), 1_500).unwrap();
        assert_ne!(stored.suspended_at(), retry.suspended_at());
        assert!(approval_replay(&stored, &retry, &checkpoint));
        let mut foreign = suspension();
        foreign.approver_user_id = "approver-2".into();
        let foreign = approval_candidate(&run, "a", 0, &foreign, 1_500).unwrap();
        assert!(!approval_replay(&stored, &foreign, &checkpoint));
        let authority = named_authority(
            "approver-1",
            stored.approver_user_id(),
            stored.approver_pool(),
            stored.requester_user_id(),
            stored.assignee_user_id(),
            stored.phase(),
        );
        let decided = stored
            .decide(ApprovalDecideArgs {
                expected_revision: stored.revision(),
                scope: stored.scope(),
                decider_user_id: "approver-1",
                authority: &authority,
                action: ApprovalDecision::Approve,
                note: "",
                key: "decision-1",
                now: 1_500,
            })
            .unwrap();
        assert!(decided.is_decided());
        assert!(!approval_replay(&decided, &retry, &checkpoint));
    }

    #[test]
    fn approval_gate_matches_only_approval_nodes() {
        let document = approval_document();
        assert!(approval_node(&document, "a"));
        assert!(!approval_node(&document, "s"));
        assert!(!approval_node(&document, "e"));
        assert!(!approval_node(&document, "missing"));
    }

    #[test]
    fn isolated_malformed_codes_never_claim_systemic_or_resumed() {
        assert!(isolated_code("GRAPH_RUN_SOURCE_INVALID"));
        assert!(isolated_code("GRAPH_RESUME_SOURCE_INVALID"));
        assert!(isolated_code("GRAPH_CHECKPOINT_PIN_MISMATCH"));
        assert!(!isolated_code("GRAPH_RUN_LEASE_HELD"));
        assert!(!isolated_code("GRAPH_RUN_LEASE_STALE"));
        assert!(!isolated_code("GRAPH_RUN_STEP_CONFLICT"));
        assert!(!isolated_code("GRAPH_RESUME_INVALID"));
        assert!(!isolated_code("GRAPH_RESUME_CONTEXT_EXPIRED"));
        assert!(!isolated_code("GRAPH_RESUME_PERMISSION_REQUIRED"));
        let mut run = run_of(crashed());
        run.run_key = "run-2".into();
        let error = plan(&run, &document()).unwrap_err();
        assert_eq!(error.code, "GRAPH_RESUME_SOURCE_INVALID");
        assert!(isolated_code(error.code));
        assert_ne!(ResumeKind::Invalid, ResumeKind::Completed);
        assert_ne!(ResumeKind::Invalid, ResumeKind::Advanced);
    }

    #[test]
    fn authoritative_clock_scale_lease_window_and_expiry() {
        let now = 1_700_000_000_000;
        let until = config().lease_until(now).unwrap();
        assert_eq!(until - now, 600_000);
        assert!((1..=MAX_SPAN_MS).contains(&(until - now)));
        let mut auth = authority();
        auth.expires_at = now + 1_000;
        assert!(authorize_execution(&auth, &scope(), now).is_ok());
        assert!(execution_current(&auth, &scope(), now + 999));
        assert_eq!(
            code(authorize_execution(&auth, &scope(), now + 1_000)),
            "GRAPH_RESUME_CONTEXT_EXPIRED"
        );
    }

    #[test]
    fn expired_lease_or_authority_blocks_node_dispatch_after_restart() {
        let mut run = run_of(crashed());
        assert_eq!(
            plan(&run, &document()).unwrap(),
            Plan::Execute("t".to_owned())
        );
        run.lease_token = Some(config().owner_token);
        run.lease_until = Some(3_000);
        assert!(lease_fresh(&run, &config(), 1_000));
        assert!(execution_current(&authority(), &scope(), 1_000));
        assert!(!lease_fresh(&run, &config(), 3_000));
        assert!(!lease_fresh(&run, &config(), 0));
        run.lease_until = None;
        assert!(!lease_fresh(&run, &config(), 1_000));
        run.lease_until = Some(3_000);
        run.lease_token = Some("owner-2-token-0002".into());
        assert!(!lease_fresh(&run, &config(), 1_000));
        run.lease_token = Some(config().owner_token);
        assert!(lease_fresh(&run, &config(), 2_000));
        assert!(!execution_current(&authority(), &scope(), 2_000));
    }

    #[test]
    fn stale_lease_rejection_preserves_prior_checkpoints() {
        let mut run = run_of(crashed());
        let steps_before: Vec<(String, String)> = run
            .checkpoint
            .steps()
            .iter()
            .map(|step| (step.node_id().to_owned(), step.output().to_owned()))
            .collect();
        let revision_before = run.checkpoint.revision();
        run.lease_until = Some(3_000);
        run.lease_token = None;
        assert!(!lease_fresh(&run, &config(), 1_000));
        run.lease_token = Some(String::new());
        assert!(!lease_fresh(&run, &config(), 1_000));
        run.lease_token = Some("owner-2-token-0002".into());
        assert!(!lease_fresh(&run, &config(), 1_000));
        run.lease_token = Some(config().owner_token);
        assert!(lease_fresh(&run, &config(), 1_000));
        run.lease_token = None;
        run.lease_until = None;
        assert_eq!(
            plan(&run, &document()).unwrap(),
            Plan::Execute("t".to_owned())
        );
        let step = node_step(&run, &scope(), "t");
        assert_eq!(step.prior_outputs, steps_before);
        assert_eq!(step.revision, revision_before);
        assert_eq!(
            run.checkpoint
                .steps()
                .iter()
                .map(|step| step.node_id())
                .collect::<Vec<_>>(),
            vec!["s"]
        );
        assert_eq!(run.checkpoint.revision(), revision_before);
    }

    struct ScriptedExecutor {
        effects: VecDeque<Result<StepEffect, BusinessError>>,
        seen: Vec<NodeStep>,
    }

    impl NodeExecutor for ScriptedExecutor {
        fn execute<'a>(&'a mut self, step: &'a NodeStep) -> StepFuture<'a> {
            Box::pin(async move {
                self.seen.push(step.clone());
                self.effects.pop_front().expect("scripted effect")
            })
        }
    }

    #[tokio::test]
    async fn executor_receives_the_deterministic_key_and_committed_outputs_only() {
        let run = run_of(crashed());
        let mut executor = ScriptedExecutor {
            effects: VecDeque::from(vec![Ok(StepEffect::Done {
                output: "out-t".into(),
                next_node: Some("e".into()),
            })]),
            seen: Vec::new(),
        };
        let step = node_step(&run, &scope(), "t");
        let effect = executor.execute(&step).await.unwrap();
        assert_eq!(
            effect,
            StepEffect::Done {
                output: "out-t".to_owned(),
                next_node: Some("e".to_owned()),
            }
        );
        assert_eq!(executor.seen.len(), 1);
        assert_eq!(executor.seen[0].node_id, "t");
        assert_eq!(executor.seen[0].step_key, step_key(&scope(), "t", 1));
        assert_eq!(
            executor.seen[0].prior_outputs,
            vec![("s".to_owned(), "out-s".to_owned())]
        );
    }

    fn node_cfg(id: &str, kind: NodeKind, config: Option<serde_json::Value>) -> GraphNode {
        GraphNode {
            id: id.into(),
            kind,
            label: None,
            config,
        }
    }

    fn edge(id: &str, from: &str, to: &str, kind: EdgeKind) -> GraphEdge {
        GraphEdge {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind,
            label: None,
            config: None,
        }
    }

    fn split_document() -> GraphDocument {
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node_cfg(
                    "sp",
                    NodeKind::Split,
                    Some(serde_json::json!({"join": "j"})),
                ),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sp", EdgeKind::Next),
                edge("e2", "sp", "a", EdgeKind::Next),
                edge("e3", "sp", "b", EdgeKind::Next),
                edge("e4", "a", "j", EdgeKind::Next),
                edge("e5", "b", "j", EdgeKind::Next),
                edge("e6", "j", "e", EdgeKind::Next),
            ],
        )
        .unwrap()
    }

    fn at_node(target: &str) -> GraphRun {
        let document = split_document();
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let mut state =
            CheckpointState::for_document(cscope.clone(), "approve", 1, &document, "s").unwrap();
        let mut done = "s";
        let mut next = "sp";
        loop {
            let running = state.acquire_lease(state.revision(), &cscope).unwrap();
            let key = step_key(&scope(), done, running.steps().len());
            let completed = running
                .complete_step(StepArgs {
                    expected_revision: running.revision(),
                    scope: &cscope,
                    lease_generation: running.lease_generation(),
                    node_id: done,
                    key: &key,
                    output: "out",
                    next_node: Some(next),
                })
                .unwrap();
            state = completed
                .release_lease(
                    completed.revision(),
                    &cscope,
                    completed.lease_generation(),
                )
                .unwrap()
                .resume()
                .unwrap();
            if next == target {
                break;
            }
            done = next;
            next = "j";
        }
        run_of(state)
    }

    #[test]
    fn split_spec_resolves_join_and_distinct_next_branches() {
        let document = split_document();
        let (join_id, branches) = split_spec(&document, "sp").unwrap();
        assert_eq!(join_id, "j");
        assert_eq!(branches, vec!["a".to_owned(), "b".to_owned()]);
        let mut dup = split_document();
        dup.edges.push(edge("e7", "sp", "a", EdgeKind::Next));
        assert_eq!(
            split_spec(&dup, "sp").unwrap().1,
            vec!["a".to_owned(), "b".to_owned()]
        );
    }

    #[test]
    fn split_spec_fails_closed_without_join_config_or_branches() {
        let mut no_config = split_document();
        no_config
            .nodes
            .iter_mut()
            .find(|entry| entry.id == "sp")
            .unwrap()
            .config = None;
        assert_eq!(
            code(split_spec(&no_config, "sp")),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut wrong_kind = split_document();
        wrong_kind
            .nodes
            .iter_mut()
            .find(|entry| entry.id == "j")
            .unwrap()
            .kind = NodeKind::Task;
        assert_eq!(
            code(split_spec(&wrong_kind, "sp")),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut one_branch = split_document();
        one_branch.edges.retain(|entry| entry.id != "e3");
        assert_eq!(
            code(split_spec(&one_branch, "sp")),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut branch_is_join = split_document();
        branch_is_join
            .edges
            .iter_mut()
            .find(|entry| entry.id == "e3")
            .unwrap()
            .to = "j".into();
        assert_eq!(
            code(split_spec(&branch_is_join, "sp")),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        assert_eq!(
            code(split_spec(&split_document(), "a")),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
    }

    #[test]
    fn join_next_requires_exactly_one_next_target() {
        let document = split_document();
        assert_eq!(join_next(&document, "j").unwrap(), "e");
        let mut none = split_document();
        none.edges.retain(|entry| entry.id != "e6");
        assert_eq!(code(join_next(&none, "j")), "GRAPH_RESUME_SOURCE_INVALID");
        let mut two = split_document();
        two.edges.push(edge("e7", "j", "a", EdgeKind::Next));
        assert_eq!(code(join_next(&two, "j")), "GRAPH_RESUME_SOURCE_INVALID");
        let mut back = split_document();
        back.edges.push(edge("e7", "j", "sp", EdgeKind::Back));
        assert_eq!(join_next(&back, "j").unwrap(), "e");
        assert_eq!(
            code(join_next(&split_document(), "sp")),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
    }

    #[test]
    fn iteration_picking_replays_matching_fork_only() {
        let branches = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(pick_iteration(&[], "j", &branches), Some(0));
        let prior = vec![("j".to_owned(), 0, branches.clone())];
        assert_eq!(pick_iteration(&prior, "j", &branches), Some(0));
        let other = vec![("j".to_owned(), 0, vec!["a".to_owned()])];
        assert_eq!(pick_iteration(&other, "j", &branches), Some(1));
        let foreign = vec![("k".to_owned(), 3, branches.clone())];
        assert_eq!(pick_iteration(&foreign, "j", &branches), Some(0));
        assert_eq!(latest_iteration(&prior, "j"), Some(0));
        assert_eq!(latest_iteration(&prior, "k"), None);
        let unsorted = vec!["b".to_owned(), "a".to_owned()];
        assert_eq!(pick_iteration(&prior, "j", &unsorted), Some(0));
    }

    #[test]
    fn epoch_fork_reuses_highest_current_matching_or_forks_next_iteration() {
        let branches = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(epoch_fork_iteration(&[], "j", &branches, false), Some(0));
        assert_eq!(epoch_fork_iteration(&[], "j", &branches, true), Some(0));
        let prior = vec![
            ("j".to_owned(), 0, branches.clone()),
            ("j".to_owned(), 1, branches.clone()),
        ];
        assert_eq!(matching_iterations(&prior, "j", &branches), vec![0, 1]);
        assert_eq!(epoch_fork_iteration(&prior, "j", &branches, false), Some(1));
        assert_eq!(epoch_fork_iteration(&prior, "j", &branches, true), Some(2));
        let unsorted = vec!["b".to_owned(), "a".to_owned()];
        assert_eq!(epoch_fork_iteration(&prior, "j", &unsorted, false), Some(1));
        let other = vec![("j".to_owned(), 0, vec!["a".to_owned()])];
        assert_eq!(epoch_fork_iteration(&other, "j", &branches, true), Some(1));
        let foreign = vec![("k".to_owned(), 3, branches.clone())];
        assert_eq!(epoch_fork_iteration(&foreign, "j", &branches, false), Some(0));
        let maxed = vec![("j".to_owned(), u32::MAX, branches.clone())];
        assert_eq!(epoch_fork_iteration(&maxed, "j", &branches, false), Some(u32::MAX));
        assert_eq!(epoch_fork_iteration(&maxed, "j", &branches, true), None);
    }

    #[test]
    fn plan_routes_split_and_join_away_from_the_normal_executor() {
        let split = split_document();
        assert_eq!(
            plan(&at_node("sp"), &split).unwrap(),
            Plan::Split("sp".to_owned())
        );
        assert_eq!(
            plan(&at_node("j"), &split).unwrap(),
            Plan::Join("j".to_owned())
        );
        assert_eq!(
            plan(&run_of(crashed()), &document()).unwrap(),
            Plan::Execute("t".to_owned())
        );
    }

    #[test]
    fn join_persist_errors_map_to_fenced_outcomes() {
        let err = |code: &'static str| {
            persist_err(&BusinessError::new(FailureKind::Conflict, code, "x").into())
        };
        assert_eq!(err("GRAPH_JOIN_LEASE_STALE"), PersistErr::Stale);
        assert_eq!(err("GRAPH_JOIN_RUN_NOT_RUNNING"), PersistErr::Stale);
        assert_eq!(err("GRAPH_JOIN_INVALID"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_JOIN_REVISION_CONFLICT"), PersistErr::Stale);
        assert_eq!(err("GRAPH_JOIN_RUN_TERMINATED"), PersistErr::Terminated);
        assert_eq!(err("GRAPH_JOIN_RUN_NOT_FOUND"), PersistErr::Missing);
        assert_eq!(err("GRAPH_JOIN_NOT_FOUND"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_JOIN_CONFLICT"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_JOIN_SOURCE_INVALID"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_JOIN_BRANCH_UNKNOWN"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_JOIN_EPOCH_STALE"), PersistErr::EpochStale);
        assert_eq!(
            err("GRAPH_JOIN_LEGACY_RECEIPTS_BLOCKED"),
            PersistErr::Invalid
        );
        assert_eq!(err("GRAPH_MIGRATION_RUN_NOT_FOUND"), PersistErr::Missing);
        assert_eq!(err("GRAPH_MIGRATION_SOURCE_INVALID"), PersistErr::Invalid);
        assert_eq!(
            err("GRAPH_JOIN_TRANSACTION_REQUIRED"),
            PersistErr::Propagate
        );
        assert!(isolated_code("GRAPH_JOIN_SOURCE_INVALID"));
    }

    #[test]
    fn branch_keys_are_deterministic_and_bind_join_iteration_and_branch() {
        let base = branch_key(&scope(), "j", 0, "a");
        assert_eq!(base, branch_key(&scope(), "j", 0, "a"));
        assert!(base.starts_with("grb:"));
        assert_eq!(base.len(), 68);
        assert_ne!(base, branch_key(&scope(), "j", 0, "b"));
        assert_ne!(base, branch_key(&scope(), "j", 1, "a"));
        assert_ne!(base, branch_key(&scope(), "k", 0, "a"));
        assert_ne!(base, step_key(&scope(), "a", 1));
        let mut other = scope();
        other.run_key = "run-2".into();
        assert_ne!(base, branch_key(&other, "j", 0, "a"));
        let mut other = scope();
        other.company = CompanyId::new("company-2").unwrap();
        assert_ne!(base, branch_key(&other, "j", 0, "a"));
    }

    #[test]
    fn branch_shapes_support_only_one_step_task_or_approval_to_the_matched_join() {
        let document = split_document();
        let branches = vec!["a".to_owned(), "b".to_owned()];
        assert!(branch_shapes_supported(&document, &branches, "j"));
        assert!(branch_shapes_supported(&document, &["a".to_owned()], "j"));
        assert!(!branch_shapes_supported(&document, &[], "j"));
        assert!(!branch_shapes_supported(
            &document,
            &vec!["a".to_owned(), "zz".to_owned()],
            "j"
        ));
        let mut approval = split_document();
        approval
            .nodes
            .iter_mut()
            .find(|entry| entry.id == "b")
            .unwrap()
            .kind = NodeKind::Approval;
        assert!(branch_shapes_supported(&approval, &branches, "j"));
        for kind in [
            NodeKind::Condition,
            NodeKind::End,
            NodeKind::Split,
            NodeKind::Join,
            NodeKind::Loop,
            NodeKind::Start,
        ] {
            let mut wrong = split_document();
            wrong
                .nodes
                .iter_mut()
                .find(|entry| entry.id == "b")
                .unwrap()
                .kind = kind;
            assert!(!branch_shapes_supported(&wrong, &branches, "j"), "{kind:?}");
        }
        let mut two_targets = split_document();
        two_targets.edges.push(edge("e7", "b", "e", EdgeKind::Next));
        assert!(!branch_shapes_supported(&two_targets, &branches, "j"));
        let mut elsewhere = split_document();
        elsewhere
            .edges
            .iter_mut()
            .find(|entry| entry.id == "e5")
            .unwrap()
            .to = "e".into();
        assert!(!branch_shapes_supported(&elsewhere, &branches, "j"));
        let mut back_only = split_document();
        back_only
            .edges
            .iter_mut()
            .find(|entry| entry.id == "e5")
            .unwrap()
            .kind = EdgeKind::Back;
        assert!(!branch_shapes_supported(&back_only, &branches, "j"));
    }

    #[test]
    fn branch_gate_skips_only_a_matching_durable_receipt() {
        let pending = GraphJoin {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
            node_id: "j".into(),
            iteration: 0,
            state: serde_json::from_value(serde_json::json!({
                "version": 1,
                "scope": {"tenantId": "company-1", "runId": "run-1", "nodeId": "j", "iteration": 0},
                "expected": ["a", "b"],
                "receipts": [],
                "revision": 0,
                "status": "pending"
            }))
            .unwrap(),
            status: "pending".into(),
            revision: 0,
            version: 1,
            created_at: 100,
            updated_at: 100,
            joined_at: None,
        };
        let key = pending.state.token("a");
        assert_eq!(key.len(), 16);
        assert_ne!(key, branch_key(&scope(), "j", 0, "a"));
        let domain_scope = pending.state.scope().clone();
        let mut received = pending.clone();
        received.state = pending
            .state
            .receive(0, &domain_scope, "a", &key)
            .unwrap();
        received.revision = 1;
        received.version = 2;
        assert_eq!(receipt_key(&received, "a"), Some(key.as_str()));
        assert_eq!(received.state.token("a"), key);
        assert_eq!(received.state.token("b"), pending.state.token("b"));
        assert_eq!(branch_gate(None, &key), BranchGate::Execute);
        assert_eq!(
            branch_gate(receipt_key(&received, "a"), &key),
            BranchGate::Skip
        );
        assert_eq!(
            branch_gate(
                receipt_key(&received, "a"),
                &branch_key(&scope(), "j", 0, "a")
            ),
            BranchGate::Conflict
        );
        assert_eq!(branch_gate(Some("grb:other"), &key), BranchGate::Conflict);
    }

    #[test]
    fn branch_skip_requires_complete_pinned_history() {
        assert!(!skip_complete(BranchGate::Skip, 0, 1));
        assert!(!skip_complete(BranchGate::Skip, 0, 2));
        assert!(!skip_complete(BranchGate::Skip, 1, 2));
        assert!(skip_complete(BranchGate::Skip, 1, 1));
        assert!(skip_complete(BranchGate::Skip, 2, 2));
        assert!(!skip_complete(BranchGate::Skip, 0, 0));
        assert!(!skip_complete(BranchGate::Execute, 2, 2));
        assert!(!skip_complete(BranchGate::Conflict, 2, 2));
    }

    #[test]
    fn done_confirmed_requires_next_edge_and_storable_output() {
        assert!(done_confirmed(true, true, true));
        assert!(!done_confirmed(false, true, true));
        assert!(!done_confirmed(true, false, true));
        assert!(!done_confirmed(true, true, false));
        assert!(!done_confirmed(false, false, false));
        assert_eq!(
            persist_err(
                &BusinessError::new(
                    FailureKind::Conflict,
                    "GRAPH_CHECKPOINT_OUTPUT_INVALID",
                    "x",
                )
                .into()
            ),
            PersistErr::StepConflict
        );
    }

    #[tokio::test]
    async fn branch_executor_receives_the_deterministic_branch_key() {
        let run = at_node("sp");
        let step = branch_step(&run, &scope(), "j", 0, "a");
        assert_eq!(step.node_id, "a");
        assert_eq!(
            step.step_key,
            branch_step_key(&scope(), "j", 0, "a", 1, "a")
        );
        assert_ne!(
            step.step_key,
            branch_step_key(&scope(), "j", 0, "a", 2, "a")
        );
        assert_ne!(
            step.step_key,
            branch_step_key(&scope(), "j", 0, "b", 1, "b")
        );
        assert_ne!(step.step_key, branch_key(&scope(), "j", 0, "a"));
        assert_eq!(step.prior_outputs, vec![("s".to_owned(), "out".to_owned())]);
        assert_eq!(step.revision, run.checkpoint.revision());
        let mut executor = ScriptedExecutor {
            effects: VecDeque::from(vec![Ok(StepEffect::Done {
                output: "out-a".into(),
                next_node: Some("j".into()),
            })]),
            seen: Vec::new(),
        };
        let effect = executor.execute(&step).await.unwrap();
        assert_eq!(
            effect,
            StepEffect::Done {
                output: "out-a".to_owned(),
                next_node: Some("j".to_owned()),
            }
        );
        assert_eq!(executor.seen.len(), 1);
        assert_eq!(
            executor.seen[0].step_key,
            branch_step_key(&scope(), "j", 0, "a", 1, "a")
        );
    }

    #[test]
    fn split_advance_completes_the_split_once_to_the_matched_join() {
        let document = split_document();
        let run = at_node("sp");
        assert_eq!(plan(&run, &document).unwrap(), Plan::Split("sp".to_owned()));
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let checkpoint = run.checkpoint.clone();
        let running = checkpoint
            .acquire_lease(checkpoint.revision(), &cscope)
            .unwrap();
        let key = step_key(&scope(), "sp", running.steps().len());
        let done = running
            .complete_step(StepArgs {
                expected_revision: running.revision(),
                scope: &cscope,
                lease_generation: running.lease_generation(),
                node_id: "sp",
                key: &key,
                output: "split:j:0",
                next_node: Some("j"),
            })
            .unwrap();
        assert_eq!(done.current_node(), Some("j"));
        assert!(done.is_completed("sp"));
        assert!(!done.is_completed("j"));
        let replayed = done
            .complete_step(StepArgs {
                expected_revision: done.revision(),
                scope: &cscope,
                lease_generation: done.lease_generation(),
                node_id: "sp",
                key: &key,
                output: "split:j:0",
                next_node: Some("j"),
            })
            .unwrap();
        assert_eq!(replayed.revision(), done.revision());
        assert!(
            done.complete_step(StepArgs {
                expected_revision: done.revision(),
                scope: &cscope,
                lease_generation: done.lease_generation(),
                node_id: "sp",
                key: &key,
                output: "split:j:1",
                next_node: Some("j")
            })
            .is_err()
        );
        let blocked = checkpoint
            .acquire_lease(checkpoint.revision(), &cscope)
            .unwrap();
        assert!(
            blocked
                .complete_step(StepArgs {
                    expected_revision: blocked.revision(),
                    scope: &cscope,
                    lease_generation: blocked.lease_generation(),
                    node_id: "sp",
                    key: &step_key(&scope(), "sp", blocked.steps().len()),
                    output: "split:j:0",
                    next_node: Some("s")
                })
                .is_err()
        );
        assert_eq!(
            plan(&run_of(done), &document).unwrap(),
            Plan::Join("j".to_owned())
        );
    }

    fn sequential_document() -> GraphDocument {
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node_cfg(
                    "sp",
                    NodeKind::Split,
                    Some(serde_json::json!({"join": "j"})),
                ),
                node("a", NodeKind::Task),
                node("a2", NodeKind::Approval),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sp", EdgeKind::Next),
                edge("e2", "sp", "a", EdgeKind::Next),
                edge("e3", "sp", "b", EdgeKind::Next),
                edge("e4", "a", "a2", EdgeKind::Next),
                edge("e5", "a2", "j", EdgeKind::Next),
                edge("e6", "b", "j", EdgeKind::Next),
                edge("e7", "j", "e", EdgeKind::Next),
            ],
        )
        .unwrap()
    }

    fn at_split(document: &GraphDocument) -> GraphRun {
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let state =
            CheckpointState::for_document(cscope.clone(), "approve", 1, document, "s").unwrap();
        let running = state.acquire_lease(state.revision(), &cscope).unwrap();
        let key = step_key(&scope(), "s", running.steps().len());
        let completed = running
            .complete_step(StepArgs {
                expected_revision: running.revision(),
                scope: &cscope,
                lease_generation: running.lease_generation(),
                node_id: "s",
                key: &key,
                output: "out",
                next_node: Some("sp"),
            })
            .unwrap();
        let done = completed
            .release_lease(
                completed.revision(),
                &cscope,
                completed.lease_generation(),
            )
            .unwrap()
            .resume()
            .unwrap();
        run_of(done)
    }

    fn history_step(
        seq: i64,
        node_id: &str,
        next_node: Option<&str>,
        output: &str,
    ) -> BranchHistory {
        BranchHistory {
            company: "company-1".into(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
            join_id: "j".into(),
            iteration: 0,
            branch_id: "a".into(),
            seq,
            step_key: branch_step_key(&scope(), "j", 0, "a", seq, node_id),
            node_id: node_id.into(),
            next_node: next_node.map(str::to_owned),
            output: output.into(),
        }
    }

    #[test]
    fn branch_step_keys_bind_scope_join_iteration_branch_seq_and_node() {
        let base = branch_step_key(&scope(), "j", 0, "a", 1, "a");
        assert_eq!(base, branch_step_key(&scope(), "j", 0, "a", 1, "a"));
        assert!(base.starts_with("gbs:"));
        assert_eq!(base.len(), 68);
        assert_ne!(base, branch_step_key(&scope(), "j", 0, "a", 2, "a"));
        assert_ne!(base, branch_step_key(&scope(), "j", 0, "a", 1, "b"));
        assert_ne!(base, branch_step_key(&scope(), "j", 0, "b", 1, "a"));
        assert_ne!(base, branch_step_key(&scope(), "j", 1, "a", 1, "a"));
        assert_ne!(base, branch_step_key(&scope(), "k", 0, "a", 1, "a"));
        assert_ne!(base, branch_key(&scope(), "j", 0, "a"));
        let mut other = scope();
        other.company = CompanyId::new("company-2").unwrap();
        assert_ne!(base, branch_step_key(&other, "j", 0, "a", 1, "a"));
        let mut other = scope();
        other.product = "crm".into();
        assert_ne!(base, branch_step_key(&other, "j", 0, "a", 1, "a"));
        let mut other = scope();
        other.workflow = "settle".into();
        assert_ne!(base, branch_step_key(&other, "j", 0, "a", 1, "a"));
        let mut other = scope();
        other.run_key = "run-2".into();
        assert_ne!(base, branch_step_key(&other, "j", 0, "a", 1, "a"));
    }

    #[test]
    fn branch_paths_walk_sequential_branches_and_deny_unsupported_shapes() {
        let document = sequential_document();
        assert_eq!(
            branch_path(&document, "sp", "a", "j").unwrap(),
            vec!["a".to_owned(), "a2".to_owned()]
        );
        assert_eq!(
            branch_path(&document, "sp", "b", "j").unwrap(),
            vec!["b".to_owned()]
        );
        assert!(branch_paths_supported(
            &document,
            "sp",
            &["a".to_owned(), "b".to_owned()],
            "j"
        ));
        assert!(branch_path(&document, "sp", "a2", "j").is_none());
        let mut conditional = sequential_document();
        conditional
            .nodes
            .iter_mut()
            .find(|entry| entry.id == "a2")
            .unwrap()
            .kind = NodeKind::Condition;
        assert!(branch_path(&conditional, "sp", "a", "j").is_none());
        let mut branching = sequential_document();
        branching.edges.push(edge("e8", "a", "b", EdgeKind::Next));
        assert!(branch_path(&branching, "sp", "a", "j").is_none());
        let mut elsewhere = sequential_document();
        elsewhere
            .edges
            .iter_mut()
            .find(|entry| entry.id == "e5")
            .unwrap()
            .to = "e".into();
        assert!(branch_path(&elsewhere, "sp", "a", "j").is_none());
        let mut cycle = sequential_document();
        cycle
            .edges
            .iter_mut()
            .find(|entry| entry.id == "e5")
            .unwrap()
            .to = "a".into();
        assert!(branch_path(&cycle, "sp", "a", "j").is_none());
        let mut unapproved = sequential_document();
        unapproved.edges.retain(|entry| entry.id != "e2");
        assert!(branch_path(&unapproved, "sp", "a", "j").is_none());
        let mut back_edge = split_document();
        back_edge
            .edges
            .iter_mut()
            .find(|entry| entry.id == "e5")
            .unwrap()
            .kind = EdgeKind::Back;
        assert!(branch_path(&back_edge, "sp", "b", "j").is_none());
    }

    fn valid_history() -> Vec<BranchHistory> {
        vec![
            history_step(1, "a", Some("a2"), "out-a"),
            history_step(2, "a2", Some("j"), "out-a2"),
        ]
    }

    #[test]
    fn durable_branch_history_keeps_validated_outputs_in_append_order() {
        let document = sequential_document();
        let path = branch_path(&document, "sp", "a", "j").unwrap();
        let history = valid_history();
        assert!(branch_history_ok(
            &document,
            &scope(),
            "j",
            0,
            "a",
            &path,
            &history
        ));
        assert_eq!(
            history
                .iter()
                .map(|step| step.output.as_str())
                .collect::<Vec<_>>(),
            vec!["out-a", "out-a2"]
        );
        assert_eq!(
            history
                .iter()
                .map(|step| step.node_id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "a2"]
        );
        assert!(branch_history_ok(
            &document,
            &scope(),
            "j",
            0,
            "a",
            &path,
            &history[..1]
        ));
        assert!(branch_history_ok(
            &document,
            &scope(),
            "j",
            0,
            "a",
            &path,
            &[]
        ));
    }

    #[test]
    fn durable_branch_history_rejects_scope_key_edge_and_cursor_drift() {
        let document = sequential_document();
        let path = branch_path(&document, "sp", "a", "j").unwrap();
        let check = |history: &[BranchHistory]| {
            branch_history_ok(&document, &scope(), "j", 0, "a", &path, history)
        };
        assert!(check(&valid_history()));
        let mut drift = valid_history();
        drift[0].company = "company-2".into();
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].product = "crm".into();
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].workflow = "settle".into();
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].run_key = "run-2".into();
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].join_id = "k".into();
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].iteration = 1;
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].branch_id = "b".into();
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].seq = 2;
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].step_key = "gbs:other".into();
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].node_id = "b".into();
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].next_node = Some("j".into());
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[0].next_node = None;
        assert!(!check(&drift));
        let mut drift = valid_history();
        drift[1].output = "x".repeat(MAX_BRANCH_OUTPUT_BYTES);
        assert!(!check(&drift));
        let mut extra = valid_history();
        extra.push(history_step(3, "j", None, "out-j"));
        assert!(!check(&extra));
        let mut gap = valid_history();
        gap.remove(0);
        assert!(!check(&gap));
    }

    #[test]
    fn restart_resumes_sequential_branch_from_the_durable_cursor() {
        let document = sequential_document();
        let run = at_split(&document);
        assert_eq!(plan(&run, &document).unwrap(), Plan::Split("sp".to_owned()));
        let path = branch_path(&document, "sp", "a", "j").unwrap();
        let history = vec![history_step(1, "a", Some("a2"), "out-a")];
        assert!(branch_history_ok(
            &document,
            &scope(),
            "j",
            0,
            "a",
            &path,
            &history
        ));
        let cursor = history.len();
        assert_eq!(path[cursor], "a2");
        let prior: Vec<(String, String)> = history
            .iter()
            .map(|step| (step.node_id.clone(), step.output.clone()))
            .collect();
        let step = branch_resume_step(&run, &scope(), "j", 0, "a", cursor, &path[cursor], &prior);
        assert_eq!(step.node_id, "a2");
        assert_eq!(
            step.step_key,
            branch_step_key(&scope(), "j", 0, "a", 2, "a2")
        );
        assert_eq!(
            step.prior_outputs,
            vec![
                ("s".to_owned(), "out".to_owned()),
                ("a".to_owned(), "out-a".to_owned())
            ]
        );
        let restarted = at_split(&document);
        let replayed = branch_resume_step(
            &restarted,
            &scope(),
            "j",
            0,
            "a",
            cursor,
            &path[cursor],
            &prior,
        );
        assert_eq!(replayed.step_key, step.step_key);
        assert_eq!(replayed.prior_outputs, step.prior_outputs);
        assert_ne!(
            replayed.step_key,
            branch_step_key(&scope(), "j", 0, "a", 1, "a")
        );
    }

    #[tokio::test]
    async fn restart_reuses_stable_keys_and_prior_outputs_after_an_unknown_effect() {
        let document = sequential_document();
        let before = at_split(&document);
        let prior = vec![("a".to_owned(), "out-a".to_owned())];
        let step = branch_resume_step(&before, &scope(), "j", 0, "a", 1, "a2", &prior);
        let mut executor = ScriptedExecutor {
            effects: VecDeque::from(vec![Ok(StepEffect::Unknown)]),
            seen: Vec::new(),
        };
        assert_eq!(executor.execute(&step).await.unwrap(), StepEffect::Unknown);
        let after = at_split(&document);
        let resumed = branch_resume_step(&after, &scope(), "j", 0, "a", 1, "a2", &prior);
        assert_eq!(resumed.step_key, step.step_key);
        assert_eq!(executor.seen[0].step_key, resumed.step_key);
        assert_eq!(
            resumed.prior_outputs,
            vec![
                ("s".to_owned(), "out".to_owned()),
                ("a".to_owned(), "out-a".to_owned())
            ]
        );
    }

    #[test]
    fn branch_step_persist_errors_map_to_fenced_outcomes() {
        let err = |code: &'static str| {
            persist_err(&BusinessError::new(FailureKind::Conflict, code, "x").into())
        };
        assert_eq!(err("GRAPH_JOIN_STEP_INVALID"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_JOIN_ALREADY_JOINED"), PersistErr::Invalid);
        assert_eq!(err("GRAPH_JOIN_STEP_CONFLICT"), PersistErr::StepConflict);
        assert_eq!(err("GRAPH_JOIN_STEP_CURSOR_CONFLICT"), PersistErr::Stale);
        assert_eq!(err("GRAPH_JOIN_BRANCH_RECEIVED"), PersistErr::Invalid);
    }

    fn subflow_document() -> GraphDocument {
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node_cfg(
                    "sf",
                    NodeKind::Subflow,
                    Some(serde_json::json!({
                        "workflowId": "child",
                        "version": 1,
                        "digest": "b".repeat(64)
                    })),
                ),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sf", EdgeKind::Next),
                edge("e2", "sf", "e", EdgeKind::Next),
            ],
        )
        .unwrap()
    }

    fn at_subflow() -> GraphRun {
        let document = subflow_document();
        let cscope = CheckpointScope::new("company-1", "run-1").unwrap();
        let state =
            CheckpointState::for_document(cscope.clone(), "approve", 1, &document, "s").unwrap();
        let running = state.acquire_lease(state.revision(), &cscope).unwrap();
        let key = step_key(&scope(), "s", running.steps().len());
        let completed = running
            .complete_step(StepArgs {
                expected_revision: running.revision(),
                scope: &cscope,
                lease_generation: running.lease_generation(),
                node_id: "s",
                key: &key,
                output: "out-s",
                next_node: Some("sf"),
            })
            .unwrap();
        let done = completed
            .release_lease(
                completed.revision(),
                &cscope,
                completed.lease_generation(),
            )
            .unwrap()
            .resume()
            .unwrap();
        run_of(done)
    }

    struct ScriptedSubflowExecutor {
        effects: VecDeque<Result<StepEffect, BusinessError>>,
        seen: Vec<SubflowStep>,
    }

    impl SubflowExecutor for ScriptedSubflowExecutor {
        fn invoke<'a>(&'a mut self, step: &'a SubflowStep) -> SubflowFuture<'a> {
            Box::pin(async move {
                self.seen.push(step.clone());
                self.effects.pop_front().expect("scripted subflow effect")
            })
        }
    }

    #[test]
    fn plan_routes_subflow_away_from_the_normal_executor() {
        let subdoc = subflow_document();
        assert_eq!(
            plan(&at_subflow(), &subdoc).unwrap(),
            Plan::Subflow("sf".to_owned())
        );
        assert_eq!(
            plan(&run_of(crashed()), &document()).unwrap(),
            Plan::Execute("t".to_owned())
        );
        assert_eq!(subflow_pin(&subdoc, "sf").unwrap().workflow_id, "child");
        assert_eq!(subflow_pin(&subdoc, "sf").unwrap().version, 1);
        assert_eq!(subflow_pin(&subdoc, "sf").unwrap().digest, "b".repeat(64));
        assert_eq!(
            code(subflow_pin(&subdoc, "s")),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut no_config = subflow_document();
        no_config
            .nodes
            .iter_mut()
            .find(|entry| entry.id == "sf")
            .unwrap()
            .config = None;
        assert_eq!(
            code(subflow_pin(&no_config, "sf")),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut bad_digest = subflow_document();
        bad_digest
            .nodes
            .iter_mut()
            .find(|entry| entry.id == "sf")
            .unwrap()
            .config = Some(serde_json::json!({
            "workflowId": "child",
            "version": 1,
            "digest": "short"
        }));
        assert_eq!(
            code(subflow_pin(&bad_digest, "sf")),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut bad_version = subflow_document();
        bad_version
            .nodes
            .iter_mut()
            .find(|entry| entry.id == "sf")
            .unwrap()
            .config = Some(serde_json::json!({
            "workflowId": "child",
            "version": 0,
            "digest": "b".repeat(64)
        }));
        assert_eq!(
            code(subflow_pin(&bad_version, "sf")),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
    }

    #[test]
    fn subflow_keys_are_replay_stable_and_scope_bound() {
        let base = subflow_step_key(&scope(), "sf", 1);
        assert_eq!(base, subflow_step_key(&scope(), "sf", 1));
        assert!(base.starts_with("gsf:"));
        assert_eq!(base.len(), 68);
        assert_ne!(base, step_key(&scope(), "sf", 1));
        assert_ne!(base, subflow_step_key(&scope(), "sf", 2));
        assert_ne!(base, subflow_step_key(&scope(), "t", 1));
        let mut other = scope();
        other.company = CompanyId::new("company-2").unwrap();
        assert_ne!(base, subflow_step_key(&other, "sf", 1));
        let mut other = scope();
        other.product = "crm".into();
        assert_ne!(base, subflow_step_key(&other, "sf", 1));
        let mut other = scope();
        other.workflow = "settle".into();
        assert_ne!(base, subflow_step_key(&other, "sf", 1));
        let mut other = scope();
        other.run_key = "run-2".into();
        assert_ne!(base, subflow_step_key(&other, "sf", 1));
    }

    #[tokio::test]
    async fn subflow_default_executor_denies_without_completing_a_step() {
        let document = subflow_document();
        let run = at_subflow();
        let pin = subflow_pin(&document, "sf").unwrap();
        let step = subflow_step(&run, &scope(), "sf", &pin);
        let mut deny = DenySubflowExecutor;
        let error = deny.invoke(&step).await.unwrap_err();
        assert_eq!(error.code, SUBFLOW_DENIED_CODE);
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(is_subflow_denied(&error));
        assert!(!is_subflow_denied(&BusinessError::invalid(
            "GRAPH_RESUME_INVALID",
            "x"
        )));
        assert_eq!(run.checkpoint.steps().len(), 1);
        assert_eq!(run.checkpoint.current_node(), Some("sf"));
    }

    #[tokio::test]
    async fn subflow_executor_receives_the_replay_stable_key_and_pin() {
        let document = subflow_document();
        let run = at_subflow();
        let pin = subflow_pin(&document, "sf").unwrap();
        let step = subflow_step(&run, &scope(), "sf", &pin);
        assert_eq!(step.step_key, subflow_step_key(&scope(), "sf", 1));
        assert_eq!(step.workflow_id, "child");
        assert_eq!(step.version, 1);
        assert_eq!(step.digest, "b".repeat(64));
        assert_eq!(
            step.prior_outputs,
            vec![("s".to_owned(), "out-s".to_owned())]
        );
        assert_eq!(step.revision, run.checkpoint.revision());
        let mut executor = ScriptedSubflowExecutor {
            effects: VecDeque::from(vec![Ok(StepEffect::Done {
                output: "out-sf".into(),
                next_node: Some("e".into()),
            })]),
            seen: Vec::new(),
        };
        let effect = executor.invoke(&step).await.unwrap();
        assert_eq!(
            effect,
            StepEffect::Done {
                output: "out-sf".to_owned(),
                next_node: Some("e".to_owned()),
            }
        );
        assert_eq!(executor.seen.len(), 1);
        assert_eq!(executor.seen[0].step_key, step.step_key);
        let restarted = run_of(run.checkpoint.clone());
        let replayed = subflow_step(&restarted, &scope(), "sf", &pin);
        assert_eq!(replayed.step_key, step.step_key);
        assert_eq!(replayed.prior_outputs, step.prior_outputs);
        assert_ne!(replayed.step_key, subflow_step_key(&scope(), "sf", 2));
    }

    #[test]
    fn pg_subflow_commands_require_pin_scope_replay_key_and_lease() {
        use erpx_workflow_server::public::graph_subflow::{
            Port, Privilege, SubflowContract, SubflowStack, ValueKind,
        };
        use std::collections::BTreeMap;

        let run = at_subflow();
        let document = subflow_document();
        let pin = subflow_pin(&document, "sf").unwrap();
        let step = subflow_step(&run, &scope(), "sf", &pin);
        assert_eq!(step.lease_fence, 1);
        assert_eq!(step.pinned_version, 1);
        assert_eq!(step.completed_steps, 1);
        let port = |name: &str| Port::new(name, ValueKind::Text, true).unwrap();
        let root = SubflowContract::new(
            "approve",
            1,
            &"a".repeat(64),
            "company-1",
            Privilege::Administrator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        let child = SubflowContract::new(
            "child",
            1,
            &"b".repeat(64),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        let encoded_stack = seed_stack(&root).unwrap();
        assert!(SubflowStack::parse(&encoded_stack).is_ok());
        let values = BTreeMap::from([("title".to_owned(), serde_json::json!("hello"))]);
        let invoke = pg_invoke_command(
            &authority(),
            &root,
            &child,
            "owner-1-token-0001",
            &encoded_stack,
            &values,
            &step,
        )
        .unwrap();
        assert_eq!(invoke.key, step.step_key);
        assert_eq!(invoke.lease.owner_token, "owner-1-token-0001");
        assert_eq!(invoke.lease.lease_fence, step.lease_fence);
        assert_eq!(invoke.pinned_version, 1);
        assert_eq!(invoke.invocation.caller_node, "sf");
        assert_eq!(invoke.invocation.workflow_id, "child");
        assert_eq!(invoke.invocation.version, 1);
        assert_eq!(invoke.invocation.digest, "b".repeat(64));
        assert_eq!(invoke.invocation.privilege, Privilege::Operator);
        assert!(invoke.validate(1_000).is_ok());
        let outputs = BTreeMap::from([("result".to_owned(), serde_json::json!("ok"))]);
        let invoked_stack = SubflowStack::parse(&encoded_stack)
            .unwrap()
            .invoke(0, &invoke.key, &child, &invoke.invocation, &values)
            .unwrap()
            .encode()
            .unwrap();
        let seed_complete = pg_complete_command(
            &authority(),
            &root,
            &child,
            "owner-1-token-0001",
            &encoded_stack,
            outputs.clone(),
            &step,
        )
        .unwrap();
        assert_eq!(
            code(seed_complete.validate(1_000)),
            "GRAPH_SUBFLOW_NO_CALLER"
        );
        let complete = pg_complete_command(
            &authority(),
            &root,
            &child,
            "owner-1-token-0001",
            &invoked_stack,
            outputs,
            &step,
        )
        .unwrap();
        assert_eq!(complete.key, subflow_complete_key(&scope(), "sf", 1));
        assert!(complete.key.starts_with("gsc:"));
        assert_ne!(complete.key, invoke.key);
        assert!(complete.validate(1_000).is_ok());
        let registered = [child.clone()];
        assert_eq!(
            step_contract(&registered, &step).unwrap().workflow_id(),
            "child"
        );
        let mut wrong_pin = step.clone();
        wrong_pin.digest = "c".repeat(64);
        assert_eq!(
            code(step_contract(&registered, &wrong_pin)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut stale = step.clone();
        stale.lease_fence = 0;
        assert_eq!(
            code(step_contract(&registered, &stale)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut forged_key = step.clone();
        forged_key.step_key = subflow_step_key(&scope(), "sf", 2);
        assert_eq!(
            code(step_contract(&registered, &forged_key)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut outside = step.clone();
        outside.scope = GraphRunScope {
            company: CompanyId::new("company-2").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
        };
        outside.step_key =
            subflow_step_key(&outside.scope, &outside.node_id, outside.completed_steps);
        assert_eq!(
            code(step_contract(&registered, &outside)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
    }

    #[test]
    fn subflow_pin_unifies_with_public_pin_and_denies_stale_child_digest() {
        use erpx_platform_shared_server::public::UserId;

        let parent = subflow_document();
        let public_pin: erpx_workflow_server::public::graph::SubflowPin =
            parent.subflow_pin("sf").unwrap();
        assert_eq!(public_pin, subflow_pin(&parent, "sf").unwrap());
        let child_document = document();
        let digest = PgGraphSubflowStore::pin_digest(&child_document.encode().unwrap()).unwrap();
        let pin = SubflowPin {
            workflow_id: "child".into(),
            version: 1,
            digest,
        };
        let stored = GraphRevision {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "child".into(),
            version: 1,
            document: child_document,
            created_by: UserId::new("user-1").unwrap(),
            created_at: 1_000,
        };
        assert!(verify_child_revision(&scope(), Some(&stored), &pin).is_ok());
        let mut stale = pin.clone();
        stale.digest = "b".repeat(64);
        assert_eq!(
            code(verify_child_revision(&scope(), Some(&stored), &stale)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        assert_eq!(
            code(verify_child_revision(&scope(), None, &pin)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut wrong_version = stored.clone();
        wrong_version.version = 2;
        assert_eq!(
            code(verify_child_revision(&scope(), Some(&wrong_version), &pin)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let mut foreign = stored;
        foreign.company = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(verify_child_revision(&scope(), Some(&foreign), &pin)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
    }

    #[test]
    fn pg_subflow_stack_missing_seeds_denied_propagates_and_incoherent_persisted_rejected() {
        use erpx_workflow_server::public::graph_subflow::{
            InputBinding, OutputBinding, Port, Privilege, SubflowInvocation, ValueKind,
        };
        let port = |name: &str| Port::new(name, ValueKind::Text, true).unwrap();
        let root = SubflowContract::new(
            "approve",
            1,
            &"a".repeat(64),
            "company-1",
            Privilege::Administrator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        let child = SubflowContract::new(
            "child",
            1,
            &"b".repeat(64),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        let run = at_subflow();
        let pin = subflow_pin(&subflow_document(), "sf").unwrap();
        let step = subflow_step(&run, &scope(), "sf", &pin);
        let persisted = SubflowStack::parse(&seed_stack(&root).unwrap())
            .unwrap()
            .invoke(
                0,
                &step.step_key,
                &child,
                &SubflowInvocation {
                    workflow_id: "child".into(),
                    version: 1,
                    digest: "b".repeat(64),
                    tenant_id: "company-1".into(),
                    privilege: Privilege::Operator,
                    caller_node: "sf".into(),
                    input_bindings: vec![InputBinding {
                        from: "title".into(),
                        to: "title".into(),
                    }],
                    output_bindings: vec![OutputBinding {
                        from: "result".into(),
                        to: "result".into(),
                    }],
                },
                &BTreeMap::from([("title".to_owned(), serde_json::json!("hello"))]),
            )
            .unwrap();
        let seeded =
            SubflowStack::parse(&resolve_stack(Ok(None), &scope(), &root).unwrap()).unwrap();
        assert_eq!(seeded.depth(), 1);
        assert_eq!(seeded.revision(), 0);
        let restored =
            SubflowStack::parse(&resolve_stack(Ok(Some(persisted)), &scope(), &root).unwrap())
                .unwrap();
        assert_eq!(restored.depth(), 2);
        assert_eq!(restored.top().unwrap().workflow_id(), "child");
        assert_eq!(restored.last_key(), Some(step.step_key.as_str()));
        assert_eq!(
            code(resolve_stack(Err(scope_mismatch()), &scope(), &root)),
            "GRAPH_RESUME_SCOPE_MISMATCH"
        );
        let alien = SubflowStack::new(
            "company-2",
            "approve",
            1,
            &"a".repeat(64),
            Privilege::Administrator,
        )
        .unwrap();
        assert_eq!(
            code(resolve_stack(Ok(Some(alien)), &scope(), &root)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let wrong_workflow = SubflowStack::new(
            "company-1",
            "other",
            1,
            &"a".repeat(64),
            Privilege::Administrator,
        )
        .unwrap();
        assert_eq!(
            code(resolve_stack(Ok(Some(wrong_workflow)), &scope(), &root)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let wrong_digest = SubflowStack::new(
            "company-1",
            "approve",
            1,
            &"c".repeat(64),
            Privilege::Administrator,
        )
        .unwrap();
        assert_eq!(
            code(resolve_stack(Ok(Some(wrong_digest)), &scope(), &root)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
        let low_root = SubflowContract::new(
            "approve",
            1,
            &"a".repeat(64),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        let escalated = SubflowStack::parse(&seed_stack(&root).unwrap()).unwrap();
        assert_eq!(
            code(resolve_stack(Ok(Some(escalated)), &scope(), &low_root)),
            "GRAPH_RESUME_SOURCE_INVALID"
        );
    }
}

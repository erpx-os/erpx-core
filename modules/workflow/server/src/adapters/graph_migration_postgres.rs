use crate::domain::default_workflow::MAX_VERSION;
use crate::domain::graph_checkpoint::{CheckpointState, CheckpointStatus, StepReceipt};
use crate::domain::graph_document::{GraphDocument, NodeKind};
use crate::domain::graph_migration::{MigrationPlan, apply_migration, plan_migration};
use crate::domain::graph_subflow::{SubflowOperation, SubflowStack};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};
use std::collections::HashSet;

type Error = PgTransactionError<BusinessError>;

const ADVISORY_LOCK: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1, 0))";
const RUN_FOR_UPDATE: &str = "SELECT company_id,product,workflow,run_key,start_node,version,status,cursor_node,cursor_seq,output,lease_token,lease_fence,lease_until,created_at,updated_at \
 FROM workflow_graph_runs WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 FOR UPDATE";
const RUN_VERSION: &str = "SELECT version FROM workflow_graph_runs \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4";
const STEPS_BY_RUN: &str = "SELECT seq,step_key,node_id,next_node,status,output,lease_fence,created_at \
 FROM workflow_graph_run_steps WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY seq";
const SUBFLOW_STEPS_BY_RUN: &str = "SELECT seq,step_key,node_id,next_node,status,output,lease_fence,created_at \
 FROM workflow_graph_subflow_steps WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY seq";
const REVISION_FOR_SHARE: &str = "SELECT company_id,product,workflow,version,schema_version,graph_doc::text AS graph_doc,created_by,created_at \
 FROM workflow_graph_revisions WHERE company_id=$1 AND product=$2 AND workflow=$3 AND version=$4 FOR SHARE";
const MIGRATION_BY_KEY: &str = "SELECT company_id,product,workflow,run_key,migration_key,from_version,to_version,from_schema_version,to_schema_version,base_revision,plan,migrated_output,created_by,created_at \
 FROM workflow_graph_migrations WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND migration_key=$5";
const MIGRATION_BY_KEY_FOR_UPDATE: &str = "SELECT company_id,product,workflow,run_key,migration_key,from_version,to_version,from_schema_version,to_schema_version,base_revision,plan,migrated_output,created_by,created_at \
 FROM workflow_graph_migrations WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND migration_key=$5 FOR UPDATE";
const MIGRATION_BY_FROM: &str = "SELECT company_id,product,workflow,run_key,migration_key,from_version,to_version,from_schema_version,to_schema_version,base_revision,plan,migrated_output,created_by,created_at \
 FROM workflow_graph_migrations WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND from_version=$5";
const INSERT_MIGRATION: &str = "INSERT INTO workflow_graph_migrations(company_id,product,workflow,run_key,migration_key,from_version,to_version,from_schema_version,to_schema_version,base_revision,plan,migrated_output,created_by,created_at) \
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) \
 ON CONFLICT DO NOTHING";
const UPDATE_RUN_MIGRATED: &str = "UPDATE workflow_graph_runs SET status=$5,cursor_node=$6,cursor_seq=$7,output=$8,lease_token=NULL,lease_until=NULL,updated_at=$9 \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND version=$10 AND lease_fence=$11 AND cursor_seq=$12 AND updated_at<=$9";

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_INVALID",
        "A scoped graph migration with a valid plan, creator, and time is required.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_MIGRATION_NOT_FOUND",
        "The graph migration does not exist in this scope.",
    )
}

fn run_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_MIGRATION_RUN_NOT_FOUND",
        "The graph run does not exist in this scope.",
    )
}

fn lease_held() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_MIGRATION_LEASE_HELD",
        "The graph run lease is still running; release it before migrating.",
    )
}

fn unknown_outcome() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_UNKNOWN_OUTCOME",
        "The stored step outcomes do not match the checkpoint pin.",
    )
}

fn approval_bypass() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_APPROVAL_BYPASS",
        "The migration plan does not preserve the approvals required by the target graph.",
    )
}

fn subflow_active() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_SUBFLOW_ACTIVE",
        "Finish or compatibly pin the active subflow child before migrating this parent.",
    )
}

fn plan_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_PLAN_INVALID",
        "The migration plan does not match the stored checkpoint and graph revisions.",
    )
}

fn concurrent() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_MIGRATION_CONCURRENT",
        "A different graph migration already succeeded this graph version for this run.",
    )
}

fn stale_version() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_MIGRATION_STALE_VERSION",
        "Reload the checkpoint pin and provide a newer target graph revision.",
    )
}

fn revision_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_MIGRATION_REVISION_CONFLICT",
        "The graph run changed; reload it and retry the graph version migration.",
    )
}

fn target_unpublished() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_MIGRATION_TARGET_UNPUBLISHED",
        "The target graph revision has not been published in this scope.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_TERMINATED",
        "The checkpoint has already finished and cannot migrate.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_SCOPE_MISMATCH",
        "Provide a migration plan for this tenant, workflow, and run.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_MIGRATION_SOURCE_INVALID",
        "The stored graph migration is invalid.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn valid_version(version: i64) -> bool {
    (1..=MAX_VERSION).contains(&version)
}

fn version_u64(version: i64) -> Result<u64, BusinessError> {
    if valid_version(version) {
        u64::try_from(version).map_err(|_| invalid())
    } else {
        Err(invalid())
    }
}

fn revision_i64(revision: u64) -> Result<i64, BusinessError> {
    i64::try_from(revision)
        .ok()
        .filter(|value| (0..=MAX_VERSION).contains(value))
        .ok_or_else(invalid)
}

fn version_i64(version: u64) -> Result<i64, BusinessError> {
    i64::try_from(version)
        .ok()
        .filter(|value| valid_version(*value))
        .ok_or_else(invalid)
}

fn lease_live(lease_until: Option<i64>, db_now: i64) -> bool {
    lease_until.is_some_and(|until| until > db_now)
}

fn migration_blocked_by_lease(
    status: CheckpointStatus,
    lease_until: Option<i64>,
    db_now: i64,
) -> bool {
    status == CheckpointStatus::Running || lease_live(lease_until, db_now)
}

fn require_transaction(connection: &PgConnection) -> Result<(), Error> {
    if connection.is_in_transaction() {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "GRAPH_MIGRATION_TRANSACTION_REQUIRED",
            "A caller transaction is required.",
        )
        .into())
    }
}

async fn db_now(connection: &mut PgConnection) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(&mut *connection)
        .await
        .map_err(Error::from)
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphMigrationScope {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
}

impl GraphMigrationScope {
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

    fn lock_key(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.company.as_str(),
            self.product,
            self.workflow,
            self.run_key
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphMigration {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub migration_key: String,
    pub from_version: i64,
    pub to_version: i64,
    pub from_schema_version: i64,
    pub to_schema_version: i64,
    pub base_revision: i64,
    pub plan: MigrationPlan,
    pub migrated: CheckpointState,
    pub created_by: UserId,
    pub created_at: i64,
}

impl GraphMigration {
    pub fn scope(&self) -> GraphMigrationScope {
        GraphMigrationScope {
            company: self.company.clone(),
            product: self.product.clone(),
            workflow: self.workflow.clone(),
            run_key: self.run_key.clone(),
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        self.plan.encode()?;
        self.migrated.encode()?;
        let expected_revision = u64::try_from(self.base_revision)
            .ok()
            .and_then(|base| base.checked_add(1))
            .ok_or_else(invalid)?;
        let coherent = self.plan.key() == self.migration_key
            && self.plan.graph_id() == self.workflow
            && self.plan.scope().tenant_id() == self.company.as_str()
            && self.plan.scope().run_id() == self.run_key
            && version_u64(self.from_version).ok() == Some(self.plan.from_revision())
            && version_u64(self.to_version).ok() == Some(self.plan.to_revision())
            && self.from_schema_version >= 1
            && self.from_schema_version == i64::from(self.plan.from_schema_version())
            && self.to_schema_version >= 1
            && self.to_schema_version == i64::from(self.plan.to_schema_version())
            && revision_i64(self.plan.base_revision()).ok() == Some(self.base_revision)
            && self.plan.base_revision() == self.base_revision.max(0) as u64
            && self.migrated.scope() == self.plan.scope()
            && self.migrated.pin().graph_id() == self.workflow
            && version_u64(self.to_version).ok() == Some(self.migrated.pin().graph_revision())
            && self.to_schema_version == i64::from(self.migrated.pin().graph_schema_version())
            && self.migrated.revision() == expected_revision
            && self.migrated.steps() == self.plan.steps()
            && self.migrated.loops() == self.plan.loops()
            && self.migrated.current_node() == self.plan.current_node()
            && !self.migrated.is_finished();
        if self.scope().validate().is_err()
            || !valid_id(&self.migration_key)
            || !valid_version(self.from_version)
            || !valid_version(self.to_version)
            || self.to_version <= self.from_version
            || self.base_revision < 0
            || self.base_revision > MAX_VERSION
            || self.created_at <= 0
            || !coherent
        {
            return Err(invalid());
        }
        Ok(())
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

fn steps_coherent(
    checkpoint: &CheckpointState,
    start_node: Option<&str>,
    stored_steps: &[StoredStep],
) -> bool {
    if stored_steps.len() != checkpoint.steps().len() {
        return false;
    }
    let mut ordered: Vec<&StoredStep> = stored_steps.iter().collect();
    ordered.sort_by_key(|stored| stored.seq);
    let mut previous_fence = 0_i64;
    let mut matched: Vec<&str> = Vec::with_capacity(ordered.len());
    for (index, stored) in ordered.iter().enumerate() {
        let Ok(seq) = i64::try_from(index + 1) else {
            return false;
        };
        let Some(receipt) = checkpoint
            .steps()
            .iter()
            .find(|step| step.node_id() == stored.node_id.as_str())
        else {
            return false;
        };
        let generation = i64::try_from(checkpoint.lease_generation()).unwrap_or(-1);
        let matches = stored.seq == seq
            && stored.step_key == receipt.key()
            && stored.status == "completed"
            && stored.output == Value::String(receipt.output().to_owned())
            && stored.next_node.as_deref().is_none_or(valid_id)
            && !matched.contains(&stored.node_id.as_str())
            && stored.lease_fence >= previous_fence
            && stored.lease_fence >= 1
            && stored.lease_fence <= generation;
        if !matches {
            return false;
        }
        matched.push(stored.node_id.as_str());
        previous_fence = stored.lease_fence;
    }
    let chain_valid = ordered
        .windows(2)
        .all(|pair| pair[0].next_node.as_deref() == Some(pair[1].node_id.as_str()));
    let start_provable = match ordered.first() {
        Some(first) => start_node == Some(first.node_id.as_str()),
        None => checkpoint.current_node() == start_node,
    };
    let tail_valid = !checkpoint.is_finished()
        && ordered
            .last()
            .is_none_or(|last| last.next_node.as_deref() == checkpoint.current_node());
    chain_valid && start_provable && tail_valid
}

fn latest_subflow_stack(steps: &[StoredStep]) -> Result<Option<SubflowStack>, BusinessError> {
    let Some(step) = steps.iter().max_by_key(|stored| stored.seq) else {
        return Ok(None);
    };
    let kind = step.output.get("kind").and_then(Value::as_str);
    if !matches!(kind, Some("graphSubflowInvoke" | "graphSubflowComplete")) {
        return Ok(None);
    }
    if step.status != "completed" || step.lease_fence < 1 {
        return Err(source_invalid());
    }
    let stack_value = step.output.get("stack").ok_or_else(source_invalid)?;
    let stack = SubflowStack::parse(&stack_value.to_string()).map_err(|_| source_invalid())?;
    let paired = matches!(
        (kind, stack.last_operation()),
        (
            Some("graphSubflowInvoke"),
            Some(SubflowOperation::Invoke)
        ) | (
            Some("graphSubflowComplete"),
            Some(SubflowOperation::Complete)
        )
    );
    if !paired {
        return Err(source_invalid());
    }
    Ok(Some(stack))
}

fn subflow_migration_ok(
    checkpoint: &CheckpointState,
    from_document: &GraphDocument,
    to_document: &GraphDocument,
    subflow_steps: &[StoredStep],
) -> Result<(), BusinessError> {
    let Some(stack) = latest_subflow_stack(subflow_steps)? else {
        return Ok(());
    };
    if stack.last_operation() != Some(SubflowOperation::Invoke) {
        return Ok(());
    }
    let root_ok = stack.frames().first().is_some_and(|root| {
        root.workflow_id() == checkpoint.pin().graph_id()
    });
    if stack.depth() < 2
        || stack.tenant_id() != checkpoint.scope().tenant_id()
        || !root_ok
    {
        return Err(source_invalid());
    }
    let Some(top) = stack.top() else {
        return Err(source_invalid());
    };
    let Some(caller) = top.caller_node() else {
        return Err(source_invalid());
    };
    if checkpoint.current_node() != Some(caller) {
        return Err(subflow_active());
    }
    let (Some(old_pin), Some(new_pin)) = (
        from_document.subflow_pin(caller),
        to_document.subflow_pin(caller),
    ) else {
        return Err(subflow_active());
    };
    let compatible = old_pin == new_pin
        && top.workflow_id() == new_pin.workflow_id.as_str()
        && top.version() == new_pin.version
        && top.digest() == new_pin.digest.as_str();
    if compatible {
        Ok(())
    } else {
        Err(subflow_active())
    }
}

fn snapshot_steps_safe(steps: &[StepReceipt], document: &GraphDocument) -> bool {
    steps.iter().all(|step| {
        if document.node(step.node_id()).map(|node| node.kind) != Some(NodeKind::Subflow) {
            return true;
        }
        let Some(pin) = document.subflow_pin(step.node_id()) else {
            return false;
        };
        step.output() == format!("subflow:{}:{}", pin.digest, step.key()).as_str()
    })
}

fn plan_matches(expected: &MigrationPlan, supplied: &MigrationPlan) -> Result<(), BusinessError> {
    if expected.added_approvals() != supplied.added_approvals() {
        return Err(approval_bypass());
    }
    if expected != supplied {
        return Err(plan_mismatch());
    }
    Ok(())
}

fn receipt_stale(
    checkpoint: &CheckpointState,
    migrated: &CheckpointState,
    plan: &MigrationPlan,
) -> bool {
    let coherent = checkpoint.scope() == migrated.scope()
        && migrated.scope() == plan.scope()
        && checkpoint.pin() == migrated.pin()
        && checkpoint.revision() >= migrated.revision()
        && checkpoint.preserves_history_of(migrated);
    let plan_on_receipt = plan.base_revision() == migrated.revision()
        && plan.steps() == migrated.steps()
        && plan.loops() == migrated.loops()
        && plan.current_node() == migrated.current_node();
    let moved_on = checkpoint.revision() != migrated.revision()
        || checkpoint.steps() != migrated.steps()
        || checkpoint.loops() != migrated.loops()
        || checkpoint.current_node() != migrated.current_node();
    !coherent || (moved_on && plan_on_receipt)
}

fn replay_stale(checkpoint: &CheckpointState, existing: &GraphMigration) -> bool {
    version_u64(existing.to_version).ok() == Some(checkpoint.pin().graph_revision())
        && checkpoint != &existing.migrated
}

fn pre_migration_state(
    migrated: &CheckpointState,
    from_revision: u64,
    from_schema_version: u32,
    base_revision: u64,
) -> Result<CheckpointState, BusinessError> {
    let encoded = migrated.encode().map_err(|_| source_invalid())?;
    let mut value: Value = serde_json::from_str(&encoded).map_err(|_| source_invalid())?;
    let pin = value
        .get_mut("pin")
        .and_then(Value::as_object_mut)
        .ok_or_else(source_invalid)?;
    pin.insert("graphRevision".to_owned(), Value::from(from_revision));
    pin.insert(
        "graphSchemaVersion".to_owned(),
        Value::from(from_schema_version),
    );
    let root = value.as_object_mut().ok_or_else(source_invalid)?;
    root.insert("revision".to_owned(), Value::from(base_revision));
    CheckpointState::parse(&value.to_string()).map_err(|_| source_invalid())
}

fn verify_stored_plan(
    existing: &GraphMigration,
    from_document: &crate::domain::graph_document::GraphDocument,
    to_document: &crate::domain::graph_document::GraphDocument,
) -> Result<(), BusinessError> {
    let pre = pre_migration_state(
        &existing.migrated,
        existing.plan.from_revision(),
        existing.plan.from_schema_version(),
        existing.plan.base_revision(),
    )?;
    let expected = plan_migration(
        &pre,
        from_document,
        to_document,
        existing.plan.to_revision(),
        existing.plan.key(),
    )?;
    if !snapshot_steps_safe(existing.plan.steps(), from_document) {
        return Err(source_invalid());
    }
    plan_matches(&expected, &existing.plan)
}

fn migrated_status(run_status: &str, base_revision: u64) -> &'static str {
    if base_revision == 0 && run_status == "pending" {
        "pending"
    } else {
        "paused"
    }
}

fn resolve_effective(original: i64, links: &[(i64, i64)]) -> Result<i64, BusinessError> {
    if !valid_version(original) {
        return Err(invalid());
    }
    let mut current = original;
    let mut visited: HashSet<i64> = HashSet::from([original]);
    loop {
        let mut next: Option<i64> = None;
        for &(from, to) in links {
            if from == current {
                if next.is_some_and(|seen| seen != to) {
                    return Err(invalid());
                }
                next = Some(to);
            }
        }
        let Some(to) = next else {
            return Ok(current);
        };
        if to <= current || !valid_version(to) || !visited.insert(to) {
            return Err(invalid());
        }
        current = to;
    }
}

fn same_migration(existing: &GraphMigration, supplied: &GraphMigration) -> bool {
    existing == supplied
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

fn migration_from_stored(
    scope: &GraphMigrationScope,
    stored_company: &str,
    stored_product: &str,
    stored_workflow: &str,
    stored_run_key: &str,
    migration_key: &str,
    from_version: i64,
    to_version: i64,
    from_schema_version: i64,
    to_schema_version: i64,
    base_revision: i64,
    plan_json: &Value,
    migrated_json: &Value,
    created_by: &str,
    created_at: i64,
) -> Result<GraphMigration, Error> {
    if stored_company != scope.company.as_str()
        || stored_product != scope.product
        || stored_workflow != scope.workflow
        || stored_run_key != scope.run_key
    {
        return Err(source_invalid().into());
    }
    let plan = MigrationPlan::parse(&plan_json.to_string()).map_err(|_| source_invalid())?;
    let migrated =
        CheckpointState::parse(&migrated_json.to_string()).map_err(|_| source_invalid())?;
    let migration = GraphMigration {
        company: scope.company.clone(),
        product: scope.product.clone(),
        workflow: scope.workflow.clone(),
        run_key: scope.run_key.clone(),
        migration_key: migration_key.to_owned(),
        from_version,
        to_version,
        from_schema_version,
        to_schema_version,
        base_revision,
        plan,
        migrated,
        created_by: UserId::new(created_by.to_owned()).map_err(|_| source_invalid())?,
        created_at,
    };
    migration.validate().map_err(|_| source_invalid())?;
    Ok(migration)
}

fn migration_from_row(scope: &GraphMigrationScope, row: &PgRow) -> Result<GraphMigration, Error> {
    let stored_company: String = row.try_get("company_id")?;
    let stored_product: String = row.try_get("product")?;
    let stored_workflow: String = row.try_get("workflow")?;
    let stored_run_key: String = row.try_get("run_key")?;
    let migration_key: String = row.try_get("migration_key")?;
    let from_version: i64 = row.try_get("from_version")?;
    let to_version: i64 = row.try_get("to_version")?;
    let from_schema_version: i64 = row.try_get("from_schema_version")?;
    let to_schema_version: i64 = row.try_get("to_schema_version")?;
    let base_revision: i64 = row.try_get("base_revision")?;
    let plan_json: Value = row.try_get("plan")?;
    let migrated_json: Value = row.try_get("migrated_output")?;
    let created_by: String = row.try_get("created_by")?;
    let created_at: i64 = row.try_get("created_at")?;
    migration_from_stored(
        scope,
        &stored_company,
        &stored_product,
        &stored_workflow,
        &stored_run_key,
        &migration_key,
        from_version,
        to_version,
        from_schema_version,
        to_schema_version,
        base_revision,
        &plan_json,
        &migrated_json,
        &created_by,
        created_at,
    )
}

struct StoredRun {
    version: i64,
    status: String,
    start_node: Option<String>,
    cursor_seq: i64,
    lease_fence: i64,
    lease_until: Option<i64>,
    checkpoint: CheckpointState,
}

async fn fetch_run_for_update(
    connection: &mut PgConnection,
    scope: &GraphMigrationScope,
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
    let stored_company: String = row.try_get("company_id")?;
    let stored_product: String = row.try_get("product")?;
    let stored_workflow: String = row.try_get("workflow")?;
    let stored_run_key: String = row.try_get("run_key")?;
    let start_node: Option<String> = row.try_get("start_node")?;
    let version: i64 = row.try_get("version")?;
    let status: String = row.try_get("status")?;
    let cursor_seq: i64 = row.try_get("cursor_seq")?;
    let output: Value = row.try_get("output")?;
    let lease_token: Option<String> = row.try_get("lease_token")?;
    let lease_fence: i64 = row.try_get("lease_fence")?;
    let lease_until: Option<i64> = row.try_get("lease_until")?;
    let updated_at: i64 = row.try_get("updated_at")?;
    if stored_company != scope.company.as_str()
        || stored_product != scope.product
        || stored_workflow != scope.workflow
        || stored_run_key != scope.run_key
        || !valid_version(version)
        || updated_at <= 0
        || !matches!(
            status.as_str(),
            "pending" | "running" | "paused" | "completed" | "failed" | "cancelled"
        )
    {
        return Err(source_invalid().into());
    }
    let checkpoint = CheckpointState::parse(&output.to_string()).map_err(|_| source_invalid())?;
    let coherent = checkpoint.scope().tenant_id() == scope.company.as_str()
        && checkpoint.scope().run_id() == scope.run_key
        && checkpoint.pin().graph_id() == scope.workflow
        && i64::try_from(checkpoint.revision()).ok() == Some(cursor_seq)
        && i64::try_from(checkpoint.lease_generation()).ok() == Some(lease_fence)
        && lease_token.is_none() == lease_until.is_none();
    if !coherent {
        return Err(source_invalid().into());
    }
    Ok(StoredRun {
        version,
        status,
        start_node,
        cursor_seq,
        lease_fence,
        lease_until,
        checkpoint,
    })
}

async fn fetch_steps(
    connection: &mut PgConnection,
    scope: &GraphMigrationScope,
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
    scope: &GraphMigrationScope,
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

async fn fetch_revision_document(
    connection: &mut PgConnection,
    scope: &GraphMigrationScope,
    version: i64,
    target: bool,
) -> Result<crate::domain::graph_document::GraphDocument, Error> {
    let row = sqlx::query(REVISION_FOR_SHARE)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(version)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(if target {
            target_unpublished().into()
        } else {
            source_invalid().into()
        });
    };
    let stored_company: String = row.try_get("company_id")?;
    let stored_product: String = row.try_get("product")?;
    let stored_workflow: String = row.try_get("workflow")?;
    let stored_version: i64 = row.try_get("version")?;
    let schema_version: i64 = row.try_get("schema_version")?;
    let graph_doc: String = row.try_get("graph_doc")?;
    if stored_company != scope.company.as_str()
        || stored_product != scope.product
        || stored_workflow != scope.workflow
        || stored_version != version
        || schema_version != 1
    {
        return Err(source_invalid().into());
    }
    crate::domain::graph_document::GraphDocument::parse(&graph_doc)
        .map_err(|_| source_invalid().into())
}

async fn fetch_migration_by_key(
    connection: &mut PgConnection,
    scope: &GraphMigrationScope,
    migration_key: &str,
    lock: bool,
) -> Result<Option<GraphMigration>, Error> {
    let query = if lock {
        MIGRATION_BY_KEY_FOR_UPDATE
    } else {
        MIGRATION_BY_KEY
    };
    let row = sqlx::query(query)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(migration_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    migration_from_row(scope, &row).map(Some)
}

async fn fetch_migration_by_from(
    connection: &mut PgConnection,
    scope: &GraphMigrationScope,
    from_version: i64,
) -> Result<Option<GraphMigration>, Error> {
    let row = sqlx::query(MIGRATION_BY_FROM)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(from_version)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    migration_from_row(scope, &row).map(Some)
}

async fn chain_tail(
    connection: &mut PgConnection,
    scope: &GraphMigrationScope,
    original: i64,
    target: i64,
) -> Result<Option<GraphMigration>, Error> {
    let mut current = original;
    let mut visited: HashSet<i64> = HashSet::from([current]);
    loop {
        let Some(record) = fetch_migration_by_from(connection, scope, current).await? else {
            return Ok(None);
        };
        if record.to_version <= current || !visited.insert(record.to_version) {
            return Ok(None);
        }
        if record.to_version == target {
            return Ok(Some(record));
        }
        current = record.to_version;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphMigrationPersist {
    Persisted,
    Replayed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgGraphMigrationStore;

impl PgGraphMigrationStore {
    pub const fn new() -> Self {
        Self
    }

    pub async fn migrate(
        &self,
        connection: &mut PgConnection,
        scope: &GraphMigrationScope,
        plan: &MigrationPlan,
        created_by: &UserId,
        now: i64,
    ) -> Result<(GraphMigration, GraphMigrationPersist), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        plan.encode()?;
        if now <= 0 {
            return Err(invalid().into());
        }
        if plan.scope().tenant_id() != scope.company.as_str()
            || plan.scope().run_id() != scope.run_key
            || plan.graph_id() != scope.workflow
        {
            return Err(scope_mismatch().into());
        }
        let from_version = version_i64(plan.from_revision())?;
        let to_version = version_i64(plan.to_revision())?;
        sqlx::query(ADVISORY_LOCK)
            .bind(scope.lock_key())
            .execute(&mut *connection)
            .await?;
        let run = fetch_run_for_update(connection, scope).await?;
        if let Some(existing) = fetch_migration_by_key(connection, scope, plan.key(), true).await? {
            let supplied = existing.plan == *plan
                && existing.created_by == *created_by
                && existing.created_at == now
                && existing.from_version == from_version
                && existing.to_version == to_version;
            if !supplied {
                return Err(concurrent().into());
            }
            if replay_stale(&run.checkpoint, &existing) {
                return Err(stale_version().into());
            }
            if version_u64(existing.to_version).ok()
                != Some(run.checkpoint.pin().graph_revision())
            {
                return Err(stale_version().into());
            }
            let from_document =
                fetch_revision_document(connection, scope, existing.from_version, false).await?;
            let to_document =
                fetch_revision_document(connection, scope, existing.to_version, true).await?;
            verify_stored_plan(&existing, &from_document, &to_document)?;
            let subflow_steps = fetch_subflow_steps(connection, scope).await?;
            subflow_migration_ok(&run.checkpoint, &from_document, &to_document, &subflow_steps)?;
            let migrated = apply_migration(&run.checkpoint, plan)?;
            if migrated != existing.migrated {
                return Err(revision_conflict().into());
            }
            return Ok((existing, GraphMigrationPersist::Replayed));
        }
        if fetch_migration_by_from(connection, scope, from_version)
            .await?
            .is_some()
        {
            return Err(concurrent().into());
        }
        let pin = run.checkpoint.pin();
        let pin_at_from = pin.graph_revision() == plan.from_revision()
            && pin.graph_schema_version() == plan.from_schema_version();
        let original_at_from = run.version == from_version;
        let chain_stale = if original_at_from {
            false
        } else {
            match chain_tail(connection, scope, run.version, from_version).await? {
                Some(existing) => receipt_stale(&run.checkpoint, &existing.migrated, plan),
                None => true,
            }
        };
        if !pin_at_from || chain_stale {
            return Err(stale_version().into());
        }
        if matches!(run.status.as_str(), "completed" | "failed" | "cancelled")
            || run.checkpoint.status() == CheckpointStatus::Finished
        {
            return Err(terminated().into());
        }
        let clock = db_now(connection).await?;
        if migration_blocked_by_lease(run.checkpoint.status(), run.lease_until, clock) {
            return Err(lease_held().into());
        }
        let steps = fetch_steps(connection, scope).await?;
        if !steps_coherent(&run.checkpoint, run.start_node.as_deref(), &steps) {
            return Err(unknown_outcome().into());
        }
        let from_document = fetch_revision_document(connection, scope, from_version, false).await?;
        let to_document = fetch_revision_document(connection, scope, to_version, true).await?;
        let expected = plan_migration(
            &run.checkpoint,
            &from_document,
            &to_document,
            plan.to_revision(),
            plan.key(),
        )?;
        plan_matches(&expected, plan)?;
        let subflow_steps = fetch_subflow_steps(connection, scope).await?;
        subflow_migration_ok(&run.checkpoint, &from_document, &to_document, &subflow_steps)?;
        if !snapshot_steps_safe(run.checkpoint.steps(), &from_document) {
            return Err(source_invalid().into());
        }
        let migrated = apply_migration(&run.checkpoint, plan)?;
        let record = GraphMigration {
            company: scope.company.clone(),
            product: scope.product.clone(),
            workflow: scope.workflow.clone(),
            run_key: scope.run_key.clone(),
            migration_key: plan.key().to_owned(),
            from_version,
            to_version,
            from_schema_version: i64::from(plan.from_schema_version()),
            to_schema_version: i64::from(plan.to_schema_version()),
            base_revision: revision_i64(plan.base_revision())?,
            plan: plan.clone(),
            migrated,
            created_by: created_by.clone(),
            created_at: now,
        };
        record.validate()?;
        let plan_encoded = plan.encode()?;
        let plan_value: Value = serde_json::from_str(&plan_encoded).map_err(|_| invalid())?;
        let migrated_value: Value =
            serde_json::from_str(&record.migrated.encode()?).map_err(|_| invalid())?;
        let inserted = sqlx::query(INSERT_MIGRATION)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .bind(plan.key())
            .bind(from_version)
            .bind(to_version)
            .bind(i64::from(plan.from_schema_version()))
            .bind(i64::from(plan.to_schema_version()))
            .bind(record.base_revision)
            .bind(plan_value)
            .bind(migrated_value)
            .bind(created_by.as_str())
            .bind(now)
            .execute(&mut *connection)
            .await?;
        if inserted.rows_affected() != 1 {
            if let Some(existing) =
                fetch_migration_by_key(connection, scope, plan.key(), true).await?
            {
                if same_migration(&existing, &record) {
                    return Ok((existing, GraphMigrationPersist::Replayed));
                }
            }
            return Err(concurrent().into());
        }
        let migrated = &record.migrated;
        let output: Value = serde_json::from_str(&migrated.encode()?).map_err(|_| invalid())?;
        let updated = sqlx::query(UPDATE_RUN_MIGRATED)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .bind(migrated_status(&run.status, plan.base_revision()))
            .bind(migrated.current_node())
            .bind(revision_i64(migrated.revision())?)
            .bind(output)
            .bind(now)
            .bind(run.version)
            .bind(run.lease_fence)
            .bind(run.cursor_seq)
            .execute(&mut *connection)
            .await?;
        if updated.rows_affected() != 1 {
            return Err(revision_conflict().into());
        }
        Ok((record, GraphMigrationPersist::Persisted))
    }

    pub async fn load(
        &self,
        connection: &mut PgConnection,
        scope: &GraphMigrationScope,
        migration_key: &str,
    ) -> Result<Option<GraphMigration>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_id(migration_key) {
            return Err(invalid().into());
        }
        fetch_migration_by_key(connection, scope, migration_key, false).await
    }

    pub async fn successor_for(
        &self,
        connection: &mut PgConnection,
        scope: &GraphMigrationScope,
        from_version: i64,
    ) -> Result<Option<GraphMigration>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_version(from_version) {
            return Err(invalid().into());
        }
        fetch_migration_by_from(connection, scope, from_version).await
    }

    pub async fn effective_version(
        &self,
        connection: &mut PgConnection,
        scope: &GraphMigrationScope,
    ) -> Result<i64, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        let original: Option<i64> = sqlx::query_scalar(RUN_VERSION)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(mut current) = original else {
            return Err(run_not_found().into());
        };
        if !valid_version(current) {
            return Err(source_invalid().into());
        }
        let mut visited: HashSet<i64> = HashSet::from([current]);
        loop {
            let Some(record) = fetch_migration_by_from(connection, scope, current).await? else {
                return Ok(current);
            };
            if record.to_version <= current
                || !valid_version(record.to_version)
                || !visited.insert(record.to_version)
            {
                return Err(source_invalid().into());
            }
            current = record.to_version;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_checkpoint::{CheckpointScope, StepArgs};
    use crate::domain::graph_document::{EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind};
    use crate::domain::graph_loop::LoopStatus;

    fn company() -> CompanyId {
        CompanyId::new("company-1").unwrap()
    }

    fn user() -> UserId {
        UserId::new("user-1").unwrap()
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

    fn doc(nodes: Vec<GraphNode>, edges: Vec<GraphEdge>) -> GraphDocument {
        GraphDocument::new(nodes, edges).unwrap()
    }

    fn linear() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "e"),
            ],
        )
    }

    fn linear_approval() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "appr"),
                edge("e4", "appr", "e"),
            ],
        )
    }

    fn linear_extra_task() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "x"),
                edge("e4", "x", "e"),
            ],
        )
    }

    fn checkpoint_scope() -> CheckpointScope {
        CheckpointScope::new("company-1", "run-1").unwrap()
    }

    fn linear_state() -> CheckpointState {
        let scope = checkpoint_scope();
        CheckpointState::for_document(scope.clone(), "graph-1", 7, &linear(), "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .release_lease(2, &scope, 1)
            .unwrap()
    }

    fn planned() -> (CheckpointState, MigrationPlan) {
        let state = linear_state();
        let plan = plan_migration(&state, &linear(), &linear_approval(), 8, "mig-1").unwrap();
        (state, plan)
    }

    fn migration_scope() -> GraphMigrationScope {
        GraphMigrationScope {
            company: company(),
            product: "finance".into(),
            workflow: "graph-1".into(),
            run_key: "run-1".into(),
        }
    }

    fn record() -> GraphMigration {
        let (state, plan) = planned();
        GraphMigration {
            company: company(),
            product: "finance".into(),
            workflow: "graph-1".into(),
            run_key: "run-1".into(),
            migration_key: "mig-1".into(),
            from_version: 7,
            to_version: 8,
            from_schema_version: 1,
            to_schema_version: 1,
            base_revision: i64::try_from(plan.base_revision()).unwrap(),
            migrated: apply_migration(&state, &plan).unwrap(),
            plan,
            created_by: user(),
            created_at: 100,
        }
    }

    fn business(error: Error) -> BusinessError {
        match error {
            Error::Business(error) => error,
            Error::Persistence(error) => panic!("expected business error, got {error:?}"),
        }
    }

    fn stored_step() -> StoredStep {
        StoredStep {
            seq: 1,
            step_key: "ka".into(),
            node_id: "a".into(),
            next_node: Some("b".into()),
            status: "completed".into(),
            output: Value::String("out-a".into()),
            lease_fence: 1,
        }
    }

    #[test]
    fn scope_validation_rejects_bad_ids() {
        assert_eq!(migration_scope().validate(), Ok(()));
        for scope in [
            GraphMigrationScope {
                product: String::new(),
                ..migration_scope()
            },
            GraphMigrationScope {
                workflow: "bad\u{1}id".into(),
                ..migration_scope()
            },
            GraphMigrationScope {
                run_key: String::new(),
                ..migration_scope()
            },
        ] {
            assert_eq!(
                scope.validate().unwrap_err().code,
                "GRAPH_MIGRATION_INVALID"
            );
        }
    }

    #[test]
    fn record_validation_accepts_planned_migration() {
        let value = record();
        assert_eq!(value.validate(), Ok(()));
        assert_eq!(value.plan.added_approvals(), ["appr"]);
        assert_eq!(value.migrated.pin().graph_revision(), 8);
        assert_eq!(value.scope(), migration_scope());
    }

    #[test]
    fn record_validation_rejects_tampered_versions_and_pin() {
        let (state, _) = planned();
        for value in [
            {
                let mut value = record();
                value.to_version = 7;
                value
            },
            {
                let mut value = record();
                value.from_version = 0;
                value
            },
            {
                let mut value = record();
                value.migrated = state.clone();
                value
            },
            {
                let mut value = record();
                value.base_revision += 1;
                value
            },
            {
                let mut value = record();
                value.created_at = 0;
                value
            },
        ] {
            assert_eq!(
                value.validate().unwrap_err().code,
                "GRAPH_MIGRATION_INVALID"
            );
        }
    }

    #[test]
    fn lease_block_covers_running_checkpoint_and_live_db_lease() {
        assert!(migration_blocked_by_lease(
            CheckpointStatus::Running,
            Some(50),
            100
        ));
        assert!(migration_blocked_by_lease(
            CheckpointStatus::Waiting,
            Some(150),
            100
        ));
        assert!(!migration_blocked_by_lease(
            CheckpointStatus::Waiting,
            Some(50),
            100
        ));
        assert!(!migration_blocked_by_lease(
            CheckpointStatus::Waiting,
            None,
            100
        ));
    }

    #[test]
    fn steps_coherent_requires_completed_matching_outcomes() {
        let state = linear_state();
        assert!(steps_coherent(&state, Some("a"), &[stored_step()]));
        for steps in [
            {
                let mut step = stored_step();
                step.status = "failed".into();
                vec![step]
            },
            {
                let mut step = stored_step();
                step.status = "skipped".into();
                vec![step]
            },
            {
                let mut step = stored_step();
                step.output = Value::String("other".into());
                vec![step]
            },
            {
                let mut step = stored_step();
                step.step_key = "wrong".into();
                vec![step]
            },
            {
                let mut step = stored_step();
                step.seq = 2;
                vec![step]
            },
            {
                let mut step = stored_step();
                step.lease_fence = 0;
                vec![step]
            },
            vec![],
            vec![stored_step(), stored_step()],
        ] {
            assert!(!steps_coherent(&state, Some("a"), &steps), "{steps:?}");
        }
    }

    #[test]
    fn plan_matches_rejects_approval_bypass_and_tampering() {
        let (state, expected) = planned();
        assert_eq!(plan_matches(&expected, &expected.clone()), Ok(()));
        let without_approval =
            plan_migration(&state, &linear(), &linear_extra_task(), 8, "mig-1").unwrap();
        assert!(without_approval.added_approvals().is_empty());
        assert_eq!(
            plan_matches(&expected, &without_approval).unwrap_err().code,
            "GRAPH_MIGRATION_APPROVAL_BYPASS"
        );
        let other_key =
            plan_migration(&state, &linear(), &linear_approval(), 8, "mig-other").unwrap();
        assert_eq!(
            plan_matches(&expected, &other_key).unwrap_err().code,
            "GRAPH_MIGRATION_PLAN_INVALID"
        );
    }

    #[test]
    fn resolve_effective_walks_successor_chain_and_rejects_cycles() {
        assert_eq!(resolve_effective(7, &[]), Ok(7));
        assert_eq!(resolve_effective(7, &[(7, 8)]), Ok(8));
        assert_eq!(resolve_effective(7, &[(8, 9), (7, 8)]), Ok(9));
        for links in [
            vec![(7, 8), (8, 7)],
            vec![(7, 8), (7, 9)],
            vec![(7, 7)],
            vec![(7, 0)],
        ] {
            assert_eq!(
                resolve_effective(7, &links).unwrap_err().code,
                "GRAPH_MIGRATION_INVALID",
                "{links:?}"
            );
        }
        assert_eq!(
            resolve_effective(0, &[]).unwrap_err().code,
            "GRAPH_MIGRATION_INVALID"
        );
    }

    #[test]
    fn migrated_status_keeps_pending_only_at_revision_zero() {
        assert_eq!(migrated_status("pending", 0), "pending");
        assert_eq!(migrated_status("pending", 2), "paused");
        assert_eq!(migrated_status("running", 0), "paused");
        assert_eq!(migrated_status("paused", 2), "paused");
    }

    #[test]
    fn receipt_stale_rejects_moved_on_and_dropped_receipts() {
        let migrated = record().migrated;
        let on_receipt =
            plan_migration(&migrated, &linear_approval(), &linear_approval(), 9, "mig-2").unwrap();
        assert!(!receipt_stale(&migrated, &migrated, &on_receipt));
        let scope = checkpoint_scope();
        let advanced = CheckpointState::for_document(scope.clone(), "graph-1", 8, &linear_approval(), "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope,
                lease_generation: 1,
                node_id: "b",
                key: "kb",
                output: "out-b",
                next_node: Some("appr"),
            })
            .unwrap()
            .release_lease(3, &scope, 1)
            .unwrap();
        assert!(receipt_stale(&advanced, &migrated, &on_receipt));
        let fresh =
            plan_migration(&advanced, &linear_approval(), &linear_approval(), 9, "mig-2").unwrap();
        assert!(receipt_stale(&advanced, &migrated, &fresh));
        let dropped = CheckpointState::for_document(scope.clone(), "graph-1", 8, &linear_approval(), "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "changed",
                next_node: Some("b"),
            })
            .unwrap()
            .release_lease(2, &scope, 1)
            .unwrap();
        let dropped_plan =
            plan_migration(&dropped, &linear_approval(), &linear_approval(), 9, "mig-3").unwrap();
        assert!(receipt_stale(&dropped, &migrated, &dropped_plan));
        let prior = CheckpointState::for_document(scope.clone(), "graph-1", 8, &linear_approval(), "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("s"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope,
                lease_generation: 1,
                node_id: "s",
                key: "ks",
                output: "out-s",
                next_node: Some("b"),
            })
            .unwrap()
            .release_lease(3, &scope, 1)
            .unwrap();
        let later = prior
            .acquire_lease(4, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 5,
                scope: &scope,
                lease_generation: 2,
                node_id: "b",
                key: "kb",
                output: "out-b",
                next_node: Some("appr"),
            })
            .unwrap()
            .release_lease(6, &scope, 2)
            .unwrap();
        let later_plan =
            plan_migration(&later, &linear_approval(), &linear_approval(), 9, "mig-4").unwrap();
        assert!(!receipt_stale(&later, &prior, &later_plan));
        let prior_plan =
            plan_migration(&prior, &linear_approval(), &linear_approval(), 9, "mig-4").unwrap();
        assert!(receipt_stale(&later, &prior, &prior_plan));
    }

    fn loop_doc() -> GraphDocument {
        let mut gate = node("c", NodeKind::Condition);
        gate.config = Some(serde_json::json!({ "conditionId": "route-1" }));
        let mut loop_node = node("loop-1", NodeKind::Loop);
        loop_node.config = Some(serde_json::json!({ "maxIterations": 3 }));
        let mut back_edge = edge("e3", "a", "loop-1");
        back_edge.kind = EdgeKind::Back;
        doc(
            vec![
                node("s", NodeKind::Start),
                gate,
                node("a", NodeKind::Task),
                loop_node,
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "a"),
                back_edge,
                edge("e4", "c", "loop-1"),
                edge("e5", "loop-1", "e"),
            ],
        )
    }

    fn loop_receipt() -> CheckpointState {
        let scope = checkpoint_scope();
        let document = loop_doc();
        let state = CheckpointState::for_document(scope.clone(), "graph-1", 7, &document, "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("loop-1"),
            })
            .unwrap()
            .add_loop(2, &scope, 1, "loop-1", 3)
            .unwrap()
            .advance_loop(3, &scope, 1, "loop-1", "adv-1")
            .unwrap()
            .release_lease(4, &scope, 1)
            .unwrap();
        let plan = plan_migration(&state, &document, &document, 8, "mig-loop-1").unwrap();
        apply_migration(&state, &plan).unwrap()
    }

    fn loop_completed(receipt: &CheckpointState) -> CheckpointState {
        let scope = checkpoint_scope();
        receipt
            .acquire_lease(6, &scope)
            .unwrap()
            .advance_loop(7, &scope, 2, "loop-1", "adv-2")
            .unwrap()
            .complete_loop(8, &scope, 2, "loop-1", "done-1")
            .unwrap()
            .release_lease(9, &scope, 2)
            .unwrap()
    }

    fn tampered_checkpoint(state: &CheckpointState, edit: impl Fn(&mut Value)) -> CheckpointState {
        let mut value: Value = serde_json::from_str(&state.encode().unwrap()).unwrap();
        edit(&mut value);
        CheckpointState::parse(&value.to_string()).unwrap()
    }

    #[test]
    fn receipt_stale_allows_valid_loop_advancement_and_completion() {
        let document = loop_doc();
        let receipt = loop_receipt();
        let completed = loop_completed(&receipt);
        assert_eq!(completed.loop_state("loop-1").unwrap().iteration(), 2);
        assert_eq!(
            completed.loop_state("loop-1").unwrap().status(),
            LoopStatus::Completed
        );
        let fresh =
            plan_migration(&completed, &document, &document, 9, "mig-loop-2").unwrap();
        assert!(!receipt_stale(&completed, &receipt, &fresh));
        let on_receipt =
            plan_migration(&receipt, &document, &document, 9, "mig-loop-2").unwrap();
        assert!(receipt_stale(&completed, &receipt, &on_receipt));
    }

    #[test]
    fn receipt_stale_rejects_scope_and_loop_tampering() {
        let document = loop_doc();
        let receipt = loop_receipt();
        let on_receipt =
            plan_migration(&receipt, &document, &document, 9, "mig-loop-2").unwrap();
        for checkpoint in [
            tampered_checkpoint(&receipt, |value| {
                value["scope"]["runId"] = Value::String("run-2".into());
            }),
            tampered_checkpoint(&receipt, |value| {
                value["loops"] = Value::Array(vec![]);
            }),
            tampered_checkpoint(&receipt, |value| {
                value["loops"][0]["iteration"] = Value::from(0_u32);
            }),
            tampered_checkpoint(&receipt, |value| {
                value["loops"][0]["revision"] = Value::from(0_u64);
            }),
            tampered_checkpoint(&receipt, |value| {
                value["loops"][0]["limit"] = Value::from(2_u32);
            }),
        ] {
            assert!(receipt_stale(&checkpoint, &receipt, &on_receipt), "{checkpoint:?}");
        }
    }

    #[test]
    fn record_validation_rejects_foreign_migrated_scope() {
        let mut value = record();
        value.migrated = tampered_checkpoint(&value.migrated, |json| {
            json["scope"]["runId"] = Value::String("run-2".into());
        });
        assert_eq!(
            value.validate().unwrap_err().code,
            "GRAPH_MIGRATION_INVALID"
        );
    }

    #[test]
    fn replay_stale_only_when_checkpoint_left_receipt() {
        let receipt = record();
        assert!(!replay_stale(&receipt.migrated, &receipt));
        assert!(!replay_stale(&linear_state(), &receipt));
        let scope = checkpoint_scope();
        let advanced = CheckpointState::for_document(scope.clone(), "graph-1", 8, &linear_approval(), "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope,
                lease_generation: 1,
                node_id: "b",
                key: "kb",
                output: "out-b",
                next_node: Some("appr"),
            })
            .unwrap()
            .release_lease(3, &scope, 1)
            .unwrap();
        assert!(replay_stale(&advanced, &receipt));
    }

    #[test]
    fn stored_plan_reverification_rejects_tampered_documents() {
        let value = record();
        assert_eq!(
            verify_stored_plan(&value, &linear(), &linear_approval()),
            Ok(())
        );
        assert_eq!(
            verify_stored_plan(&value, &linear(), &linear_extra_task())
                .unwrap_err()
                .code,
            "GRAPH_MIGRATION_APPROVAL_BYPASS"
        );
        let mut source = linear();
        source
            .nodes
            .iter_mut()
            .find(|node| node.id == "a")
            .unwrap()
            .config = Some(serde_json::json!({ "amount": 100 }));
        let mut target = linear_approval();
        target
            .nodes
            .iter_mut()
            .find(|node| node.id == "a")
            .unwrap()
            .config = Some(serde_json::json!({ "amount": 200 }));
        assert_eq!(
            verify_stored_plan(&value, &source, &target)
                .unwrap_err()
                .code,
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn stored_migration_maps_exactly_and_rejects_other_scope() {
        let value = record();
        let plan_json: Value = serde_json::from_str(&value.plan.encode().unwrap()).unwrap();
        let migrated_json: Value = serde_json::from_str(&value.migrated.encode().unwrap()).unwrap();
        let stored = migration_from_stored(
            &migration_scope(),
            "company-1",
            "finance",
            "graph-1",
            "run-1",
            "mig-1",
            7,
            8,
            1,
            1,
            value.base_revision,
            &plan_json,
            &migrated_json,
            "user-1",
            100,
        )
        .unwrap();
        assert_eq!(stored, value);
        let error = business(
            migration_from_stored(
                &migration_scope(),
                "company-2",
                "finance",
                "graph-1",
                "run-1",
                "mig-1",
                7,
                8,
                1,
                1,
                value.base_revision,
                &plan_json,
                &migrated_json,
                "user-1",
                100,
            )
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_MIGRATION_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn sql_is_scoped_locked_and_cas_bound() {
        assert!(
            ADVISORY_LOCK.contains("pg_advisory_xact_lock"),
            "{ADVISORY_LOCK}"
        );
        assert!(RUN_FOR_UPDATE.contains("FOR UPDATE"), "{RUN_FOR_UPDATE}");
        assert!(
            REVISION_FOR_SHARE.contains("FOR SHARE"),
            "{REVISION_FOR_SHARE}"
        );
        assert!(
            MIGRATION_BY_FROM.contains("from_version=$5"),
            "{MIGRATION_BY_FROM}"
        );
        assert!(
            INSERT_MIGRATION.contains("ON CONFLICT DO NOTHING"),
            "{INSERT_MIGRATION}"
        );
        assert!(
            UPDATE_RUN_MIGRATED.contains("lease_token=NULL"),
            "{UPDATE_RUN_MIGRATED}"
        );
        assert!(
            UPDATE_RUN_MIGRATED.contains("version=$10"),
            "{UPDATE_RUN_MIGRATED}"
        );
        assert!(
            UPDATE_RUN_MIGRATED.contains("cursor_seq=$12"),
            "{UPDATE_RUN_MIGRATED}"
        );
        assert!(
            UPDATE_RUN_MIGRATED.contains("updated_at<=$9"),
            "{UPDATE_RUN_MIGRATED}"
        );
    }

    fn subflow_node(id: &str, version: u64, digest: &str) -> GraphNode {
        let mut value = node(id, NodeKind::Subflow);
        value.config = Some(serde_json::json!({
            "workflowId": "w-sub",
            "version": version,
            "digest": digest,
        }));
        value
    }

    fn subflow_parent(version: u64, digest: &str, future_approval: bool) -> GraphDocument {
        if future_approval {
            doc(
                vec![
                    node("s", NodeKind::Start),
                    subflow_node("sub", version, digest),
                    node("appr", NodeKind::Approval),
                    node("e", NodeKind::End),
                ],
                vec![
                    edge("e1", "s", "sub"),
                    edge("e2", "sub", "appr"),
                    edge("e3", "appr", "e"),
                ],
            )
        } else {
            doc(
                vec![
                    node("s", NodeKind::Start),
                    subflow_node("sub", version, digest),
                    node("e", NodeKind::End),
                ],
                vec![edge("e1", "s", "sub"), edge("e2", "sub", "e")],
            )
        }
    }

    fn invoked_subflow(version: u32, digest: &str) -> (SubflowStack, SubflowStack) {
        use crate::domain::graph_subflow::{
            InputBinding, OutputBinding, Port, Privilege, SubflowContract, SubflowInvocation,
            ValueKind,
        };
        use std::collections::BTreeMap;
        let contract = SubflowContract::new(
            "w-sub",
            version,
            digest,
            "company-1",
            Privilege::Operator,
            vec![Port::new("title", ValueKind::Text, true).unwrap()],
            vec![Port::new("result", ValueKind::Text, true).unwrap()],
        )
        .unwrap();
        let invocation = SubflowInvocation {
            workflow_id: "w-sub".into(),
            version,
            digest: digest.to_owned(),
            tenant_id: "company-1".into(),
            privilege: Privilege::Viewer,
            caller_node: "sub".into(),
            input_bindings: vec![InputBinding {
                from: "title".into(),
                to: "title".into(),
            }],
            output_bindings: vec![OutputBinding {
                from: "result".into(),
                to: "outcome".into(),
            }],
        };
        let root = SubflowStack::new(
            "company-1",
            "graph-1",
            7,
            &"0".repeat(64),
            Privilege::Administrator,
        )
        .unwrap();
        let values = BTreeMap::from([("title".to_owned(), Value::String("typed-secret".into()))]);
        let invoked = root.invoke(0, "k-invoke", &contract, &invocation, &values).unwrap();
        let outputs = BTreeMap::from([("result".to_owned(), Value::String("child-ok".into()))]);
        let (completed, _) = invoked.complete(1, "k-complete", &contract, &outputs).unwrap();
        (invoked, completed)
    }

    fn subflow_step(seq: i64, kind: &str, stack: &SubflowStack) -> StoredStep {
        let stack_value: Value = serde_json::from_str(&stack.encode().unwrap()).unwrap();
        StoredStep {
            seq,
            step_key: format!("k-{seq}"),
            node_id: format!("subflow-{}", stack.revision()),
            next_node: None,
            status: "completed".into(),
            output: serde_json::json!({ "kind": kind, "stack": stack_value }),
            lease_fence: 1,
        }
    }

    #[test]
    fn subflow_gate_preserves_active_frame_and_hides_typed_payload() {
        let digest_a = "a".repeat(64);
        let digest_b = "b".repeat(64);
        let from = subflow_parent(3, &digest_a, false);
        let state = CheckpointState::for_document(checkpoint_scope(), "graph-1", 7, &from, "sub")
            .unwrap();
        let (invoked, completed) = invoked_subflow(3, &digest_a);
        let invoked_step = subflow_step(1, "graphSubflowInvoke", &invoked);
        let compatible_future = subflow_parent(3, &digest_a, true);
        assert_eq!(
            subflow_migration_ok(&state, &from, &compatible_future, &[invoked_step.clone()]),
            Ok(())
        );
        let repinned = subflow_parent(4, &digest_b, false);
        assert_eq!(
            subflow_migration_ok(&state, &from, &repinned, &[invoked_step.clone()])
                .unwrap_err()
                .code,
            "GRAPH_MIGRATION_SUBFLOW_ACTIVE"
        );
        let (invoked_b, _) = invoked_subflow(4, &digest_b);
        let forged_step = subflow_step(1, "graphSubflowInvoke", &invoked_b);
        assert_eq!(
            subflow_migration_ok(&state, &from, &compatible_future, &[forged_step])
                .unwrap_err()
                .code,
            "GRAPH_MIGRATION_SUBFLOW_ACTIVE"
        );
        let completed_step = subflow_step(2, "graphSubflowComplete", &completed);
        assert_eq!(
            subflow_migration_ok(&state, &from, &repinned, &[invoked_step, completed_step]),
            Ok(())
        );
        let safe: StepReceipt = serde_json::from_value(serde_json::json!({
            "nodeId": "sub",
            "key": "k1",
            "output": format!("subflow:{digest_a}:k1"),
        }))
        .unwrap();
        assert!(snapshot_steps_safe(&[safe], &from));
        let leaking: StepReceipt = serde_json::from_value(serde_json::json!({
            "nodeId": "sub",
            "key": "k1",
            "output": invoked.encode().unwrap(),
        }))
        .unwrap();
        assert!(!snapshot_steps_safe(&[leaking], &from));
        assert!(SUBFLOW_STEPS_BY_RUN.contains("workflow_graph_subflow_steps"));
    }

    #[test]
    fn store_constructs_as_default() {
        assert_eq!(
            PgGraphMigrationStore::new(),
            PgGraphMigrationStore::default()
        );
    }
}

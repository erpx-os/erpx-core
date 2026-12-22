use super::graph_revision_postgres::PgGraphRevisionStore;
use super::graph_run_postgres::{GraphRun, GraphRunScope, PgGraphRunStore};
use crate::domain::default_workflow::MAX_VERSION;
use crate::domain::graph_branch::{BranchError, BranchPlan};
use crate::domain::graph_condition::{ConditionFieldPolicy, ConditionLimits, ConditionRecord};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

const BRANCH_BY_KEY: &str = "SELECT company_id,product,workflow,run_key,branch_key,node_id,graph_version,plan,winning_branch,winning_target,winning_priority,winning_fallback,base_revision,lease_fence,created_at,updated_at \
 FROM workflow_graph_branches WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND branch_key=$5";
const BRANCH_BY_KEY_FOR_UPDATE: &str = "SELECT company_id,product,workflow,run_key,branch_key,node_id,graph_version,plan,winning_branch,winning_target,winning_priority,winning_fallback,base_revision,lease_fence,created_at,updated_at \
 FROM workflow_graph_branches WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND branch_key=$5 FOR UPDATE";
const LOCK_RUN: &str = "SELECT lease_token,lease_fence,lease_until,cursor_seq \
 FROM workflow_graph_runs WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 FOR UPDATE";
const BRANCH_BY_NODE_REVISION: &str = "SELECT company_id,product,workflow,run_key,branch_key,node_id,graph_version,plan,winning_branch,winning_target,winning_priority,winning_fallback,base_revision,lease_fence,created_at,updated_at \
 FROM workflow_graph_branches WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND node_id=$5 AND base_revision=$6 \
 ORDER BY created_at,branch_key LIMIT 1";
const INSERT_BRANCH: &str = "INSERT INTO workflow_graph_branches(company_id,product,workflow,run_key,branch_key,node_id,graph_version,plan,winning_branch,winning_target,winning_priority,winning_fallback,base_revision,lease_fence,created_at,updated_at) \
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16) \
 ON CONFLICT(company_id,product,workflow,run_key,branch_key) DO NOTHING";

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_BRANCH_INVALID",
        "A scoped graph branch with a valid plan, current node, revision, and time is required.",
    )
}

fn run_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_BRANCH_RUN_NOT_FOUND",
        "The graph run does not exist in this scope.",
    )
}

fn lease_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_BRANCH_LEASE_STALE",
        "The caller does not hold the current graph run lease.",
    )
}

fn revision_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_BRANCH_REVISION_CONFLICT",
        "The graph run changed; reload it and retry the branch decision.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_BRANCH_CONFLICT",
        "A different branch decision already exists for this branch key.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_BRANCH_SOURCE_INVALID",
        "The stored graph branch is invalid.",
    )
}

fn branch_failure(error: &BranchError) -> BusinessError {
    match error {
        BranchError::Invalid => invalid(),
        BranchError::GuardDenied { .. } => BusinessError::invalid(
            "GRAPH_BRANCH_GUARD_DENIED",
            "A branch guard could not be evaluated for this record.",
        ),
        BranchError::Tie { .. } => BusinessError::invalid(
            "GRAPH_BRANCH_TIE",
            "More than one branch matches at the winning priority.",
        ),
        BranchError::NoMatch => {
            BusinessError::invalid("GRAPH_BRANCH_NO_MATCH", "No branch matches this record.")
        }
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn valid_node(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 128
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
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

fn valid_version(version: i64) -> bool {
    (1..=MAX_VERSION).contains(&version)
}

fn valid_count(count: i64) -> bool {
    (0..=MAX_VERSION).contains(&count)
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

fn require_transaction(connection: &PgConnection) -> Result<(), Error> {
    if connection.is_in_transaction() {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "GRAPH_BRANCH_TRANSACTION_REQUIRED",
            "A caller transaction is required.",
        )
        .into())
    }
}

fn plan_value(plan: &BranchPlan) -> Result<Value, BusinessError> {
    serde_json::from_str(&plan.encode()?).map_err(|_| invalid())
}

fn winning_coherent(
    plan: &BranchPlan,
    winning_branch: &str,
    winning_target: &str,
    winning_priority: i32,
    winning_fallback: bool,
) -> bool {
    let Some(branch) = plan.branches().iter().find(|b| b.id() == winning_branch) else {
        return false;
    };
    branch.target() == winning_target
        && branch.priority() == winning_priority
        && branch.is_fallback() == winning_fallback
        && winning_fallback == branch.guard().is_none()
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphBranchScope {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
}

impl GraphBranchScope {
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

    fn run_scope(&self) -> GraphRunScope {
        GraphRunScope {
            company: self.company.clone(),
            product: self.product.clone(),
            workflow: self.workflow.clone(),
            run_key: self.run_key.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphBranch {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub branch_key: String,
    pub node_id: String,
    pub graph_version: i64,
    pub plan: BranchPlan,
    pub winning_branch: String,
    pub winning_target: String,
    pub winning_priority: i32,
    pub winning_fallback: bool,
    pub base_revision: i64,
    pub lease_fence: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

impl GraphBranch {
    pub fn scope(&self) -> GraphBranchScope {
        GraphBranchScope {
            company: self.company.clone(),
            product: self.product.clone(),
            workflow: self.workflow.clone(),
            run_key: self.run_key.clone(),
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.scope().validate().is_err()
            || !valid_id(&self.branch_key)
            || !valid_node(&self.node_id)
            || !valid_version(self.graph_version)
            || !valid_id(&self.winning_branch)
            || !valid_node(&self.winning_target)
            || !valid_count(self.base_revision)
            || self.lease_fence < 1
            || self.lease_fence > MAX_VERSION
            || self.created_at <= 0
            || self.updated_at != self.created_at
            || self.plan.encode().is_err()
            || !winning_coherent(
                &self.plan,
                &self.winning_branch,
                &self.winning_target,
                self.winning_priority,
                self.winning_fallback,
            )
        {
            return Err(invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphBranchDecision {
    Decided,
    Replayed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgGraphBranchStore;

impl PgGraphBranchStore {
    pub const fn new() -> Self {
        Self
    }
}

struct LockedRun {
    lease_token: Option<String>,
    lease_fence: i64,
    lease_until: Option<i64>,
    cursor_seq: i64,
}

fn same_decision(existing: &GraphBranch, node_id: &str, plan: &BranchPlan) -> bool {
    existing.node_id == node_id && existing.plan == *plan
}

fn require_owner(run: &LockedRun, owner_token: &str, now: i64) -> Result<(), Error> {
    let held = run.lease_until.is_some_and(|until| until > now);
    if held && run.lease_token.as_deref() == Some(hash_token(owner_token).as_str()) {
        Ok(())
    } else {
        Err(lease_stale().into())
    }
}

#[allow(clippy::too_many_arguments)]
fn replayable(
    existing: &GraphBranch,
    node_id: &str,
    plan: &BranchPlan,
    effective_version: i64,
    locked: &LockedRun,
    owner_token: &str,
    expected_revision: u64,
    db_now: i64,
) -> Result<(), Error> {
    require_owner(locked, owner_token, db_now)?;
    if existing.graph_version != effective_version
        || u64::try_from(existing.base_revision).ok() != Some(expected_revision)
    {
        return Err(revision_conflict().into());
    }
    if !same_decision(existing, node_id, plan) {
        return Err(conflict().into());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn branch_from_stored(
    scope: &GraphBranchScope,
    stored_company: &str,
    stored_product: &str,
    stored_workflow: &str,
    stored_run_key: &str,
    branch_key: &str,
    node_id: &str,
    graph_version: i64,
    plan_json: &Value,
    winning_branch: &str,
    winning_target: &str,
    winning_priority: i64,
    winning_fallback: bool,
    base_revision: i64,
    lease_fence: i64,
    created_at: i64,
    updated_at: i64,
) -> Result<GraphBranch, Error> {
    if stored_company != scope.company.as_str()
        || stored_product != scope.product
        || stored_workflow != scope.workflow
        || stored_run_key != scope.run_key
    {
        return Err(source_invalid().into());
    }
    let plan = BranchPlan::parse(&plan_json.to_string()).map_err(|_| source_invalid())?;
    let priority = i32::try_from(winning_priority).map_err(|_| source_invalid())?;
    let branch = GraphBranch {
        company: scope.company.clone(),
        product: scope.product.clone(),
        workflow: scope.workflow.clone(),
        run_key: scope.run_key.clone(),
        branch_key: branch_key.to_owned(),
        node_id: node_id.to_owned(),
        graph_version,
        plan,
        winning_branch: winning_branch.to_owned(),
        winning_target: winning_target.to_owned(),
        winning_priority: priority,
        winning_fallback,
        base_revision,
        lease_fence,
        created_at,
        updated_at,
    };
    branch.validate().map_err(|_| source_invalid())?;
    Ok(branch)
}

fn branch_from_row(scope: &GraphBranchScope, row: &PgRow) -> Result<GraphBranch, Error> {
    let stored_company: String = row.try_get("company_id")?;
    let stored_product: String = row.try_get("product")?;
    let stored_workflow: String = row.try_get("workflow")?;
    let stored_run_key: String = row.try_get("run_key")?;
    let branch_key: String = row.try_get("branch_key")?;
    let node_id: String = row.try_get("node_id")?;
    let graph_version: i64 = row.try_get("graph_version")?;
    let plan_json: Value = row.try_get("plan")?;
    let winning_branch: String = row.try_get("winning_branch")?;
    let winning_target: String = row.try_get("winning_target")?;
    let winning_priority: i64 = row.try_get("winning_priority")?;
    let winning_fallback: bool = row.try_get("winning_fallback")?;
    let base_revision: i64 = row.try_get("base_revision")?;
    let lease_fence: i64 = row.try_get("lease_fence")?;
    let created_at: i64 = row.try_get("created_at")?;
    let updated_at: i64 = row.try_get("updated_at")?;
    branch_from_stored(
        scope,
        &stored_company,
        &stored_product,
        &stored_workflow,
        &stored_run_key,
        &branch_key,
        &node_id,
        graph_version,
        &plan_json,
        &winning_branch,
        &winning_target,
        winning_priority,
        winning_fallback,
        base_revision,
        lease_fence,
        created_at,
        updated_at,
    )
}

async fn fetch_branch(
    connection: &mut PgConnection,
    scope: &GraphBranchScope,
    branch_key: &str,
    lock: bool,
) -> Result<Option<GraphBranch>, Error> {
    let query = if lock {
        BRANCH_BY_KEY_FOR_UPDATE
    } else {
        BRANCH_BY_KEY
    };
    let row = sqlx::query(query)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(branch_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    branch_from_row(scope, &row).map(Some)
}

async fn fetch_branch_by_node_revision(
    connection: &mut PgConnection,
    scope: &GraphBranchScope,
    node_id: &str,
    base_revision: i64,
) -> Result<Option<GraphBranch>, Error> {
    let row = sqlx::query(BRANCH_BY_NODE_REVISION)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(node_id)
        .bind(base_revision)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    branch_from_row(scope, &row).map(Some)
}

async fn fetch_run(
    connection: &mut PgConnection,
    scope: &GraphBranchScope,
) -> Result<Option<GraphRun>, Error> {
    match PgGraphRunStore::new()
        .load(connection, &scope.run_scope())
        .await
    {
        Ok(run) => Ok(run),
        Err(Error::Business(error))
            if error.code == "GRAPH_RUN_SOURCE_INVALID"
                || error.code == "GRAPH_RUN_STALE_VERSION" =>
        {
            Err(source_invalid().into())
        }
        Err(error) => Err(error),
    }
}

async fn lock_run(
    connection: &mut PgConnection,
    scope: &GraphBranchScope,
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
    Ok(LockedRun {
        lease_token: row.try_get("lease_token")?,
        lease_fence: row.try_get("lease_fence")?,
        lease_until: row.try_get("lease_until")?,
        cursor_seq: row.try_get("cursor_seq")?,
    })
}

fn pinned_coherent(run: &GraphRun, locked: &LockedRun, scope: &GraphBranchScope) -> bool {
    let checkpoint = &run.checkpoint;
    checkpoint.scope().tenant_id() == scope.company.as_str()
        && checkpoint.scope().run_id() == scope.run_key
        && checkpoint.pin().graph_id() == scope.workflow
        && u64::try_from(run.version).ok() == Some(checkpoint.pin().graph_revision())
        && u64::try_from(locked.lease_fence).ok() == Some(checkpoint.lease_generation())
}

async fn fetch_locked(
    connection: &mut PgConnection,
    scope: &GraphBranchScope,
) -> Result<(GraphRun, LockedRun), Error> {
    let locked = lock_run(connection, scope).await?;
    let Some(run) = fetch_run(connection, scope).await? else {
        return Err(source_invalid().into());
    };
    if run.lease_fence != locked.lease_fence
        || run.cursor_seq != locked.cursor_seq
        || run.lease_until != locked.lease_until
        || !pinned_coherent(&run, &locked, scope)
    {
        return Err(source_invalid().into());
    }
    Ok((run, locked))
}

impl PgGraphBranchStore {
    #[allow(clippy::too_many_arguments)]
    pub async fn decide(
        &self,
        connection: &mut PgConnection,
        scope: &GraphBranchScope,
        owner_token: &str,
        branch_key: &str,
        node_id: &str,
        plan: &BranchPlan,
        record: &ConditionRecord,
        policy: &ConditionFieldPolicy,
        limits: &ConditionLimits,
        expected_revision: u64,
        now: i64,
    ) -> Result<(GraphBranch, GraphBranchDecision), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token)
            || !valid_id(branch_key)
            || !valid_node(node_id)
            || now <= 0
            || expected_revision > MAX_VERSION as u64
        {
            return Err(invalid().into());
        }
        let stored_plan = plan_value(plan)?;
        let (run, locked) = fetch_locked(connection, scope).await?;
        let current = db_now(connection).await?;
        let terminal = terminal_status(&run.status) || run.checkpoint.is_finished();
        if terminal {
            return Err(lease_stale().into());
        }
        require_owner(&locked, owner_token, current)?;
        let expected_base = i64::try_from(expected_revision).map_err(|_| invalid())?;
        if let Some(existing) = fetch_branch(connection, scope, branch_key, true).await? {
            replayable(
                &existing,
                node_id,
                plan,
                run.version,
                &locked,
                owner_token,
                expected_revision,
                current,
            )?;
            return Ok((existing, GraphBranchDecision::Replayed));
        }
        if let Some(existing) =
            fetch_branch_by_node_revision(connection, scope, node_id, expected_base).await?
        {
            replayable(
                &existing,
                node_id,
                plan,
                run.version,
                &locked,
                owner_token,
                expected_revision,
                current,
            )?;
            return Ok((existing, GraphBranchDecision::Replayed));
        }
        let checkpoint = &run.checkpoint;
        if checkpoint.revision() != expected_revision {
            return Err(revision_conflict().into());
        }
        if checkpoint.current_node() != Some(node_id) {
            return Err(invalid().into());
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
        let targets_known = plan
            .branches()
            .iter()
            .all(|branch| revision.document.node(branch.target()).is_some());
        if revision.document.node(node_id).is_none() || !targets_known {
            return Err(invalid().into());
        }
        let choice = plan
            .select(record, policy, limits)
            .map_err(|error| branch_failure(&error))?;
        let branch = GraphBranch {
            company: scope.company.clone(),
            product: scope.product.clone(),
            workflow: scope.workflow.clone(),
            run_key: scope.run_key.clone(),
            branch_key: branch_key.to_owned(),
            node_id: node_id.to_owned(),
            graph_version: run.version,
            plan: plan.clone(),
            winning_branch: choice.branch().to_owned(),
            winning_target: choice.target().to_owned(),
            winning_priority: choice.priority(),
            winning_fallback: choice.is_fallback(),
            base_revision: i64::try_from(checkpoint.revision()).map_err(|_| invalid())?,
            lease_fence: run.lease_fence,
            created_at: now,
            updated_at: now,
        };
        branch.validate()?;
        let result = sqlx::query(INSERT_BRANCH)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .bind(branch_key)
            .bind(node_id)
            .bind(run.version)
            .bind(&stored_plan)
            .bind(choice.branch())
            .bind(choice.target())
            .bind(i64::from(choice.priority()))
            .bind(choice.is_fallback())
            .bind(branch.base_revision)
            .bind(run.lease_fence)
            .bind(now)
            .bind(now)
            .execute(&mut *connection)
            .await?;
        if result.rows_affected() == 1 {
            return Ok((branch, GraphBranchDecision::Decided));
        }
        let Some(existing) = fetch_branch(connection, scope, branch_key, true).await? else {
            return Err(source_invalid().into());
        };
        replayable(
            &existing,
            node_id,
            plan,
            run.version,
            &locked,
            owner_token,
            expected_revision,
            current,
        )?;
        Ok((existing, GraphBranchDecision::Replayed))
    }

    pub async fn load(
        &self,
        connection: &mut PgConnection,
        scope: &GraphBranchScope,
        branch_key: &str,
    ) -> Result<Option<GraphBranch>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_id(branch_key) {
            return Err(invalid().into());
        }
        fetch_branch(connection, scope, branch_key, false).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_branch::Branch;
    use crate::domain::graph_checkpoint::{CheckpointScope, CheckpointState};
    use crate::domain::graph_condition::{
        ComparisonOperator, ConditionValue, GraphCondition, GraphConditionError,
    };
    use crate::domain::graph_document::GraphDocument;

    fn scope() -> GraphBranchScope {
        GraphBranchScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
        }
    }

    fn amt_ge(value: i64) -> GraphCondition {
        GraphCondition::Comparison {
            field: "amt".into(),
            operator: ComparisonOperator::GreaterThanOrEqual,
            value: ConditionValue::Integer(value),
        }
    }

    fn plan() -> BranchPlan {
        BranchPlan::new(vec![
            Branch::guarded("b-late", "t-late", 20, amt_ge(40)).unwrap(),
            Branch::fallback("b-fb", "t-fb", 0).unwrap(),
            Branch::guarded("b-early", "t-early", 10, amt_ge(40)).unwrap(),
        ])
        .unwrap()
    }

    fn decided() -> GraphBranch {
        GraphBranch {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
            branch_key: "branch-1".into(),
            node_id: "c".into(),
            graph_version: 1,
            plan: plan(),
            winning_branch: "b-early".into(),
            winning_target: "t-early".into(),
            winning_priority: 10,
            winning_fallback: false,
            base_revision: 2,
            lease_fence: 1,
            created_at: 100,
            updated_at: 100,
        }
    }

    fn stored(branch: &GraphBranch, priority: i64) -> Result<GraphBranch, Error> {
        branch_from_stored(
            &scope(),
            branch.company.as_str(),
            &branch.product,
            &branch.workflow,
            &branch.run_key,
            &branch.branch_key,
            &branch.node_id,
            branch.graph_version,
            &plan_value(&branch.plan).unwrap(),
            &branch.winning_branch,
            &branch.winning_target,
            priority,
            branch.winning_fallback,
            branch.base_revision,
            branch.lease_fence,
            branch.created_at,
            branch.updated_at,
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
    fn scope_and_token_validation() {
        assert_eq!(scope().validate(), Ok(()));
        let bad = GraphBranchScope {
            product: String::new(),
            ..scope()
        };
        assert_eq!(bad.validate().unwrap_err().code, "GRAPH_BRANCH_INVALID");
        assert!(valid_token("owner-1-token-0001"));
        assert!(!valid_token("short"));
        assert!(!valid_token(&"x".repeat(201)));
        assert!(valid_node("c-1"));
        assert!(!valid_node("has space"));
        assert_eq!(hash_token("owner-1-token-0001").len(), 64);
        assert_ne!(
            hash_token("owner-1-token-0001"),
            hash_token("owner-2-token-0002")
        );
    }

    #[test]
    fn stored_branch_round_trips_without_reevaluation() {
        let branch = decided();
        assert_eq!(branch.validate(), Ok(()));
        let restored = stored(&branch, 10).unwrap();
        assert_eq!(restored, branch);
        assert_eq!(restored.winning_branch, "b-early");
        assert_eq!(restored.winning_target, "t-early");
        assert_eq!(restored.winning_priority, 10);
        assert!(!restored.winning_fallback);
        let reordered = BranchPlan::new(vec![
            Branch::guarded("b-early", "t-early", 10, amt_ge(40)).unwrap(),
            Branch::fallback("b-fb", "t-fb", 0).unwrap(),
            Branch::guarded("b-late", "t-late", 20, amt_ge(40)).unwrap(),
        ])
        .unwrap();
        assert!(same_decision(&branch, "c", &reordered));
        assert!(!same_decision(&branch, "other", &reordered));
    }

    #[test]
    fn stored_branch_rejects_incoherent_winner() {
        let mut wrong_target = decided();
        wrong_target.winning_target = "t-late".into();
        assert_eq!(
            code(stored(&wrong_target, 10)),
            "GRAPH_BRANCH_SOURCE_INVALID"
        );
        let mut wrong_fallback = decided();
        wrong_fallback.winning_fallback = true;
        assert_eq!(
            code(stored(&wrong_fallback, 10)),
            "GRAPH_BRANCH_SOURCE_INVALID"
        );
        let branch = decided();
        assert_eq!(code(stored(&branch, 20)), "GRAPH_BRANCH_SOURCE_INVALID");
        assert_eq!(
            code(stored(&branch, 3_000_000_000)),
            "GRAPH_BRANCH_SOURCE_INVALID"
        );
        let mut foreign = decided();
        foreign.winning_branch = "b-other".into();
        assert_eq!(code(stored(&foreign, 10)), "GRAPH_BRANCH_SOURCE_INVALID");
    }

    #[test]
    fn branch_validate_rejects_bad_fence_times_and_plan() {
        let mut branch = decided();
        branch.lease_fence = 0;
        assert_eq!(branch.validate().unwrap_err().code, "GRAPH_BRANCH_INVALID");
        let mut branch = decided();
        branch.updated_at = 101;
        assert_eq!(branch.validate().unwrap_err().code, "GRAPH_BRANCH_INVALID");
        let mut branch = decided();
        branch.branch_key = String::new();
        assert_eq!(branch.validate().unwrap_err().code, "GRAPH_BRANCH_INVALID");
        assert!(winning_coherent(&plan(), "b-fb", "t-fb", 0, true));
        assert!(!winning_coherent(&plan(), "b-fb", "t-fb", 0, false));
        assert!(!winning_coherent(&plan(), "ghost", "t-fb", 0, true));
    }

    #[test]
    fn branch_errors_map_to_stable_codes() {
        assert_eq!(
            branch_failure(&BranchError::Invalid).code,
            "GRAPH_BRANCH_INVALID"
        );
        assert_eq!(
            branch_failure(&BranchError::GuardDenied {
                branch: "b-1".into(),
                source: GraphConditionError::FieldDenied("secret".into()),
            })
            .code,
            "GRAPH_BRANCH_GUARD_DENIED"
        );
        assert_eq!(
            branch_failure(&BranchError::Tie {
                priority: 10,
                branches: vec!["b-a".into(), "b-b".into()],
            })
            .code,
            "GRAPH_BRANCH_TIE"
        );
        assert_eq!(
            branch_failure(&BranchError::NoMatch).code,
            "GRAPH_BRANCH_NO_MATCH"
        );
        let value = plan_value(&plan()).unwrap();
        assert_eq!(BranchPlan::parse(&value.to_string()).unwrap(), plan());
    }

    fn locked() -> LockedRun {
        LockedRun {
            lease_token: Some(hash_token("owner-1-token-0001")),
            lease_fence: 1,
            lease_until: Some(200),
            cursor_seq: 2,
        }
    }

    fn other_plan() -> BranchPlan {
        BranchPlan::new(vec![
            Branch::guarded("b-early", "t-early", 99, amt_ge(40)).unwrap(),
            Branch::fallback("b-fb", "t-fb", 0).unwrap(),
        ])
        .unwrap()
    }

    #[test]
    fn replay_requires_current_authority_and_effective_revision() {
        let branch = decided();
        assert!(
            replayable(&branch, "c", &plan(), 1, &locked(), "owner-1-token-0001", 2, 100)
                .is_ok()
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &locked(),
                "owner-2-token-0002",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &locked(),
                "owner-1-token-0001",
                2,
                200
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &other_plan(),
                1,
                &locked(),
                "owner-1-token-0001",
                2,
                100
            )),
            "GRAPH_BRANCH_CONFLICT"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "other",
                &plan(),
                1,
                &locked(),
                "owner-1-token-0001",
                2,
                100
            )),
            "GRAPH_BRANCH_CONFLICT"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &locked(),
                "owner-1-token-0001",
                3,
                100
            )),
            "GRAPH_BRANCH_REVISION_CONFLICT"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                2,
                &locked(),
                "owner-1-token-0001",
                2,
                100
            )),
            "GRAPH_BRANCH_REVISION_CONFLICT"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &locked(),
                "owner-2-token-0002",
                3,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &other_plan(),
                1,
                &locked(),
                "owner-2-token-0002",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
    }

    const PIN_DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"c\",\"kind\":\"condition\",\"config\":{\"conditionId\":\"route-1\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"c\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"c\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"c\",\"to\":\"e\",\"kind\":\"next\"}]}";

    fn pinned_run(version: i64, tenant: &str, graph: &str, revision: u64) -> GraphRun {
        let checkpoint = CheckpointState::for_document(
            CheckpointScope::new(tenant, "run-key-1").unwrap(),
            graph,
            revision,
            &GraphDocument::parse(PIN_DOC).unwrap(),
            "s",
        )
        .unwrap();
        GraphRun {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
            start_node: "s".into(),
            version,
            status: "running".into(),
            cursor_node: Some("s".into()),
            cursor_seq: 0,
            lease_token: None,
            lease_fence: 0,
            lease_until: Some(200),
            created_at: 1,
            updated_at: 1,
            checkpoint,
        }
    }

    #[test]
    fn pinned_coherent_rejects_cross_tenant_and_stale_pin() {
        let scope = scope();
        let held = LockedRun {
            lease_token: Some(hash_token("owner-1-token-0001")),
            lease_fence: 0,
            lease_until: Some(200),
            cursor_seq: 0,
        };
        assert!(pinned_coherent(
            &pinned_run(2, "company-1", "approve", 2),
            &held,
            &scope
        ));
        assert!(!pinned_coherent(
            &pinned_run(1, "company-1", "approve", 2),
            &held,
            &scope
        ));
        assert!(!pinned_coherent(
            &pinned_run(2, "company-2", "approve", 2),
            &held,
            &scope
        ));
        assert!(!pinned_coherent(
            &pinned_run(2, "company-1", "other", 2),
            &held,
            &scope
        ));
        let fenced = LockedRun {
            lease_token: Some(hash_token("owner-1-token-0001")),
            lease_fence: 1,
            lease_until: Some(200),
            cursor_seq: 0,
        };
        assert!(!pinned_coherent(
            &pinned_run(2, "company-1", "approve", 2),
            &fenced,
            &scope
        ));
    }

    #[test]
    fn migrated_replay_rejects_stale_version_and_former_owner() {
        let branch = decided();
        let transferred = LockedRun {
            lease_token: Some(hash_token("owner-2-token-0002")),
            lease_fence: 2,
            lease_until: Some(200),
            cursor_seq: 2,
        };
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                2,
                &transferred,
                "owner-2-token-0002",
                2,
                100
            )),
            "GRAPH_BRANCH_REVISION_CONFLICT"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                2,
                &transferred,
                "owner-1-token-0001",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &other_plan(),
                2,
                &transferred,
                "owner-1-token-0001",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        let foreign = branch_from_stored(
            &scope(),
            "company-2",
            &branch.product,
            &branch.workflow,
            &branch.run_key,
            &branch.branch_key,
            &branch.node_id,
            branch.graph_version,
            &plan_value(&branch.plan).unwrap(),
            &branch.winning_branch,
            &branch.winning_target,
            10,
            branch.winning_fallback,
            branch.base_revision,
            branch.lease_fence,
            branch.created_at,
            branch.updated_at,
        );
        assert_eq!(code(foreign), "GRAPH_BRANCH_SOURCE_INVALID");
        let foreign_run = branch_from_stored(
            &scope(),
            branch.company.as_str(),
            &branch.product,
            &branch.workflow,
            "run-key-2",
            &branch.branch_key,
            &branch.node_id,
            branch.graph_version,
            &plan_value(&branch.plan).unwrap(),
            &branch.winning_branch,
            &branch.winning_target,
            10,
            branch.winning_fallback,
            branch.base_revision,
            branch.lease_fence,
            branch.created_at,
            branch.updated_at,
        );
        assert_eq!(code(foreign_run), "GRAPH_BRANCH_SOURCE_INVALID");
    }

    #[test]
    fn terminal_replay_requires_live_owner() {
        let branch = decided();
        let cleared = LockedRun {
            lease_token: None,
            lease_fence: 1,
            lease_until: None,
            cursor_seq: 2,
        };
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &cleared,
                "owner-1-token-0001",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &cleared,
                "owner-2-token-0002",
                3,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        let retained = LockedRun {
            lease_token: Some(hash_token("owner-1-token-0001")),
            lease_fence: 1,
            lease_until: None,
            cursor_seq: 2,
        };
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &retained,
                "owner-1-token-0001",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &retained,
                "owner-2-token-0002",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &retained,
                "owner-2-token-0002",
                3,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &other_plan(),
                1,
                &retained,
                "owner-2-token-0002",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        let fenced = LockedRun {
            lease_token: Some(hash_token("owner-1-token-0001")),
            lease_fence: 2,
            lease_until: None,
            cursor_seq: 2,
        };
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &fenced,
                "owner-1-token-0001",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &retained,
                "owner-1-token-0001",
                3,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &other_plan(),
                1,
                &retained,
                "owner-1-token-0001",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        let transferred = LockedRun {
            lease_token: Some(hash_token("owner-2-token-0002")),
            lease_fence: 2,
            lease_until: Some(200),
            cursor_seq: 2,
        };
        assert!(
            replayable(
                &branch,
                "c",
                &plan(),
                1,
                &transferred,
                "owner-2-token-0002",
                2,
                100
            )
            .is_ok()
        );
        assert_eq!(
            code(replayable(
                &branch,
                "c",
                &plan(),
                1,
                &transferred,
                "owner-1-token-0001",
                2,
                100
            )),
            "GRAPH_BRANCH_LEASE_STALE"
        );
    }
}

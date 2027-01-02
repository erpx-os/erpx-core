use super::graph_run_postgres::{GraphRun, GraphRunScope, PgGraphRunStore};
use crate::domain::default_workflow::MAX_VERSION;
use crate::domain::graph_checkpoint::{CheckpointState, CheckpointStatus};
use crate::domain::graph_loop::{
    LoopOperation, LoopState, LoopStatus, MAX_ID_CHARS, MAX_ITERATIONS,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const LOCK_RUN: &str = "SELECT version,lease_token,lease_fence,lease_until,cursor_seq,updated_at \
 FROM workflow_graph_runs WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 FOR UPDATE";
const UPDATE_RUN: &str = "UPDATE workflow_graph_runs SET status=$5,cursor_node=$6,cursor_seq=$7,output=$8,lease_token=$9,lease_fence=$10,lease_until=$11,updated_at=$12 \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND version=$13 AND lease_fence=$14 AND cursor_seq=$15 AND updated_at<=$12 AND status NOT IN ('completed','failed','cancelled') AND lease_token IS NOT DISTINCT FROM $16 \
 AND NOT EXISTS (SELECT 1 FROM workflow_graph_migrations m WHERE m.company_id=$1 AND m.product=$2 AND m.workflow=$3 AND m.run_key=$4 AND m.from_version=$17)";

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_LOOP_INVALID",
        "A scoped graph loop with a valid owner, loop, key, limit, and time is required.",
    )
}

fn run_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_LOOP_RUN_NOT_FOUND",
        "The graph run does not exist in this scope.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_LOOP_TERMINATED",
        "The graph run has already finished.",
    )
}

fn lease_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_LOOP_LEASE_STALE",
        "The caller does not hold the current graph run lease.",
    )
}

fn revision_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_LOOP_REVISION_CONFLICT",
        "The graph run changed; reload it and retry the loop transition.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_LOOP_SOURCE_INVALID",
        "The stored graph run is invalid.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn valid_loop_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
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
            "GRAPH_LOOP_TRANSACTION_REQUIRED",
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

fn encode(state: &CheckpointState) -> Result<Value, BusinessError> {
    serde_json::from_str(&state.encode()?).map_err(|_| invalid())
}

fn holding(checkpoint: &CheckpointState) -> Result<CheckpointState, BusinessError> {
    if checkpoint.status() == CheckpointStatus::Running {
        return Ok(checkpoint.clone());
    }
    checkpoint.acquire_lease(checkpoint.revision(), checkpoint.scope())
}

fn is_terminal(run: &GraphRun) -> bool {
    run.checkpoint.is_finished()
        || matches!(run.status.as_str(), "completed" | "failed" | "cancelled")
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphLoopScope {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
}

impl GraphLoopScope {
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
pub struct GraphLoop {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub loop_id: String,
    pub iteration: u32,
    pub limit: u32,
    pub revision: u64,
    pub status: LoopStatus,
    pub last_key: Option<String>,
    pub last_operation: Option<LoopOperation>,
    pub run_revision: u64,
    pub cursor_node: Option<String>,
    pub lease_fence: i64,
    pub run_status: String,
    pub updated_at: i64,
}

impl GraphLoop {
    pub fn scope(&self) -> GraphLoopScope {
        GraphLoopScope {
            company: self.company.clone(),
            product: self.product.clone(),
            workflow: self.workflow.clone(),
            run_key: self.run_key.clone(),
        }
    }

    pub fn remaining(&self) -> u32 {
        self.limit.saturating_sub(self.iteration)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let paired = match (self.last_key.as_deref(), self.last_operation, self.status) {
            (None, None, _) => true,
            (
                Some(key),
                Some(LoopOperation::Advance),
                LoopStatus::Active | LoopStatus::Exhausted,
            ) => valid_loop_id(key),
            (Some(key), Some(LoopOperation::Complete), LoopStatus::Completed) => valid_loop_id(key),
            _ => false,
        };
        let run_revision_ok = seq_of(self.run_revision).is_ok();
        let coherent = paired
            && self.scope().validate().is_ok()
            && valid_loop_id(&self.loop_id)
            && (1..=MAX_ITERATIONS).contains(&self.limit)
            && self.iteration <= self.limit
            && run_revision_ok
            && (0..=MAX_VERSION).contains(&self.lease_fence)
            && matches!(
                self.run_status.as_str(),
                "pending" | "running" | "paused" | "completed" | "failed" | "cancelled"
            )
            && self.updated_at > 0;
        if coherent { Ok(()) } else { Err(invalid()) }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphLoopAdvance {
    Advanced,
    Replayed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphLoopComplete {
    Completed,
    Replayed,
}

struct LockedRun {
    version: i64,
    lease_token: Option<String>,
    lease_fence: i64,
    lease_until: Option<i64>,
    cursor_seq: i64,
}

fn snapshot(run: &GraphRun, entry: &LoopState) -> Result<GraphLoop, Error> {
    let entry = entry.resume()?;
    let restored = GraphLoop {
        company: run.company.clone(),
        product: run.product.clone(),
        workflow: run.workflow.clone(),
        run_key: run.run_key.clone(),
        loop_id: entry.loop_id().to_owned(),
        iteration: entry.iteration(),
        limit: entry.limit(),
        revision: entry.revision(),
        status: entry.status(),
        last_key: entry.last_key().map(str::to_owned),
        last_operation: entry.last_operation(),
        run_revision: run.checkpoint.revision(),
        cursor_node: run.checkpoint.current_node().map(str::to_owned),
        lease_fence: run.lease_fence,
        run_status: run.status.clone(),
        updated_at: run.updated_at,
    };
    if restored.validate().is_err() {
        return Err(source_invalid().into());
    }
    Ok(restored)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LoopDisposition {
    Replay,
    Conflict,
    Terminated,
    New,
}

fn loop_disposition(
    entry: &LoopState,
    operation: LoopOperation,
    key: &str,
    expected_revision: u64,
    run_revision: u64,
) -> Result<LoopDisposition, BusinessError> {
    let entry = entry.resume()?;
    if entry.last_key() == Some(key) {
        return Ok(if entry.last_operation() == Some(operation) {
            LoopDisposition::Replay
        } else {
            LoopDisposition::Conflict
        });
    }
    if expected_revision != run_revision {
        return Ok(LoopDisposition::Conflict);
    }
    if entry.status() != LoopStatus::Active {
        return Ok(LoopDisposition::Terminated);
    }
    Ok(LoopDisposition::New)
}

fn terminal_disposition(
    replay: bool,
    expected_revision: u64,
    run_revision: u64,
) -> LoopDisposition {
    if expected_revision != run_revision {
        LoopDisposition::Conflict
    } else if replay {
        LoopDisposition::Replay
    } else {
        LoopDisposition::Terminated
    }
}

async fn fetch_run(
    connection: &mut PgConnection,
    scope: &GraphLoopScope,
) -> Result<Option<GraphRun>, Error> {
    match PgGraphRunStore::new()
        .load(connection, &scope.run_scope())
        .await
    {
        Ok(run) => Ok(run),
        Err(Error::Business(error)) if error.code == "GRAPH_RUN_SOURCE_INVALID" => {
            Err(source_invalid().into())
        }
        Err(error) => Err(error),
    }
}

async fn lock_run(
    connection: &mut PgConnection,
    scope: &GraphLoopScope,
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
        version: row.try_get("version")?,
        lease_token: row.try_get("lease_token")?,
        lease_fence: row.try_get("lease_fence")?,
        lease_until: row.try_get("lease_until")?,
        cursor_seq: row.try_get("cursor_seq")?,
    })
}

async fn fetch_locked(
    connection: &mut PgConnection,
    scope: &GraphLoopScope,
) -> Result<(GraphRun, LockedRun), Error> {
    let locked = lock_run(connection, scope).await?;
    let Some(run) = fetch_run(connection, scope).await? else {
        return Err(source_invalid().into());
    };
    if run.lease_fence != locked.lease_fence
        || run.cursor_seq != locked.cursor_seq
        || run.lease_until != locked.lease_until
    {
        return Err(source_invalid().into());
    }
    Ok((run, locked))
}

fn require_owner(locked: &LockedRun, owner_token: &str, db_now: i64) -> Result<(), Error> {
    let held = locked.lease_until.is_some_and(|until| until > db_now);
    if locked.lease_token.as_deref() == Some(hash_token(owner_token).as_str()) && held {
        Ok(())
    } else {
        Err(lease_stale().into())
    }
}

async fn persist(
    connection: &mut PgConnection,
    scope: &GraphLoopScope,
    locked: &LockedRun,
    owner_token: &str,
    state: &CheckpointState,
    now: i64,
) -> Result<(), Error> {
    let output = encode(state)?;
    let fence = seq_of(state.lease_generation())?;
    let seq = seq_of(state.revision())?;
    let pin = seq_of(state.pin().graph_revision())?;
    let hashed = hash_token(owner_token);
    let result = sqlx::query(UPDATE_RUN)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind("running")
        .bind(state.current_node())
        .bind(seq)
        .bind(&output)
        .bind(Some(hashed.as_str()))
        .bind(fence)
        .bind(locked.lease_until)
        .bind(now)
        .bind(locked.version)
        .bind(locked.lease_fence)
        .bind(locked.cursor_seq)
        .bind(locked.lease_token.as_deref())
        .bind(pin)
        .execute(&mut *connection)
        .await?;
    if result.rows_affected() == 1 {
        Ok(())
    } else {
        Err(revision_conflict().into())
    }
}

fn finish_run(run: &mut GraphRun, state: CheckpointState, now: i64) -> Result<(), Error> {
    let fence = seq_of(state.lease_generation())?;
    let seq = seq_of(state.revision())?;
    run.status = "running".to_owned();
    run.cursor_node = state.current_node().map(str::to_owned);
    run.cursor_seq = seq;
    run.lease_fence = fence;
    run.updated_at = now;
    run.checkpoint = state;
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgGraphLoopStore;

pub struct AddLoopArgs<'a> {
    pub scope: &'a GraphLoopScope,
    pub owner_token: &'a str,
    pub expected_revision: u64,
    pub loop_id: &'a str,
    pub limit: u32,
    pub now: i64,
}

pub struct AdvanceLoopArgs<'a> {
    pub scope: &'a GraphLoopScope,
    pub owner_token: &'a str,
    pub expected_revision: u64,
    pub loop_id: &'a str,
    pub key: &'a str,
    pub now: i64,
}

pub struct CompleteLoopArgs<'a> {
    pub scope: &'a GraphLoopScope,
    pub owner_token: &'a str,
    pub expected_revision: u64,
    pub loop_id: &'a str,
    pub key: &'a str,
    pub now: i64,
}

struct TransitionArgs<'a> {
    scope: &'a GraphLoopScope,
    owner_token: &'a str,
    expected_revision: u64,
    loop_id: &'a str,
    key: &'a str,
    operation: LoopOperation,
    now: i64,
}

impl PgGraphLoopStore {
    pub const fn new() -> Self {
        Self
    }

    pub async fn load_loop(
        &self,
        connection: &mut PgConnection,
        scope: &GraphLoopScope,
        loop_id: &str,
    ) -> Result<Option<GraphLoop>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_loop_id(loop_id) {
            return Err(invalid().into());
        }
        let Some(run) = fetch_run(connection, scope).await? else {
            return Ok(None);
        };
        let Some(entry) = run.checkpoint.loop_state(loop_id) else {
            return Ok(None);
        };
        Ok(Some(snapshot(&run, entry)?))
    }

    pub async fn list_loops(
        &self,
        connection: &mut PgConnection,
        scope: &GraphLoopScope,
    ) -> Result<Option<Vec<GraphLoop>>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        let Some(run) = fetch_run(connection, scope).await? else {
            return Ok(None);
        };
        let mut loops = Vec::with_capacity(run.checkpoint.loops().len());
        for entry in run.checkpoint.loops() {
            loops.push(snapshot(&run, entry)?);
        }
        Ok(Some(loops))
    }

    pub async fn add_loop(
        &self,
        connection: &mut PgConnection,
        args: AddLoopArgs<'_>,
    ) -> Result<GraphLoop, Error> {
        let AddLoopArgs {
            scope,
            owner_token,
            expected_revision,
            loop_id,
            limit,
            now,
        } = args;
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token)
            || !valid_loop_id(loop_id)
            || !(1..=MAX_ITERATIONS).contains(&limit)
            || now <= 0
            || seq_of(expected_revision).is_err()
        {
            return Err(invalid().into());
        }
        let (mut run, locked) = fetch_locked(connection, scope).await?;
        if is_terminal(&run) {
            return Err(terminated().into());
        }
        require_owner(&locked, owner_token, db_now(connection).await?)?;
        if run.checkpoint.revision() != expected_revision {
            return Err(revision_conflict().into());
        }
        let running = holding(&run.checkpoint)?;
        let state = running.add_loop(
            running.revision(),
            running.scope(),
            running.lease_generation(),
            loop_id,
            limit,
        )?;
        persist(connection, scope, &locked, owner_token, &state, now).await?;
        finish_run(&mut run, state, now)?;
        let entry = run
            .checkpoint
            .loop_state(loop_id)
            .ok_or_else(source_invalid)?;
        snapshot(&run, entry)
    }

    pub async fn advance_loop(
        &self,
        connection: &mut PgConnection,
        args: AdvanceLoopArgs<'_>,
    ) -> Result<(GraphLoop, GraphLoopAdvance), Error> {
        let AdvanceLoopArgs {
            scope,
            owner_token,
            expected_revision,
            loop_id,
            key,
            now,
        } = args;
        let (restored, replayed) = self
            .transition(
                connection,
                TransitionArgs {
                    scope,
                    owner_token,
                    expected_revision,
                    loop_id,
                    key,
                    operation: LoopOperation::Advance,
                    now,
                },
            )
            .await?;
        let outcome = if replayed {
            GraphLoopAdvance::Replayed
        } else {
            GraphLoopAdvance::Advanced
        };
        Ok((restored, outcome))
    }

    pub async fn complete_loop(
        &self,
        connection: &mut PgConnection,
        args: CompleteLoopArgs<'_>,
    ) -> Result<(GraphLoop, GraphLoopComplete), Error> {
        let CompleteLoopArgs {
            scope,
            owner_token,
            expected_revision,
            loop_id,
            key,
            now,
        } = args;
        let (restored, replayed) = self
            .transition(
                connection,
                TransitionArgs {
                    scope,
                    owner_token,
                    expected_revision,
                    loop_id,
                    key,
                    operation: LoopOperation::Complete,
                    now,
                },
            )
            .await?;
        let outcome = if replayed {
            GraphLoopComplete::Replayed
        } else {
            GraphLoopComplete::Completed
        };
        Ok((restored, outcome))
    }

    async fn transition(
        &self,
        connection: &mut PgConnection,
        args: TransitionArgs<'_>,
    ) -> Result<(GraphLoop, bool), Error> {
        let TransitionArgs {
            scope,
            owner_token,
            expected_revision,
            loop_id,
            key,
            operation,
            now,
        } = args;
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_token(owner_token)
            || !valid_loop_id(loop_id)
            || !valid_loop_id(key)
            || now <= 0
            || seq_of(expected_revision).is_err()
        {
            return Err(invalid().into());
        }
        let (mut run, locked) = fetch_locked(connection, scope).await?;
        let replay = run.checkpoint.loop_state(loop_id).is_some_and(|entry| {
            entry.last_key() == Some(key) && entry.last_operation() == Some(operation)
        });
        if is_terminal(&run) {
            match terminal_disposition(replay, expected_revision, run.checkpoint.revision()) {
                LoopDisposition::Replay => {
                    let entry = run
                        .checkpoint
                        .loop_state(loop_id)
                        .ok_or_else(source_invalid)?;
                    return Ok((snapshot(&run, entry)?, true));
                }
                LoopDisposition::Conflict => return Err(revision_conflict().into()),
                LoopDisposition::Terminated | LoopDisposition::New => {
                    return Err(terminated().into());
                }
            }
        }
        require_owner(&locked, owner_token, db_now(connection).await?)?;
        if let Some(entry) = run.checkpoint.loop_state(loop_id) {
            match loop_disposition(
                entry,
                operation,
                key,
                expected_revision,
                run.checkpoint.revision(),
            )? {
                LoopDisposition::Replay => return Ok((snapshot(&run, entry)?, true)),
                LoopDisposition::Conflict => return Err(revision_conflict().into()),
                LoopDisposition::Terminated => return Err(terminated().into()),
                LoopDisposition::New => {}
            }
        }
        if run.checkpoint.revision() != expected_revision {
            return Err(revision_conflict().into());
        }
        let running = holding(&run.checkpoint)?;
        let state = match operation {
            LoopOperation::Advance => running.advance_loop(
                running.revision(),
                running.scope(),
                running.lease_generation(),
                loop_id,
                key,
            )?,
            LoopOperation::Complete => running.complete_loop(
                running.revision(),
                running.scope(),
                running.lease_generation(),
                loop_id,
                key,
            )?,
        };
        persist(connection, scope, &locked, owner_token, &state, now).await?;
        finish_run(&mut run, state, now)?;
        let entry = run
            .checkpoint
            .loop_state(loop_id)
            .ok_or_else(source_invalid)?;
        Ok((snapshot(&run, entry)?, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_checkpoint::CheckpointScope;
    use crate::domain::graph_document::{EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind};

    const OWNER: &str = "owner-1-token-0001";

    fn sample() -> GraphLoop {
        GraphLoop {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-key-1".to_owned(),
            loop_id: "loop-1".to_owned(),
            iteration: 2,
            limit: 3,
            revision: 2,
            status: LoopStatus::Active,
            last_key: Some("k2".to_owned()),
            last_operation: Some(LoopOperation::Advance),
            run_revision: 7,
            cursor_node: Some("s".to_owned()),
            lease_fence: 4,
            run_status: "running".to_owned(),
            updated_at: 200,
        }
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    fn business(error: Error) -> BusinessError {
        match error {
            Error::Business(error) => error,
            Error::Persistence(error) => panic!("expected business error, got {error:?}"),
        }
    }

    fn locked(lease_until: Option<i64>) -> LockedRun {
        LockedRun {
            version: 2,
            lease_token: Some(hash_token(OWNER)),
            lease_fence: 1,
            lease_until,
            cursor_seq: 1,
        }
    }

    fn checkpoint() -> CheckpointState {
        let node = |id: &str, kind: NodeKind| GraphNode {
            id: id.into(),
            kind,
            label: None,
            config: None,
        };
        let edge = |id: &str, from: &str, to: &str| GraphEdge {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind: EdgeKind::Next,
            label: None,
            config: None,
        };
        let document = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![edge("e1", "s", "t"), edge("e2", "t", "e")],
        )
        .unwrap();
        CheckpointState::for_document(
            CheckpointScope::new("company-1", "run-key-1").unwrap(),
            "approve",
            2,
            &document,
            "t",
        )
        .unwrap()
    }

    #[test]
    fn sample_restores_with_remaining_budget() {
        let restored = sample();
        restored.validate().unwrap();
        assert_eq!(restored.remaining(), 1);
        assert_eq!(restored.scope().run_key, "run-key-1");
    }

    #[test]
    fn validate_rejects_retry_reset_shapes() {
        let mut over_limit = sample();
        over_limit.iteration = 4;
        assert_eq!(code(over_limit.validate()), "GRAPH_LOOP_INVALID");
        let mut mismatched = sample();
        mismatched.last_operation = Some(LoopOperation::Complete);
        assert_eq!(code(mismatched.validate()), "GRAPH_LOOP_INVALID");
        let mut bad_key = sample();
        bad_key.last_key = Some("has space".to_owned());
        assert_eq!(code(bad_key.validate()), "GRAPH_LOOP_INVALID");
        let mut bad_limit = sample();
        bad_limit.limit = 0;
        bad_limit.iteration = 0;
        assert_eq!(code(bad_limit.validate()), "GRAPH_LOOP_INVALID");
    }

    fn completed_loop() -> LoopState {
        LoopState::new("loop-1", 3)
            .unwrap()
            .advance(0, "k1")
            .unwrap()
            .advance(1, "k2")
            .unwrap()
            .complete(2, "k-done")
            .unwrap()
    }

    #[test]
    fn stale_completed_iteration_cannot_reset_budget_or_mutate_completed_loop() {
        let entry = completed_loop();
        let before = entry.clone();
        assert_eq!(
            loop_disposition(&entry, LoopOperation::Advance, "k-done", 11, 11).unwrap(),
            LoopDisposition::Conflict
        );
        assert_eq!(
            loop_disposition(&entry, LoopOperation::Advance, "k9", 11, 11).unwrap(),
            LoopDisposition::Terminated
        );
        assert_eq!(
            loop_disposition(&entry, LoopOperation::Advance, "k9", 9, 11).unwrap(),
            LoopDisposition::Conflict
        );
        assert_eq!(
            loop_disposition(&entry, LoopOperation::Complete, "k-other", 11, 11).unwrap(),
            LoopDisposition::Terminated
        );
        assert_eq!(
            loop_disposition(&entry, LoopOperation::Complete, "k-done", 9, 11).unwrap(),
            LoopDisposition::Replay
        );
        assert_eq!(entry, before);
        assert_eq!(entry.iteration(), 2);
        assert_eq!(entry.limit(), 3);
        assert_eq!(entry.status(), LoopStatus::Completed);
        assert_eq!(entry.remaining(), 1);
    }

    #[test]
    fn terminal_loop_cannot_advance_after_run_revision_migration() {
        let entry = completed_loop();
        let before = entry.clone();
        assert_eq!(terminal_disposition(true, 13, 13), LoopDisposition::Replay);
        assert_eq!(
            terminal_disposition(true, 11, 13),
            LoopDisposition::Conflict
        );
        assert_eq!(
            terminal_disposition(false, 11, 13),
            LoopDisposition::Conflict
        );
        assert_eq!(
            terminal_disposition(false, 13, 13),
            LoopDisposition::Terminated
        );
        assert_eq!(
            loop_disposition(&entry, LoopOperation::Advance, "k9", 13, 13).unwrap(),
            LoopDisposition::Terminated
        );
        assert_eq!(
            loop_disposition(&entry, LoopOperation::Complete, "k-done", 11, 13).unwrap(),
            LoopDisposition::Replay
        );
        assert_eq!(entry, before);
        assert_eq!(entry.status(), LoopStatus::Completed);
    }

    #[test]
    fn lease_transfer_stale_revision_conflicts_and_exhausted_budget_stays_bounded() {
        let active = LoopState::new("loop-1", 2)
            .unwrap()
            .advance(0, "k1")
            .unwrap();
        let before = active.clone();
        assert_eq!(
            loop_disposition(&active, LoopOperation::Advance, "k2", 3, 5).unwrap(),
            LoopDisposition::Conflict
        );
        assert_eq!(
            loop_disposition(&active, LoopOperation::Advance, "k2", 5, 5).unwrap(),
            LoopDisposition::New
        );
        assert_eq!(
            loop_disposition(&active, LoopOperation::Advance, "k1", 3, 5).unwrap(),
            LoopDisposition::Replay
        );
        assert_eq!(
            loop_disposition(&active, LoopOperation::Complete, "k1", 5, 5).unwrap(),
            LoopDisposition::Conflict
        );
        assert_eq!(active, before);
        let spent = active.advance(1, "k2").unwrap();
        assert_eq!(spent.iteration(), 2);
        assert_eq!(spent.status(), LoopStatus::Exhausted);
        assert_eq!(
            loop_disposition(&spent, LoopOperation::Advance, "k3", 7, 7).unwrap(),
            LoopDisposition::Terminated
        );
        assert_eq!(
            loop_disposition(&spent, LoopOperation::Complete, "k3", 7, 7).unwrap(),
            LoopDisposition::Terminated
        );
        assert_eq!(
            loop_disposition(&spent, LoopOperation::Advance, "k2", 5, 7).unwrap(),
            LoopDisposition::Replay
        );
        assert_eq!(spent.iteration(), 2);
        assert_eq!(spent.remaining(), 0);
    }

    #[test]
    fn persisted_iteration_over_limit_is_rejected_before_transition() {
        let forged = r#"{"version":1,"loopId":"loop-1","iteration":4,"limit":3,"revision":2,"status":"active","lastKey":"k2","lastOperation":"advance"}"#;
        assert_eq!(code(LoopState::parse(forged)), "GRAPH_LOOP_STATE_INVALID");
    }

    #[test]
    fn live_owner_holds_running_checkpoint_without_reacquire() {
        let waiting = checkpoint();
        let running = waiting.acquire_lease(0, waiting.scope()).unwrap();
        assert!(require_owner(&locked(Some(200)), OWNER, 199).is_ok());
        let held = holding(&running).unwrap();
        assert_eq!(held, running);
        assert_eq!(held.status(), CheckpointStatus::Running);
        assert_eq!(held.revision(), 1);
        assert_eq!(held.lease_generation(), 1);
        let with_loop = held
            .add_loop(
                held.revision(),
                held.scope(),
                held.lease_generation(),
                "loop-1",
                3,
            )
            .unwrap();
        assert_eq!(with_loop.revision(), 2);
        assert!(with_loop.loop_state("loop-1").is_some());
    }

    #[test]
    fn expired_lease_never_reaches_holding_and_waiting_still_acquires() {
        let locked = locked(Some(200));
        assert!(require_owner(&locked, OWNER, 199).is_ok());
        for now in [200, 201] {
            assert_eq!(
                business(require_owner(&locked, OWNER, now).unwrap_err()).code,
                "GRAPH_LOOP_LEASE_STALE"
            );
        }
        assert_eq!(
            business(require_owner(&locked, "owner-2-token-0002", 199).unwrap_err()).code,
            "GRAPH_LOOP_LEASE_STALE"
        );
        let acquired = holding(&checkpoint()).unwrap();
        assert_eq!(acquired.status(), CheckpointStatus::Running);
        assert_eq!(acquired.revision(), 1);
        assert_eq!(acquired.lease_generation(), 1);
    }

    #[test]
    fn loop_persist_rejects_stale_pre_migration_checkpoint_atomically() {
        let stale_guard = "NOT EXISTS (SELECT 1 FROM workflow_graph_migrations m WHERE m.company_id=$1 AND m.product=$2 AND m.workflow=$3 AND m.run_key=$4 AND m.from_version=$17)";
        assert!(UPDATE_RUN.contains(stale_guard), "{UPDATE_RUN}");
        assert!(
            UPDATE_RUN.contains("lease_token IS NOT DISTINCT FROM $16"),
            "{UPDATE_RUN}"
        );
        assert!(
            UPDATE_RUN.contains("status NOT IN ('completed','failed','cancelled')"),
            "{UPDATE_RUN}"
        );
        assert_eq!(seq_of(checkpoint().pin().graph_revision()).unwrap(), 2);
    }
}

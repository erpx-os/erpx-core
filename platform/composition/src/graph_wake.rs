use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use erpx_workflow_server::public::graph_run::{
    CheckpointStatus, GraphRun, GraphRunScope, PgGraphRunStore,
};

use erpx_workflow_server::public::graph_timer::{
    GraphTimer, GraphTimerComplete, GraphTimerScope, PgGraphTimerStore,
};
use erpx_workflow_server::public::graph_timer::{ReleaseArgs, TimerCompleteArgs};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

const MAX_SPAN_MS: i64 = 3_600_000;
const MAX_LIMIT: i64 = 512;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_WAKE_INVALID",
        "A wake worker with a valid identity, owner token, batch limit, lease spans, and time is required.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn ok_token(value: &str) -> bool {
    (16..=200).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

fn ok_span(span: i64) -> bool {
    (1..=MAX_SPAN_MS).contains(&span)
}

fn code_of(error: &Error) -> Option<&str> {
    match error {
        Error::Business(error) => Some(error.code),
        Error::Persistence(_) => None,
    }
}

const DB_NOW: &str = "SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint";

async fn db_now(connection: &mut PgConnection) -> Result<i64, Error> {
    sqlx::query_scalar(DB_NOW)
        .fetch_one(&mut *connection)
        .await
        .map_err(Error::from)
}

#[derive(Clone, Debug, PartialEq)]
pub struct WakeConfig {
    pub worker_id: String,
    pub owner_token: String,
    pub limit: i64,
    pub claim_span_ms: i64,
    pub lease_span_ms: i64,
}

impl WakeConfig {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(&self.worker_id)
            && ok_token(&self.owner_token)
            && (1..=MAX_LIMIT).contains(&self.limit)
            && ok_span(self.claim_span_ms)
            && ok_span(self.lease_span_ms)
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    fn claim_until(&self, now: i64) -> Result<i64, BusinessError> {
        now.checked_add(self.claim_span_ms).ok_or_else(invalid)
    }

    fn lease_until(&self, now: i64) -> Result<i64, BusinessError> {
        now.checked_add(self.lease_span_ms).ok_or_else(invalid)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeferredReason {
    NotDue,
    CursorMismatch,
    LeaseHeld,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CancelReason {
    RunMissing,
    RunTerminated,
    TimerCancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WakeKind {
    Resumed,
    ResumedReplayed,
    Deferred { reason: DeferredReason },
    Cancelled { reason: CancelReason },
    Stale,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WakeReport {
    pub company: String,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub timer_key: String,
    pub node_id: String,
    pub kind: WakeKind,
    pub claim_fence: i64,
    pub lease_fence: Option<i64>,
}

fn report(timer: &GraphTimer, kind: WakeKind, lease_fence: Option<i64>) -> WakeReport {
    WakeReport {
        company: timer.company.as_str().to_owned(),
        product: timer.product.clone(),
        workflow: timer.workflow.clone(),
        run_key: timer.run_key.clone(),
        timer_key: timer.timer_key.clone(),
        node_id: timer.node_id.clone(),
        kind,
        claim_fence: timer.claim_fence,
        lease_fence,
    }
}

fn run_scope(timer: &GraphTimer) -> GraphRunScope {
    GraphRunScope {
        company: timer.company.clone(),
        product: timer.product.clone(),
        workflow: timer.workflow.clone(),
        run_key: timer.run_key.clone(),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Precheck {
    Ready,
    Replayed,
    Stale,
    NotDue,
    Cancelled,
}

fn precheck(timer: &GraphTimer, worker_id: &str, authoritative_now: i64) -> Precheck {
    if timer.status == "cancelled" {
        return Precheck::Cancelled;
    }
    if timer.status == "fired" {
        let replayable = timer.claim_token.as_deref() == Some(worker_id)
            && timer.due_at <= authoritative_now
            && timer.fired_at.is_some_and(|at| at <= authoritative_now);
        return if replayable {
            Precheck::Replayed
        } else {
            Precheck::Stale
        };
    }
    let held = timer
        .claim_until
        .is_some_and(|until| until > authoritative_now);
    if timer.status != "claimed" || timer.claim_token.as_deref() != Some(worker_id) || !held {
        Precheck::Stale
    } else if timer.due_at > authoritative_now {
        Precheck::NotDue
    } else {
        Precheck::Ready
    }
}

fn grants_lease(precheck: Precheck) -> bool {
    precheck == Precheck::Ready
}

fn allows_replay(gate: Stored) -> bool {
    gate == Stored::Duplicate
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stored {
    Current,
    Duplicate,
    Cancelled,
    Stale,
    Missing,
}

fn stored_state(snapshot: &GraphTimer, stored: &GraphTimer, worker_id: &str, now: i64) -> Stored {
    let own = stored.claim_token.as_deref() == Some(worker_id)
        && stored.claim_fence == snapshot.claim_fence;
    let lineage = stored.claim_fence == snapshot.claim_fence
        && stored.version >= snapshot.version
        && stored.node_id == snapshot.node_id
        && stored.due_at == snapshot.due_at
        && (stored.claim_token.is_none() || stored.claim_token.as_deref() == Some(worker_id));
    let version_current = stored.version == snapshot.version;
    let version_after = snapshot.version.checked_add(1) == Some(stored.version);
    match stored.status.as_str() {
        "cancelled"
            if lineage && stored.cancelled_at.is_some_and(|at| at <= now) =>
        {
            Stored::Cancelled
        }
        "claimed"
            if own
                && version_current
                && stored.due_at == snapshot.due_at
                && stored.node_id == snapshot.node_id
                && stored.claim_until.is_some_and(|until| until > now) =>
        {
            Stored::Current
        }
        "fired"
            if own
                && (version_current || version_after)
                && stored.due_at == snapshot.due_at
                && stored.node_id == snapshot.node_id
                && stored.due_at <= now
                && stored.fired_at.is_some_and(|at| at <= now) =>
        {
            Stored::Duplicate
        }
        _ => Stored::Stale,
    }
}

fn stored_gate(
    snapshot: &GraphTimer,
    stored: Option<&GraphTimer>,
    worker_id: &str,
    now: i64,
) -> Stored {
    match stored {
        None => Stored::Missing,
        Some(stored) => stored_state(snapshot, stored, worker_id, now),
    }
}

fn may_cancel(snapshot: &GraphTimer, stored: Option<&GraphTimer>, worker_id: &str) -> bool {
    match stored {
        None => true,
        Some(stored) if stored.status == "cancelled" => {
            stored.claim_fence == snapshot.claim_fence
                && stored.version >= snapshot.version
                && stored.node_id == snapshot.node_id
                && stored.due_at == snapshot.due_at
                && (stored.claim_token.is_none()
                    || stored.claim_token.as_deref() == Some(worker_id))
        }
        Some(stored) => {
            let version_ok = stored.version == snapshot.version
                || snapshot.version.checked_add(1) == Some(stored.version);
            version_ok
                && stored.claim_fence == snapshot.claim_fence
                && stored.node_id == snapshot.node_id
                && stored.due_at == snapshot.due_at
                && match stored.claim_token.as_deref() {
                    None => true,
                    Some(holder) => holder == worker_id,
                }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RunState {
    Ready,
    Terminal,
    CursorMismatch,
}

fn run_state(status: &str, cursor: Option<&str>, node_id: &str) -> RunState {
    match status {
        "pending" | "running" | "paused" => {
            if cursor == Some(node_id) {
                RunState::Ready
            } else {
                RunState::CursorMismatch
            }
        }
        _ => RunState::Terminal,
    }
}

fn run_current(run: &GraphRun, scope: &GraphRunScope) -> bool {
    run.checkpoint.scope().tenant_id() == scope.company.as_str()
        && run.checkpoint.scope().run_id() == scope.run_key
        && run.checkpoint.pin().graph_id() == scope.workflow
        && u64::try_from(run.version).ok() == Some(run.checkpoint.pin().graph_revision())
}

fn same_suspension(loaded: &GraphRun, acquired: &GraphRun) -> bool {
    let bumps: i64 = if loaded.checkpoint.status() == CheckpointStatus::Running {
        2
    } else {
        1
    };
    loaded.lease_fence.checked_add(1) == Some(acquired.lease_fence)
        && loaded.cursor_seq.checked_add(bumps) == Some(acquired.cursor_seq)
        && loaded.checkpoint.steps() == acquired.checkpoint.steps()
}

fn settles_replay(gate: Stored, run: Option<RunState>) -> bool {
    gate == Stored::Duplicate && matches!(run, None | Some(RunState::Terminal))
}

fn cursor_settles_replay(replayed: bool, gate: Stored) -> bool {
    replayed && gate == Stored::Duplicate
}

fn cursor_defers(replayed: bool, gate: Stored) -> bool {
    !replayed && matches!(gate, Stored::Current | Stored::Duplicate)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ErrKind {
    LeaseHeld,
    TimerCancelled,
    RunTerminated,
    RunNotFound,
    Stale,
    NotFound,
    Propagate,
}

fn err_kind(error: &Error) -> ErrKind {
    match code_of(error) {
        Some("GRAPH_RUN_LEASE_HELD") => ErrKind::LeaseHeld,
        Some("GRAPH_TIMER_CANCELLED") => ErrKind::TimerCancelled,
        Some("GRAPH_RUN_TERMINATED" | "GRAPH_TIMER_RUN_TERMINATED") => ErrKind::RunTerminated,
        Some("GRAPH_TIMER_CLAIM_STALE" | "GRAPH_TIMER_REVISION_CONFLICT") => ErrKind::Stale,
        Some(
            "GRAPH_RUN_STALE_VERSION" | "GRAPH_RUN_LEASE_STALE" | "GRAPH_RUN_REVISION_CONFLICT",
        ) => ErrKind::Stale,
        Some("GRAPH_TIMER_NOT_FOUND") => ErrKind::NotFound,
        Some("GRAPH_TIMER_RUN_NOT_FOUND" | "GRAPH_RUN_NOT_FOUND") => ErrKind::RunNotFound,
        _ => ErrKind::Propagate,
    }
}

async fn release_claim(
    timers: &PgGraphTimerStore,
    connection: &mut PgConnection,
    timer: &GraphTimer,
    worker_id: &str,
    now: i64,
) -> Result<(), Error> {
    match timers
        .release(
            connection,
            ReleaseArgs {
                scope: &timer.scope(),
                timer_key: &timer.timer_key,
                claim_token: worker_id,
                claim_fence: timer.claim_fence,
                expected_version: timer.version,
                now,
                new_due_at: None,
            },
        )
        .await
    {
        Ok(_) => Ok(()),
        Err(error @ Error::Business(_)) => {
            let _ = error;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

async fn cancel_claim(
    timers: &PgGraphTimerStore,
    connection: &mut PgConnection,
    timer: &GraphTimer,
    now: i64,
) -> Result<(), Error> {
    match timers
        .cancel(connection, &timer.scope(), &timer.timer_key, now)
        .await
    {
        Ok(_) => Ok(()),
        Err(error @ Error::Business(_)) => {
            let _ = error;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

async fn cancel_owned(
    timers: &PgGraphTimerStore,
    connection: &mut PgConnection,
    timer: &GraphTimer,
    worker_id: &str,
    now: i64,
) -> Result<bool, Error> {
    let stored = timers
        .load(connection, &timer.scope(), &timer.timer_key)
        .await?;
    if !may_cancel(timer, stored.as_ref(), worker_id) {
        return Ok(false);
    }
    cancel_claim(timers, connection, timer, now).await?;
    Ok(true)
}

async fn rollback_lease(
    runs: &PgGraphRunStore,
    connection: &mut PgConnection,
    scope: &GraphRunScope,
    config: &WakeConfig,
    now: i64,
) -> Result<(), Error> {
    runs.release_lease(connection, scope, &config.owner_token, now)
        .await?;
    Ok(())
}

async fn complete_replayed(
    timers: &PgGraphTimerStore,
    connection: &mut PgConnection,
    timer: &GraphTimer,
    worker_id: &str,
    now: i64,
) -> Result<WakeReport, Error> {
    match timers
        .complete(
            connection,
            TimerCompleteArgs {
                scope: &timer.scope(),
                timer_key: &timer.timer_key,
                claim_token: worker_id,
                claim_fence: timer.claim_fence,
                expected_version: timer.version,
                now,
            },
        )
        .await
    {
        Ok((_, GraphTimerComplete::Replayed)) => Ok(report(timer, WakeKind::ResumedReplayed, None)),
        Ok((_, GraphTimerComplete::Fired)) => Ok(report(timer, WakeKind::Stale, None)),
        Err(error) => match err_kind(&error) {
            ErrKind::TimerCancelled => Ok(report(
                timer,
                WakeKind::Cancelled {
                    reason: CancelReason::TimerCancelled,
                },
                None,
            )),
            ErrKind::RunTerminated => {
                if !cancel_owned(timers, connection, timer, worker_id, now).await? {
                    return Ok(report(timer, WakeKind::Stale, None));
                }
                Ok(report(
                    timer,
                    WakeKind::Cancelled {
                        reason: CancelReason::RunTerminated,
                    },
                    None,
                ))
            }
            ErrKind::RunNotFound => Ok(report(timer, WakeKind::ResumedReplayed, None)),
            ErrKind::Stale | ErrKind::NotFound => Ok(report(timer, WakeKind::Stale, None)),
            _ => Err(error),
        },
    }
}

pub async fn resume_claimed(
    timers: &PgGraphTimerStore,
    runs: &PgGraphRunStore,
    connection: &mut PgConnection,
    config: &WakeConfig,
    timer: &GraphTimer,
    now: i64,
) -> Result<WakeReport, Error> {
    config.validate()?;
    if now <= 0 {
        return Err(invalid().into());
    }
    timer.validate()?;
    let now = db_now(connection).await?;
    if now <= 0 {
        return Err(invalid().into());
    }
    let precheck = precheck(timer, &config.worker_id, now);
    let replayed = precheck == Precheck::Replayed;
    match precheck {
        Precheck::Cancelled => {
            return Ok(report(
                timer,
                WakeKind::Cancelled {
                    reason: CancelReason::TimerCancelled,
                },
                None,
            ));
        }
        Precheck::Stale => return Ok(report(timer, WakeKind::Stale, None)),
        Precheck::NotDue => {
            return Ok(report(
                timer,
                WakeKind::Deferred {
                    reason: DeferredReason::NotDue,
                },
                None,
            ));
        }
        Precheck::Replayed | Precheck::Ready => {}
    }
    let scope = run_scope(timer);
    scope.validate()?;
    let stored = timers
        .load(connection, &timer.scope(), &timer.timer_key)
        .await?;
    let gate = stored_gate(timer, stored.as_ref(), &config.worker_id, now);
    if gate == Stored::Cancelled {
        return Ok(report(
            timer,
            WakeKind::Cancelled {
                reason: CancelReason::TimerCancelled,
            },
            None,
        ));
    }
    let run = match runs.load(connection, &scope).await {
        Ok(Some(run)) => run,
        Ok(None) => {
            if settles_replay(gate, None) {
                return complete_replayed(timers, connection, timer, &config.worker_id, now)
                    .await;
            }
            if !cancel_owned(timers, connection, timer, &config.worker_id, now).await? {
                return Ok(report(timer, WakeKind::Stale, None));
            }
            return Ok(report(
                timer,
                WakeKind::Cancelled {
                    reason: CancelReason::RunMissing,
                },
                None,
            ));
        }
        Err(error) if err_kind(&error) == ErrKind::Stale => {
            release_claim(timers, connection, timer, &config.worker_id, now).await?;
            return Ok(report(timer, WakeKind::Stale, None));
        }
        Err(error) => return Err(error),
    };
    if run.company.as_str() != timer.company.as_str()
        || run.product != timer.product
        || run.workflow != timer.workflow
        || run.run_key != timer.run_key
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "GRAPH_WAKE_SOURCE_INVALID",
            "The stored graph run does not match the claimed timer scope.",
        )
        .into());
    }
    if !run_current(&run, &scope) {
        release_claim(timers, connection, timer, &config.worker_id, now).await?;
        return Ok(report(timer, WakeKind::Stale, None));
    }
    match run_state(&run.status, run.cursor_node.as_deref(), &timer.node_id) {
        RunState::Terminal if settles_replay(gate, Some(RunState::Terminal)) => {
            return complete_replayed(timers, connection, timer, &config.worker_id, now).await;
        }
        RunState::Terminal => {
            if !cancel_owned(timers, connection, timer, &config.worker_id, now).await? {
                return Ok(report(timer, WakeKind::Stale, None));
            }
            return Ok(report(
                timer,
                WakeKind::Cancelled {
                    reason: CancelReason::RunTerminated,
                },
                None,
            ));
        }
        RunState::CursorMismatch if cursor_settles_replay(replayed, gate) => {
            return complete_replayed(timers, connection, timer, &config.worker_id, now).await;
        }
        RunState::CursorMismatch if cursor_defers(replayed, gate) => {
            release_claim(timers, connection, timer, &config.worker_id, now).await?;
            return Ok(report(
                timer,
                WakeKind::Deferred {
                    reason: DeferredReason::CursorMismatch,
                },
                None,
            ));
        }
        RunState::CursorMismatch | RunState::Ready => {}
    }
    match gate {
        Stored::Current | Stored::Duplicate => {}
        Stored::Cancelled => {
            return Ok(report(
                timer,
                WakeKind::Cancelled {
                    reason: CancelReason::TimerCancelled,
                },
                None,
            ));
        }
        Stored::Stale | Stored::Missing => return Ok(report(timer, WakeKind::Stale, None)),
    }
    if !grants_lease(precheck) {
        return if allows_replay(gate) {
            complete_replayed(timers, connection, timer, &config.worker_id, now).await
        } else {
            Ok(report(timer, WakeKind::Stale, None))
        };
    }
    let lease_until = config.lease_until(now)?;
    let acquired = match runs
        .acquire_lease(connection, &scope, &config.owner_token, now, lease_until)
        .await
    {
        Ok(run) => run,
        Err(error) => match err_kind(&error) {
            ErrKind::LeaseHeld => {
                release_claim(timers, connection, timer, &config.worker_id, now).await?;
                return Ok(report(
                    timer,
                    WakeKind::Deferred {
                        reason: DeferredReason::LeaseHeld,
                    },
                    None,
                ));
            }
            ErrKind::RunTerminated => {
                if !cancel_owned(timers, connection, timer, &config.worker_id, now).await? {
                    return Ok(report(timer, WakeKind::Stale, None));
                }
                return Ok(report(
                    timer,
                    WakeKind::Cancelled {
                        reason: CancelReason::RunTerminated,
                    },
                    None,
                ));
            }
            ErrKind::Stale => {
                release_claim(timers, connection, timer, &config.worker_id, now).await?;
                return Ok(report(timer, WakeKind::Stale, None));
            }
            _ => return Err(error),
        },
    };
    if !run_current(&acquired, &scope) {
        rollback_lease(runs, connection, &scope, config, now).await?;
        release_claim(timers, connection, timer, &config.worker_id, now).await?;
        return Ok(report(timer, WakeKind::Stale, None));
    }
    if !same_suspension(&run, &acquired) {
        rollback_lease(runs, connection, &scope, config, now).await?;
        release_claim(timers, connection, timer, &config.worker_id, now).await?;
        return Ok(report(
            timer,
            WakeKind::Deferred {
                reason: DeferredReason::CursorMismatch,
            },
            None,
        ));
    }
    match run_state(
        &acquired.status,
        acquired.cursor_node.as_deref(),
        &timer.node_id,
    ) {
        RunState::Terminal => {
            rollback_lease(runs, connection, &scope, config, now).await?;
            if !cancel_owned(timers, connection, timer, &config.worker_id, now).await? {
                return Ok(report(timer, WakeKind::Stale, None));
            }
            return Ok(report(
                timer,
                WakeKind::Cancelled {
                    reason: CancelReason::RunTerminated,
                },
                None,
            ));
        }
        RunState::CursorMismatch if cursor_settles_replay(replayed, gate) => {
            rollback_lease(runs, connection, &scope, config, now).await?;
            return complete_replayed(timers, connection, timer, &config.worker_id, now).await;
        }
        RunState::CursorMismatch if cursor_defers(replayed, gate) => {
            rollback_lease(runs, connection, &scope, config, now).await?;
            release_claim(timers, connection, timer, &config.worker_id, now).await?;
            return Ok(report(
                timer,
                WakeKind::Deferred {
                    reason: DeferredReason::CursorMismatch,
                },
                None,
            ));
        }
        RunState::CursorMismatch | RunState::Ready => {}
    }
    match timers
        .complete(
            connection,
            TimerCompleteArgs {
                scope: &timer.scope(),
                timer_key: &timer.timer_key,
                claim_token: &config.worker_id,
                claim_fence: timer.claim_fence,
                expected_version: timer.version,
                now,
            },
        )
        .await
    {
        Ok((_, GraphTimerComplete::Fired)) => {
            Ok(report(timer, WakeKind::Resumed, Some(acquired.lease_fence)))
        }
        Ok((_, GraphTimerComplete::Replayed)) => Ok(report(
            timer,
            WakeKind::ResumedReplayed,
            Some(acquired.lease_fence),
        )),
        Err(error) => match err_kind(&error) {
            ErrKind::TimerCancelled => {
                rollback_lease(runs, connection, &scope, config, now).await?;
                Ok(report(
                    timer,
                    WakeKind::Cancelled {
                        reason: CancelReason::TimerCancelled,
                    },
                    None,
                ))
            }
            ErrKind::RunTerminated => {
                rollback_lease(runs, connection, &scope, config, now).await?;
                if !cancel_owned(timers, connection, timer, &config.worker_id, now).await? {
                    return Ok(report(timer, WakeKind::Stale, None));
                }
                Ok(report(
                    timer,
                    WakeKind::Cancelled {
                        reason: CancelReason::RunTerminated,
                    },
                    None,
                ))
            }
            ErrKind::Stale => {
                rollback_lease(runs, connection, &scope, config, now).await?;
                Ok(report(timer, WakeKind::Stale, None))
            }
            _ => {
                let _ = rollback_lease(runs, connection, &scope, config, now).await;
                Err(error)
            }
        },
    }
}

pub async fn wake_due(
    timers: &PgGraphTimerStore,
    runs: &PgGraphRunStore,
    connection: &mut PgConnection,
    config: &WakeConfig,
    now: i64,
) -> Result<Vec<WakeReport>, Error> {
    config.validate()?;
    if now <= 0 {
        return Err(invalid().into());
    }
    let claim_until = config.claim_until(now)?;
    let claimed = timers
        .claim_due(
            connection,
            &config.worker_id,
            now,
            claim_until,
            config.limit,
        )
        .await?;
    let mut reports = Vec::with_capacity(claimed.len());
    for timer in &claimed {
        reports.push(resume_claimed(timers, runs, connection, config, timer, now).await?);
    }
    Ok(reports)
}

pub async fn wake_due_once(
    pool: &DatabasePool,
    clock: &(dyn Clock + Send + Sync),
    config: &WakeConfig,
) -> Result<Vec<WakeReport>, Error> {
    config.validate()?;
    let now = clock.now().get();
    if now <= 0 {
        return Err(invalid().into());
    }
    let config = config.clone();
    PgUnitOfWork::new(pool.clone())
        .run_once(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                let timers = PgGraphTimerStore::new();
                let runs = PgGraphRunStore::new();
                wake_due(&timers, &runs, connection, &config, now).await
            })
        })
        .await
}

pub async fn cancel_run(
    timers: &PgGraphTimerStore,
    connection: &mut PgConnection,
    scope: &GraphTimerScope,
    now: i64,
) -> Result<u64, Error> {
    scope.validate()?;
    if now <= 0 {
        return Err(invalid().into());
    }
    timers.cancel_run(connection, scope, now).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;
    use erpx_workflow_server::public::graph::GraphDocument;
    use erpx_workflow_server::public::graph_run::{
        CheckpointScope, CheckpointState, GraphPin, StepArgs,
    };
    use serde_json::json;

    fn config() -> WakeConfig {
        WakeConfig {
            worker_id: "worker-a".into(),
            owner_token: "owner-1-token-0001".into(),
            limit: 10,
            claim_span_ms: 60_000,
            lease_span_ms: 600_000,
        }
    }

    fn claimed() -> GraphTimer {
        GraphTimer {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
            timer_key: "timer-1".into(),
            node_id: "wait".into(),
            due_at: 500,
            payload: json!({"wake": true}),
            status: "claimed".into(),
            claim_token: Some("worker-a".into()),
            claim_fence: 1,
            claim_until: Some(900),
            claim_count: 1,
            version: 2,
            created_at: 100,
            updated_at: 400,
            fired_at: None,
            cancelled_at: None,
        }
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    fn err(code: &'static str) -> Error {
        BusinessError::new(FailureKind::Conflict, code, "x").into()
    }

    #[test]
    fn config_accepts_bounded_worker_and_rejects_unbounded_or_weak_tokens() {
        assert!(config().validate().is_ok());
        let mut weak = config();
        weak.owner_token = "short".into();
        assert_eq!(code(weak.validate()), "GRAPH_WAKE_INVALID");
        let mut bad = config();
        bad.worker_id = "bad\tworker".into();
        assert_eq!(code(bad.validate()), "GRAPH_WAKE_INVALID");
        let mut bad = config();
        bad.limit = 0;
        assert_eq!(code(bad.validate()), "GRAPH_WAKE_INVALID");
        let mut bad = config();
        bad.limit = 513;
        assert_eq!(code(bad.validate()), "GRAPH_WAKE_INVALID");
        let mut bad = config();
        bad.claim_span_ms = 0;
        assert_eq!(code(bad.validate()), "GRAPH_WAKE_INVALID");
        let mut bad = config();
        bad.lease_span_ms = MAX_SPAN_MS + 1;
        assert_eq!(code(bad.validate()), "GRAPH_WAKE_INVALID");
        assert_eq!(
            config().claim_until(i64::MAX).unwrap_err().code,
            "GRAPH_WAKE_INVALID"
        );
    }

    #[test]
    fn precheck_requires_held_claim_by_this_worker_and_due_time() {
        let timer = claimed();
        assert_eq!(precheck(&timer, "worker-a", 500), Precheck::Ready);
        assert_eq!(precheck(&timer, "worker-a", 499), Precheck::NotDue);
        assert_eq!(precheck(&timer, "worker-b", 500), Precheck::Stale);
        assert_eq!(precheck(&timer, "worker-a", 900), Precheck::Stale);
        let mut pending = timer.clone();
        pending.status = "pending".into();
        pending.claim_token = None;
        pending.claim_until = None;
        pending.claim_fence = 0;
        pending.claim_count = 0;
        assert_eq!(precheck(&pending, "worker-a", 500), Precheck::Stale);
        let mut foreign = timer.clone();
        foreign.claim_token = Some("worker-b".into());
        assert_eq!(precheck(&foreign, "worker-a", 500), Precheck::Stale);
    }

    #[test]
    fn precheck_replays_only_own_fired_timer_after_due_and_fire_time() {
        let mut fired = claimed();
        fired.status = "fired".into();
        fired.claim_until = None;
        fired.fired_at = Some(600);
        fired.version = 3;
        fired.updated_at = 600;
        assert_eq!(precheck(&fired, "worker-a", 600), Precheck::Replayed);
        assert_eq!(precheck(&fired, "worker-a", 599), Precheck::Stale);
        assert_eq!(precheck(&fired, "worker-b", 600), Precheck::Stale);
        let mut early = fired.clone();
        early.fired_at = Some(400);
        assert_eq!(precheck(&early, "worker-a", 450), Precheck::Stale);
        let mut cancelled = fired.clone();
        cancelled.status = "cancelled".into();
        cancelled.claim_token = None;
        cancelled.fired_at = None;
        cancelled.cancelled_at = Some(600);
        assert_eq!(precheck(&cancelled, "worker-a", 600), Precheck::Cancelled);
        let mut unfired = fired.clone();
        unfired.fired_at = None;
        assert_eq!(precheck(&unfired, "worker-a", 600), Precheck::Stale);
        let mut unowned = fired.clone();
        unowned.claim_token = None;
        assert_eq!(precheck(&unfired, "worker-a", 600), Precheck::Stale);
        assert_eq!(precheck(&unowned, "worker-a", 600), Precheck::Stale);
        assert_eq!(precheck(&fired, "worker-a", 500), Precheck::Stale);
    }

    #[test]
    fn acquired_lease_state_must_revalidate_cursor_before_timer_completion() {
        assert_eq!(run_state("running", Some("wait"), "wait"), RunState::Ready);
        assert_eq!(
            run_state("running", Some("other"), "wait"),
            RunState::CursorMismatch
        );
        assert_eq!(run_state("running", None, "wait"), RunState::CursorMismatch);
        assert_eq!(
            run_state("completed", Some("wait"), "wait"),
            RunState::Terminal
        );
        assert_eq!(
            run_state("failed", Some("wait"), "wait"),
            RunState::Terminal
        );
        assert_eq!(
            run_state("cancelled", Some("wait"), "wait"),
            RunState::Terminal
        );
    }

    #[test]
    fn run_state_blocks_terminal_and_off_cursor_resumes() {
        assert_eq!(run_state("paused", Some("wait"), "wait"), RunState::Ready);
        assert_eq!(run_state("pending", Some("wait"), "wait"), RunState::Ready);
        assert_eq!(run_state("running", Some("wait"), "wait"), RunState::Ready);
        assert_eq!(
            run_state("cancelled", Some("wait"), "wait"),
            RunState::Terminal
        );
        assert_eq!(run_state("completed", None, "wait"), RunState::Terminal);
        assert_eq!(
            run_state("failed", Some("wait"), "wait"),
            RunState::Terminal
        );
        assert_eq!(
            run_state("paused", Some("other"), "wait"),
            RunState::CursorMismatch
        );
        assert_eq!(run_state("paused", None, "wait"), RunState::CursorMismatch);
    }

    #[test]
    fn run_state_fails_closed_on_unknown_status() {
        assert_eq!(
            run_state("archived", Some("wait"), "wait"),
            RunState::Terminal
        );
        assert_eq!(
            run_state("archived", Some("other"), "wait"),
            RunState::Terminal
        );
        assert_eq!(run_state("", Some("wait"), "wait"), RunState::Terminal);
        assert_eq!(
            run_state("COMPLETED", Some("wait"), "wait"),
            RunState::Terminal
        );
        assert_eq!(run_state("pending", Some("wait"), "wait"), RunState::Ready);
        assert_eq!(
            run_state("paused", Some("other"), "wait"),
            RunState::CursorMismatch
        );
    }

    #[test]
    fn err_kind_maps_only_known_fencing_and_cancellation_codes() {
        assert_eq!(err_kind(&err("GRAPH_RUN_LEASE_HELD")), ErrKind::LeaseHeld);
        assert_eq!(
            err_kind(&err("GRAPH_TIMER_CANCELLED")),
            ErrKind::TimerCancelled
        );
        assert_eq!(
            err_kind(&err("GRAPH_RUN_TERMINATED")),
            ErrKind::RunTerminated
        );
        assert_eq!(
            err_kind(&err("GRAPH_TIMER_RUN_TERMINATED")),
            ErrKind::RunTerminated
        );
        assert_eq!(err_kind(&err("GRAPH_TIMER_CLAIM_STALE")), ErrKind::Stale);
        assert_eq!(
            err_kind(&err("GRAPH_TIMER_REVISION_CONFLICT")),
            ErrKind::Stale
        );
        assert_eq!(err_kind(&err("GRAPH_TIMER_NOT_FOUND")), ErrKind::NotFound);
        assert_eq!(err_kind(&err("SOMETHING_ELSE")), ErrKind::Propagate);
    }

    #[test]
    fn report_carries_timer_scope_and_fences_without_owner_token() {
        let timer = claimed();
        let resumed = report(&timer, WakeKind::Resumed, Some(3));
        assert_eq!(resumed.company, "company-1");
        assert_eq!(resumed.run_key, "run-1");
        assert_eq!(resumed.timer_key, "timer-1");
        assert_eq!(resumed.node_id, "wait");
        assert_eq!(resumed.claim_fence, 1);
        assert_eq!(resumed.lease_fence, Some(3));
        let deferred = report(
            &timer,
            WakeKind::Deferred {
                reason: DeferredReason::LeaseHeld,
            },
            None,
        );
        assert_eq!(deferred.lease_fence, None);
    }

    #[test]
    fn run_not_found_maps_to_replay_settle_kind() {
        assert_eq!(
            err_kind(&err("GRAPH_TIMER_RUN_NOT_FOUND")),
            ErrKind::RunNotFound
        );
        assert_eq!(
            err_kind(&err("GRAPH_RUN_NOT_FOUND")),
            ErrKind::RunNotFound
        );
        assert_eq!(err_kind(&err("GRAPH_TIMER_NOT_FOUND")), ErrKind::NotFound);
        assert!(settles_replay(
            Stored::Duplicate,
            None
        ));
    }

    #[test]
    fn stale_graph_version_maps_to_stale_not_propagated() {
        assert_eq!(err_kind(&err("GRAPH_RUN_STALE_VERSION")), ErrKind::Stale);
        assert_eq!(err_kind(&err("GRAPH_RUN_LEASE_STALE")), ErrKind::Stale);
        assert_eq!(
            err_kind(&err("GRAPH_RUN_REVISION_CONFLICT")),
            ErrKind::Stale
        );
    }

    #[test]
    fn duplicate_fired_wake_replays_only_for_own_token_after_due_and_fire() {
        let mut fired = claimed();
        fired.status = "fired".into();
        fired.claim_until = None;
        fired.fired_at = Some(600);
        fired.version = 3;
        fired.updated_at = 600;
        assert_eq!(precheck(&fired, "worker-a", 10_000), Precheck::Replayed);
        assert_eq!(precheck(&fired, "worker-b", 10_000), Precheck::Stale);
        let mut not_due = fired.clone();
        not_due.due_at = 700;
        assert_eq!(precheck(&not_due, "worker-a", 650), Precheck::Stale);
        let mut late_claim = claimed();
        late_claim.claim_until = Some(900);
        assert_eq!(precheck(&late_claim, "worker-a", 901), Precheck::Stale);
    }

    #[test]
    fn fired_redelivery_never_grants_a_run_lease() {
        assert!(grants_lease(Precheck::Ready));
        assert!(!grants_lease(Precheck::Replayed));
        assert!(!grants_lease(Precheck::Stale));
        assert!(!grants_lease(Precheck::NotDue));
        assert!(!grants_lease(Precheck::Cancelled));
    }

    #[test]
    fn stored_state_catches_cancel_and_takeover_before_lease_and_keeps_duplicate() {
        let snapshot = claimed();
        assert_eq!(
            stored_state(&snapshot, &snapshot.clone(), "worker-a", 600),
            Stored::Current
        );
        let mut cancelled = snapshot.clone();
        cancelled.status = "cancelled".into();
        cancelled.claim_until = None;
        cancelled.version = 3;
        cancelled.cancelled_at = Some(600);
        assert_eq!(
            stored_state(&snapshot, &cancelled, "worker-a", 600),
            Stored::Cancelled
        );
        assert_eq!(
            stored_state(&snapshot, &cancelled, "worker-a", 599),
            Stored::Stale
        );
        let mut foreign_cancelled = cancelled.clone();
        foreign_cancelled.claim_token = Some("worker-b".into());
        foreign_cancelled.claim_fence = 2;
        foreign_cancelled.version = 4;
        assert_eq!(
            stored_state(&snapshot, &foreign_cancelled, "worker-a", 600),
            Stored::Stale
        );
        let mut takeover = snapshot.clone();
        takeover.claim_token = Some("worker-b".into());
        takeover.claim_fence = 2;
        takeover.version = 3;
        assert_eq!(
            stored_state(&snapshot, &takeover, "worker-a", 600),
            Stored::Stale
        );
        let mut reclaim = snapshot.clone();
        reclaim.claim_fence = 2;
        reclaim.version = 4;
        assert_eq!(
            stored_state(&snapshot, &reclaim, "worker-a", 600),
            Stored::Stale
        );
        let mut released = snapshot.clone();
        released.status = "pending".into();
        released.claim_token = None;
        released.claim_until = None;
        released.claim_fence = 1;
        released.version = 3;
        assert_eq!(
            stored_state(&snapshot, &released, "worker-a", 600),
            Stored::Stale
        );
        let mut expired = snapshot.clone();
        expired.claim_until = Some(500);
        assert_eq!(
            stored_state(&snapshot, &expired, "worker-a", 600),
            Stored::Stale
        );
        let mut duplicate = snapshot.clone();
        duplicate.status = "fired".into();
        duplicate.claim_until = None;
        duplicate.version = 3;
        duplicate.fired_at = Some(600);
        assert_eq!(
            stored_state(&snapshot, &duplicate, "worker-a", 600),
            Stored::Duplicate
        );
        let mut foreign_fired = duplicate.clone();
        foreign_fired.claim_token = Some("worker-b".into());
        assert_eq!(
            stored_state(&snapshot, &foreign_fired, "worker-a", 600),
            Stored::Stale
        );
    }

    #[test]
    fn missing_stored_timer_is_stale_before_any_lease() {
        let snapshot = claimed();
        assert_eq!(
            stored_gate(&snapshot, None, "worker-a", 600),
            Stored::Missing
        );
        assert_eq!(
            stored_gate(&snapshot, Some(&snapshot.clone()), "worker-a", 600),
            Stored::Current
        );
        let mut cancelled = snapshot.clone();
        cancelled.status = "cancelled".into();
        cancelled.claim_until = None;
        cancelled.version = 3;
        cancelled.cancelled_at = Some(600);
        assert_eq!(
            stored_gate(&snapshot, Some(&cancelled), "worker-a", 600),
            Stored::Cancelled
        );
    }

    #[test]
    fn missing_fired_timer_is_stale_and_never_replays() {
        let mut fired = claimed();
        fired.status = "fired".into();
        fired.claim_until = None;
        fired.fired_at = Some(600);
        fired.version = 3;
        fired.updated_at = 600;
        assert_eq!(precheck(&fired, "worker-a", 600), Precheck::Replayed);
        let missing = stored_gate(&fired, None, "worker-a", 600);
        assert_eq!(missing, Stored::Missing);
        assert!(!allows_replay(missing));
        let duplicate = stored_gate(&fired, Some(&fired.clone()), "worker-a", 600);
        assert_eq!(duplicate, Stored::Duplicate);
        assert!(allows_replay(duplicate));
        let mut still_claimed = fired.clone();
        still_claimed.status = "claimed".into();
        still_claimed.claim_until = Some(900);
        still_claimed.fired_at = None;
        let current = stored_gate(&fired, Some(&still_claimed), "worker-a", 600);
        assert_eq!(current, Stored::Current);
        assert!(!allows_replay(current));
        assert_eq!(err_kind(&err("GRAPH_TIMER_NOT_FOUND")), ErrKind::NotFound);
    }

    #[test]
    fn database_now_behind_caller_clock_still_replays_own_fired_timer() {
        let mut fired = claimed();
        fired.status = "fired".into();
        fired.claim_until = None;
        fired.fired_at = Some(600);
        fired.version = 3;
        fired.updated_at = 600;
        assert_eq!(precheck(&fired, "worker-a", 600), Precheck::Replayed);
        assert_eq!(precheck(&fired, "worker-a", 599), Precheck::Stale);
        assert_eq!(precheck(&fired, "worker-b", 600), Precheck::Stale);
        let mut future_due = fired.clone();
        future_due.due_at = 700;
        assert_eq!(precheck(&future_due, "worker-a", 650), Precheck::Stale);
        assert_eq!(precheck(&future_due, "worker-a", 700), Precheck::Replayed);
    }

    #[test]
    fn database_now_ahead_of_caller_clock_rejects_expired_claim() {
        let timer = claimed();
        assert_eq!(precheck(&timer, "worker-a", 899), Precheck::Ready);
        assert_eq!(precheck(&timer, "worker-a", 900), Precheck::Stale);
        assert_eq!(precheck(&timer, "worker-a", 10_000), Precheck::Stale);
        assert_eq!(config().lease_until(1_000_000).unwrap(), 1_600_000);
        assert_eq!(config().claim_until(1_000_000).unwrap(), 1_060_000);
    }

    #[test]
    fn settled_duplicate_replays_despite_terminal_or_missing_run() {
        assert!(settles_replay(Stored::Duplicate, Some(RunState::Terminal)));
        assert!(settles_replay(Stored::Duplicate, None));
        assert!(!settles_replay(
            Stored::Duplicate,
            Some(RunState::Ready)
        ));
        assert!(!settles_replay(
            Stored::Duplicate,
            Some(RunState::CursorMismatch)
        ));
        assert!(!settles_replay(Stored::Current, Some(RunState::Terminal)));
        assert!(!settles_replay(Stored::Current, None));
        assert!(!settles_replay(
            Stored::Cancelled,
            Some(RunState::Terminal)
        ));
        assert!(!settles_replay(Stored::Stale, None));
        assert!(!settles_replay(Stored::Missing, Some(RunState::Terminal)));
    }

    #[test]
    fn takeover_timer_is_stale_and_not_cancellable_by_prior_worker() {
        let snapshot = claimed();
        assert!(may_cancel(&snapshot, None, "worker-a"));
        assert!(may_cancel(&snapshot, Some(&snapshot.clone()), "worker-a"));
        let mut foreign = snapshot.clone();
        foreign.claim_token = Some("worker-b".into());
        foreign.claim_fence = 2;
        foreign.version = 3;
        assert_eq!(
            stored_state(&snapshot, &foreign, "worker-a", 600),
            Stored::Stale
        );
        assert!(!may_cancel(&snapshot, Some(&foreign), "worker-a"));
        let mut reclaimed = snapshot.clone();
        reclaimed.claim_fence = 2;
        reclaimed.version = 4;
        assert!(!may_cancel(&snapshot, Some(&reclaimed), "worker-a"));
        let mut released = snapshot.clone();
        released.status = "pending".into();
        released.claim_token = None;
        released.claim_until = None;
        released.version = 3;
        assert!(may_cancel(&snapshot, Some(&released), "worker-a"));
        let mut cancelled = released.clone();
        cancelled.status = "cancelled".into();
        cancelled.version = 4;
        cancelled.cancelled_at = Some(600);
        assert!(may_cancel(&snapshot, Some(&cancelled), "worker-a"));
    }

    #[test]
    fn stale_token_cannot_cancel_migrated_or_rescheduled_pending_timer() {
        let snapshot = claimed();
        let mut migrated = snapshot.clone();
        migrated.status = "pending".into();
        migrated.claim_token = None;
        migrated.claim_until = None;
        migrated.claim_fence = 2;
        migrated.version = 5;
        migrated.due_at = 900;
        migrated.updated_at = 800;
        assert!(!may_cancel(&snapshot, Some(&migrated), "worker-a"));
        let mut rescheduled = snapshot.clone();
        rescheduled.status = "pending".into();
        rescheduled.claim_token = None;
        rescheduled.claim_until = None;
        rescheduled.version = 3;
        rescheduled.due_at = 900;
        rescheduled.updated_at = 700;
        assert!(!may_cancel(&snapshot, Some(&rescheduled), "worker-a"));
        let mut drifted = snapshot.clone();
        drifted.status = "pending".into();
        drifted.claim_token = None;
        drifted.claim_until = None;
        drifted.claim_fence = 2;
        drifted.version = 4;
        assert!(!may_cancel(&snapshot, Some(&drifted), "worker-a"));
        let mut released = snapshot.clone();
        released.status = "pending".into();
        released.claim_token = None;
        released.claim_until = None;
        released.version = 3;
        released.updated_at = 700;
        assert!(may_cancel(&snapshot, Some(&released), "worker-a"));
        let mut cancelled = migrated.clone();
        cancelled.status = "cancelled".into();
        cancelled.cancelled_at = Some(800);
        assert!(!may_cancel(&snapshot, Some(&cancelled), "worker-a"));
        assert_eq!(
            stored_state(&snapshot, &cancelled, "worker-a", 800),
            Stored::Stale
        );
        let mut node_migrated = released.clone();
        node_migrated.node_id = "other".into();
        assert!(!may_cancel(&snapshot, Some(&node_migrated), "worker-a"));
    }

    #[test]
    fn cancelled_from_pending_keeps_lineage_for_prior_claimant() {
        let snapshot = claimed();
        let mut cancelled = snapshot.clone();
        cancelled.status = "cancelled".into();
        cancelled.claim_token = None;
        cancelled.claim_until = None;
        cancelled.version = 4;
        cancelled.cancelled_at = Some(700);
        assert_eq!(
            stored_state(&snapshot, &cancelled, "worker-a", 700),
            Stored::Cancelled
        );
        assert_eq!(
            stored_state(&snapshot, &cancelled, "worker-a", 699),
            Stored::Stale
        );
        assert!(may_cancel(&snapshot, Some(&cancelled), "worker-a"));
        let mut rescheduled = cancelled.clone();
        rescheduled.due_at = 900;
        assert_eq!(
            stored_state(&snapshot, &rescheduled, "worker-a", 700),
            Stored::Stale
        );
        assert!(!may_cancel(&snapshot, Some(&rescheduled), "worker-a"));
        let mut node_migrated = cancelled.clone();
        node_migrated.node_id = "other".into();
        assert_eq!(
            stored_state(&snapshot, &node_migrated, "worker-a", 700),
            Stored::Stale
        );
        assert!(!may_cancel(&snapshot, Some(&node_migrated), "worker-a"));
    }

    #[test]
    fn rescheduled_timer_with_same_node_stays_uncancellable_by_prior_claimant() {
        let snapshot = claimed();
        let mut rescheduled = snapshot.clone();
        rescheduled.due_at = 900;
        rescheduled.version = 3;
        rescheduled.updated_at = 700;
        assert!(!may_cancel(&snapshot, Some(&rescheduled), "worker-a"));
        assert_eq!(
            stored_state(&snapshot, &rescheduled, "worker-a", 600),
            Stored::Stale
        );
        let mut fired = rescheduled.clone();
        fired.status = "fired".into();
        fired.claim_until = None;
        fired.fired_at = Some(700);
        assert!(!may_cancel(&snapshot, Some(&fired), "worker-a"));
    }

    #[test]
    fn duplicate_fired_replay_survives_committed_downstream_cursor_move() {
        let mut fired = claimed();
        fired.status = "fired".into();
        fired.claim_until = None;
        fired.fired_at = Some(600);
        fired.version = 3;
        fired.updated_at = 600;
        let gate = stored_gate(&fired, Some(&fired.clone()), "worker-a", 600);
        assert_eq!(gate, Stored::Duplicate);
        assert_eq!(
            run_state("running", Some("e"), "wait"),
            RunState::CursorMismatch
        );
        assert!(allows_replay(gate));
        assert!(!allows_replay(Stored::Current));
        assert!(!allows_replay(Stored::Cancelled));
        assert!(!allows_replay(Stored::Stale));
        assert!(!allows_replay(Stored::Missing));
    }

    #[test]
    fn cursor_mismatch_settles_only_replayed_duplicate_and_defers_claimed() {
        let snapshot = claimed();
        let mut duplicate = snapshot.clone();
        duplicate.status = "fired".into();
        duplicate.claim_until = None;
        duplicate.version = 3;
        duplicate.fired_at = Some(600);
        duplicate.updated_at = 600;
        let gate = stored_state(&snapshot, &duplicate, "worker-a", 600);
        assert_eq!(gate, Stored::Duplicate);
        assert!(!cursor_settles_replay(false, gate));
        assert!(cursor_defers(false, gate));
        assert!(cursor_settles_replay(true, gate));
        assert!(!cursor_defers(true, gate));
        assert!(cursor_defers(false, Stored::Current));
        assert!(!cursor_defers(true, Stored::Current));
        assert!(!cursor_settles_replay(false, Stored::Current));
        assert!(!cursor_settles_replay(true, Stored::Current));
        assert!(!cursor_defers(false, Stored::Stale));
        assert!(!cursor_defers(true, Stored::Stale));
        assert!(!cursor_defers(false, Stored::Missing));
        assert!(!cursor_defers(true, Stored::Missing));
        assert!(!cursor_settles_replay(false, Stored::Stale));
        assert!(!cursor_settles_replay(true, Stored::Stale));
        assert!(!cursor_settles_replay(false, Stored::Missing));
        assert!(!cursor_settles_replay(true, Stored::Missing));
        assert!(!cursor_settles_replay(false, Stored::Cancelled));
        assert!(!cursor_settles_replay(true, Stored::Cancelled));
    }

    fn migrated_run(version: i64, pin_revision: u64, graph_id: &str) -> GraphRun {
        let document = GraphDocument::parse(
            "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"wait\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"wait\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"wait\",\"to\":\"e\",\"kind\":\"next\"}]}",
        )
        .unwrap();
        let pin = GraphPin::from_document(graph_id, pin_revision, &document).unwrap();
        let checkpoint = CheckpointState::new(
            CheckpointScope::new("company-1", "run-1").unwrap(),
            pin,
            "wait",
        )
        .unwrap();
        GraphRun {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
            start_node: "s".into(),
            version,
            status: "paused".into(),
            cursor_node: Some("wait".into()),
            cursor_seq: 0,
            lease_token: None,
            lease_fence: 0,
            lease_until: None,
            created_at: 100,
            updated_at: 400,
            checkpoint,
        }
    }

    #[test]
    fn superseded_pin_is_not_current_for_late_wake() {
        let scope = run_scope(&claimed());
        assert!(run_current(&migrated_run(2, 2, "approve"), &scope));
        assert!(!run_current(&migrated_run(3, 2, "approve"), &scope));
        assert!(!run_current(&migrated_run(1, 2, "approve"), &scope));
        assert!(!run_current(&migrated_run(2, 2, "other"), &scope));
    }

    #[test]
    fn same_suspension_accepts_only_our_lease_bump_on_waiting_run() {
        let mut loaded = migrated_run(2, 2, "approve");
        loaded.cursor_seq = 3;
        loaded.lease_fence = 2;
        let mut acquired = loaded.clone();
        acquired.cursor_seq = 4;
        acquired.lease_fence = 3;
        assert!(same_suspension(&loaded, &acquired));
        acquired.lease_fence = 4;
        assert!(!same_suspension(&loaded, &acquired));
        acquired.lease_fence = 3;
        acquired.cursor_seq = 6;
        assert!(!same_suspension(&loaded, &acquired));
    }

    #[test]
    fn same_suspension_accepts_release_and_acquire_bumps_on_running_run() {
        let mut loaded = migrated_run(2, 2, "approve");
        let scope = loaded.checkpoint.scope().clone();
        let running = loaded
            .checkpoint
            .acquire_lease(0, &scope)
            .unwrap();
        loaded.checkpoint = running;
        loaded.cursor_seq = 1;
        loaded.lease_fence = 1;
        let mut acquired = loaded.clone();
        let released = acquired
            .checkpoint
            .release_lease(1, acquired.checkpoint.scope(), 1)
            .unwrap();
        let scope = released.scope().clone();
        acquired.checkpoint = released.acquire_lease(2, &scope).unwrap();
        acquired.cursor_seq = 3;
        acquired.lease_fence = 2;
        assert!(same_suspension(&loaded, &acquired));
    }

    #[test]
    fn same_suspension_rejects_step_completed_since_load_at_same_node() {
        let mut loaded = migrated_run(2, 2, "approve");
        loaded.cursor_seq = 3;
        loaded.lease_fence = 2;
        let scope = loaded.checkpoint.scope().clone();
        let running = loaded
            .checkpoint
            .acquire_lease(0, &scope)
            .unwrap();
        let stepped = running
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "wait",
                key: "k-wait",
                output: "out-wait",
                next_node: Some("wait"),
            })
            .unwrap();
        assert_eq!(stepped.current_node(), Some("wait"));
        let mut acquired = loaded.clone();
        acquired.checkpoint = stepped;
        acquired.cursor_seq = 4;
        acquired.lease_fence = 3;
        assert!(!same_suspension(&loaded, &acquired));
    }

    #[tokio::test]
    async fn wake_due_once_rejects_invalid_config_and_clock_before_transaction() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use erpx_platform_shared_server::public::TimestampMillis;

        struct FixedClock(i64);

        impl Clock for FixedClock {
            fn now(&self) -> TimestampMillis {
                TimestampMillis::new(self.0)
            }
        }

        let url =
            DatabaseConfig::from_url("postgres://user@localhost/graph_wake_test").unwrap();
        let pool = connect_pool_lazy(&url, PoolLimits::default()).unwrap();
        pool.close().await;
        let mut bad = config();
        bad.limit = 0;
        match wake_due_once(&pool, &FixedClock(600), &bad).await {
            Err(Error::Business(error)) => assert_eq!(error.code, "GRAPH_WAKE_INVALID"),
            other => panic!("expected invalid config, got {other:?}"),
        }
        match wake_due_once(&pool, &FixedClock(0), &config()).await {
            Err(Error::Business(error)) => assert_eq!(error.code, "GRAPH_WAKE_INVALID"),
            other => panic!("expected invalid clock, got {other:?}"),
        }
    }
}

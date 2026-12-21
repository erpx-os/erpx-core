use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::graph_run::{GraphRunScope, PgGraphRunStore};
use erpx_workflow_server::public::graph_timer::{
    GraphTimer, GraphTimerComplete, GraphTimerScope, PgGraphTimerStore,
};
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
    let held = timer.claim_until.is_some_and(|until| until > authoritative_now);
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
    let version_current = stored.version == snapshot.version;
    let version_after = snapshot.version.checked_add(1) == Some(stored.version);
    match stored.status.as_str() {
        "cancelled"
            if own
                && (version_current || version_after)
                && stored.cancelled_at.is_some_and(|at| at <= now) =>
        {
            Stored::Cancelled
        }
        "claimed"
            if own
                && version_current
                && stored.due_at == snapshot.due_at
                && stored.claim_until.is_some_and(|until| until > now) =>
        {
            Stored::Current
        }
        "fired"
            if own
                && (version_current || version_after)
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RunState {
    Ready,
    Terminal,
    CursorMismatch,
}

fn run_state(status: &str, cursor: Option<&str>, node_id: &str) -> RunState {
    if matches!(status, "completed" | "failed" | "cancelled") {
        RunState::Terminal
    } else if cursor != Some(node_id) {
        RunState::CursorMismatch
    } else {
        RunState::Ready
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ErrKind {
    LeaseHeld,
    TimerCancelled,
    RunTerminated,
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
        Some("GRAPH_RUN_STALE_VERSION" | "GRAPH_RUN_LEASE_STALE" | "GRAPH_RUN_REVISION_CONFLICT") => {
            ErrKind::Stale
        }
        Some("GRAPH_TIMER_NOT_FOUND") => ErrKind::NotFound,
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
            &timer.scope(),
            &timer.timer_key,
            worker_id,
            timer.claim_fence,
            timer.version,
            now,
            None,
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
            &timer.scope(),
            &timer.timer_key,
            worker_id,
            timer.claim_fence,
            timer.version,
            now,
        )
        .await
    {
        Ok((_, GraphTimerComplete::Replayed)) => {
            Ok(report(timer, WakeKind::ResumedReplayed, None))
        }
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
                cancel_claim(timers, connection, timer, now).await?;
                Ok(report(
                    timer,
                    WakeKind::Cancelled {
                        reason: CancelReason::RunTerminated,
                    },
                    None,
                ))
            }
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
    let run = match runs.load(connection, &scope).await {
        Ok(Some(run)) => run,
        Ok(None) => {
            cancel_claim(timers, connection, timer, now).await?;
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
    match run_state(&run.status, run.cursor_node.as_deref(), &timer.node_id) {
        RunState::Terminal => {
            cancel_claim(timers, connection, timer, now).await?;
            return Ok(report(
                timer,
                WakeKind::Cancelled {
                    reason: CancelReason::RunTerminated,
                },
                None,
            ));
        }
        RunState::CursorMismatch if !replayed => {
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
    let stored = timers
        .load(connection, &timer.scope(), &timer.timer_key)
        .await?;
    let gate = stored_gate(timer, stored.as_ref(), &config.worker_id, now);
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
                cancel_claim(timers, connection, timer, now).await?;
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
    match run_state(
        &acquired.status,
        acquired.cursor_node.as_deref(),
        &timer.node_id,
    ) {
        RunState::Terminal => {
            rollback_lease(runs, connection, &scope, config, now).await?;
            cancel_claim(timers, connection, timer, now).await?;
            return Ok(report(
                timer,
                WakeKind::Cancelled {
                    reason: CancelReason::RunTerminated,
                },
                None,
            ));
        }
        RunState::CursorMismatch if !replayed => {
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
            &timer.scope(),
            &timer.timer_key,
            &config.worker_id,
            timer.claim_fence,
            timer.version,
            now,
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
                cancel_claim(timers, connection, timer, now).await?;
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
        assert_eq!(
            run_state("running", Some("wait"), "wait"),
            RunState::Ready
        );
        assert_eq!(
            run_state("running", Some("other"), "wait"),
            RunState::CursorMismatch
        );
        assert_eq!(run_state("running", None, "wait"), RunState::CursorMismatch);
        assert_eq!(run_state("completed", Some("wait"), "wait"), RunState::Terminal);
        assert_eq!(run_state("failed", Some("wait"), "wait"), RunState::Terminal);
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
    fn stale_graph_version_maps_to_stale_not_propagated() {
        assert_eq!(
            err_kind(&err("GRAPH_RUN_STALE_VERSION")),
            ErrKind::Stale
        );
        assert_eq!(
            err_kind(&err("GRAPH_RUN_LEASE_STALE")),
            ErrKind::Stale
        );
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
}

use crate::graph_outbox::graph_entitlement::bound_target;
use crate::graph_outbox::{GraphOutboxIntent, PlannedIntent, StoredIntent, load_intent, plan};
use crate::graph_reconcile::{ReceiptProbe, ReconcileRequest, Resolution, note_unknown, reconcile};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::graph_recovery::{
    CompensationCommand, CompensationScope, GRAPH_RECOVERY_MAX_ACTIONS, ManualItem,
    ManualItemReason, Outcome, ProbeResult, RecoveryDecision, RecoveryState, plan_compensation,
};
use erpx_workflow_server::public::graph_run::GraphRunScope;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{future::Future, pin::Pin};

pub type ActionFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Outcome, BusinessError>> + Send + 'a>>;
pub type CompensateFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>>;
pub type LedgerError = PgTransactionError<BusinessError>;

const COMPENSATION_EVENT: &str = "graph.compensation";
const AGGREGATE_TYPE: &str = "graph_run";
const MAX_CLOCK: i64 = 9_007_199_254_740_991;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_INVALID",
        "A scoped recovery request with stable owner, action, node, attempt, and time is required.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_RECOVERY_SCOPE_MISMATCH",
        "The recovery scope does not match the recovery state scope.",
    )
}

fn ledger_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RECOVERY_LEDGER_CONFLICT",
        "A different payload already exists for this compensation key.",
    )
}

fn ledger_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_RECOVERY_LEDGER_UNAVAILABLE",
        "The durable compensation ledger is unavailable.",
    )
}

fn ledger_business(error: LedgerError) -> BusinessError {
    match error {
        LedgerError::Business(error) => error,
        LedgerError::Persistence(_) => ledger_unavailable(),
    }
}

fn compensation_blocked() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECOVERY_COMPENSATION_BLOCKED",
        "Resolve unknown action outcomes before planning compensation.",
    )
}

fn retry_blocked() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RECOVERY_RETRY_BLOCKED",
        "Resolve unknown action outcomes before retrying another action.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn ok_key(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 123
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn stale_revision() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RECOVERY_STALE_REVISION",
        "The recovery state is not at the expected revision.",
    )
}

fn definitive(error: &BusinessError) -> bool {
    matches!(
        error.kind,
        FailureKind::InvalidInput
            | FailureKind::Unauthenticated
            | FailureKind::Forbidden
            | FailureKind::NotFound
            | FailureKind::Conflict
    )
}

fn check_revision(state: &RecoveryState, expected: u64) -> Result<(), BusinessError> {
    if state.revision() != expected {
        return Err(stale_revision());
    }
    Ok(())
}

fn preflight(
    state: &RecoveryState,
    request: &RetryRequest,
    attempt: u32,
) -> Result<(), BusinessError> {
    if !ok_key(&request.action_key) || !ok_id(&request.node_id) || attempt == 0 {
        return Err(invalid());
    }
    if state
        .records()
        .iter()
        .any(|record| record.key() != request.action_key && record.outcome() == Outcome::Unknown)
    {
        return Err(retry_blocked());
    }
    match state.record(&request.action_key) {
        None => {
            if attempt == 1 {
                Ok(())
            } else {
                Err(invalid())
            }
        }
        Some(record) => {
            if record.node_id() != request.node_id || record.reversible() != request.reversible {
                return Err(invalid());
            }
            if attempt != record.attempts() + 1 {
                return Err(invalid());
            }
            match record.outcome() {
                Outcome::ConfirmedFailure if record.attempts() < state.policy().max_attempts() => {
                    Ok(())
                }
                _ => Err(invalid()),
            }
        }
    }
}

fn manual_items(state: &RecoveryState) -> Vec<ManualItem> {
    state
        .inbox()
        .iter()
        .filter(|item| {
            !(item.reason() == ManualItemReason::UnknownOutcome
                && state
                    .record(item.action_key())
                    .map(|record| record.outcome())
                    != Some(Outcome::Unknown))
        })
        .cloned()
        .collect()
}

fn bind(state: &RecoveryState, scope: &GraphRunScope) -> Result<(), BusinessError> {
    scope.validate()?;
    if state.tenant_id() != scope.company.as_str() || state.flow_id() != scope.workflow {
        return Err(scope_mismatch());
    }
    Ok(())
}

fn bind_key(key: &str, expected: &str) -> Result<(), BusinessError> {
    if key == expected {
        Ok(())
    } else {
        Err(invalid())
    }
}

fn bind_decision(decision: &RecoveryDecision, expected: &str) -> Result<(), BusinessError> {
    let key = match decision {
        RecoveryDecision::Settled { action_key } => action_key,
        RecoveryDecision::Retry {
            action_key,
            next_attempt: _,
            delay_ms: _,
        } => action_key,
        RecoveryDecision::ProbeReceipt { action_key } => action_key,
        RecoveryDecision::ManualReview {
            action_key,
            reason: _,
        } => action_key,
    };
    bind_key(key, expected)
}

#[derive(Clone, Debug, PartialEq)]
pub struct RetryRequest {
    pub scope: GraphRunScope,
    pub owner_id: String,
    pub action_key: String,
    pub node_id: String,
    pub reversible: bool,
    pub first_attempt: u32,
    pub expected_revision: u64,
    pub now: i64,
}

impl RetryRequest {
    pub fn validate(&self) -> Result<(), BusinessError> {
        self.scope.validate()?;
        if ok_id(&self.owner_id)
            && ok_key(&self.action_key)
            && ok_id(&self.node_id)
            && self.first_attempt >= 1
            && self.now > 0
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttemptReport {
    pub attempt: u32,
    pub outcome: Outcome,
    pub retry_delay_ms: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetryStatus {
    Settled,
    ManualReview { reason: ManualItemReason },
    ProbePending,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RetrySummary {
    pub action_key: String,
    pub status: RetryStatus,
    pub attempts: Vec<AttemptReport>,
}

pub trait RetryActionPort: Send {
    fn execute<'a>(
        &'a mut self,
        owner_id: &'a str,
        action_key: &'a str,
        node_id: &'a str,
        attempt: u32,
    ) -> ActionFuture<'a>;
}

#[derive(Debug, Eq, PartialEq)]
enum UnknownResolution {
    Settled,
    Retry { next_attempt: u32 },
    Manual { reason: ManualItemReason },
    Pending,
}

fn decision_resolution(decision: RecoveryDecision) -> UnknownResolution {
    match decision {
        RecoveryDecision::Settled { .. } => UnknownResolution::Settled,
        RecoveryDecision::Retry { next_attempt, .. } => UnknownResolution::Retry { next_attempt },
        RecoveryDecision::ManualReview { reason, .. } => UnknownResolution::Manual { reason },
        RecoveryDecision::ProbeReceipt { .. } => UnknownResolution::Pending,
    }
}

const RETRY_EVENT: &str = "graph.retry_attempt";

#[derive(Clone, Debug, PartialEq)]
pub struct AttemptIntent {
    pub scope: GraphRunScope,
    pub owner_id: String,
    pub action_key: String,
    pub node_id: String,
    pub attempt: u32,
}

impl AttemptIntent {
    pub fn validate(&self) -> Result<(), BusinessError> {
        self.scope.validate()?;
        if ok_id(&self.owner_id)
            && ok_key(&self.action_key)
            && ok_id(&self.node_id)
            && self.attempt >= 1
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    fn step_key(&self) -> String {
        format!("retry:{}:{}", self.action_key, self.attempt)
    }
}

pub trait AttemptLedger: Send {
    fn contains<'a>(
        &'a mut self,
        intent: &'a AttemptIntent,
    ) -> Pin<Box<dyn Future<Output = Result<bool, LedgerError>> + Send + 'a>>;

    fn record<'a>(
        &'a mut self,
        intent: &'a AttemptIntent,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>>;

    fn claim<'a>(
        &'a mut self,
        intent: &'a AttemptIntent,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<bool, LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            if self.contains(intent).await? {
                return Ok(false);
            }
            self.record(intent, now).await?;
            Ok(true)
        })
    }

    fn release<'a>(
        &'a mut self,
        intent: &'a AttemptIntent,
    ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>>;
}

fn planned_attempt(intent: &AttemptIntent) -> Result<PlannedIntent, LedgerError> {
    intent.validate().map_err(LedgerError::Business)?;
    let step_key = intent.step_key();
    let payload = serde_json::json!({
        "actionKey": intent.action_key,
        "attempt": intent.attempt,
        "nodeId": intent.node_id,
        "ownerId": intent.owner_id,
        "target_company_id": intent.scope.company.as_str(),
    });
    let planned = plan(&GraphOutboxIntent {
        scope: intent.scope.clone(),
        node_id: intent.node_id.clone(),
        step_key,
        event_type: RETRY_EVENT.to_string(),
        command_id: intent.step_key(),
        payload: payload.to_string(),
    })?;
    if bound_target(&planned.payload).ok() != Some(intent.scope.company.clone()) {
        return Err(invalid().into());
    }
    Ok(planned)
}

async fn load_planned(
    pool: &PgPool,
    scope: &GraphRunScope,
    planned: &PlannedIntent,
    aggregate_id: &str,
) -> Result<Option<StoredIntent>, LedgerError> {
    let mut connection = pool.acquire().await?;
    match load_intent(&mut connection, scope, &planned.id).await? {
        None => Ok(None),
        Some(stored) if ledger_replay(&stored, planned, aggregate_id) => Ok(Some(stored)),
        Some(_) => Err(ledger_conflict().into()),
    }
}

async fn insert_planned(
    pool: &PgPool,
    scope: &GraphRunScope,
    planned: &PlannedIntent,
    aggregate_id: &str,
    version: i64,
    now: i64,
) -> Result<bool, LedgerError> {
    let mut connection = pool.acquire().await?;
    let inserted = sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at,next_attempt_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&planned.id)
    .bind(&planned.command_id)
    .bind(&planned.event_type)
    .bind(AGGREGATE_TYPE)
    .bind(aggregate_id)
    .bind(version)
    .bind(planned.payload.to_string())
    .bind(now)
    .bind(MAX_CLOCK)
    .execute(&mut *connection)
    .await?;
    if inserted.rows_affected() == 1 {
        return Ok(true);
    }
    match load_intent(&mut connection, scope, &planned.id).await? {
        Some(stored) if ledger_replay(&stored, planned, aggregate_id) => Ok(false),
        _ => Err(ledger_conflict().into()),
    }
}

async fn delete_planned(
    pool: &PgPool,
    scope: &GraphRunScope,
    planned: &PlannedIntent,
    aggregate_id: &str,
) -> Result<(), LedgerError> {
    let mut connection = pool.acquire().await?;
    let stored = match load_intent(&mut connection, scope, &planned.id).await? {
        None => return Ok(()),
        Some(stored) if ledger_replay(&stored, planned, aggregate_id) => stored,
        Some(_) => return Err(ledger_conflict().into()),
    };
    sqlx::query(
        "DELETE FROM outbox_events WHERE id=$1 AND aggregate_type=$2 AND aggregate_id=$3 AND aggregate_version=$4",
    )
    .bind(&planned.id)
    .bind(AGGREGATE_TYPE)
    .bind(aggregate_id)
    .bind(stored.aggregate_version)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

pub struct OutboxAttemptLedger {
    pool: PgPool,
    revision: u64,
}

impl OutboxAttemptLedger {
    pub fn new(pool: PgPool, revision: u64) -> Self {
        Self { pool, revision }
    }
}

impl AttemptLedger for OutboxAttemptLedger {
    fn contains<'a>(
        &'a mut self,
        intent: &'a AttemptIntent,
    ) -> Pin<Box<dyn Future<Output = Result<bool, LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            let planned = planned_attempt(intent)?;
            let aggregate_id = scope_key(&intent.scope);
            Ok(
                load_planned(&self.pool, &intent.scope, &planned, &aggregate_id)
                    .await?
                    .is_some(),
            )
        })
    }

    fn record<'a>(
        &'a mut self,
        intent: &'a AttemptIntent,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            if now <= 0 {
                return Err(invalid().into());
            }
            let planned = planned_attempt(intent)?;
            let aggregate_id = scope_key(&intent.scope);
            let version = i64::try_from(self.revision).map_err(|_| invalid())?;
            insert_planned(
                &self.pool,
                &intent.scope,
                &planned,
                &aggregate_id,
                version,
                now,
            )
            .await?;
            Ok(())
        })
    }

    fn claim<'a>(
        &'a mut self,
        intent: &'a AttemptIntent,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<bool, LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            if now <= 0 {
                return Err(invalid().into());
            }
            let planned = planned_attempt(intent)?;
            let aggregate_id = scope_key(&intent.scope);
            let version = i64::try_from(self.revision).map_err(|_| invalid())?;
            insert_planned(
                &self.pool,
                &intent.scope,
                &planned,
                &aggregate_id,
                version,
                now,
            )
            .await
        })
    }

    fn release<'a>(
        &'a mut self,
        intent: &'a AttemptIntent,
    ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            let planned = planned_attempt(intent)?;
            let aggregate_id = scope_key(&intent.scope);
            delete_planned(&self.pool, &intent.scope, &planned, &aggregate_id).await
        })
    }
}

fn summary(
    request: &RetryRequest,
    status: RetryStatus,
    attempts: Vec<AttemptReport>,
) -> RetrySummary {
    RetrySummary {
        action_key: request.action_key.clone(),
        status,
        attempts,
    }
}

fn resolution_resolution(
    resolution: Resolution,
    expected: &str,
) -> Result<UnknownResolution, BusinessError> {
    match resolution {
        Resolution::Settled { action_key, .. } => {
            bind_key(&action_key, expected)?;
            Ok(UnknownResolution::Settled)
        }
        Resolution::ConfirmedFailure {
            action_key, decision, ..
        } => {
            bind_key(&action_key, expected)?;
            bind_decision(&decision, expected)?;
            Ok(decision_resolution(decision))
        }
        Resolution::Escalated { action_key, .. } => {
            bind_key(&action_key, expected)?;
            Ok(UnknownResolution::Manual {
                reason: ManualItemReason::UnknownOutcome,
            })
        }
        Resolution::PendingProbe { action_key } => {
            bind_key(&action_key, expected)?;
            Ok(UnknownResolution::Pending)
        }
        Resolution::Duplicate { decision } => {
            bind_decision(&decision, expected)?;
            Ok(decision_resolution(decision))
        }
    }
}

async fn resolve_unknown(
    state: &mut RecoveryState,
    probe: Option<&dyn ReceiptProbe>,
    request: &RetryRequest,
    attempt: u32,
) -> Result<UnknownResolution, BusinessError> {
    let note = ReconcileRequest {
        scope: request.scope.clone(),
        owner_id: request.owner_id.clone(),
        action_key: request.action_key.clone(),
        node_id: request.node_id.clone(),
        reversible: request.reversible,
        attempt,
        expected_revision: state.revision(),
        now: request.now,
    };
    let noted = note_unknown(state, &note)?;
    let Some(probe) = probe else {
        return resolution_resolution(noted, &request.action_key);
    };
    let mut probe_request = note;
    probe_request.expected_revision = state.revision();
    resolution_resolution(
        reconcile(state, probe, &probe_request)?,
        &request.action_key,
    )
}

pub async fn run_retry<P: RetryActionPort, L: AttemptLedger>(
    state: &mut RecoveryState,
    port: &mut P,
    probe: Option<&dyn ReceiptProbe>,
    ledger: &mut L,
    request: &RetryRequest,
) -> Result<RetrySummary, BusinessError> {
    request.validate()?;
    bind(state, &request.scope)?;
    check_revision(state, request.expected_revision)?;
    let mut attempt = request.first_attempt;
    let mut pending_probe = false;
    if let Some(record) = state.record(&request.action_key).cloned() {
        if record.node_id() != request.node_id || record.reversible() != request.reversible {
            return Err(invalid());
        }
        let intent = AttemptIntent {
            scope: request.scope.clone(),
            owner_id: request.owner_id.clone(),
            action_key: request.action_key.clone(),
            node_id: record.node_id().to_string(),
            attempt: record.attempts(),
        };
        if !ledger.contains(&intent).await.map_err(ledger_business)? {
            return Err(scope_mismatch());
        }
        match record.outcome() {
            Outcome::ConfirmedSuccess => {
                let decision = state.record_attempt(
                    &request.action_key,
                    &request.node_id,
                    request.reversible,
                    record.attempts(),
                    Outcome::ConfirmedSuccess,
                )?;
                bind_decision(&decision, &request.action_key)?;
                match decision {
                    RecoveryDecision::Retry {
                        next_attempt,
                        delay_ms: _,
                        ..
                    } => {
                        attempt = next_attempt;
                    }
                    RecoveryDecision::ManualReview { reason, .. } => {
                        return Ok(summary(
                            request,
                            RetryStatus::ManualReview { reason },
                            Vec::new(),
                        ));
                    }
                    RecoveryDecision::Settled { .. } => {
                        return Ok(summary(request, RetryStatus::Settled, Vec::new()));
                    }
                    RecoveryDecision::ProbeReceipt { .. } => {
                        return Ok(summary(request, RetryStatus::ProbePending, Vec::new()));
                    }
                }
            }
            Outcome::Unknown => {
                attempt = record.attempts();
                pending_probe = true;
            }
            Outcome::ConfirmedFailure if probe.is_some() => {
                attempt = record.attempts();
                pending_probe = true;
            }
            Outcome::ConfirmedFailure => {
                let decision = state.record_attempt(
                    &request.action_key,
                    &request.node_id,
                    request.reversible,
                    record.attempts(),
                    Outcome::ConfirmedFailure,
                )?;
                bind_decision(&decision, &request.action_key)?;
                match decision {
                    RecoveryDecision::Retry {
                        next_attempt,
                        delay_ms: _,
                        ..
                    } => {
                        attempt = next_attempt;
                    }
                    RecoveryDecision::ManualReview { reason, .. } => {
                        return Ok(summary(
                            request,
                            RetryStatus::ManualReview { reason },
                            Vec::new(),
                        ));
                    }
                    RecoveryDecision::Settled { .. } => {
                        return Ok(summary(request, RetryStatus::Settled, Vec::new()));
                    }
                    RecoveryDecision::ProbeReceipt { .. } => {
                        return Ok(summary(request, RetryStatus::ProbePending, Vec::new()));
                    }
                }
            }
        }
    } else if attempt != 1 {
        return Err(invalid());
    }
    if pending_probe {
        return match resolve_unknown(state, probe, request, attempt).await? {
            UnknownResolution::Settled => Ok(summary(request, RetryStatus::Settled, Vec::new())),
            UnknownResolution::Retry { next_attempt } => {
                run_retry_from(
                    state,
                    port,
                    probe,
                    ledger,
                    request,
                    next_attempt,
                    Vec::new(),
                )
                .await
            }
            UnknownResolution::Manual { reason } => Ok(summary(
                request,
                RetryStatus::ManualReview { reason },
                Vec::new(),
            )),
            UnknownResolution::Pending => {
                Ok(summary(request, RetryStatus::ProbePending, Vec::new()))
            }
        };
    }
    run_retry_from(state, port, probe, ledger, request, attempt, Vec::new()).await
}

async fn run_retry_from<P: RetryActionPort, L: AttemptLedger>(
    state: &mut RecoveryState,
    port: &mut P,
    probe: Option<&dyn ReceiptProbe>,
    ledger: &mut L,
    request: &RetryRequest,
    mut attempt: u32,
    mut reports: Vec<AttemptReport>,
) -> Result<RetrySummary, BusinessError> {
    let max_executions = state.policy().max_attempts() as usize + 1;
    let mut executions = 0usize;
    loop {
        if executions >= max_executions {
            return Err(invalid());
        }
        executions += 1;
        preflight(state, request, attempt)?;
        let intent = AttemptIntent {
            scope: request.scope.clone(),
            owner_id: request.owner_id.clone(),
            action_key: request.action_key.clone(),
            node_id: request.node_id.clone(),
            attempt,
        };
        if !ledger
            .claim(&intent, request.now)
            .await
            .map_err(ledger_business)?
        {
            match resolve_unknown(state, probe, request, attempt).await? {
                UnknownResolution::Settled => {
                    return Ok(summary(request, RetryStatus::Settled, reports));
                }
                UnknownResolution::Retry { next_attempt } => {
                    attempt = next_attempt;
                    continue;
                }
                UnknownResolution::Manual { reason } => {
                    return Ok(summary(
                        request,
                        RetryStatus::ManualReview { reason },
                        reports,
                    ));
                }
                UnknownResolution::Pending => {
                    return Ok(summary(request, RetryStatus::ProbePending, reports));
                }
            }
        }
        let outcome = match port
            .execute(
                &request.owner_id,
                &request.action_key,
                &request.node_id,
                attempt,
            )
            .await
        {
            Ok(outcome) => outcome,
            Err(error) if definitive(&error) => {
                ledger.release(&intent).await.map_err(ledger_business)?;
                return Err(error);
            }
            Err(_) => Outcome::Unknown,
        };
        if outcome == Outcome::Unknown {
            reports.push(AttemptReport {
                attempt,
                outcome,
                retry_delay_ms: None,
            });
            match resolve_unknown(state, probe, request, attempt).await? {
                UnknownResolution::Settled => {
                    return Ok(summary(request, RetryStatus::Settled, reports));
                }
                UnknownResolution::Retry { next_attempt } => {
                    attempt = next_attempt;
                    continue;
                }
                UnknownResolution::Manual { reason } => {
                    return Ok(summary(
                        request,
                        RetryStatus::ManualReview { reason },
                        reports,
                    ));
                }
                UnknownResolution::Pending => {
                    return Ok(summary(request, RetryStatus::ProbePending, reports));
                }
            }
        }
        let decision = state.record_attempt(
            &request.action_key,
            &request.node_id,
            request.reversible,
            attempt,
            outcome,
        )?;
        bind_decision(&decision, &request.action_key)?;
        match decision {
            RecoveryDecision::Settled { action_key } => {
                debug_assert_eq!(action_key, request.action_key);
                reports.push(AttemptReport {
                    attempt,
                    outcome,
                    retry_delay_ms: None,
                });
                return Ok(summary(request, RetryStatus::Settled, reports));
            }
            RecoveryDecision::Retry {
                action_key,
                next_attempt,
                delay_ms,
            } => {
                debug_assert_eq!(action_key, request.action_key);
                reports.push(AttemptReport {
                    attempt,
                    outcome,
                    retry_delay_ms: Some(delay_ms),
                });
                if probe.is_some() {
                    match resolve_unknown(state, probe, request, attempt).await? {
                        UnknownResolution::Settled => {
                            return Ok(summary(request, RetryStatus::Settled, reports));
                        }
                        UnknownResolution::Retry { next_attempt } => {
                            attempt = next_attempt;
                        }
                        UnknownResolution::Manual { reason } => {
                            return Ok(summary(
                                request,
                                RetryStatus::ManualReview { reason },
                                reports,
                            ));
                        }
                        UnknownResolution::Pending => {
                            return Ok(summary(request, RetryStatus::ProbePending, reports));
                        }
                    }
                } else {
                    attempt = next_attempt;
                }
            }
            RecoveryDecision::ManualReview { action_key, reason } => {
                debug_assert_eq!(action_key, request.action_key);
                reports.push(AttemptReport {
                    attempt,
                    outcome,
                    retry_delay_ms: None,
                });
                return Ok(summary(
                    request,
                    RetryStatus::ManualReview { reason },
                    reports,
                ));
            }
            RecoveryDecision::ProbeReceipt { action_key } => {
                debug_assert_eq!(action_key, request.action_key);
                reports.push(AttemptReport {
                    attempt,
                    outcome,
                    retry_delay_ms: None,
                });
                return Ok(summary(request, RetryStatus::ProbePending, reports));
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompensationIntent {
    pub scope: GraphRunScope,
    pub owner_id: String,
    pub failed_key: String,
    pub action_key: String,
    pub node_id: String,
    pub compensation_key: String,
}

impl CompensationIntent {
    pub fn validate(&self) -> Result<(), BusinessError> {
        self.scope.validate()?;
        if ok_id(&self.owner_id)
            && ok_key(&self.failed_key)
            && ok_key(&self.action_key)
            && ok_id(&self.node_id)
            && self.compensation_key == format!("comp:{}", self.action_key)
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompensationClaim {
    Claimed,
    Pending,
    Complete,
}

pub trait CompensationLedger: Send {
    fn contains<'a>(
        &'a mut self,
        intent: &'a CompensationIntent,
    ) -> Pin<Box<dyn Future<Output = Result<bool, LedgerError>> + Send + 'a>>;

    fn record<'a>(
        &'a mut self,
        intent: &'a CompensationIntent,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>>;

    fn claim<'a>(
        &'a mut self,
        intent: &'a CompensationIntent,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<CompensationClaim, LedgerError>> + Send + 'a>>;

    fn mark_complete<'a>(
        &'a mut self,
        intent: &'a CompensationIntent,
    ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>>;

    fn release<'a>(
        &'a mut self,
        intent: &'a CompensationIntent,
    ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>>;
}

pub trait CompensationPort: Send {
    fn compensate<'a>(&'a mut self, intent: &'a CompensationIntent) -> CompensateFuture<'a>;
}

pub trait CompensationProbe: Send + Sync {
    fn probe_compensation(
        &self,
        intent: &CompensationIntent,
    ) -> Result<ProbeResult, BusinessError>;
}

fn scope_key(scope: &GraphRunScope) -> String {
    let mut bytes: Vec<u8> = Vec::new();
    for part in [
        scope.company.as_str(),
        scope.product.as_str(),
        scope.workflow.as_str(),
        scope.run_key.as_str(),
    ] {
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0);
    }
    let digest = Sha256::digest(&bytes);
    let mut key = String::with_capacity(68);
    key.push_str("gxs:");
    for byte in digest.iter() {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

fn planned(intent: &CompensationIntent) -> Result<PlannedIntent, LedgerError> {
    intent.validate().map_err(LedgerError::Business)?;
    let payload = serde_json::json!({
        "actionKey": intent.action_key,
        "compensationKey": intent.compensation_key,
        "failedKey": intent.failed_key,
        "ownerId": intent.owner_id,
        "scopeKey": scope_key(&intent.scope),
        "target_company_id": intent.scope.company.as_str(),
    });
    let planned = plan(&GraphOutboxIntent {
        scope: intent.scope.clone(),
        node_id: intent.node_id.clone(),
        step_key: intent.compensation_key.clone(),
        event_type: COMPENSATION_EVENT.to_string(),
        command_id: intent.compensation_key.clone(),
        payload: payload.to_string(),
    })?;
    if bound_target(&planned.payload).ok() != Some(intent.scope.company.clone()) {
        return Err(invalid().into());
    }
    Ok(planned)
}

fn ledger_replay(
    stored: &StoredIntent,
    planned: &PlannedIntent,
    aggregate_id: &str,
) -> bool {
    stored.payload == planned.payload
        && stored.command_id == planned.command_id
        && stored.event_type == planned.event_type
        && stored.aggregate_type == AGGREGATE_TYPE
        && stored.aggregate_id == aggregate_id
}

fn planned_complete(payload: &serde_json::Value) -> serde_json::Value {
    let mut complete = payload.clone();
    if let serde_json::Value::Object(map) = &mut complete {
        map.insert(
            "compensationState".to_string(),
            serde_json::Value::String("complete".to_string()),
        );
    }
    complete
}

fn ledger_complete_replay(
    stored: &StoredIntent,
    planned: &PlannedIntent,
    aggregate_id: &str,
) -> bool {
    stored.payload == planned_complete(&planned.payload)
        && stored.command_id == planned.command_id
        && stored.event_type == planned.event_type
        && stored.aggregate_type == AGGREGATE_TYPE
        && stored.aggregate_id == aggregate_id
}

async fn claim_compensation_row(
    pool: &PgPool,
    scope: &GraphRunScope,
    planned: &PlannedIntent,
    aggregate_id: &str,
    version: i64,
    now: i64,
) -> Result<CompensationClaim, LedgerError> {
    let mut connection = pool.acquire().await?;
    let inserted = sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at,next_attempt_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&planned.id)
    .bind(&planned.command_id)
    .bind(&planned.event_type)
    .bind(AGGREGATE_TYPE)
    .bind(aggregate_id)
    .bind(version)
    .bind(planned.payload.to_string())
    .bind(now)
    .bind(MAX_CLOCK)
    .execute(&mut *connection)
    .await?;
    if inserted.rows_affected() == 1 {
        return Ok(CompensationClaim::Claimed);
    }
    match load_intent(&mut connection, scope, &planned.id).await? {
        Some(stored) if ledger_replay(&stored, planned, aggregate_id) => {
            Ok(CompensationClaim::Pending)
        }
        Some(stored) if ledger_complete_replay(&stored, planned, aggregate_id) => {
            Ok(CompensationClaim::Complete)
        }
        _ => Err(ledger_conflict().into()),
    }
}

pub struct OutboxCompensationLedger {
    pool: PgPool,
    revision: u64,
}

impl OutboxCompensationLedger {
    pub fn new(pool: PgPool, revision: u64) -> Self {
        Self { pool, revision }
    }
}

impl CompensationLedger for OutboxCompensationLedger {
    fn contains<'a>(
        &'a mut self,
        intent: &'a CompensationIntent,
    ) -> Pin<Box<dyn Future<Output = Result<bool, LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            let planned = planned(intent)?;
            let aggregate_id = scope_key(&intent.scope);
            let mut connection = self.pool.acquire().await?;
            match load_intent(&mut connection, &intent.scope, &planned.id).await? {
                None => Ok(false),
                Some(stored)
                    if ledger_replay(&stored, &planned, &aggregate_id)
                        || ledger_complete_replay(&stored, &planned, &aggregate_id) =>
                {
                    Ok(true)
                }
                Some(_) => Err(ledger_conflict().into()),
            }
        })
    }

    fn record<'a>(
        &'a mut self,
        intent: &'a CompensationIntent,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            if now <= 0 {
                return Err(invalid().into());
            }
            let planned = planned(intent)?;
            let aggregate_id = scope_key(&intent.scope);
            let version = i64::try_from(self.revision).map_err(|_| invalid())?;
            claim_compensation_row(
                &self.pool,
                &intent.scope,
                &planned,
                &aggregate_id,
                version,
                now,
            )
            .await?;
            Ok(())
        })
    }

    fn claim<'a>(
        &'a mut self,
        intent: &'a CompensationIntent,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<CompensationClaim, LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            if now <= 0 {
                return Err(invalid().into());
            }
            let planned = planned(intent)?;
            let aggregate_id = scope_key(&intent.scope);
            let version = i64::try_from(self.revision).map_err(|_| invalid())?;
            claim_compensation_row(
                &self.pool,
                &intent.scope,
                &planned,
                &aggregate_id,
                version,
                now,
            )
            .await
        })
    }

    fn mark_complete<'a>(
        &'a mut self,
        intent: &'a CompensationIntent,
    ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            let planned = planned(intent)?;
            let aggregate_id = scope_key(&intent.scope);
            let mut connection = self.pool.acquire().await?;
            let stored = match load_intent(&mut connection, &intent.scope, &planned.id).await? {
                Some(stored)
                    if ledger_complete_replay(&stored, &planned, &aggregate_id) =>
                {
                    return Ok(());
                }
                Some(stored) if ledger_replay(&stored, &planned, &aggregate_id) => stored,
                _ => return Err(ledger_conflict().into()),
            };
            let updated = sqlx::query(
                "UPDATE outbox_events SET payload_json=$1 \
                 WHERE id=$2 AND aggregate_type=$3 AND aggregate_id=$4 AND payload_json=$5 AND aggregate_version=$6",
            )
            .bind(planned_complete(&planned.payload).to_string())
            .bind(&planned.id)
            .bind(AGGREGATE_TYPE)
            .bind(&aggregate_id)
            .bind(planned.payload.to_string())
            .bind(stored.aggregate_version)
            .execute(&mut *connection)
            .await?;
            if updated.rows_affected() == 1 {
                return Ok(());
            }
            match load_intent(&mut connection, &intent.scope, &planned.id).await? {
                Some(stored)
                    if ledger_complete_replay(&stored, &planned, &aggregate_id) =>
                {
                    Ok(())
                }
                _ => Err(ledger_conflict().into()),
            }
        })
    }

    fn release<'a>(
        &'a mut self,
        intent: &'a CompensationIntent,
    ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            let planned = planned(intent)?;
            let aggregate_id = scope_key(&intent.scope);
            let mut connection = self.pool.acquire().await?;
            let stored = match load_intent(&mut connection, &intent.scope, &planned.id).await? {
                None => return Ok(()),
                Some(stored)
                    if ledger_complete_replay(&stored, &planned, &aggregate_id) =>
                {
                    return Ok(());
                }
                Some(stored) if ledger_replay(&stored, &planned, &aggregate_id) => stored,
                Some(_) => return Err(ledger_conflict().into()),
            };
            let deleted = sqlx::query(
                "DELETE FROM outbox_events WHERE id=$1 AND aggregate_type=$2 AND aggregate_id=$3 AND payload_json=$4 AND aggregate_version=$5",
            )
            .bind(&planned.id)
            .bind(AGGREGATE_TYPE)
            .bind(&aggregate_id)
            .bind(planned.payload.to_string())
            .bind(stored.aggregate_version)
            .execute(&mut *connection)
            .await?;
            if deleted.rows_affected() == 1 {
                return Ok(());
            }
            match load_intent(&mut connection, &intent.scope, &planned.id).await? {
                None => Ok(()),
                Some(stored)
                    if ledger_complete_replay(&stored, &planned, &aggregate_id) =>
                {
                    Ok(())
                }
                Some(_) => Err(ledger_conflict().into()),
            }
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompensationSummary {
    pub failed_key: String,
    pub executed: Vec<String>,
    pub skipped: Vec<String>,
    pub interrupted: Vec<String>,
    pub blocked: Vec<String>,
    pub manual: Vec<ManualItem>,
    pub complete: bool,
}

fn target_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RECOVERY_COMPENSATION_TARGET_INVALID",
        "Compensation may only target a previously confirmed reversible effect.",
    )
}

fn check_target(
    state: &RecoveryState,
    failed_key: &str,
    command: &CompensationCommand,
) -> Result<(), BusinessError> {
    if command.tenant_id != state.tenant_id()
        || command.flow_id != state.flow_id()
        || command.revision != state.revision()
        || command.failed_key != failed_key
        || command.action_key == failed_key
        || command.action_key.starts_with("comp:")
        || command.compensation_key != format!("comp:{}", command.action_key)
    {
        return Err(target_invalid());
    }
    let failed_index = state
        .records()
        .iter()
        .position(|record| record.key() == failed_key)
        .ok_or_else(target_invalid)?;
    let failed = &state.records()[failed_index];
    if failed.outcome() != Outcome::ConfirmedFailure
        || failed.attempts() < state.policy().max_attempts()
    {
        return Err(target_invalid());
    }
    let target_index = state
        .records()
        .iter()
        .position(|record| record.key() == command.action_key)
        .ok_or_else(target_invalid)?;
    if target_index >= failed_index {
        return Err(target_invalid());
    }
    let target = &state.records()[target_index];
    if target.node_id() != command.node_id
        || target.outcome() != Outcome::ConfirmedSuccess
        || !target.reversible()
    {
        return Err(target_invalid());
    }
    if let Some(receipt) = state.record(&command.compensation_key) {
        if receipt.node_id() != command.node_id {
            return Err(target_invalid());
        }
        match receipt.outcome() {
            Outcome::ConfirmedFailure if receipt.attempts() < state.policy().max_attempts() => {}
            _ => return Err(target_invalid()),
        }
    }
    Ok(())
}

fn record_comp_receipt(
    state: &mut RecoveryState,
    intent: &CompensationIntent,
) -> Result<(), BusinessError> {
    let reversible = state
        .record(&intent.action_key)
        .map(|record| record.reversible())
        .unwrap_or(true);
    let receipt = state.record(&intent.compensation_key).map(|record| {
        (
            record.node_id().to_owned(),
            record.attempts(),
            record.outcome(),
        )
    });
    match receipt {
        None => {
            state.record_attempt(
                &intent.compensation_key,
                &intent.node_id,
                reversible,
                1,
                Outcome::ConfirmedSuccess,
            )?;
        }
        Some((node, _, Outcome::Unknown)) if node == intent.node_id => {
            state.record_probe(&intent.compensation_key, ProbeResult::ConfirmedSuccess)?;
        }
        Some((node, attempts, Outcome::ConfirmedFailure)) if node == intent.node_id => {
            let next = attempts.checked_add(1).ok_or_else(invalid)?;
            state.record_attempt(
                &intent.compensation_key,
                &intent.node_id,
                reversible,
                next,
                Outcome::ConfirmedSuccess,
            )?;
        }
        Some((node, _, Outcome::ConfirmedSuccess)) if node == intent.node_id => {}
        _ => return Err(target_invalid()),
    }
    Ok(())
}

async fn dispatch_compensation<P: CompensationPort, L: CompensationLedger>(
    port: &mut P,
    ledger: &mut L,
    intent: &CompensationIntent,
) -> Result<(), BusinessError> {
    match port.compensate(intent).await {
        Ok(()) => {
            ledger.mark_complete(intent).await.map_err(ledger_business)?;
            Ok(())
        }
        Err(error) if definitive(&error) => {
            ledger.release(intent).await.map_err(ledger_business)?;
            Err(error)
        }
        Err(error) => Err(error),
    }
}

enum CompStep {
    Executed,
    Skipped,
    Interrupted,
}

async fn dispatch_outcome<P: CompensationPort, L: CompensationLedger>(
    port: &mut P,
    ledger: &mut L,
    intent: &CompensationIntent,
) -> Result<CompStep, BusinessError> {
    match dispatch_compensation(port, ledger, intent).await {
        Ok(()) => Ok(CompStep::Executed),
        Err(error) if definitive(&error) => Err(error),
        Err(_) => Ok(CompStep::Interrupted),
    }
}

async fn comp_step<P: CompensationPort, L: CompensationLedger>(
    state: &RecoveryState,
    port: &mut P,
    probe: Option<&dyn CompensationProbe>,
    ledger: &mut L,
    intent: &CompensationIntent,
    command: &CompensationCommand,
    failed_key: &str,
    now: i64,
) -> Result<CompStep, BusinessError> {
    check_target(state, failed_key, command)?;
    let claim = match ledger.claim(intent, now).await.map_err(ledger_business) {
        Ok(claim) => claim,
        Err(error) if definitive(&error) => return Err(error),
        Err(_) => return Ok(CompStep::Interrupted),
    };
    match claim {
        CompensationClaim::Complete => Ok(CompStep::Skipped),
        CompensationClaim::Claimed => dispatch_outcome(port, ledger, intent).await,
        CompensationClaim::Pending => match probe {
            None => Ok(CompStep::Interrupted),
            Some(probe) => match probe.probe_compensation(intent) {
                Err(error) if definitive(&error) => Err(error),
                Err(_) => Ok(CompStep::Interrupted),
                Ok(ProbeResult::ConfirmedSuccess) => {
                    match ledger.mark_complete(intent).await.map_err(ledger_business) {
                        Ok(()) => Ok(CompStep::Skipped),
                        Err(error) if definitive(&error) => Err(error),
                        Err(_) => Ok(CompStep::Interrupted),
                    }
                }
                Ok(ProbeResult::ConfirmedFailure) => {
                    dispatch_outcome(port, ledger, intent).await
                }
                Ok(ProbeResult::Inconclusive) => Ok(CompStep::Interrupted),
            },
        },
    }
}

pub async fn run_compensation<P: CompensationPort, L: CompensationLedger>(
    state: &mut RecoveryState,
    port: &mut P,
    probe: Option<&dyn CompensationProbe>,
    ledger: &mut L,
    scope: &GraphRunScope,
    owner_id: &str,
    expected_revision: u64,
    now: i64,
) -> Result<CompensationSummary, BusinessError> {
    if now <= 0 || !ok_id(owner_id) {
        return Err(invalid());
    }
    bind(state, scope)?;
    check_revision(state, expected_revision)?;
    if let Some(failed_index) = state.records().iter().position(|record| {
        !record.key().starts_with("comp:")
            && record.outcome() == Outcome::ConfirmedFailure
            && record.attempts() >= state.policy().max_attempts()
    }) {
        for record in &state.records()[..failed_index] {
            if record.key().starts_with("comp:")
                && record.outcome() == Outcome::ConfirmedSuccess
                && record.reversible()
            {
                let base = &record.key()["comp:".len()..];
                if base.starts_with("comp:") {
                    return Err(target_invalid());
                }
                let target_index = state
                    .records()
                    .iter()
                    .position(|target| target.key() == base)
                    .ok_or_else(target_invalid)?;
                let target = &state.records()[target_index];
                if target_index >= failed_index
                    || target.node_id() != record.node_id()
                    || target.outcome() != Outcome::ConfirmedSuccess
                    || !target.reversible()
                {
                    return Err(target_invalid());
                }
            }
        }
    }
    let comp_scope = CompensationScope::new(scope.company.as_str(), scope.workflow.as_str())?;
    let outcome = match plan_compensation(
        state,
        &comp_scope,
        expected_revision,
        GRAPH_RECOVERY_MAX_ACTIONS,
    ) {
        Ok(outcome) => outcome,
        Err(error)
            if error.code == "GRAPH_COMPENSATION_PLAN_INVALID"
                && state
                    .records()
                    .iter()
                    .any(|record| record.outcome() == Outcome::Unknown) =>
        {
            return Err(compensation_blocked());
        }
        Err(error) => return Err(error),
    };
    let failed_key = outcome.failed_key.clone();
    let blocked: Vec<String> = outcome
        .reviews
        .iter()
        .filter(|review| review.reason == ManualItemReason::UncompensableIrreversible)
        .map(|review| review.action_key.clone())
        .collect();
    let planned_complete = outcome.complete;
    for record in state.records() {
        if record.outcome() != Outcome::ConfirmedSuccess || !record.key().starts_with("comp:") {
            continue;
        }
        let intent = CompensationIntent {
            scope: scope.clone(),
            owner_id: owner_id.to_string(),
            failed_key: failed_key.clone(),
            action_key: record.key()["comp:".len()..].to_string(),
            node_id: record.node_id().to_string(),
            compensation_key: record.key().to_string(),
        };
        intent.validate()?;
        if !ledger.contains(&intent).await.map_err(ledger_business)? {
            return Err(scope_mismatch());
        }
    }
    let mut executed = Vec::new();
    let mut skipped = Vec::new();
    let mut interrupted = Vec::new();
    let mut reconciled = Vec::new();
    let mut halted = false;
    let mut failure = None;
    for command in outcome.commands {
        let intent = CompensationIntent {
            scope: scope.clone(),
            owner_id: owner_id.to_string(),
            failed_key: command.failed_key.clone(),
            action_key: command.action_key.clone(),
            node_id: command.node_id.clone(),
            compensation_key: command.compensation_key.clone(),
        };
        if let Err(error) = intent.validate() {
            failure = Some(error);
            break;
        }
        if halted {
            continue;
        }
        match comp_step(
            state,
            port,
            probe,
            ledger,
            &intent,
            &command,
            &failed_key,
            now,
        )
        .await
        {
            Err(error) => {
                failure = Some(error);
                break;
            }
            Ok(CompStep::Executed) => {
                executed.push(intent.compensation_key.clone());
                reconciled.push(intent);
            }
            Ok(CompStep::Skipped) => {
                skipped.push(intent.compensation_key.clone());
                reconciled.push(intent);
            }
            Ok(CompStep::Interrupted) => {
                halted = true;
                interrupted.push(intent.compensation_key.clone());
            }
        }
    }
    if let Some(error) = failure {
        for intent in &reconciled {
            let _ = record_comp_receipt(state, intent);
        }
        return Err(error);
    }
    for intent in &reconciled {
        record_comp_receipt(state, intent)?;
    }
    Ok(CompensationSummary {
        failed_key,
        executed,
        skipped,
        interrupted: interrupted.clone(),
        blocked,
        manual: manual_items(state),
        complete: planned_complete && interrupted.is_empty(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;
    use erpx_workflow_server::public::graph_recovery::RetryPolicy;
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::sync::Mutex;

    const NOW: i64 = 1_700_000_000_000;

    fn scope() -> GraphRunScope {
        GraphRunScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
        }
    }

    fn state(max_attempts: u32) -> RecoveryState {
        RecoveryState::new(
            "company-1",
            "approve",
            RetryPolicy::new(max_attempts, 100, 250).unwrap(),
        )
        .unwrap()
    }

    fn request(state: &RecoveryState) -> RetryRequest {
        RetryRequest {
            scope: scope(),
            owner_id: "owner-cmd-1".into(),
            action_key: "k1".into(),
            node_id: "n1".into(),
            reversible: true,
            first_attempt: 1,
            expected_revision: state.revision(),
            now: NOW,
        }
    }

    struct ScriptedPort {
        outcomes: VecDeque<Result<Outcome, BusinessError>>,
        calls: Vec<u32>,
        owners: Vec<String>,
    }

    impl ScriptedPort {
        fn new(outcomes: Vec<Outcome>) -> Self {
            Self {
                outcomes: outcomes.into_iter().map(Ok).collect(),
                calls: Vec::new(),
                owners: Vec::new(),
            }
        }

        fn scripted(results: Vec<Result<Outcome, BusinessError>>) -> Self {
            Self {
                outcomes: results.into(),
                calls: Vec::new(),
                owners: Vec::new(),
            }
        }
    }

    impl RetryActionPort for ScriptedPort {
        fn execute<'a>(
            &'a mut self,
            owner_id: &'a str,
            _action_key: &'a str,
            _node_id: &'a str,
            attempt: u32,
        ) -> ActionFuture<'a> {
            Box::pin(async move {
                self.calls.push(attempt);
                self.owners.push(owner_id.to_string());
                self.outcomes.pop_front().expect("scripted outcome")
            })
        }
    }

    struct ScriptedProbe {
        outcome: ProbeResult,
        calls: Mutex<usize>,
        attempts: Mutex<Vec<u32>>,
    }

    impl ReceiptProbe for ScriptedProbe {
        fn probe(
            &self,
            request: &ReconcileRequest,
        ) -> Result<crate::graph_reconcile::OwnerReceipt, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            self.attempts.lock().unwrap().push(request.attempt);
            Ok(crate::graph_reconcile::OwnerReceipt {
                scope: request.scope.clone(),
                owner_id: request.owner_id.clone(),
                receipt_id: "rcpt-1".into(),
                action_key: request.action_key.clone(),
                node_id: request.node_id.clone(),
                attempt: request.attempt,
                outcome: self.outcome,
                observed_at: request.now,
            })
        }
    }

    struct AttemptProbe {
        outcomes: HashMap<u32, ProbeResult>,
        calls: Mutex<usize>,
        attempts: Mutex<Vec<u32>>,
    }

    impl ReceiptProbe for AttemptProbe {
        fn probe(
            &self,
            request: &ReconcileRequest,
        ) -> Result<crate::graph_reconcile::OwnerReceipt, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            self.attempts.lock().unwrap().push(request.attempt);
            let outcome = self
                .outcomes
                .get(&request.attempt)
                .copied()
                .unwrap_or(ProbeResult::ConfirmedFailure);
            Ok(crate::graph_reconcile::OwnerReceipt {
                scope: request.scope.clone(),
                owner_id: request.owner_id.clone(),
                receipt_id: "rcpt-1".into(),
                action_key: request.action_key.clone(),
                node_id: request.node_id.clone(),
                attempt: request.attempt,
                outcome,
                observed_at: request.now,
            })
        }
    }

    #[derive(Default)]
    struct MemoryAttempts {
        done: HashMap<(String, String, u32), (String, String)>,
    }

    impl MemoryAttempts {
        fn seed(&mut self, action_key: &str, attempt: u32) {
            self.done.insert(
                (scope_key(&scope()), action_key.to_string(), attempt),
                ("owner-cmd-1".to_string(), "n1".to_string()),
            );
        }

        fn has(&self, action_key: &str, attempt: u32) -> bool {
            self.done
                .contains_key(&(scope_key(&scope()), action_key.to_string(), attempt))
        }
    }

    impl AttemptLedger for MemoryAttempts {
        fn contains<'a>(
            &'a mut self,
            intent: &'a AttemptIntent,
        ) -> Pin<Box<dyn Future<Output = Result<bool, LedgerError>> + Send + 'a>> {
            Box::pin(async move {
                let key = (
                    scope_key(&intent.scope),
                    intent.action_key.clone(),
                    intent.attempt,
                );
                match self.done.get(&key) {
                    None => Ok(false),
                    Some((owner, node))
                        if owner == &intent.owner_id && node == &intent.node_id =>
                    {
                        Ok(true)
                    }
                    Some(_) => Err(ledger_conflict().into()),
                }
            })
        }

        fn record<'a>(
            &'a mut self,
            intent: &'a AttemptIntent,
            _now: i64,
        ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>> {
            Box::pin(async move {
                let key = (
                    scope_key(&intent.scope),
                    intent.action_key.clone(),
                    intent.attempt,
                );
                match self.done.get(&key) {
                    Some((owner, node))
                        if owner == &intent.owner_id && node == &intent.node_id =>
                    {
                        Ok(())
                    }
                    Some(_) => Err(ledger_conflict().into()),
                    None => {
                        self.done.insert(
                            key,
                            (intent.owner_id.clone(), intent.node_id.clone()),
                        );
                        Ok(())
                    }
                }
            })
        }

        fn claim<'a>(
            &'a mut self,
            intent: &'a AttemptIntent,
            _now: i64,
        ) -> Pin<Box<dyn Future<Output = Result<bool, LedgerError>> + Send + 'a>> {
            Box::pin(async move {
                let key = (
                    scope_key(&intent.scope),
                    intent.action_key.clone(),
                    intent.attempt,
                );
                match self.done.get(&key) {
                    Some((owner, node))
                        if owner == &intent.owner_id && node == &intent.node_id =>
                    {
                        Ok(false)
                    }
                    Some(_) => Err(ledger_conflict().into()),
                    None => {
                        self.done.insert(
                            key,
                            (intent.owner_id.clone(), intent.node_id.clone()),
                        );
                        Ok(true)
                    }
                }
            })
        }

        fn release<'a>(
            &'a mut self,
            intent: &'a AttemptIntent,
        ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>> {
            Box::pin(async move {
                let key = (
                    scope_key(&intent.scope),
                    intent.action_key.clone(),
                    intent.attempt,
                );
                match self.done.get(&key) {
                    None => Ok(()),
                    Some((owner, node))
                        if owner == &intent.owner_id && node == &intent.node_id =>
                    {
                        self.done.remove(&key);
                        Ok(())
                    }
                    Some(_) => Err(ledger_conflict().into()),
                }
            })
        }
    }

    #[derive(Default)]
    struct MemoryLedger {
        done: HashMap<String, (String, bool, String)>,
    }

    impl CompensationLedger for MemoryLedger {
        fn contains<'a>(
            &'a mut self,
            intent: &'a CompensationIntent,
        ) -> Pin<Box<dyn Future<Output = Result<bool, LedgerError>> + Send + 'a>> {
            Box::pin(async move {
                let key = scope_key(&intent.scope);
                match self.done.get(&intent.compensation_key).cloned() {
                    None => Ok(false),
                    Some((owner, _, stored)) if stored == key && owner == intent.owner_id => {
                        Ok(true)
                    }
                    Some((_, _, stored)) if stored != key => Ok(false),
                    Some(_) => Err(ledger_conflict().into()),
                }
            })
        }

        fn record<'a>(
            &'a mut self,
            intent: &'a CompensationIntent,
            _now: i64,
        ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>> {
            Box::pin(async move {
                let key = scope_key(&intent.scope);
                match self.done.get(&intent.compensation_key).cloned() {
                    Some((owner, _, stored)) if owner == intent.owner_id && stored == key => Ok(()),
                    Some((_, _, stored)) if stored != key => {
                        self.done.insert(
                            intent.compensation_key.clone(),
                            (intent.owner_id.clone(), false, key),
                        );
                        Ok(())
                    }
                    Some(_) => Err(ledger_conflict().into()),
                    None => {
                        self.done.insert(
                            intent.compensation_key.clone(),
                            (intent.owner_id.clone(), false, key),
                        );
                        Ok(())
                    }
                }
            })
        }

        fn claim<'a>(
            &'a mut self,
            intent: &'a CompensationIntent,
            _now: i64,
        ) -> Pin<Box<dyn Future<Output = Result<CompensationClaim, LedgerError>> + Send + 'a>>
        {
            Box::pin(async move {
                let key = scope_key(&intent.scope);
                match self.done.get(&intent.compensation_key).cloned() {
                    Some((owner, complete, stored))
                        if owner == intent.owner_id && stored == key && !complete =>
                    {
                        Ok(CompensationClaim::Pending)
                    }
                    Some((owner, complete, stored))
                        if owner == intent.owner_id && stored == key && complete =>
                    {
                        Ok(CompensationClaim::Complete)
                    }
                    Some((_, _, stored)) if stored != key => {
                        self.done.insert(
                            intent.compensation_key.clone(),
                            (intent.owner_id.clone(), false, key),
                        );
                        Ok(CompensationClaim::Claimed)
                    }
                    Some(_) => Err(ledger_conflict().into()),
                    None => {
                        self.done.insert(
                            intent.compensation_key.clone(),
                            (intent.owner_id.clone(), false, key),
                        );
                        Ok(CompensationClaim::Claimed)
                    }
                }
            })
        }

        fn mark_complete<'a>(
            &'a mut self,
            intent: &'a CompensationIntent,
        ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>> {
            Box::pin(async move {
                let key = scope_key(&intent.scope);
                match self.done.get_mut(&intent.compensation_key) {
                    Some((owner, complete, stored))
                        if owner == &intent.owner_id && *stored == key =>
                    {
                        *complete = true;
                        Ok(())
                    }
                    _ => Err(ledger_conflict().into()),
                }
            })
        }

        fn release<'a>(
            &'a mut self,
            intent: &'a CompensationIntent,
        ) -> Pin<Box<dyn Future<Output = Result<(), LedgerError>> + Send + 'a>> {
            Box::pin(async move {
                let key = scope_key(&intent.scope);
                match self.done.get(&intent.compensation_key).cloned() {
                    None => Ok(()),
                    Some((_, _, stored)) if stored != key => Ok(()),
                    Some((owner, complete, _)) if owner == intent.owner_id && !complete => {
                        self.done.remove(&intent.compensation_key);
                        Ok(())
                    }
                    Some((owner, true, _)) if owner == intent.owner_id => Ok(()),
                    Some(_) => Err(ledger_conflict().into()),
                }
            })
        }
    }

    #[derive(Default)]
    struct ScriptedCompensation {
        calls: Vec<String>,
        owners: Vec<String>,
        done: HashSet<String>,
        fail_key: Option<String>,
        fail_kind: Option<FailureKind>,
    }

    impl CompensationPort for ScriptedCompensation {
        fn compensate<'a>(&'a mut self, intent: &'a CompensationIntent) -> CompensateFuture<'a> {
            Box::pin(async move {
                self.calls.push(intent.compensation_key.clone());
                self.owners.push(intent.owner_id.clone());
                if self.fail_key.as_deref() == Some(intent.compensation_key.as_str()) {
                    let kind = self.fail_kind.unwrap_or(FailureKind::Unavailable);
                    let code = if kind == FailureKind::Unavailable {
                        "OWNER_COMPENSATION_DOWN"
                    } else {
                        "OWNER_COMPENSATION_REJECTED"
                    };
                    return Err(BusinessError::new(
                        kind,
                        code,
                        "The owner compensation port failed.",
                    ));
                }
                self.done.insert(intent.compensation_key.clone());
                Ok(())
            })
        }
    }

    struct DownCompensationProbe;

    impl CompensationProbe for DownCompensationProbe {
        fn probe_compensation(
            &self,
            _intent: &CompensationIntent,
        ) -> Result<ProbeResult, BusinessError> {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "OWNER_PROBE_DOWN",
                "The owner compensation probe is unavailable.",
            ))
        }
    }

    struct ScriptedCompensationProbe {
        outcome: ProbeResult,
        calls: Mutex<usize>,
    }

    impl CompensationProbe for ScriptedCompensationProbe {
        fn probe_compensation(
            &self,
            _intent: &CompensationIntent,
        ) -> Result<ProbeResult, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            Ok(self.outcome)
        }
    }

    fn single_step() -> RecoveryState {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow
    }

    fn single_intent() -> CompensationIntent {
        CompensationIntent {
            scope: scope(),
            owner_id: "owner-cmd-1".into(),
            failed_key: "d".into(),
            action_key: "a".into(),
            node_id: "na".into(),
            compensation_key: "comp:a".into(),
        }
    }

    fn partial() -> RecoveryState {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow
    }

    #[tokio::test]
    async fn retry_succeeds_after_bounded_delays_and_replay_skips_owner() {
        let mut flow = state(3);
        let req = request(&flow);
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![
            Outcome::ConfirmedFailure,
            Outcome::ConfirmedFailure,
            Outcome::ConfirmedSuccess,
        ]);
        let summary = run_retry(&mut flow, &mut port, None, &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert_eq!(port.calls, [1, 2, 3]);
        assert_eq!(
            summary
                .attempts
                .iter()
                .map(|attempt| attempt.retry_delay_ms)
                .collect::<Vec<_>>(),
            [Some(100), Some(200), None]
        );
        assert_eq!(flow.record("k1").unwrap().attempts(), 3);
        let replay_req = request(&flow);
        let replay = run_retry(&mut flow, &mut port, None, &mut attempts, &replay_req)
            .await
            .unwrap();
        assert_eq!(replay.status, RetryStatus::Settled);
        assert!(replay.attempts.is_empty());
        assert_eq!(port.calls, [1, 2, 3]);
    }

    #[tokio::test]
    async fn exhausted_retries_go_to_manual_review() {
        let mut flow = state(2);
        let req = request(&flow);
        let mut attempts = MemoryAttempts::default();
        let mut port =
            ScriptedPort::new(vec![Outcome::ConfirmedFailure, Outcome::ConfirmedFailure]);
        let summary = run_retry(&mut flow, &mut port, None, &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(
            summary.status,
            RetryStatus::ManualReview {
                reason: ManualItemReason::RetriesExhausted
            }
        );
        assert_eq!(port.calls, [1, 2]);
        assert_eq!(flow.inbox().len(), 1);
    }

    #[tokio::test]
    async fn unknown_outcome_is_probed_before_any_retry() {
        let mut flow = state(3);
        let req = request(&flow);
        let probe = ScriptedProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![Outcome::Unknown, Outcome::ConfirmedSuccess]);
        let summary = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert_eq!(port.calls, [1, 2]);
        assert_eq!(*probe.calls.lock().unwrap(), 1);
        assert_eq!(*probe.attempts.lock().unwrap(), [1]);
        assert_eq!(
            flow.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
    }

    #[tokio::test]
    async fn unresolved_other_key_blocks_retry_until_probed() {
        let mut flow = state(3);
        flow.record_attempt("u", "nu", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let req = request(&flow);
        let mut attempts = MemoryAttempts::default();
        attempts.seed("k1", 1);
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let error = run_retry(&mut flow, &mut port, None, &mut attempts, &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "GRAPH_RECOVERY_RETRY_BLOCKED");
        assert!(port.calls.is_empty());
        assert!(!attempts.has("k1", 2));
        assert_eq!(flow.record("k1").unwrap().attempts(), 1);
        let mut other = RecoveryState::new(
            "company-2",
            "approve",
            RetryPolicy::new(3, 100, 250).unwrap(),
        )
        .unwrap();
        let mut scope2 = scope();
        scope2.company = CompanyId::new("company-2").unwrap();
        let req2 = RetryRequest {
            scope: scope2,
            owner_id: "owner-cmd-1".into(),
            action_key: "k1".into(),
            node_id: "n1".into(),
            reversible: true,
            first_attempt: 1,
            expected_revision: other.revision(),
            now: NOW,
        };
        let mut attempts2 = MemoryAttempts::default();
        let mut port2 = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let summary = run_retry(&mut other, &mut port2, None, &mut attempts2, &req2)
            .await
            .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert_eq!(port2.calls, [1]);
    }

    #[tokio::test]
    async fn unknown_on_second_attempt_probes_original_attempt() {
        let mut flow = state(3);
        let req = request(&flow);
        let probe = AttemptProbe {
            outcomes: HashMap::from([
                (1, ProbeResult::ConfirmedFailure),
                (2, ProbeResult::ConfirmedSuccess),
            ]),
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedFailure, Outcome::Unknown]);
        let summary = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert_eq!(port.calls, [1, 2]);
        assert_eq!(*probe.calls.lock().unwrap(), 2);
        assert_eq!(*probe.attempts.lock().unwrap(), [1, 2]);
        assert_eq!(flow.record("k1").unwrap().attempts(), 2);
        assert_eq!(
            flow.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
    }

    #[tokio::test]
    async fn late_success_settles_recorded_failure_without_redispatch() {
        let mut flow = state(3);
        flow.record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let mut attempts = MemoryAttempts::default();
        attempts.seed("k1", 1);
        let probe = ScriptedProbe {
            outcome: ProbeResult::ConfirmedSuccess,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let req = request(&flow);
        let summary = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert!(summary.attempts.is_empty());
        assert!(port.calls.is_empty());
        assert_eq!(*probe.calls.lock().unwrap(), 1);
        assert_eq!(*probe.attempts.lock().unwrap(), [1]);
        assert!(!attempts.has("k1", 2));
        assert_eq!(flow.record("k1").unwrap().attempts(), 1);
        assert_eq!(
            flow.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
    }

    #[tokio::test]
    async fn late_failure_probe_advances_recorded_failure_to_next_attempt() {
        let mut flow = state(3);
        flow.record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let mut attempts = MemoryAttempts::default();
        attempts.seed("k1", 1);
        let probe = ScriptedProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let req = request(&flow);
        let summary = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert_eq!(port.calls, [2]);
        assert_eq!(*probe.attempts.lock().unwrap(), [1]);
        assert_eq!(flow.record("k1").unwrap().attempts(), 2);
        assert_eq!(
            flow.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
    }

    #[tokio::test]
    async fn late_success_after_fresh_failure_blocks_next_attempt() {
        let mut flow = state(3);
        let req = request(&flow);
        let probe = ScriptedProbe {
            outcome: ProbeResult::ConfirmedSuccess,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut attempts = MemoryAttempts::default();
        let mut port =
            ScriptedPort::new(vec![Outcome::ConfirmedFailure, Outcome::ConfirmedSuccess]);
        let summary = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert_eq!(port.calls, [1]);
        assert_eq!(*probe.attempts.lock().unwrap(), [1]);
        assert_eq!(summary.attempts.len(), 1);
        assert_eq!(summary.attempts[0].attempt, 1);
        assert_eq!(summary.attempts[0].outcome, Outcome::ConfirmedFailure);
        assert!(!attempts.has("k1", 2));
        assert_eq!(flow.record("k1").unwrap().attempts(), 1);
        assert_eq!(
            flow.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
    }

    #[tokio::test]
    async fn inconclusive_probe_goes_manual_without_resend() {
        let mut flow = state(3);
        let req = request(&flow);
        let probe = ScriptedProbe {
            outcome: ProbeResult::Inconclusive,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![Outcome::Unknown]);
        let summary = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(
            summary.status,
            RetryStatus::ManualReview {
                reason: ManualItemReason::UnknownOutcome
            }
        );
        assert_eq!(flow.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(flow.record("k1").unwrap().attempts(), 1);
        let replay_req = request(&flow);
        let replay = run_retry(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut attempts,
            &replay_req,
        )
        .await
        .unwrap();
        assert_eq!(replay.status, summary.status);
        assert!(replay.attempts.is_empty());
        assert_eq!(port.calls, [1]);
        assert_eq!(*probe.attempts.lock().unwrap(), [1, 1]);
    }

    #[tokio::test]
    async fn compensation_reverses_skips_irreversible_and_dedups_replay() {
        let mut flow = partial();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.failed_key, "d");
        assert_eq!(summary.executed, ["comp:c", "comp:a"]);
        assert!(summary.skipped.is_empty());
        assert_eq!(summary.blocked, ["b"]);
        assert!(!summary.complete);
        assert!(summary.manual.iter().any(|item| item.action_key() == "b"
            && item.reason() == ManualItemReason::UncompensableIrreversible));
        assert!(
            summary.manual.iter().any(|item| item.action_key() == "d"
                && item.reason() == ManualItemReason::RetriesExhausted)
        );
        let expected = flow.revision();
        let replay = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert!(replay.executed.is_empty());
        assert!(replay.skipped.is_empty());
        assert!(replay.interrupted.is_empty());
        assert_eq!(
            flow.record("comp:c").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(
            flow.record("comp:a").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(port.calls, ["comp:c", "comp:a"]);
    }

    #[tokio::test]
    async fn transient_mid_batch_failure_keeps_reserved_keys_without_redispatch() {
        let mut flow = partial();
        let mut port = ScriptedCompensation {
            fail_key: Some("comp:a".into()),
            ..ScriptedCompensation::default()
        };
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.failed_key, "d");
        assert_eq!(summary.executed, ["comp:c"]);
        assert_eq!(summary.interrupted, ["comp:a"]);
        assert!(!summary.complete);
        assert_eq!(
            flow.record("comp:c").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert!(ledger.done.contains_key("comp:c"));
        assert!(ledger.done.contains_key("comp:a"));
        port.fail_key = None;
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert!(summary.executed.is_empty());
        assert!(summary.skipped.is_empty());
        assert_eq!(summary.interrupted, ["comp:a"]);
        assert!(!summary.complete);
        assert_eq!(port.calls, ["comp:c", "comp:a"]);
        assert_eq!(port.done.len(), 1);
    }

    #[tokio::test]
    async fn uncertain_compensation_preserves_failed_step_and_halts() {
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let mut port = ScriptedCompensation {
            fail_key: Some("comp:a".into()),
            ..ScriptedCompensation::default()
        };
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.failed_key, "d");
        assert!(summary.executed.is_empty());
        assert!(summary.skipped.is_empty());
        assert_eq!(summary.interrupted, ["comp:a"]);
        assert!(!summary.complete);
        assert!(summary.manual.iter().any(|item| item.action_key() == "d"
            && item.reason() == ManualItemReason::RetriesExhausted));
        assert_eq!(port.calls, ["comp:a"]);
        assert_eq!(
            flow.record("d").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert_eq!(flow.record("d").unwrap().attempts(), 2);
        let receipt = flow.record("comp:a").unwrap();
        assert_eq!(receipt.attempts(), 1);
        assert_eq!(receipt.outcome(), Outcome::ConfirmedFailure);
        assert!(!ledger.done["comp:a"].1);
        port.fail_key = None;
        let probe = ScriptedCompensationProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
        };
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.failed_key, "d");
        assert_eq!(summary.executed, ["comp:a"]);
        assert!(summary.interrupted.is_empty());
        assert!(summary.complete);
        assert_eq!(port.calls, ["comp:a", "comp:a"]);
        let receipt = flow.record("comp:a").unwrap();
        assert_eq!(receipt.attempts(), 2);
        assert_eq!(receipt.outcome(), Outcome::ConfirmedSuccess);
        assert!(ledger.done["comp:a"].1);
        let mut flow = single_step();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        ledger.record(&single_intent(), NOW).await.unwrap();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            Some(&DownCompensationProbe),
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.failed_key, "d");
        assert_eq!(summary.interrupted, ["comp:a"]);
        assert!(!summary.complete);
        assert!(port.calls.is_empty());
        assert!(flow.record("comp:a").is_none());
        assert!(!ledger.done["comp:a"].1);
    }

    #[tokio::test]
    async fn definitive_compensation_failure_releases_reservation_for_retry() {
        let mut flow = partial();
        let mut port = ScriptedCompensation {
            fail_key: Some("comp:a".into()),
            fail_kind: Some(FailureKind::InvalidInput),
            ..ScriptedCompensation::default()
        };
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        assert_eq!(error.unwrap_err().code, "OWNER_COMPENSATION_REJECTED");
        assert_eq!(
            flow.record("comp:c").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert!(ledger.done.contains_key("comp:c"));
        assert!(!ledger.done.contains_key("comp:a"));
        port.fail_key = None;
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.executed, ["comp:a"]);
        assert!(summary.skipped.is_empty());
        assert_eq!(port.calls, ["comp:c", "comp:a", "comp:a"]);
        assert_eq!(port.done.len(), 2);
    }

    #[tokio::test]
    async fn foreign_scope_dispatches_nothing() {
        let mut flow = partial();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let mut foreign = scope();
        foreign.company = CompanyId::new("company-2").unwrap();
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &foreign,
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_SCOPE_MISMATCH");
        assert!(port.calls.is_empty());
        assert!(ledger.done.is_empty());
        let mut retry_port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let mut attempts = MemoryAttempts::default();
        let mut bad = request(&flow);
        bad.scope.workflow = "settle".into();
        let mut fresh = state(3);
        let retry_error = run_retry(&mut fresh, &mut retry_port, None, &mut attempts, &bad).await;
        assert_eq!(
            retry_error.unwrap_err().code,
            "GRAPH_RECOVERY_SCOPE_MISMATCH"
        );
        assert!(retry_port.calls.is_empty());
    }

    #[tokio::test]
    async fn duplicate_receipt_skips_compensated_step_in_durable_compensation() {
        let mut flow = partial();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let revision = flow.revision();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        assert_eq!(flow.revision(), revision);
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        ledger.record(&compensation_intent(), NOW).await.unwrap();
        ledger.mark_complete(&compensation_intent()).await.unwrap();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            revision,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.failed_key, "d");
        assert_eq!(summary.executed, ["comp:a"]);
        assert!(summary.skipped.is_empty());
        assert!(summary.interrupted.is_empty());
        assert_eq!(summary.blocked, ["b"]);
        assert!(!summary.complete);
        assert_eq!(port.calls, ["comp:a"]);
        assert_eq!(
            ledger.done["comp:c"],
            ("owner-cmd-1".to_string(), true, scope_key(&scope()))
        );
        assert_eq!(
            ledger.done["comp:a"],
            ("owner-cmd-1".to_string(), true, scope_key(&scope()))
        );
    }

    #[tokio::test]
    async fn unknown_receipt_blocks_durable_compensation_without_claim() {
        let mut flow = partial();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::Unknown)
            .unwrap();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        let error = error.unwrap_err();
        assert_eq!(error.code, "GRAPH_RECOVERY_COMPENSATION_BLOCKED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert!(port.calls.is_empty());
        assert!(ledger.done.is_empty());
    }

    #[tokio::test]
    async fn unknown_after_failure_blocks_durable_compensation_as_invalid_input() {
        let mut flow = partial();
        flow.record_attempt("e", "ne", true, 1, Outcome::Unknown)
            .unwrap();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let stale = flow.revision() + 1;
        let error = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            stale,
            NOW,
        )
        .await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_STALE_REVISION");
        assert!(port.calls.is_empty());
        assert!(ledger.done.is_empty());
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "GRAPH_RECOVERY_COMPENSATION_BLOCKED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(flow.revision(), expected);
        assert!(port.calls.is_empty());
        assert!(ledger.done.is_empty());
    }

    fn compensation_intent() -> CompensationIntent {
        CompensationIntent {
            scope: scope(),
            owner_id: "owner-cmd-1".into(),
            failed_key: "d".into(),
            action_key: "c".into(),
            node_id: "nc".into(),
            compensation_key: "comp:c".into(),
        }
    }

    fn stored_like(planned: &PlannedIntent, aggregate_id: &str) -> StoredIntent {
        StoredIntent {
            id: planned.id.clone(),
            command_id: planned.command_id.clone(),
            event_type: planned.event_type.clone(),
            aggregate_type: AGGREGATE_TYPE.into(),
            aggregate_id: aggregate_id.into(),
            aggregate_version: 1,
            payload: planned.payload.clone(),
            created_at: NOW,
            claim_token: None,
            claim_until: None,
            claim_fence: 0,
            uncertain_at: None,
        }
    }

    #[test]
    fn planned_payload_binds_the_scope_company() {
        let intent = compensation_intent();
        let planned = planned(&intent).unwrap();
        assert_eq!(planned.id.len(), 68);
        assert!(planned.id.starts_with("gxo:"));
        assert_eq!(planned.command_id, "comp:c");
        assert_eq!(planned.event_type, COMPENSATION_EVENT);
        assert_eq!(
            planned.payload,
            serde_json::json!({
                "actionKey": "c",
                "compensationKey": "comp:c",
                "failedKey": "d",
                "ownerId": "owner-cmd-1",
                "scopeKey": scope_key(&intent.scope),
                "target_company_id": "company-1",
            })
        );
        assert_eq!(
            bound_target(&planned.payload).unwrap(),
            intent.scope.company
        );
    }

    #[test]
    fn planned_rejects_an_unbound_intent_before_any_insert() {
        let mut intent = compensation_intent();
        intent.node_id = String::new();
        match planned(&intent) {
            Err(LedgerError::Business(error)) => {
                assert_eq!(error.code, "GRAPH_RECOVERY_INVALID")
            }
            _ => panic!("expected business error"),
        }
    }

    #[test]
    fn scope_fingerprint_binds_the_full_tenant_scope() {
        let base = scope_key(&scope());
        assert!(base.starts_with("gxs:"));
        assert_eq!(base.len(), 68);
        assert_eq!(base, scope_key(&scope()));
        assert_ne!(base, scope().run_key);
        let mut other = scope();
        other.company = CompanyId::new("company-2").unwrap();
        assert_ne!(base, scope_key(&other));
        let mut other = scope();
        other.product = "crm".into();
        assert_ne!(base, scope_key(&other));
        let mut other = scope();
        other.workflow = "ship".into();
        assert_ne!(base, scope_key(&other));
        let mut other = scope();
        other.run_key = "run-2".into();
        assert_ne!(base, scope_key(&other));
    }

    #[test]
    fn ledger_replay_dedups_only_the_same_owner_intent() {
        let intent = compensation_intent();
        let planned = planned(&intent).unwrap();
        let aggregate_id = scope_key(&intent.scope);
        let stored = stored_like(&planned, &aggregate_id);
        assert!(ledger_replay(&stored, &planned, &aggregate_id));
        for claimed_version in [0, 2, 42] {
            let mut claimed = stored.clone();
            claimed.aggregate_version = claimed_version;
            assert!(ledger_replay(&claimed, &planned, &aggregate_id));
            assert!(!ledger_complete_replay(&claimed, &planned, &aggregate_id));
        }
        let mut different_payload = stored.clone();
        different_payload.payload = serde_json::json!({
            "actionKey": "c",
            "compensationKey": "comp:c",
            "failedKey": "d",
        });
        assert!(!ledger_replay(&different_payload, &planned, &aggregate_id));
        let mut different_command = stored.clone();
        different_command.command_id = "comp:other".into();
        assert!(!ledger_replay(&different_command, &planned, &aggregate_id));
        let mut different_event = stored.clone();
        different_event.event_type = "graph.other".into();
        assert!(!ledger_replay(&different_event, &planned, &aggregate_id));
        let mut different_aggregate = stored.clone();
        different_aggregate.aggregate_type = "invoice".into();
        assert!(!ledger_replay(&different_aggregate, &planned, &aggregate_id));
        assert!(!ledger_replay(&stored, &planned, &intent.scope.run_key));
        let mut foreign = scope();
        foreign.company = CompanyId::new("company-2").unwrap();
        assert!(!ledger_replay(&stored, &planned, &scope_key(&foreign)));
    }

    #[test]
    fn foreign_decision_key_is_denied_for_every_variant() {
        let matching = [
            RecoveryDecision::Settled {
                action_key: "k1".into(),
            },
            RecoveryDecision::Retry {
                action_key: "k1".into(),
                next_attempt: 2,
                delay_ms: 100,
            },
            RecoveryDecision::ProbeReceipt {
                action_key: "k1".into(),
            },
            RecoveryDecision::ManualReview {
                action_key: "k1".into(),
                reason: ManualItemReason::RetriesExhausted,
            },
        ];
        for decision in &matching {
            bind_decision(decision, "k1").unwrap();
        }
        let foreign = [
            RecoveryDecision::Settled {
                action_key: "foreign".into(),
            },
            RecoveryDecision::Retry {
                action_key: "foreign".into(),
                next_attempt: 2,
                delay_ms: 100,
            },
            RecoveryDecision::ProbeReceipt {
                action_key: "foreign".into(),
            },
            RecoveryDecision::ManualReview {
                action_key: "foreign".into(),
                reason: ManualItemReason::UnknownOutcome,
            },
        ];
        for decision in &foreign {
            assert_eq!(
                bind_decision(decision, "k1").unwrap_err().code,
                "GRAPH_RECOVERY_INVALID"
            );
        }
        assert_eq!(
            bind_key("foreign", "k1").unwrap_err().code,
            "GRAPH_RECOVERY_INVALID"
        );
    }

    #[tokio::test]
    async fn invalid_keys_never_dispatch() {
        for bad_key in ["k 1".to_string(), "k".repeat(124)] {
            let mut flow = state(3);
            let mut req = request(&flow);
            req.action_key = bad_key;
            let mut attempts = MemoryAttempts::default();
            let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
            let error = run_retry(&mut flow, &mut port, None, &mut attempts, &req).await;
            assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_INVALID");
            assert!(port.calls.is_empty());
            assert!(attempts.done.is_empty());
            assert!(flow.records().is_empty());
        }
        let mut flow = state(3);
        let mut req = request(&flow);
        req.node_id = "n 1".into();
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let error = run_retry(&mut flow, &mut port, None, &mut attempts, &req).await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_INVALID");
        assert!(port.calls.is_empty());
        assert!(attempts.done.is_empty());
    }

    #[test]
    fn invalid_compensation_keys_never_plan() {
        let mut intent = compensation_intent();
        intent.action_key = "c 1".into();
        intent.compensation_key = "comp:c 1".into();
        match planned(&intent) {
            Err(LedgerError::Business(error)) => {
                assert_eq!(error.code, "GRAPH_RECOVERY_INVALID")
            }
            _ => panic!("expected business error"),
        }
    }

    #[tokio::test]
    async fn definitive_port_error_propagates_without_probe_or_retry() {
        let mut flow = state(3);
        let req = request(&flow);
        let mut attempts = MemoryAttempts::default();
        let probe = ScriptedProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut port = ScriptedPort::scripted(vec![Err(BusinessError::new(
            FailureKind::InvalidInput,
            "OWNER_REJECTED",
            "The owner rejected this action.",
        ))]);
        let error = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &req).await;
        assert_eq!(error.unwrap_err().code, "OWNER_REJECTED");
        assert_eq!(port.calls, [1]);
        assert_eq!(*probe.calls.lock().unwrap(), 0);
        assert!(probe.attempts.lock().unwrap().is_empty());
        assert!(flow.record("k1").is_none());
        assert!(!attempts.has("k1", 1));
    }

    #[tokio::test]
    async fn transient_port_error_is_probed_not_redispatch() {
        let mut flow = state(3);
        let req = request(&flow);
        let mut attempts = MemoryAttempts::default();
        let probe = ScriptedProbe {
            outcome: ProbeResult::ConfirmedSuccess,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut port = ScriptedPort::scripted(vec![Err(BusinessError::new(
            FailureKind::Unavailable,
            "OWNER_DOWN",
            "The owner is unavailable.",
        ))]);
        let summary = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert_eq!(port.calls, [1]);
        assert_eq!(*probe.calls.lock().unwrap(), 1);
        assert_eq!(*probe.attempts.lock().unwrap(), [1]);
        assert_eq!(
            flow.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
    }

    #[tokio::test]
    async fn stale_revision_dispatches_nothing_retry_and_compensation() {
        let mut flow = state(3);
        let mut req = request(&flow);
        req.expected_revision += 1;
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let error = run_retry(&mut flow, &mut port, None, &mut attempts, &req).await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_STALE_REVISION");
        assert!(port.calls.is_empty());
        assert!(attempts.done.is_empty());
        let mut comp_port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let mut flow = partial();
        let expected = flow.revision() + 1;
        let error = run_compensation(
            &mut flow,
            &mut comp_port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_STALE_REVISION");
        assert!(comp_port.calls.is_empty());
        assert!(ledger.done.is_empty());
    }

    #[tokio::test]
    async fn crash_replay_probes_instead_of_redispatching() {
        let mut flow = state(3);
        let mut attempts = MemoryAttempts::default();
        attempts.seed("k1", 1);
        let probe = ScriptedProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let req = request(&flow);
        let summary = run_retry(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut attempts,
            &req,
        )
        .await
        .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert_eq!(port.calls, [2]);
        assert_eq!(*probe.calls.lock().unwrap(), 1);
        assert_eq!(*probe.attempts.lock().unwrap(), [1]);
    }

    #[tokio::test]
    async fn crash_replay_inconclusive_goes_manual_without_dispatch() {
        let mut flow = state(3);
        let mut attempts = MemoryAttempts::default();
        attempts.seed("k1", 1);
        let probe = ScriptedProbe {
            outcome: ProbeResult::Inconclusive,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let req = request(&flow);
        let summary = run_retry(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut attempts,
            &req,
        )
        .await
        .unwrap();
        assert_eq!(
            summary.status,
            RetryStatus::ManualReview {
                reason: ManualItemReason::UnknownOutcome
            }
        );
        assert_eq!(*probe.attempts.lock().unwrap(), [1]);
        assert!(port.calls.is_empty());
    }

    #[tokio::test]
    async fn settled_replay_under_foreign_run_fails_closed() {
        let mut flow = state(3);
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let req = request(&flow);
        run_retry(&mut flow, &mut port, None, &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(port.calls, [1]);
        let mut foreign = request(&flow);
        foreign.scope.run_key = "run-2".into();
        let error = run_retry(&mut flow, &mut port, None, &mut attempts, &foreign).await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_SCOPE_MISMATCH");
        assert_eq!(port.calls, [1]);
        let mut foreign = request(&flow);
        foreign.scope.product = "crm".into();
        let error = run_retry(&mut flow, &mut port, None, &mut attempts, &foreign).await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_SCOPE_MISMATCH");
        assert_eq!(port.calls, [1]);
    }

    #[test]
    fn decision_resolution_maps_terminal_decisions() {
        assert_eq!(
            decision_resolution(RecoveryDecision::Settled {
                action_key: "k1".into()
            }),
            UnknownResolution::Settled
        );
        assert_eq!(
            decision_resolution(RecoveryDecision::Retry {
                action_key: "k1".into(),
                next_attempt: 5,
                delay_ms: 100,
            }),
            UnknownResolution::Retry { next_attempt: 5 }
        );
        assert_eq!(
            decision_resolution(RecoveryDecision::ManualReview {
                action_key: "k1".into(),
                reason: ManualItemReason::RetriesExhausted,
            }),
            UnknownResolution::Manual {
                reason: ManualItemReason::RetriesExhausted
            }
        );
        assert_eq!(
            decision_resolution(RecoveryDecision::ProbeReceipt {
                action_key: "k1".into()
            }),
            UnknownResolution::Pending
        );
    }

    #[tokio::test]
    async fn resolved_unknown_item_is_filtered_from_compensation_summary() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_probe("c", ProbeResult::Inconclusive).unwrap();
        assert!(
            flow.inbox()
                .iter()
                .any(|item| item.reason() == ManualItemReason::UnknownOutcome)
        );
        flow.record_probe("c", ProbeResult::ConfirmedFailure)
            .unwrap();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.failed_key, "c");
        assert_eq!(summary.executed, ["comp:a"]);
        assert!(
            !summary
                .manual
                .iter()
                .any(|item| item.reason() == ManualItemReason::UnknownOutcome)
        );
        assert!(
            summary.manual.iter().any(|item| item.action_key() == "c"
                && item.reason() == ManualItemReason::RetriesExhausted)
        );
    }

    #[test]
    fn attempt_intent_plans_the_durable_scope_key() {
        let intent = AttemptIntent {
            scope: scope(),
            owner_id: "owner-cmd-1".into(),
            action_key: "k1".into(),
            node_id: "n1".into(),
            attempt: 2,
        };
        let planned = planned_attempt(&intent).unwrap();
        assert_eq!(planned.id.len(), 68);
        assert!(planned.id.starts_with("gxo:"));
        assert_eq!(planned.command_id, "retry:k1:2");
        assert_eq!(planned.event_type, RETRY_EVENT);
        assert_eq!(
            planned.payload,
            serde_json::json!({
                "actionKey": "k1",
                "attempt": 2,
                "nodeId": "n1",
                "ownerId": "owner-cmd-1",
                "target_company_id": "company-1",
            })
        );
        assert_eq!(
            bound_target(&planned.payload).unwrap(),
            intent.scope.company
        );
        let mut foreign = intent.clone();
        foreign.scope.product = "crm".into();
        assert_ne!(planned_attempt(&foreign).unwrap().id, planned.id);
    }

    #[tokio::test]
    async fn definitive_retry_error_replay_redispatches_same_attempt_without_probe() {
        let mut flow = state(3);
        let req = request(&flow);
        let mut attempts = MemoryAttempts::default();
        let probe = ScriptedProbe {
            outcome: ProbeResult::ConfirmedSuccess,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let mut port = ScriptedPort::scripted(vec![
            Err(BusinessError::new(
                FailureKind::InvalidInput,
                "OWNER_REJECTED",
                "The owner rejected this action.",
            )),
            Ok(Outcome::ConfirmedSuccess),
        ]);
        let error = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &req).await;
        assert_eq!(error.unwrap_err().code, "OWNER_REJECTED");
        assert_eq!(port.calls, [1]);
        assert_eq!(port.owners, ["owner-cmd-1"]);
        assert_eq!(*probe.calls.lock().unwrap(), 0);
        assert!(probe.attempts.lock().unwrap().is_empty());
        assert!(!attempts.has("k1", 1));
        assert!(flow.record("k1").is_none());
        let replay_req = request(&flow);
        let summary = run_retry(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut attempts,
            &replay_req,
        )
        .await
        .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert_eq!(port.calls, [1, 1]);
        assert_eq!(port.owners, ["owner-cmd-1", "owner-cmd-1"]);
        assert_eq!(*probe.calls.lock().unwrap(), 0);
        assert!(attempts.has("k1", 1));
    }

    #[tokio::test]
    async fn owner_swap_on_replay_fails_closed_for_retry_and_compensation() {
        let mut flow = state(3);
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let req = request(&flow);
        run_retry(&mut flow, &mut port, None, &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(port.owners, ["owner-cmd-1"]);
        let mut swapped = request(&flow);
        swapped.owner_id = "owner-cmd-2".into();
        let error = run_retry(&mut flow, &mut port, None, &mut attempts, &swapped).await;
        assert_eq!(
            error.unwrap_err().code,
            "GRAPH_RECOVERY_LEDGER_CONFLICT"
        );
        assert_eq!(port.calls, [1]);
        let mut flow = partial();
        let mut comp_port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        run_compensation(
            &mut flow,
            &mut comp_port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(comp_port.owners, ["owner-cmd-1", "owner-cmd-1"]);
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut comp_port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-2",
            expected,
            NOW,
        )
        .await;
        assert_eq!(
            error.unwrap_err().code,
            "GRAPH_RECOVERY_LEDGER_CONFLICT"
        );
        assert_eq!(comp_port.calls, ["comp:c", "comp:a"]);
    }

    #[tokio::test]
    async fn claim_is_atomic_for_attempt_and_compensation_intents() {
        let mut attempts = MemoryAttempts::default();
        let intent = AttemptIntent {
            scope: scope(),
            owner_id: "owner-cmd-1".into(),
            action_key: "k1".into(),
            node_id: "n1".into(),
            attempt: 1,
        };
        assert!(attempts.claim(&intent, NOW).await.unwrap());
        assert!(!attempts.claim(&intent, NOW).await.unwrap());
        let mut foreign = intent.clone();
        foreign.owner_id = "owner-cmd-2".into();
        match attempts.claim(&foreign, NOW).await {
            Err(LedgerError::Business(error)) => {
                assert_eq!(error.code, "GRAPH_RECOVERY_LEDGER_CONFLICT")
            }
            _ => panic!("expected ledger conflict"),
        }
        let mut ledger = MemoryLedger::default();
        let intent = single_intent();
        assert_eq!(
            ledger.claim(&intent, NOW).await.unwrap(),
            CompensationClaim::Claimed
        );
        assert_eq!(
            ledger.claim(&intent, NOW).await.unwrap(),
            CompensationClaim::Pending
        );
        ledger.mark_complete(&intent).await.unwrap();
        assert_eq!(
            ledger.claim(&intent, NOW).await.unwrap(),
            CompensationClaim::Complete
        );
        let mut foreign = single_intent();
        foreign.owner_id = "owner-cmd-2".into();
        match ledger.claim(&foreign, NOW).await {
            Err(LedgerError::Business(error)) => {
                assert_eq!(error.code, "GRAPH_RECOVERY_LEDGER_CONFLICT")
            }
            _ => panic!("expected ledger conflict"),
        }
    }

    #[tokio::test]
    async fn interrupted_compensation_without_probe_is_not_skipped_or_complete() {
        let mut flow = single_step();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        ledger.record(&single_intent(), NOW).await.unwrap();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert!(summary.executed.is_empty());
        assert!(summary.skipped.is_empty());
        assert_eq!(summary.interrupted, ["comp:a"]);
        assert!(!summary.complete);
        assert!(port.calls.is_empty());
    }

    #[tokio::test]
    async fn interrupted_compensation_reconciles_via_probe() {
        let mut flow = single_step();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        ledger.record(&single_intent(), NOW).await.unwrap();
        let probe = ScriptedCompensationProbe {
            outcome: ProbeResult::ConfirmedSuccess,
            calls: Mutex::new(0),
        };
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(*probe.calls.lock().unwrap(), 1);
        assert!(summary.executed.is_empty());
        assert_eq!(summary.skipped, ["comp:a"]);
        assert!(summary.interrupted.is_empty());
        assert!(summary.complete);
        assert!(port.calls.is_empty());
        assert_eq!(
            ledger.done["comp:a"],
            ("owner-cmd-1".to_string(), true, scope_key(&scope()))
        );
        let mut flow = single_step();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        ledger.record(&single_intent(), NOW).await.unwrap();
        let probe = ScriptedCompensationProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
        };
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.executed, ["comp:a"]);
        assert!(summary.skipped.is_empty());
        assert!(summary.interrupted.is_empty());
        assert!(summary.complete);
        assert_eq!(port.calls, ["comp:a"]);
        assert_eq!(port.done.len(), 1);
        let mut flow = single_step();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        ledger.record(&single_intent(), NOW).await.unwrap();
        let probe = ScriptedCompensationProbe {
            outcome: ProbeResult::Inconclusive,
            calls: Mutex::new(0),
        };
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.interrupted, ["comp:a"]);
        assert!(!summary.complete);
        assert!(port.calls.is_empty());
    }

    #[tokio::test]
    async fn interrupted_compensation_halts_remaining_dispatch() {
        let mut flow = partial();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let pending = CompensationIntent {
            scope: scope(),
            owner_id: "owner-cmd-1".into(),
            failed_key: "d".into(),
            action_key: "c".into(),
            node_id: "nc".into(),
            compensation_key: "comp:c".into(),
        };
        ledger.record(&pending, NOW).await.unwrap();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.interrupted, ["comp:c"]);
        assert!(summary.executed.is_empty());
        assert!(summary.skipped.is_empty());
        assert!(!summary.complete);
        assert!(port.calls.is_empty());
        assert!(!ledger.done.contains_key("comp:a"));
        let probe = ScriptedCompensationProbe {
            outcome: ProbeResult::ConfirmedSuccess,
            calls: Mutex::new(0),
        };
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.skipped, ["comp:c"]);
        assert_eq!(summary.executed, ["comp:a"]);
        assert!(summary.interrupted.is_empty());
        assert_eq!(port.calls, ["comp:a"]);
    }

    #[tokio::test]
    async fn duplicate_terminal_note_without_probe_reports_its_decision() {
        let mut flow = state(3);
        flow.record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let req = request(&flow);
        assert_eq!(
            resolve_unknown(&mut flow, None, &req, 1).await.unwrap(),
            UnknownResolution::Retry { next_attempt: 2 }
        );
    }

    #[test]
    fn complete_payload_differs_only_by_completion_state() {
        let intent = compensation_intent();
        let planned = planned(&intent).unwrap();
        let aggregate_id = scope_key(&intent.scope);
        let mut stored = stored_like(&planned, &aggregate_id);
        assert!(ledger_replay(&stored, &planned, &aggregate_id));
        assert!(!ledger_complete_replay(&stored, &planned, &aggregate_id));
        stored.payload = planned_complete(&planned.payload);
        assert!(!ledger_replay(&stored, &planned, &aggregate_id));
        assert!(ledger_complete_replay(&stored, &planned, &aggregate_id));
        stored.aggregate_version = 99;
        assert!(ledger_complete_replay(&stored, &planned, &aggregate_id));
    }

    #[test]
    fn restart_replay_matches_claimed_row_at_any_prior_revision() {
        let intent = compensation_intent();
        let planned = planned(&intent).unwrap();
        let aggregate_id = scope_key(&intent.scope);
        for claimed_version in [1, 2, 7, 42] {
            let mut pending = stored_like(&planned, &aggregate_id);
            pending.aggregate_version = claimed_version;
            assert!(ledger_replay(&pending, &planned, &aggregate_id));
            assert!(!ledger_complete_replay(&pending, &planned, &aggregate_id));
            let mut complete = pending.clone();
            complete.payload = planned_complete(&planned.payload);
            assert!(ledger_complete_replay(&complete, &planned, &aggregate_id));
            assert!(!ledger_replay(&complete, &planned, &aggregate_id));
            let mut foreign = pending.clone();
            let mut payload = planned_complete(&planned.payload);
            if let serde_json::Value::Object(map) = &mut payload {
                map.insert(
                    "ownerId".to_string(),
                    serde_json::Value::String("owner-cmd-2".to_string()),
                );
            }
            foreign.payload = payload;
            assert!(!ledger_replay(&foreign, &planned, &aggregate_id));
            assert!(!ledger_complete_replay(&foreign, &planned, &aggregate_id));
        }
    }

    #[tokio::test]
    #[ignore = "requires ERPX_GRAPH_RECOVERY_TEST_DATABASE_URL pointing at an isolated migrated database"]
    async fn pg_restart_replay_at_later_revision_never_conflicts() {
        let url = std::env::var("ERPX_GRAPH_RECOVERY_TEST_DATABASE_URL")
            .expect("ERPX_GRAPH_RECOVERY_TEST_DATABASE_URL required");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .expect("isolated test database unavailable");
        let comp_intent = compensation_intent();
        let comp_planned = planned(&comp_intent).unwrap();
        let attempt_intent = AttemptIntent {
            scope: scope(),
            owner_id: "owner-cmd-1".into(),
            action_key: "k1".into(),
            node_id: "n1".into(),
            attempt: 1,
        };
        let attempt_planned = planned_attempt(&attempt_intent).unwrap();
        sqlx::query("DELETE FROM outbox_events WHERE id=$1 OR id=$2")
            .bind(&comp_planned.id)
            .bind(&attempt_planned.id)
            .execute(&pool)
            .await
            .unwrap();
        let mut comp_at_1 = OutboxCompensationLedger::new(pool.clone(), 1);
        assert_eq!(
            comp_at_1.claim(&comp_intent, NOW).await.unwrap(),
            CompensationClaim::Claimed
        );
        let mut attempt_at_1 = OutboxAttemptLedger::new(pool.clone(), 1);
        assert!(attempt_at_1.claim(&attempt_intent, NOW).await.unwrap());
        let mut comp_at_7 = OutboxCompensationLedger::new(pool.clone(), 7);
        assert!(comp_at_7.contains(&comp_intent).await.unwrap());
        assert_eq!(
            comp_at_7.claim(&comp_intent, NOW).await.unwrap(),
            CompensationClaim::Pending
        );
        comp_at_7.mark_complete(&comp_intent).await.unwrap();
        assert_eq!(
            comp_at_7.claim(&comp_intent, NOW).await.unwrap(),
            CompensationClaim::Complete
        );
        comp_at_7.release(&comp_intent).await.unwrap();
        assert_eq!(
            comp_at_7.claim(&comp_intent, NOW).await.unwrap(),
            CompensationClaim::Complete
        );
        let mut attempt_at_7 = OutboxAttemptLedger::new(pool.clone(), 7);
        assert!(attempt_at_7.contains(&attempt_intent).await.unwrap());
        assert!(!attempt_at_7.claim(&attempt_intent, NOW).await.unwrap());
        attempt_at_7.release(&attempt_intent).await.unwrap();
        assert!(!attempt_at_7.contains(&attempt_intent).await.unwrap());
        sqlx::query("DELETE FROM outbox_events WHERE id=$1 OR id=$2")
            .bind(&comp_planned.id)
            .bind(&attempt_planned.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn complete_compensation_survives_conflicting_restart_receipt() {
        let mut ledger = MemoryLedger::default();
        let intent = single_intent();
        assert_eq!(
            ledger.claim(&intent, NOW).await.unwrap(),
            CompensationClaim::Claimed
        );
        ledger.mark_complete(&intent).await.unwrap();
        let mut flow = single_step();
        let mut port = ScriptedCompensation::default();
        let probe = ScriptedCompensationProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
        };
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.skipped, ["comp:a"]);
        assert!(summary.executed.is_empty());
        assert!(summary.interrupted.is_empty());
        assert!(summary.complete);
        assert_eq!(*probe.calls.lock().unwrap(), 0);
        assert!(port.calls.is_empty());
        assert_eq!(
            ledger.done["comp:a"],
            ("owner-cmd-1".to_string(), true, scope_key(&scope()))
        );
        assert_eq!(
            ledger.claim(&intent, NOW).await.unwrap(),
            CompensationClaim::Complete
        );
    }

    #[tokio::test]
    async fn release_cannot_discard_completed_compensation() {
        let mut ledger = MemoryLedger::default();
        let intent = single_intent();
        ledger.claim(&intent, NOW).await.unwrap();
        ledger.mark_complete(&intent).await.unwrap();
        ledger.release(&intent).await.unwrap();
        assert_eq!(
            ledger.done["comp:a"],
            ("owner-cmd-1".to_string(), true, scope_key(&scope()))
        );
        assert_eq!(
            ledger.claim(&intent, NOW).await.unwrap(),
            CompensationClaim::Complete
        );
        let mut pending = MemoryLedger::default();
        pending.claim(&intent, NOW).await.unwrap();
        pending.release(&intent).await.unwrap();
        assert!(pending.done.is_empty());
    }

    fn target_command(
        state: &RecoveryState,
        failed_key: &str,
        action_key: &str,
        node_id: &str,
    ) -> CompensationCommand {
        CompensationCommand {
            tenant_id: "company-1".into(),
            flow_id: "approve".into(),
            failed_key: failed_key.into(),
            action_key: action_key.into(),
            node_id: node_id.into(),
            compensation_key: format!("comp:{action_key}"),
            revision: state.revision(),
        }
    }

    #[test]
    fn compensation_target_guard_requires_prior_confirmed_reversible_effect() {
        let flow = partial();
        check_target(&flow, "d", &target_command(&flow, "d", "c", "nc")).unwrap();
        check_target(&flow, "d", &target_command(&flow, "d", "a", "na")).unwrap();
        let denied = |flow: &RecoveryState, failed: &str, command: &CompensationCommand| {
            assert_eq!(
                check_target(flow, failed, command).unwrap_err().code,
                "GRAPH_RECOVERY_COMPENSATION_TARGET_INVALID"
            );
        };
        denied(&flow, "d", &target_command(&flow, "d", "b", "nb"));
        denied(&flow, "d", &target_command(&flow, "d", "d", "nd"));
        denied(&flow, "d", &target_command(&flow, "d", "zz", "nz"));
        denied(&flow, "d", &target_command(&flow, "d", "c", "nx"));
        denied(&flow, "d", &target_command(&flow, "x", "c", "nc"));
        let mut foreign = target_command(&flow, "d", "c", "nc");
        foreign.tenant_id = "company-2".into();
        denied(&flow, "d", &foreign);
        let mut foreign = target_command(&flow, "d", "c", "nc");
        foreign.flow_id = "ship".into();
        denied(&flow, "d", &foreign);
        let mut flow = partial();
        flow.record_attempt("e", "ne", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        denied(&flow, "d", &target_command(&flow, "d", "e", "ne"));
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        denied(&flow, "d", &target_command(&flow, "d", "b", "nb"));
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("e", "ne", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        denied(&flow, "d", &target_command(&flow, "d", "e", "ne"));
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        denied(&flow, "d", &target_command(&flow, "d", "a", "na"));
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        denied(&flow, "d", &target_command(&flow, "d", "comp:a", "na"));
    }

    #[tokio::test]
    async fn settled_receipt_before_failure_requires_bound_ledger_entry() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        assert_eq!(
            error.unwrap_err().code,
            "GRAPH_RECOVERY_SCOPE_MISMATCH"
        );
        assert!(port.calls.is_empty());
        assert!(ledger.done.is_empty());
    }

    #[tokio::test]
    async fn settled_receipt_before_failure_skips_only_that_step() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let settled = CompensationIntent {
            scope: scope(),
            owner_id: "owner-cmd-1".into(),
            failed_key: "d".into(),
            action_key: "c".into(),
            node_id: "nc".into(),
            compensation_key: "comp:c".into(),
        };
        ledger.claim(&settled, NOW).await.unwrap();
        ledger.mark_complete(&settled).await.unwrap();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.failed_key, "d");
        assert_eq!(summary.executed, ["comp:a"]);
        assert!(summary.skipped.is_empty());
        assert!(summary.interrupted.is_empty());
        assert!(summary.blocked.is_empty());
        assert!(summary.complete);
        assert_eq!(port.calls, ["comp:a"]);
        assert_eq!(
            flow.record("comp:a").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(flow.record("comp:c").unwrap().attempts(), 1);
    }

    #[tokio::test]
    async fn unknown_prior_action_blocks_durable_compensation_without_dispatch() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        assert_eq!(
            error.unwrap_err().code,
            "GRAPH_RECOVERY_COMPENSATION_BLOCKED"
        );
        assert!(port.calls.is_empty());
        assert!(ledger.done.is_empty());
    }

    #[test]
    fn compensation_stale_revision_and_exhausted_receipt_fail_closed() {
        let flow = partial();
        let mut stale = target_command(&flow, "d", "c", "nc");
        stale.revision += 1;
        assert_eq!(
            check_target(&flow, "d", &stale).unwrap_err().code,
            "GRAPH_RECOVERY_COMPENSATION_TARGET_INVALID"
        );
        let mut exhausted = state(2);
        exhausted
            .record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        exhausted
            .record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        exhausted
            .record_attempt("comp:a", "na", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        exhausted
            .record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        exhausted
            .record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            check_target(
                &exhausted,
                "d",
                &target_command(&exhausted, "d", "a", "na")
            )
            .unwrap_err()
            .code,
            "GRAPH_RECOVERY_COMPENSATION_TARGET_INVALID"
        );
        let mut unknown = state(2);
        unknown
            .record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        unknown
            .record_attempt("comp:a", "na", true, 1, Outcome::Unknown)
            .unwrap();
        unknown
            .record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        unknown
            .record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            check_target(&unknown, "d", &target_command(&unknown, "d", "a", "na"))
                .unwrap_err()
                .code,
            "GRAPH_RECOVERY_COMPENSATION_TARGET_INVALID"
        );
        let mut settled = state(2);
        settled
            .record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        settled
            .record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        settled
            .record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        settled
            .record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        assert_eq!(
            check_target(&settled, "d", &target_command(&settled, "d", "a", "na"))
                .unwrap_err()
                .code,
            "GRAPH_RECOVERY_COMPENSATION_TARGET_INVALID"
        );
    }

    #[tokio::test]
    async fn retry_first_attempt_above_pin_fails_closed_without_dispatch() {
        let mut flow = state(3);
        let mut req = request(&flow);
        req.first_attempt = 2;
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let error = run_retry(&mut flow, &mut port, None, &mut attempts, &req).await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_INVALID");
        assert!(port.calls.is_empty());
        assert!(attempts.done.is_empty());
        assert!(flow.records().is_empty());
    }

    #[tokio::test]
    async fn exhausted_retry_replay_never_dispatches() {
        let mut flow = state(1);
        flow.record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let req = request(&flow);
        let mut attempts = MemoryAttempts::default();
        attempts.seed("k1", 1);
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let summary = run_retry(&mut flow, &mut port, None, &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(
            summary.status,
            RetryStatus::ManualReview {
                reason: ManualItemReason::RetriesExhausted
            }
        );
        assert!(summary.attempts.is_empty());
        assert!(port.calls.is_empty());
    }

    #[tokio::test]
    async fn restart_receipt_fails_closed_without_redispatch_after_ledger_loss() {
        let mut flow = single_step();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        ledger.record(&single_intent(), NOW).await.unwrap();
        let probe = ScriptedCompensationProbe {
            outcome: ProbeResult::ConfirmedSuccess,
            calls: Mutex::new(0),
        };
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            Some(&probe),
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.skipped, ["comp:a"]);
        assert!(summary.executed.is_empty());
        assert!(summary.interrupted.is_empty());
        assert!(summary.complete);
        assert_eq!(*probe.calls.lock().unwrap(), 1);
        assert!(port.calls.is_empty());
        let receipt = flow.record("comp:a").unwrap();
        assert_eq!(receipt.node_id(), "na");
        assert_eq!(receipt.attempts(), 1);
        assert_eq!(receipt.outcome(), Outcome::ConfirmedSuccess);
        let mut lost = MemoryLedger::default();
        let mut replay_port = ScriptedCompensation::default();
        let replay_probe = ScriptedCompensationProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
        };
        let expected = flow.revision();
        let replay = run_compensation(
            &mut flow,
            &mut replay_port,
            Some(&replay_probe),
            &mut lost,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        assert_eq!(replay.unwrap_err().code, "GRAPH_RECOVERY_SCOPE_MISMATCH");
        assert!(replay_port.calls.is_empty());
        assert_eq!(*replay_probe.calls.lock().unwrap(), 0);
        assert!(lost.done.is_empty());
    }

    #[tokio::test]
    async fn mid_batch_error_flushes_receipt_and_dropped_ledger_never_redispatches() {
        let mut flow = partial();
        let mut port = ScriptedCompensation {
            fail_key: Some("comp:a".into()),
            ..ScriptedCompensation::default()
        };
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.failed_key, "d");
        assert_eq!(summary.executed, ["comp:c"]);
        assert_eq!(summary.interrupted, ["comp:a"]);
        assert!(!summary.complete);
        assert_eq!(
            flow.record("comp:c").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert!(flow.record("comp:a").is_none());
        let mut lost = MemoryLedger::default();
        let mut replay_port = ScriptedCompensation::default();
        let expected = flow.revision();
        let replay = run_compensation(
            &mut flow,
            &mut replay_port,
            None,
            &mut lost,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        assert_eq!(replay.unwrap_err().code, "GRAPH_RECOVERY_SCOPE_MISMATCH");
        assert!(replay_port.calls.is_empty());
        assert!(lost.done.is_empty());
    }

    #[tokio::test]
    async fn settled_receipt_without_bound_ledger_entry_fails_closed() {
        let mut flow = single_step();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_SCOPE_MISMATCH");
        assert!(port.calls.is_empty());
        assert!(ledger.done.is_empty());
    }

    #[tokio::test]
    async fn settled_receipt_replay_with_foreign_product_or_run_fails_closed() {
        let mut flow = single_step();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert!(summary.complete);
        assert_eq!(port.calls, ["comp:a"]);
        let mut foreign = scope();
        foreign.product = "crm".into();
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &foreign,
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_SCOPE_MISMATCH");
        let mut foreign = scope();
        foreign.run_key = "run-2".into();
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &foreign,
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await;
        assert_eq!(error.unwrap_err().code, "GRAPH_RECOVERY_SCOPE_MISMATCH");
        assert_eq!(port.calls, ["comp:a"]);
    }

    #[tokio::test]
    async fn retryable_receipt_resumes_at_policy_bound_without_redispatch() {
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.failed_key, "d");
        assert_eq!(summary.executed, ["comp:c", "comp:a"]);
        assert!(summary.skipped.is_empty());
        assert!(summary.interrupted.is_empty());
        assert!(summary.blocked.is_empty());
        assert!(summary.complete);
        assert_eq!(port.calls, ["comp:c", "comp:a"]);
        let receipt = flow.record("comp:c").unwrap();
        assert_eq!(receipt.attempts(), 2);
        assert_eq!(receipt.outcome(), Outcome::ConfirmedSuccess);
        assert_eq!(
            flow.record("comp:a").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        let expected = flow.revision();
        let replay = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert!(replay.executed.is_empty());
        assert!(replay.skipped.is_empty());
        assert!(replay.interrupted.is_empty());
        assert!(replay.complete);
        assert_eq!(port.calls, ["comp:c", "comp:a"]);
    }

    #[tokio::test]
    async fn same_sale_different_actor_never_reissues_closed_or_unknown_retry() {
        let mut flow = state(3);
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![Outcome::ConfirmedSuccess]);
        let req = request(&flow);
        let summary = run_retry(&mut flow, &mut port, None, &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(summary.status, RetryStatus::Settled);
        assert_eq!(port.calls, [1]);
        let mut restarted = state(3);
        let mut swapped = request(&restarted);
        swapped.owner_id = "owner-cmd-2".into();
        let probe = ScriptedProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let error = run_retry(
            &mut restarted,
            &mut port,
            Some(&probe),
            &mut attempts,
            &swapped,
        )
        .await;
        assert_eq!(
            error.unwrap_err().code,
            "GRAPH_RECOVERY_LEDGER_CONFLICT"
        );
        assert_eq!(port.calls, [1]);
        assert_eq!(port.owners, ["owner-cmd-1"]);
        assert_eq!(*probe.calls.lock().unwrap(), 0);
        assert!(restarted.records().is_empty());
        let mut flow = state(3);
        let mut attempts = MemoryAttempts::default();
        let mut port = ScriptedPort::new(vec![Outcome::Unknown]);
        let probe = ScriptedProbe {
            outcome: ProbeResult::Inconclusive,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let req = request(&flow);
        let summary = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &req)
            .await
            .unwrap();
        assert_eq!(
            summary.status,
            RetryStatus::ManualReview {
                reason: ManualItemReason::UnknownOutcome
            }
        );
        assert_eq!(
            flow.record("k1").unwrap().outcome(),
            Outcome::Unknown
        );
        let mut swapped = request(&flow);
        swapped.owner_id = "owner-cmd-2".into();
        let probe = ScriptedProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
            attempts: Mutex::new(Vec::new()),
        };
        let error = run_retry(&mut flow, &mut port, Some(&probe), &mut attempts, &swapped).await;
        assert_eq!(
            error.unwrap_err().code,
            "GRAPH_RECOVERY_LEDGER_CONFLICT"
        );
        assert_eq!(port.calls, [1]);
        assert_eq!(port.owners, ["owner-cmd-1"]);
        assert_eq!(*probe.calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn same_sale_different_actor_never_reissues_closed_or_pending_compensation() {
        let mut flow = single_step();
        let mut port = ScriptedCompensation::default();
        let mut ledger = MemoryLedger::default();
        let expected = flow.revision();
        let summary = run_compensation(
            &mut flow,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-1",
            expected,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(summary.executed, ["comp:a"]);
        assert!(summary.complete);
        let mut restarted = single_step();
        let expected = restarted.revision();
        let error = run_compensation(
            &mut restarted,
            &mut port,
            None,
            &mut ledger,
            &scope(),
            "owner-cmd-2",
            expected,
            NOW,
        )
        .await;
        assert_eq!(
            error.unwrap_err().code,
            "GRAPH_RECOVERY_LEDGER_CONFLICT"
        );
        assert_eq!(port.calls, ["comp:a"]);
        assert_eq!(port.owners, ["owner-cmd-1"]);
        let mut flow = single_step();
        let mut pending_ledger = MemoryLedger::default();
        pending_ledger
            .record(&single_intent(), NOW)
            .await
            .unwrap();
        let mut pending_port = ScriptedCompensation::default();
        let probe = ScriptedCompensationProbe {
            outcome: ProbeResult::ConfirmedFailure,
            calls: Mutex::new(0),
        };
        let expected = flow.revision();
        let error = run_compensation(
            &mut flow,
            &mut pending_port,
            Some(&probe),
            &mut pending_ledger,
            &scope(),
            "owner-cmd-2",
            expected,
            NOW,
        )
        .await;
        assert_eq!(
            error.unwrap_err().code,
            "GRAPH_RECOVERY_LEDGER_CONFLICT"
        );
        assert!(pending_port.calls.is_empty());
        assert_eq!(*probe.calls.lock().unwrap(), 0);
    }
}

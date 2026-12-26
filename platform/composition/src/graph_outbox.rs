use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::graph_run::{GraphRun, GraphRunScope, PgGraphRunStore};

use erpx_workflow_server::public::graph_run::RunCompleteStepArgs;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, PgPool, Row};
use std::future::Future;

#[path = "graph_entitlement.rs"]
pub mod graph_entitlement;

type Error = PgTransactionError<BusinessError>;

const MAX_PAYLOAD_BYTES: usize = 256 * 1024;
const AGGREGATE_TYPE: &str = "graph_run";
const CLAIM_LEASE_MS: i64 = 90_000;
const MAX_CLOCK: i64 = 9_007_199_254_740_991;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_OUTBOX_INVALID",
        "A scoped graph outbox intent with a valid node, step, event, command, and JSON payload is required.",
    )
}

fn payload_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_OUTBOX_PAYLOAD_CONFLICT",
        "A different payload already exists for this graph outbox intent.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_OUTBOX_SOURCE_INVALID",
        "The stored graph outbox intent does not match the graph run.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_OUTBOX_NOT_FOUND",
        "No committed graph outbox intent exists for this id.",
    )
}

fn dispatch_claimed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_OUTBOX_DISPATCH_CLAIMED",
        "Another dispatch attempt holds this graph outbox intent.",
    )
}

fn claim_lost() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_OUTBOX_CLAIM_LOST",
        "The dispatch claim no longer holds this graph outbox intent.",
    )
}

fn claim_deadline(now: i64) -> Result<i64, BusinessError> {
    now.checked_add(CLAIM_LEASE_MS)
        .filter(|deadline| *deadline <= MAX_CLOCK)
        .ok_or_else(invalid)
}

fn stale_version() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_OUTBOX_STALE_VERSION",
        "The graph outbox intent is not at the current graph run version.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn ok_claim_token(value: &str) -> bool {
    ok_id(value) && value.chars().count() >= 32
}

fn fence_exhausted() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_OUTBOX_FENCE_EXHAUSTED",
        "The graph outbox intent has exhausted its claim fence.",
    )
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

fn redacted(mut intent: StoredIntent) -> StoredIntent {
    intent.claim_token = None;
    intent.claim_until = None;
    intent
}

fn binding_matches(stored: &StoredIntent, aggregate_id: &str, event_type: &str) -> bool {
    stored.aggregate_type == AGGREGATE_TYPE
        && stored.aggregate_id == aggregate_id
        && stored.event_type == event_type
}

fn bound_to_scope(intent: &StoredIntent, scope: &GraphRunScope) -> Result<(), BusinessError> {
    if intent.aggregate_type == AGGREGATE_TYPE && intent.aggregate_id == scope_key(scope) {
        Ok(())
    } else {
        Err(source_invalid())
    }
}

async fn db_now(connection: &mut PgConnection) -> Result<i64, Error> {
    Ok(
        sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
            .fetch_one(&mut *connection)
            .await?,
    )
}

fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|left, right| left.0.cmp(right.0));
            let mut sorted = serde_json::Map::new();
            for (key, item) in entries {
                sorted.insert(key.clone(), canonical(item));
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

fn parse_payload(payload: &str) -> Result<Value, BusinessError> {
    let parsed: Value = serde_json::from_str(payload).map_err(|_| invalid())?;
    Ok(canonical(&parsed))
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphOutboxIntent {
    pub scope: GraphRunScope,
    pub node_id: String,
    pub step_key: String,
    pub event_type: String,
    pub command_id: String,
    pub payload: String,
}

impl GraphOutboxIntent {
    pub fn validate(&self) -> Result<(), BusinessError> {
        self.scope.validate().map_err(|_| invalid())?;
        if ok_id(&self.node_id)
            && ok_id(&self.step_key)
            && ok_id(&self.event_type)
            && ok_id(&self.command_id)
            && !self.payload.is_empty()
            && self.payload.len() <= MAX_PAYLOAD_BYTES
            && parse_payload(&self.payload).is_ok()
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedIntent {
    pub id: String,
    pub event_type: String,
    pub command_id: String,
    pub payload: Value,
}

fn intent_key(intent: &GraphOutboxIntent) -> String {
    let mut bytes: Vec<u8> = Vec::new();
    for part in [
        intent.scope.company.as_str(),
        intent.scope.product.as_str(),
        intent.scope.workflow.as_str(),
        intent.scope.run_key.as_str(),
        intent.node_id.as_str(),
        intent.step_key.as_str(),
        intent.event_type.as_str(),
    ] {
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0);
    }
    let digest = Sha256::digest(&bytes);
    let mut key = String::with_capacity(68);
    key.push_str("gxo:");
    for byte in digest.iter() {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

pub fn plan(intent: &GraphOutboxIntent) -> Result<PlannedIntent, BusinessError> {
    intent.validate()?;
    Ok(PlannedIntent {
        id: intent_key(intent),
        event_type: intent.event_type.clone(),
        command_id: intent.command_id.clone(),
        payload: parse_payload(&intent.payload)?,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum IntentDisposition {
    New,
    Replay,
    Conflict,
}

fn disposition(stored: Option<&Value>, planned: &Value) -> IntentDisposition {
    match stored {
        None => IntentDisposition::New,
        Some(payload) if payload == planned => IntentDisposition::Replay,
        Some(_) => IntentDisposition::Conflict,
    }
}

fn payload_mismatch(stored: &StoredIntent, intent: &StoredIntent, terminal: bool) -> bool {
    !terminal
        && (stored.payload != intent.payload
            || stored.command_id != intent.command_id
            || stored.event_type != intent.event_type)
}

fn reuse_conflict(rows: &[StoredIntent], id: &str, event_type: &str, payload: &Value) -> bool {
    rows.iter()
        .any(|row| row.id != id || row.event_type != event_type || row.payload != *payload)
}

fn replay_fence(recorded_version: i64, run_version: i64) -> Result<(), BusinessError> {
    if recorded_version <= run_version {
        Ok(())
    } else {
        Err(stale_version())
    }
}

fn version_fence(recorded_version: i64, run_version: i64) -> Result<(), BusinessError> {
    if recorded_version == run_version {
        Ok(())
    } else {
        Err(stale_version())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredIntent {
    pub id: String,
    pub command_id: String,
    pub event_type: String,
    pub aggregate_type: String,
    pub aggregate_id: String,
    pub aggregate_version: i64,
    pub payload: Value,
    pub created_at: i64,
    pub claim_token: Option<String>,
    pub claim_until: Option<i64>,
    pub claim_fence: i64,
    pub uncertain_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Recorded {
    Started { run: GraphRun, intent: StoredIntent },
    Replayed { run: GraphRun, intent: StoredIntent },
}

fn same_scope(run: &GraphRun, scope: &GraphRunScope) -> bool {
    run.company == scope.company
        && run.product == scope.product
        && run.workflow == scope.workflow
        && run.run_key == scope.run_key
}

fn step_matches(run: &GraphRun, intent: &GraphOutboxIntent, output: &str) -> bool {
    run.checkpoint.steps().iter().any(|step| {
        step.node_id() == intent.node_id && step.key() == intent.step_key && step.output() == output
    })
}

fn intent_from_row(row: &sqlx::postgres::PgRow) -> Result<StoredIntent, Error> {
    let payload_text: String = row.try_get("payload_json")?;
    let parsed: Value = serde_json::from_str(&payload_text).map_err(|_| source_invalid())?;
    Ok(StoredIntent {
        id: row.try_get("id")?,
        command_id: row.try_get("command_id")?,
        event_type: row.try_get("event_type")?,
        aggregate_type: row.try_get("aggregate_type")?,
        aggregate_id: row.try_get("aggregate_id")?,
        aggregate_version: row.try_get("aggregate_version")?,
        payload: canonical(&parsed),
        created_at: row.try_get("created_at")?,
        claim_token: row.try_get("graph_claim_token")?,
        claim_until: row.try_get("graph_claim_until")?,
        claim_fence: row.try_get("graph_claim_fence")?,
        uncertain_at: row.try_get("graph_uncertain_at")?,
    })
}

async fn load_stored(
    connection: &mut PgConnection,
    id: &str,
) -> Result<Option<StoredIntent>, Error> {
    let row = sqlx::query(
        "SELECT id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at,\
         graph_claim_token,graph_claim_until,graph_claim_fence,graph_uncertain_at \
         FROM outbox_events WHERE id=$1",
    )
    .bind(id)
    .fetch_optional(&mut *connection)
    .await?;
    match row {
        Some(row) => Ok(Some(intent_from_row(&row)?)),
        None => Ok(None),
    }
}

async fn load_command_intents(
    connection: &mut PgConnection,
    aggregate_id: &str,
    command_id: &str,
) -> Result<Vec<StoredIntent>, Error> {
    let rows = sqlx::query(
        "SELECT id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at,\
         graph_claim_token,graph_claim_until,graph_claim_fence,graph_uncertain_at \
         FROM outbox_events WHERE aggregate_type=$1 AND aggregate_id=$2 AND command_id=$3",
    )
    .bind(AGGREGATE_TYPE)
    .bind(aggregate_id)
    .bind(command_id)
    .fetch_all(&mut *connection)
    .await?;
    rows.iter().map(intent_from_row).collect()
}

pub async fn load_intent(
    connection: &mut PgConnection,
    scope: &GraphRunScope,
    id: &str,
) -> Result<Option<StoredIntent>, Error> {
    scope.validate().map_err(|_| invalid())?;
    if !ok_id(id) {
        return Err(invalid().into());
    }
    let row = sqlx::query(
        "SELECT id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at,\
         graph_claim_token,graph_claim_until,graph_claim_fence,graph_uncertain_at \
         FROM outbox_events WHERE id=$1 AND aggregate_type=$2 AND aggregate_id=$3",
    )
    .bind(id)
    .bind(AGGREGATE_TYPE)
    .bind(scope_key(scope))
    .fetch_optional(&mut *connection)
    .await?;
    match row {
        Some(row) => Ok(Some(redacted(intent_from_row(&row)?))),
        None => Ok(None),
    }
}

async fn load_dispatch_state(
    connection: &mut PgConnection,
    id: &str,
) -> Result<Option<(StoredIntent, bool)>, Error> {
    if !ok_id(id) {
        return Err(invalid().into());
    }
    let row = sqlx::query(
        "SELECT id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at,published_at,\
         processed_at,dead_letter_at,graph_claim_token,graph_claim_until,graph_claim_fence,graph_uncertain_at \
         FROM outbox_events WHERE id=$1",
    )
    .bind(id)
    .fetch_optional(&mut *connection)
    .await?;
    match row {
        Some(row) => {
            let published_at: Option<i64> = row.try_get("published_at")?;
            let processed_at: Option<i64> = row.try_get("processed_at")?;
            let dead_letter_at: Option<i64> = row.try_get("dead_letter_at")?;
            let terminal =
                published_at.is_some() || processed_at.is_some() || dead_letter_at.is_some();
            Ok(Some((intent_from_row(&row)?, terminal)))
        }
        None => Ok(None),
    }
}

pub async fn record(
    store: &PgGraphRunStore,
    connection: &mut PgConnection,
    intent: &GraphOutboxIntent,
    owner_token: &str,
    expected_revision: u64,
    output: &str,
    next_node: Option<&str>,
    now: i64,
) -> Result<Recorded, Error> {
    if now <= 0 || !connection.is_in_transaction() {
        return Err(invalid().into());
    }
    let planned = plan(intent)?;
    let aggregate_id = scope_key(&intent.scope);
    let existing = load_stored(connection, &planned.id).await?;
    if let Some(stored) = existing.as_ref() {
        if !binding_matches(stored, &aggregate_id, &planned.event_type) {
            return Err(source_invalid().into());
        }
    }
    let siblings = load_command_intents(connection, &aggregate_id, &planned.command_id).await?;
    if reuse_conflict(
        &siblings,
        &planned.id,
        &planned.event_type,
        &planned.payload,
    ) {
        return Err(payload_conflict().into());
    }
    match disposition(existing.as_ref().map(|stored| &stored.payload), &planned.payload) {
        IntentDisposition::Conflict => Err(payload_conflict().into()),
        IntentDisposition::Replay => match existing {
            Some(stored) => {
                let Some(run) = store.load(connection, &intent.scope).await? else {
                    return Err(source_invalid().into());
                };
                if !same_scope(&run, &intent.scope) || !step_matches(&run, intent, output) {
                    return Err(source_invalid().into());
                }
                replay_fence(stored.aggregate_version, run.cursor_seq)?;
                Ok(Recorded::Replayed {
                    run,
                    intent: redacted(stored),
                })
            }
            None => Err(source_invalid().into()),
        },
        IntentDisposition::New => {
            let target = graph_entitlement::bound_target(&planned.payload)?;
            graph_entitlement::require_dispatch_edition(connection, &intent.scope.company, &target)
                .await?;
            let run = store
                .complete_step(
                    connection,
                    RunCompleteStepArgs {
                        scope: &intent.scope,
                        owner_token,
                        expected_revision,
                        node_id: &intent.node_id,
                        step_key: &intent.step_key,
                        output,
                        next_node,
                        now,
                    },
                )
                .await?;
            if !same_scope(&run, &intent.scope) || !step_matches(&run, intent, output) {
                return Err(source_invalid().into());
            }
            let version = run.cursor_seq;
            let aggregate_id = scope_key(&intent.scope);
            let inserted = sqlx::query(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at,next_attempt_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(id) DO NOTHING",
            )
            .bind(&planned.id)
            .bind(&planned.command_id)
            .bind(&planned.event_type)
            .bind(AGGREGATE_TYPE)
            .bind(&aggregate_id)
            .bind(version)
            .bind(planned.payload.to_string())
            .bind(now)
            .bind(MAX_CLOCK)
            .execute(&mut *connection)
            .await?;
            if inserted.rows_affected() == 1 {
                return Ok(Recorded::Started {
                    run,
                    intent: StoredIntent {
                        id: planned.id,
                        command_id: planned.command_id,
                        event_type: planned.event_type,
                        aggregate_type: AGGREGATE_TYPE.to_owned(),
                        aggregate_id,
                        aggregate_version: version,
                        payload: planned.payload,
                        created_at: now,
                        claim_token: None,
                        claim_until: None,
                        claim_fence: 0,
                        uncertain_at: None,
                    },
                });
            }
            let Some(winner) = load_stored(connection, &planned.id).await? else {
                return Err(source_invalid().into());
            };
            if !binding_matches(&winner, &aggregate_id, &planned.event_type) {
                return Err(source_invalid().into());
            }
            if disposition(Some(&winner.payload), &planned.payload)
                == IntentDisposition::Conflict
            {
                return Err(payload_conflict().into());
            }
            replay_fence(winner.aggregate_version, run.cursor_seq)?;
            Ok(Recorded::Replayed {
                run,
                intent: redacted(winner),
            })
        }
    }
}

async fn send<F, Fut>(intent: &StoredIntent, sender: F) -> Result<(), BusinessError>
where
    F: FnOnce(StoredIntent) -> Fut,
    Fut: Future<Output = Result<(), BusinessError>>,
{
    sender(intent.clone()).await
}

fn sender_view(intent: &StoredIntent) -> StoredIntent {
    let mut view = intent.clone();
    view.claim_token = None;
    view.claim_until = None;
    view
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Claim {
    Ready,
    Live,
    Uncertain,
}

fn claim_of(intent: &StoredIntent, now: i64) -> Claim {
    if intent.uncertain_at.is_some() {
        return Claim::Uncertain;
    }
    match (intent.claim_token.as_ref(), intent.claim_until) {
        (Some(_), Some(until)) if until >= now => Claim::Live,
        (Some(_), Some(_)) => Claim::Ready,
        (Some(_), None) | (None, Some(_)) => Claim::Uncertain,
        (None, None) => Claim::Ready,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Gate {
    Ready,
    Duplicate,
    Claimed,
    Uncertain,
}

fn gate(
    intent: &StoredIntent,
    terminal: bool,
    current_version: i64,
    now: i64,
) -> Result<Gate, BusinessError> {
    if intent.aggregate_type != AGGREGATE_TYPE {
        return Err(source_invalid());
    }
    if terminal {
        return Ok(Gate::Duplicate);
    }
    match claim_of(intent, now) {
        Claim::Live => return Ok(Gate::Claimed),
        Claim::Uncertain => return Ok(Gate::Uncertain),
        Claim::Ready => {}
    }
    if intent.aggregate_version != current_version {
        return Err(stale_version());
    }
    Ok(Gate::Ready)
}

async fn classify(
    pool: &PgPool,
    store: &PgGraphRunStore,
    scope: &GraphRunScope,
    intent_id: &str,
    _now: i64,
) -> Result<(StoredIntent, Gate), Error> {
    let mut connection = pool.acquire().await?;
    let mut tx: sqlx::postgres::PgTransaction<'_> = (&mut *connection).begin().await?;
    let Some((intent, terminal)) = load_dispatch_state(&mut tx, intent_id).await? else {
        return Err(not_found().into());
    };
    if intent.aggregate_id != scope_key(scope) {
        return Err(source_invalid().into());
    }
    let Some(run) = store.load(&mut tx, scope).await? else {
        return Err(source_invalid().into());
    };
    if !same_scope(&run, scope) {
        return Err(source_invalid().into());
    }
    let database_now = db_now(&mut tx).await?;
    let gate = gate(&intent, terminal, run.cursor_seq, database_now)?;
    tx.commit().await?;
    Ok((redacted(intent), gate))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dispatch {
    Sent(StoredIntent),
    Duplicate(StoredIntent),
    Claimed(StoredIntent),
    Uncertain(StoredIntent),
}

const CLAIM_SQL: &str = "UPDATE outbox_events SET graph_claim_token=$2,graph_claim_until=$3,\
     graph_claim_fence=graph_claim_fence+1 \
     WHERE id=$1 AND published_at IS NULL AND processed_at IS NULL \
     AND dead_letter_at IS NULL \
     AND (graph_claim_token IS NULL OR graph_claim_until<$6) \
     AND graph_uncertain_at IS NULL AND graph_claim_fence<$4 \
     AND aggregate_version=$5 RETURNING graph_claim_fence";
const UNCERTAIN_SQL: &str = "UPDATE outbox_events SET graph_uncertain_at=$3 \
     WHERE id=$1 AND graph_claim_token=$2 AND graph_claim_fence=$4 AND published_at IS NULL \
     AND aggregate_version=$5";
const UNCERTAIN_NOW_SQL: &str = "UPDATE outbox_events SET graph_uncertain_at=(extract(epoch FROM clock_timestamp()) * 1000)::bigint \
     WHERE id=$1 AND graph_claim_token=$2 AND graph_claim_fence=$3 AND published_at IS NULL \
     AND aggregate_version=$4";
const PUBLISHED_SQL: &str = "UPDATE outbox_events SET published_at=$3,processed_at=$3,graph_claim_token=NULL,\
     graph_claim_until=NULL,graph_uncertain_at=NULL \
     WHERE id=$1 AND graph_claim_token=$2 AND graph_claim_fence=$4 AND published_at IS NULL \
     AND graph_claim_until>=$3 AND aggregate_version=$5";
const RECONCILE_DELIVER_SQL: &str = concat!(
    "WITH runtime_owner AS MATERIALIZED (SELECT set_config('erpx.outbox_runtime','native-rust',true)) ",
    "UPDATE outbox_events SET published_at=$5,processed_at=$5,graph_claim_token=NULL,\
     graph_claim_until=NULL,graph_uncertain_at=NULL \
     FROM runtime_owner \
     WHERE id=$1 AND graph_claim_token=$2 AND graph_claim_fence=$3 AND published_at IS NULL \
     AND aggregate_version=$6 \
     AND (graph_uncertain_at IS NOT NULL OR graph_claim_until<$4)"
);
const RECONCILE_RELEASE_SQL: &str = concat!(
    "WITH runtime_owner AS MATERIALIZED (SELECT set_config('erpx.outbox_runtime','native-rust',true)) ",
    "UPDATE outbox_events SET graph_claim_token=NULL,graph_claim_until=NULL,\
     graph_uncertain_at=NULL \
     FROM runtime_owner \
     WHERE id=$1 AND graph_claim_token=$2 AND graph_claim_fence=$3 AND published_at IS NULL \
     AND aggregate_version=$5 \
     AND (graph_uncertain_at IS NOT NULL OR graph_claim_until<$4)"
);

pub async fn dispatch<F, Fut>(
    pool: &PgPool,
    store: &PgGraphRunStore,
    scope: &GraphRunScope,
    intent_id: &str,
    claim_token: &str,
    now: i64,
    sender: F,
) -> Result<Dispatch, Error>
where
    F: FnOnce(StoredIntent) -> Fut,
    Fut: Future<Output = Result<(), BusinessError>>,
{
    scope.validate().map_err(|_| invalid())?;
    if now <= 0 || !ok_id(intent_id) || !ok_claim_token(claim_token) {
        return Err(invalid().into());
    }
    let (mut intent, gate, fence, cross_target, deadline) = {
        let mut connection = pool.acquire().await?;
        let mut tx: sqlx::postgres::PgTransaction<'_> = (&mut *connection).begin().await?;
        let Some((intent, terminal)) = load_dispatch_state(&mut tx, intent_id).await? else {
            return Err(not_found().into());
        };
        if intent.aggregate_id != scope_key(scope) {
            return Err(source_invalid().into());
        }
        let Some(run) = store.load(&mut tx, scope).await? else {
            return Err(source_invalid().into());
        };
        if !same_scope(&run, scope) {
            return Err(source_invalid().into());
        }
        let database_now = db_now(&mut tx).await?;
        let deadline = claim_deadline(database_now)?;
        let gate = gate(&intent, terminal, run.cursor_seq, database_now)?;
        let cross_target = if gate == Gate::Ready {
            let siblings =
                load_command_intents(&mut tx, &intent.aggregate_id, &intent.command_id).await?;
            if reuse_conflict(&siblings, &intent.id, &intent.event_type, &intent.payload) {
                return Err(payload_conflict().into());
            }
            let target = graph_entitlement::bound_target(&intent.payload)?;
            graph_entitlement::require_dispatch_edition(&mut *tx, &run.company, &target).await?;
            Some(target)
        } else {
            None
        };
        let fence = match gate {
            Gate::Ready => {
                let row = sqlx::query(CLAIM_SQL)
                    .bind(intent_id)
                    .bind(claim_token)
                    .bind(deadline)
                    .bind(MAX_CLOCK)
                    .bind(intent.aggregate_version)
                    .bind(database_now)
                    .fetch_optional(&mut *tx)
                    .await?;
                row.map(|row| row.try_get::<i64, _>("graph_claim_fence"))
                    .transpose()?
            }
            _ => None,
        };
        tx.commit().await?;
        (intent, gate, fence, cross_target, deadline)
    };
    if gate == Gate::Duplicate {
        return Ok(Dispatch::Duplicate(redacted(intent)));
    }
    if gate == Gate::Claimed {
        return Ok(Dispatch::Claimed(redacted(intent)));
    }
    if gate == Gate::Uncertain {
        return Ok(Dispatch::Uncertain(redacted(intent)));
    }
    let Some(fence) = fence else {
        let (fresh, fresh_gate) = classify(pool, store, scope, intent_id, now).await?;
        return match fresh_gate {
            Gate::Duplicate => Ok(Dispatch::Duplicate(fresh)),
            Gate::Uncertain => Ok(Dispatch::Uncertain(fresh)),
            Gate::Claimed => Ok(Dispatch::Claimed(fresh)),
            Gate::Ready => Err(fence_exhausted().into()),
        };
    };
    intent.claim_token = Some(claim_token.to_owned());
    intent.claim_until = Some(deadline);
    intent.claim_fence = fence;
    intent.uncertain_at = None;
    let mut hold_tx = None;
    if let Some(target) = &cross_target {
        if *target != scope.company {
            let mut tx = pool.begin().await?;
            graph_entitlement::require_dispatch_edition(&mut *tx, &scope.company, target).await?;
            hold_tx = Some(tx);
        }
    }
    let sender_intent = sender_view(&intent);
    if let Err(error) = send(&sender_intent, sender).await {
        match hold_tx.take() {
            Some(mut tx) => {
                let uncertain_at = db_now(&mut tx).await?;
                let marked = sqlx::query(UNCERTAIN_SQL)
                    .bind(intent_id)
                    .bind(claim_token)
                    .bind(uncertain_at)
                    .bind(fence)
                    .bind(intent.aggregate_version)
                    .execute(&mut *tx)
                    .await?;
                if marked.rows_affected() != 1 {
                    return Err(claim_lost().into());
                }
                tx.commit().await?;
            }
            None => {
                let mut connection = pool.acquire().await?;
                let marked = sqlx::query(UNCERTAIN_NOW_SQL)
                    .bind(intent_id)
                    .bind(claim_token)
                    .bind(fence)
                    .bind(intent.aggregate_version)
                    .execute(&mut *connection)
                    .await?;
                if marked.rows_affected() != 1 {
                    return Err(claim_lost().into());
                }
            }
        }
        return Err(error.into());
    }
    let marked = match hold_tx.take() {
        Some(mut tx) => {
            let completed_at = db_now(&mut tx).await?;
            let Some(run) = store.load(&mut tx, scope).await? else {
                return Err(source_invalid().into());
            };
            if !same_scope(&run, scope) {
                return Err(source_invalid().into());
            }
            let marked = sqlx::query(PUBLISHED_SQL)
                .bind(intent_id)
                .bind(claim_token)
                .bind(completed_at)
                .bind(fence)
                .bind(run.cursor_seq)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            marked
        }
        None => {
            let mut tx = pool.begin().await?;
            let completed_at = db_now(&mut tx).await?;
            let Some(run) = store.load(&mut tx, scope).await? else {
                return Err(source_invalid().into());
            };
            if !same_scope(&run, scope) {
                return Err(source_invalid().into());
            }
            let marked = sqlx::query(PUBLISHED_SQL)
                .bind(intent_id)
                .bind(claim_token)
                .bind(completed_at)
                .bind(fence)
                .bind(run.cursor_seq)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            marked
        }
    };
    if marked.rows_affected() == 1 {
        return Ok(Dispatch::Sent(redacted(intent)));
    }
    let mut connection = pool.acquire().await?;
    sqlx::query(UNCERTAIN_NOW_SQL)
        .bind(intent_id)
        .bind(claim_token)
        .bind(fence)
        .bind(intent.aggregate_version)
        .execute(&mut *connection)
        .await?;
    let Some((fresh, terminal)) = load_dispatch_state(&mut *connection, intent_id).await? else {
        return Err(source_invalid().into());
    };
    bound_to_scope(&fresh, scope)?;
    Ok(if terminal {
        Dispatch::Duplicate(redacted(fresh))
    } else {
        Dispatch::Uncertain(redacted(fresh))
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReconcileGate {
    Deliver,
    Release,
}

fn reconcile_gate(
    intent: &StoredIntent,
    token: &str,
    fence: i64,
    now: i64,
    delivered: bool,
) -> Result<ReconcileGate, BusinessError> {
    if intent.claim_token.as_deref() != Some(token) || intent.claim_fence != fence {
        return Err(claim_lost());
    }
    match claim_of(intent, now) {
        Claim::Live => Err(dispatch_claimed()),
        Claim::Uncertain | Claim::Ready => Ok(if delivered {
            ReconcileGate::Deliver
        } else {
            ReconcileGate::Release
        }),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reconciled {
    Delivered(StoredIntent),
    Released(StoredIntent),
    Duplicate(StoredIntent),
}

pub async fn reconcile(
    pool: &PgPool,
    store: &PgGraphRunStore,
    scope: &GraphRunScope,
    intent: &StoredIntent,
    delivered: bool,
    now: i64,
) -> Result<Reconciled, Error> {
    scope.validate().map_err(|_| invalid())?;
    let Some(token) = intent.claim_token.as_ref() else {
        return Err(claim_lost().into());
    };
    if now <= 0 || !ok_id(&intent.id) || !ok_claim_token(token) {
        return Err(invalid().into());
    }
    let mut connection = pool.acquire().await?;
    let mut tx: sqlx::postgres::PgTransaction<'_> = (&mut *connection).begin().await?;
    let Some((stored, terminal)) = load_dispatch_state(&mut tx, &intent.id).await? else {
        return Err(not_found().into());
    };
    if stored.aggregate_type != AGGREGATE_TYPE || stored.aggregate_id != scope_key(scope) {
        return Err(source_invalid().into());
    }
    let Some(run) = store.load(&mut tx, scope).await? else {
        return Err(source_invalid().into());
    };
    if !same_scope(&run, scope) {
        return Err(source_invalid().into());
    }
    if !binding_matches(intent, &scope_key(scope), &stored.event_type) {
        return Err(source_invalid().into());
    }
    if payload_mismatch(&stored, intent, terminal) {
        return Err(payload_conflict().into());
    }
    if terminal {
        tx.commit().await?;
        return Ok(Reconciled::Duplicate(redacted(stored)));
    }
    version_fence(stored.aggregate_version, run.cursor_seq)?;
    let database_now = db_now(&mut tx).await?;
    let gate = reconcile_gate(&stored, token, intent.claim_fence, database_now, delivered)?;
    if gate == ReconcileGate::Deliver {
        let target = graph_entitlement::bound_target(&stored.payload)?;
        graph_entitlement::require_dispatch_edition(&mut *tx, &run.company, &target).await?;
    }
    let completed_at = database_now;
    let updated = match gate {
        ReconcileGate::Deliver => {
            sqlx::query(RECONCILE_DELIVER_SQL)
                .bind(&intent.id)
                .bind(token.as_str())
                .bind(intent.claim_fence)
                .bind(database_now)
                .bind(completed_at)
                .bind(run.cursor_seq)
                .execute(&mut *tx)
                .await?
        }
        ReconcileGate::Release => {
            sqlx::query(RECONCILE_RELEASE_SQL)
                .bind(&intent.id)
                .bind(token.as_str())
                .bind(intent.claim_fence)
                .bind(database_now)
                .bind(run.cursor_seq)
                .execute(&mut *tx)
                .await?
        }
    };
    if updated.rows_affected() == 1 {
        tx.commit().await?;
        let mut settled = stored;
        settled.claim_token = None;
        settled.claim_until = None;
        settled.uncertain_at = None;
        return Ok(if gate == ReconcileGate::Deliver {
            Reconciled::Delivered(settled)
        } else {
            Reconciled::Released(settled)
        });
    }
    tx.rollback().await?;
    let Some((fresh, terminal)) = load_dispatch_state(&mut *connection, &intent.id).await? else {
        return Err(source_invalid().into());
    };
    bound_to_scope(&fresh, scope)?;
    Ok(if terminal {
        Reconciled::Duplicate(redacted(fresh))
    } else {
        return Err(claim_lost().into());
    })
}

pub const MAX_DISCOVERY_LIMIT: i64 = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PendingOutcome {
    Ready,
    Claimed,
    Uncertain,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingIntent {
    pub scope: GraphRunScope,
    pub intent: StoredIntent,
    pub outcome: PendingOutcome,
    pub native_owned: bool,
}

const PENDING_SQL: &str = "SELECT o.id,o.command_id,o.event_type,o.aggregate_type,o.aggregate_id,\
     o.aggregate_version,o.payload_json,o.created_at,o.graph_claim_token,o.graph_claim_until,\
     o.graph_claim_fence,o.graph_uncertain_at,erpx_native_outbox_owned(o) AS native_owned \
     FROM outbox_events o WHERE o.aggregate_type=$1 AND o.aggregate_id=$2 \
     AND o.published_at IS NULL AND o.processed_at IS NULL AND o.dead_letter_at IS NULL \
     AND (NOT $6 OR (o.created_at,o.id)>($4,$5)) \
     ORDER BY o.created_at,o.id LIMIT $3";
const PENDING_GENERIC_SQL: &str = "SELECT q.id,q.command_id,q.event_type,q.aggregate_type,q.aggregate_id,\
     q.aggregate_version,q.payload_json,q.created_at,q.graph_claim_token,q.graph_claim_until,\
     q.graph_claim_fence,q.graph_uncertain_at,q.native_owned,q.pending_rank \
     FROM (SELECT o.id,o.command_id,o.event_type,o.aggregate_type,o.aggregate_id,\
     o.aggregate_version,o.payload_json,o.created_at,o.graph_claim_token,o.graph_claim_until,\
     o.graph_claim_fence,o.graph_uncertain_at,erpx_native_outbox_owned(o) AS native_owned,\
     CASE WHEN o.graph_uncertain_at IS NOT NULL \
       OR (o.graph_claim_token IS NULL) <> (o.graph_claim_until IS NULL) THEN 2 \
       WHEN o.graph_claim_token IS NOT NULL AND o.graph_claim_until>=$4 THEN 1 ELSE 0 END AS pending_rank \
     FROM outbox_events o WHERE o.aggregate_type=$1 AND o.aggregate_id=$2 \
     AND o.published_at IS NULL AND o.processed_at IS NULL AND o.dead_letter_at IS NULL \
     AND NOT erpx_native_outbox_owned(o)) q \
     WHERE NOT $8 OR (q.pending_rank,q.created_at,q.id)>($5,$6,$7) \
     ORDER BY q.pending_rank,q.created_at,q.id LIMIT $3";

#[derive(Clone, Debug, PartialEq)]
struct PendingCursor {
    rank: i32,
    created_at: i64,
    id: String,
}

fn pending_cursor(
    rank: Option<i32>,
    created_at: Option<i64>,
    id: Option<String>,
    generic_only: bool,
) -> Option<PendingCursor> {
    if generic_only && rank.is_none() {
        return None;
    }
    Some(PendingCursor {
        rank: rank.unwrap_or(0),
        created_at: created_at?,
        id: id?,
    })
}

fn pending_outcome(
    intent: &StoredIntent,
    terminal: bool,
    current_version: i64,
    now: i64,
) -> Result<Option<PendingOutcome>, BusinessError> {
    if intent.aggregate_type != AGGREGATE_TYPE {
        return Err(source_invalid());
    }
    if terminal {
        return Ok(None);
    }
    match claim_of(intent, now) {
        Claim::Uncertain => Ok(Some(PendingOutcome::Uncertain)),
        Claim::Live => Ok(Some(PendingOutcome::Claimed)),
        Claim::Ready => Ok(if intent.aggregate_version == current_version {
            Some(PendingOutcome::Ready)
        } else {
            None
        }),
    }
}

fn stored_shape_ok(intent: &StoredIntent) -> bool {
    ok_id(&intent.id)
        && ok_id(&intent.command_id)
        && ok_id(&intent.event_type)
        && intent.created_at > 0
        && intent.aggregate_version >= 0
        && intent.claim_fence >= 0
}

fn listed_pending(
    scope: &GraphRunScope,
    intent: StoredIntent,
    native_owned: bool,
    current_version: i64,
    now: i64,
) -> Option<PendingIntent> {
    if intent.aggregate_id != scope_key(scope) || !stored_shape_ok(&intent) {
        return None;
    }
    if graph_entitlement::bound_target(&intent.payload).is_err() {
        return None;
    }
    let outcome = pending_outcome(&intent, false, current_version, now)
        .ok()??;
    Some(PendingIntent {
        scope: scope.clone(),
        intent: redacted(intent),
        outcome,
        native_owned,
    })
}

fn validate_discovery(
    scopes: &[GraphRunScope],
    limit: i64,
    now: i64,
) -> Result<Vec<GraphRunScope>, BusinessError> {
    if now <= 0 || !(1..=MAX_DISCOVERY_LIMIT).contains(&limit) {
        return Err(invalid());
    }
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut ready: Vec<GraphRunScope> = Vec::new();
    for scope in scopes {
        scope.validate().map_err(|_| invalid())?;
        if seen.insert(scope_key(scope)) {
            ready.push(scope.clone());
        }
    }
    Ok(ready)
}

pub async fn discover_pending(
    pool: &PgPool,
    store: &PgGraphRunStore,
    scopes: &[GraphRunScope],
    limit: i64,
    now: i64,
) -> Result<Vec<PendingIntent>, Error> {
    discover(pool, store, scopes, limit, now, false).await
}

async fn discover(
    pool: &PgPool,
    store: &PgGraphRunStore,
    scopes: &[GraphRunScope],
    limit: i64,
    now: i64,
    generic_only: bool,
) -> Result<Vec<PendingIntent>, Error> {
    let scopes = validate_discovery(scopes, limit, now)?;
    let mut connection = pool.acquire().await?;
    let mut tx: sqlx::postgres::PgTransaction<'_> = (&mut *connection).begin().await?;
    let database_now = db_now(&mut tx).await?;
    let mut found: Vec<PendingIntent> = Vec::new();
    for scope in &scopes {
        if found.len() as i64 >= limit {
            break;
        }
        let aggregate_id = scope_key(scope);
        let mut current_version: Option<i64> = None;
        let mut cursor: Option<PendingCursor> = None;
        loop {
            if found.len() as i64 >= limit {
                break;
            }
            let remaining = limit - found.len() as i64;
            let rows = if generic_only {
                let (rank, created_at, id, has_cursor) = match &cursor {
                    Some(cursor) => (cursor.rank, cursor.created_at, cursor.id.clone(), true),
                    None => (0, 0, String::new(), false),
                };
                sqlx::query(PENDING_GENERIC_SQL)
                    .bind(AGGREGATE_TYPE)
                    .bind(&aggregate_id)
                    .bind(remaining)
                    .bind(database_now)
                    .bind(rank)
                    .bind(created_at)
                    .bind(id)
                    .bind(has_cursor)
                    .fetch_all(&mut *tx)
                    .await?
            } else {
                let (created_at, id, has_cursor) = match &cursor {
                    Some(cursor) => (cursor.created_at, cursor.id.clone(), true),
                    None => (0, String::new(), false),
                };
                sqlx::query(PENDING_SQL)
                    .bind(AGGREGATE_TYPE)
                    .bind(&aggregate_id)
                    .bind(remaining)
                    .bind(created_at)
                    .bind(id)
                    .bind(has_cursor)
                    .fetch_all(&mut *tx)
                    .await?
            };
            if rows.is_empty() {
                break;
            }
            if current_version.is_none() {
                let Some(run) = store.load(&mut tx, scope).await? else {
                    return Err(source_invalid().into());
                };
                if !same_scope(&run, scope) {
                    return Err(source_invalid().into());
                }
                current_version = Some(run.cursor_seq);
            }
            let Some(version) = current_version else {
                break;
            };
            for row in &rows {
                let Ok(intent) = intent_from_row(row) else {
                    continue;
                };
                let Ok(native_owned) = row.try_get::<bool, _>("native_owned") else {
                    continue;
                };
                if let Some(pending) =
                    listed_pending(scope, intent, native_owned, version, database_now)
                {
                    found.push(pending);
                }
            }
            let fetched = rows.len() as i64;
            let Some(last) = rows.last() else {
                break;
            };
            let rank = if generic_only {
                last.try_get::<i32, _>("pending_rank").ok()
            } else {
                None
            };
            match pending_cursor(
                rank,
                last.try_get::<i64, _>("created_at").ok(),
                last.try_get::<String, _>("id").ok(),
                generic_only,
            ) {
                Some(next) => cursor = Some(next),
                None => break,
            }
            if fetched < remaining {
                break;
            }
        }
    }
    tx.commit().await?;
    Ok(found)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PendingDispatchStatus {
    Sent,
    Duplicate,
    Claimed,
    Uncertain,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingDispatch {
    pub id: String,
    pub status: PendingDispatchStatus,
    pub code: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PendingAction {
    Dispatch,
    SkipClaimed,
    SkipUncertain,
    SkipNativeOwned,
}

fn pending_action(outcome: PendingOutcome, native_owned: bool) -> PendingAction {
    if native_owned {
        return PendingAction::SkipNativeOwned;
    }
    match outcome {
        PendingOutcome::Ready => PendingAction::Dispatch,
        PendingOutcome::Claimed => PendingAction::SkipClaimed,
        PendingOutcome::Uncertain => PendingAction::SkipUncertain,
    }
}

fn dispatch_status(dispatched: &Dispatch) -> PendingDispatchStatus {
    match dispatched {
        Dispatch::Sent(_) => PendingDispatchStatus::Sent,
        Dispatch::Duplicate(_) => PendingDispatchStatus::Duplicate,
        Dispatch::Claimed(_) => PendingDispatchStatus::Claimed,
        Dispatch::Uncertain(_) => PendingDispatchStatus::Uncertain,
    }
}

fn error_code(error: &Error) -> &'static str {
    match error {
        Error::Business(business) => business.code,
        Error::Persistence(persistence) => persistence.code,
    }
}

fn settled(id: String, result: Result<Dispatch, Error>) -> PendingDispatch {
    match result {
        Ok(dispatched) => PendingDispatch {
            id,
            status: dispatch_status(&dispatched),
            code: None,
        },
        Err(error) => PendingDispatch {
            id,
            status: PendingDispatchStatus::Failed,
            code: Some(error_code(&error)),
        },
    }
}

pub async fn dispatch_pending<F, Fut>(
    pool: &PgPool,
    store: &PgGraphRunStore,
    scopes: &[GraphRunScope],
    limit: i64,
    claim_token: &str,
    now: i64,
    sender: F,
) -> Result<Vec<PendingDispatch>, Error>
where
    F: Fn(StoredIntent) -> Fut,
    Fut: Future<Output = Result<(), BusinessError>>,
{
    if now <= 0 || !ok_claim_token(claim_token) {
        return Err(invalid().into());
    }
    let pending = discover(pool, store, scopes, limit, now, true).await?;
    let mut report = Vec::with_capacity(pending.len());
    for row in pending {
        let id = row.intent.id.clone();
        match pending_action(row.outcome, row.native_owned) {
            PendingAction::SkipNativeOwned => continue,
            PendingAction::SkipClaimed => report.push(PendingDispatch {
                id,
                status: PendingDispatchStatus::Claimed,
                code: None,
            }),
            PendingAction::SkipUncertain => report.push(PendingDispatch {
                id,
                status: PendingDispatchStatus::Uncertain,
                code: None,
            }),
            PendingAction::Dispatch => {
                let sender_ref = &sender;
                let result = dispatch(
                    pool,
                    store,
                    &row.scope,
                    &row.intent.id,
                    claim_token,
                    now,
                    move |sent: StoredIntent| (*sender_ref)(sent),
                )
                .await;
                report.push(settled(id, result));
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn company(id: &str) -> CompanyId {
        CompanyId::new(id).unwrap()
    }

    fn scope() -> GraphRunScope {
        GraphRunScope {
            company: company("company-1"),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
        }
    }

    fn intent() -> GraphOutboxIntent {
        GraphOutboxIntent {
            scope: scope(),
            node_id: "t".into(),
            step_key: "k1".into(),
            event_type: "finance.invoice.paid".into(),
            command_id: "cmd-1".into(),
            payload: "{\"b\":1,\"a\":2}".into(),
        }
    }

    fn stored() -> StoredIntent {
        StoredIntent {
            id: "gxo:stored".into(),
            command_id: "cmd-1".into(),
            event_type: "finance.invoice.paid".into(),
            aggregate_type: AGGREGATE_TYPE.into(),
            aggregate_id: scope_key(&scope()),
            aggregate_version: 3,
            payload: serde_json::json!({"a": 2, "b": 1}),
            created_at: 100,
            claim_token: None,
            claim_until: None,
            claim_fence: 0,
            uncertain_at: None,
        }
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    #[test]
    fn plan_binds_intent_to_stable_scoped_key() {
        let planned = plan(&intent()).unwrap();
        assert_eq!(planned.id.len(), 68);
        assert!(planned.id.starts_with("gxo:"));
        assert_eq!(planned, plan(&intent()).unwrap());
        let mut whitespace = intent();
        whitespace.payload = "{ \"a\" : 2, \"b\" : 1 }".into();
        assert_eq!(planned.id, plan(&whitespace).unwrap().id);
        let mut other_payload = intent();
        other_payload.payload = "{\"a\":3}".into();
        let replanned = plan(&other_payload).unwrap();
        assert_eq!(planned.id, replanned.id);
        assert_ne!(planned.payload, replanned.payload);
        let mut other_node = intent();
        other_node.node_id = "u".into();
        assert_ne!(planned.id, plan(&other_node).unwrap().id);
        let mut other_step = intent();
        other_step.step_key = "k2".into();
        assert_ne!(planned.id, plan(&other_step).unwrap().id);
        let mut other_event = intent();
        other_event.event_type = "finance.invoice.issued".into();
        assert_ne!(planned.id, plan(&other_event).unwrap().id);
        let mut other_run = intent();
        other_run.scope.run_key = "run-key-2".into();
        assert_ne!(planned.id, plan(&other_run).unwrap().id);
        let mut other_company = intent();
        other_company.scope.company = company("company-2");
        assert_ne!(planned.id, plan(&other_company).unwrap().id);
    }

    #[test]
    fn plan_canonicalizes_nested_payload_keys() {
        let mut nested = intent();
        nested.payload = "{\"b\":{\"y\":2,\"x\":3},\"a\":[{\"q\":1,\"p\":0}]}".into();
        let planned = plan(&nested).unwrap();
        assert_eq!(
            planned.payload,
            serde_json::json!({"a": [{"p": 0, "q": 1}], "b": {"x": 3, "y": 2}})
        );
        assert_eq!(
            planned.payload.to_string(),
            "{\"a\":[{\"p\":0,\"q\":1}],\"b\":{\"x\":3,\"y\":2}}"
        );
    }

    #[test]
    fn plan_rejects_invalid_intents() {
        let mut bad = intent();
        bad.node_id = String::new();
        assert_eq!(code(plan(&bad)), "GRAPH_OUTBOX_INVALID");
        let mut bad = intent();
        bad.step_key = "bad\tkey".into();
        assert_eq!(code(plan(&bad)), "GRAPH_OUTBOX_INVALID");
        let mut bad = intent();
        bad.event_type = String::new();
        assert_eq!(code(plan(&bad)), "GRAPH_OUTBOX_INVALID");
        let mut bad = intent();
        bad.command_id = "c".repeat(201);
        assert_eq!(code(plan(&bad)), "GRAPH_OUTBOX_INVALID");
        let mut bad = intent();
        bad.payload = String::new();
        assert_eq!(code(plan(&bad)), "GRAPH_OUTBOX_INVALID");
        let mut bad = intent();
        bad.payload = "{".into();
        assert_eq!(code(plan(&bad)), "GRAPH_OUTBOX_INVALID");
        let mut bad = intent();
        bad.payload = "1".repeat(MAX_PAYLOAD_BYTES + 1);
        assert_eq!(code(plan(&bad)), "GRAPH_OUTBOX_INVALID");
        let mut bad = intent();
        bad.scope.workflow = String::new();
        assert_eq!(code(plan(&bad)), "GRAPH_OUTBOX_INVALID");
    }

    #[test]
    fn disposition_covers_new_replay_and_conflict() {
        let planned = plan(&intent()).unwrap();
        assert_eq!(
            disposition(None, &planned.payload),
            IntentDisposition::New
        );
        let same = serde_json::json!({"a": 2, "b": 1});
        assert_eq!(
            disposition(Some(&same), &planned.payload),
            IntentDisposition::Replay
        );
        let different = serde_json::json!({"a": 2, "b": 9});
        assert_eq!(
            disposition(Some(&different), &planned.payload),
            IntentDisposition::Conflict
        );
    }

    #[test]
    fn command_reuse_with_changed_payload_fails_closed() {
        let planned = plan(&intent()).unwrap();
        let mut same = stored();
        same.id = planned.id.clone();
        assert!(!reuse_conflict(
            &[same.clone()],
            &planned.id,
            &planned.event_type,
            &planned.payload
        ));
        assert!(!reuse_conflict(
            &[],
            &planned.id,
            &planned.event_type,
            &planned.payload
        ));
        let mut changed = same.clone();
        changed.id = "gxo:other-step".into();
        changed.payload = serde_json::json!({"a": 2, "b": 9});
        assert!(reuse_conflict(
            &[changed],
            &planned.id,
            &planned.event_type,
            &planned.payload
        ));
        let mut other_event = same.clone();
        other_event.event_type = "finance.invoice.issued".into();
        assert!(reuse_conflict(
            &[other_event],
            &planned.id,
            &planned.event_type,
            &planned.payload
        ));
        let mut other_intent = same;
        other_intent.id = "gxo:other-step".into();
        assert!(reuse_conflict(
            &[other_intent],
            &planned.id,
            &planned.event_type,
            &planned.payload
        ));
    }

    #[test]
    fn replay_fence_allows_replay_at_or_after_the_recorded_version() {
        assert_eq!(replay_fence(3, 3), Ok(()));
        for run in [4, 5] {
            assert_eq!(replay_fence(3, run), Ok(()), "run={run}");
        }
        for (recorded, run) in [(4, 3), (5, 3)] {
            let error = replay_fence(recorded, run).unwrap_err();
            assert_eq!(
                error.code, "GRAPH_OUTBOX_STALE_VERSION",
                "recorded={recorded} run={run}"
            );
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn restart_replay_after_run_advances_resolves_persisted_identity() {
        let stored = stored();
        assert_eq!(replay_fence(stored.aggregate_version, 3), Ok(()));
        for advanced in [4, 5] {
            assert_eq!(
                replay_fence(stored.aggregate_version, advanced),
                Ok(()),
                "advanced={advanced}"
            );
        }
        for behind in [2, 1] {
            let error = replay_fence(stored.aggregate_version, behind).unwrap_err();
            assert_eq!(
                error.code, "GRAPH_OUTBOX_STALE_VERSION",
                "behind={behind}"
            );
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        let different = serde_json::json!({"a": 2, "b": 9});
        assert_eq!(
            disposition(Some(&different), &serde_json::json!({"a": 2, "b": 1})),
            IntentDisposition::Conflict
        );
    }

    #[test]
    fn restart_replay_with_regenerated_command_returns_the_persisted_identity() {
        let planned = plan(&intent()).unwrap();
        let mut persisted = stored();
        persisted.id = planned.id.clone();
        let mut restarted = intent();
        restarted.command_id = "cmd-regenerated".into();
        let replanned = plan(&restarted).unwrap();
        assert_eq!(replanned.id, persisted.id);
        assert_eq!(
            disposition(Some(&persisted.payload), &replanned.payload),
            IntentDisposition::Replay
        );
        assert!(!reuse_conflict(
            &[],
            &replanned.id,
            &replanned.event_type,
            &replanned.payload
        ));
        assert_eq!(replay_fence(persisted.aggregate_version, 7), Ok(()));
        let resolved = redacted(persisted.clone());
        assert_eq!(resolved.id, persisted.id);
        assert_eq!(resolved.command_id, "cmd-1");
        assert_eq!(resolved.payload, planned.payload);
    }

    #[test]
    fn scope_key_binds_the_full_tenant_scope() {
        let base = scope_key(&scope());
        assert!(base.starts_with("gxs:"));
        assert_eq!(base, scope_key(&scope()));
        let mut other = scope();
        other.company = company("company-2");
        assert_ne!(base, scope_key(&other));
        let mut other = scope();
        other.product = "crm".into();
        assert_ne!(base, scope_key(&other));
        let mut other = scope();
        other.workflow = "ship".into();
        assert_ne!(base, scope_key(&other));
        let mut other = scope();
        other.run_key = "run-key-2".into();
        assert_ne!(base, scope_key(&other));
    }

    #[test]
    fn redacted_view_drops_the_claim_token_only() {
        let mut held = stored();
        held.claim_token = Some("claim-token-held-0123456789abcdef".into());
        held.claim_until = Some(500);
        held.claim_fence = 7;
        let view = redacted(held.clone());
        assert_eq!(view.claim_token, None);
        assert_eq!(view.claim_fence, 7);
        assert_eq!(view.claim_until, None);
        assert_eq!(view.payload, held.payload);
        assert!(ok_claim_token("claim-token-held-0123456789abcdef"));
        assert!(!ok_claim_token("tok-1"));
        assert!(!ok_claim_token(""));
        assert!(ok_claim_token(&"x".repeat(32)));
        assert!(!ok_claim_token(&"x".repeat(31)));
    }

    #[test]
    fn lost_ack_views_preserve_fence_for_delayed_receipt_reconcile() {
        let mut row = claimed("tok-1", 500);
        row.uncertain_at = Some(120);
        row.aggregate_version = 2;
        let view = redacted(row.clone());
        assert_eq!(view.id, row.id);
        assert_eq!(view.command_id, row.command_id);
        assert_eq!(view.event_type, row.event_type);
        assert_eq!(view.payload, row.payload);
        assert_eq!(view.aggregate_version, row.aggregate_version);
        assert_eq!(view.claim_token, None);
        assert_eq!(view.claim_until, None);
        assert_eq!(view.claim_fence, row.claim_fence);
        assert_eq!(
            reconcile_gate(&row, "tok-1", view.claim_fence, 200, true),
            Ok(ReconcileGate::Deliver)
        );
        assert_eq!(
            reconcile_gate(&row, "tok-1", view.claim_fence, 200, false),
            Ok(ReconcileGate::Release)
        );
        let error = reconcile_gate(&row, "tok-1", 0, 200, true).unwrap_err();
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
        let mut holder = sender_view(&row);
        assert_eq!(holder.id, row.id);
        assert_eq!(holder.command_id, row.command_id);
        assert_eq!(holder.event_type, row.event_type);
        assert_eq!(holder.payload, row.payload);
        assert_eq!(holder.aggregate_version, row.aggregate_version);
        assert_eq!(holder.claim_token, None);
        assert_eq!(holder.claim_until, None);
        assert_eq!(holder.claim_fence, row.claim_fence);
        holder.claim_token = row.claim_token.clone();
        assert_eq!(
            reconcile_gate(&row, "tok-1", holder.claim_fence, 200, true),
            Ok(ReconcileGate::Deliver)
        );
        assert_eq!(
            reconcile_gate(&row, "tok-1", holder.claim_fence, 200, false),
            Ok(ReconcileGate::Release)
        );
        let error = reconcile_gate(&row, "tok-1", 0, 200, true).unwrap_err();
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
    }

    #[test]
    fn binding_matches_requires_type_scope_and_event() {
        let stored = stored();
        assert!(binding_matches(
            &stored,
            &scope_key(&scope()),
            "finance.invoice.paid"
        ));
        let mut foreign = stored.clone();
        foreign.aggregate_type = "invoice".into();
        assert!(!binding_matches(
            &foreign,
            &scope_key(&scope()),
            "finance.invoice.paid"
        ));
        let mut other_scope = scope();
        other_scope.run_key = "run-key-2".into();
        assert!(!binding_matches(
            &stored,
            &scope_key(&other_scope),
            "finance.invoice.paid"
        ));
        assert!(!binding_matches(
            &stored,
            &scope_key(&scope()),
            "finance.invoice.issued"
        ));
    }

    #[test]
    fn reconcile_caller_binding_rejects_cross_tenant_aggregate() {
        let stored = stored();
        let caller = stored.clone();
        assert!(binding_matches(
            &caller,
            &scope_key(&scope()),
            &stored.event_type
        ));
        let mut other = scope();
        other.company = company("company-2");
        let mut foreign = stored.clone();
        foreign.aggregate_id = scope_key(&other);
        assert!(!binding_matches(
            &foreign,
            &scope_key(&scope()),
            &stored.event_type
        ));
        let mut other = scope();
        other.product = "crm".into();
        let mut foreign = stored.clone();
        foreign.aggregate_id = scope_key(&other);
        assert!(!binding_matches(
            &foreign,
            &scope_key(&scope()),
            &stored.event_type
        ));
        let mut foreign = stored.clone();
        foreign.aggregate_type = "invoice".into();
        assert!(!binding_matches(
            &foreign,
            &scope_key(&scope()),
            &stored.event_type
        ));
    }

    #[test]
    fn bound_to_scope_rejects_row_from_another_company_scope() {
        let stored = stored();
        assert_eq!(bound_to_scope(&stored, &scope()), Ok(()));
        let mut other = scope();
        other.company = company("company-2");
        assert_eq!(
            bound_to_scope(&stored, &other).unwrap_err().code,
            "GRAPH_OUTBOX_SOURCE_INVALID"
        );
        let mut foreign = stored.clone();
        foreign.aggregate_id = scope_key(&other);
        assert_eq!(
            bound_to_scope(&foreign, &scope()).unwrap_err().code,
            "GRAPH_OUTBOX_SOURCE_INVALID"
        );
        let mut wrong_type = self::stored();
        wrong_type.aggregate_type = "invoice".into();
        assert!(bound_to_scope(&wrong_type, &scope()).is_err());
    }

    #[test]
    fn duplicate_reconcile_reuses_committed_payload_for_mismatched_caller() {
        let stored = stored();
        let mut forged = stored.clone();
        forged.payload = serde_json::json!({"a": 9, "b": 1});
        assert!(payload_mismatch(&stored, &forged, false));
        assert!(!payload_mismatch(&stored, &forged, true));
        assert!(!payload_mismatch(&stored, &stored, false));
        assert_eq!(redacted(stored.clone()), redacted(stored.clone()));
        assert_eq!(redacted(stored.clone()).payload, stored.payload);
        assert_ne!(redacted(stored.clone()).payload, forged.payload);
    }

    #[tokio::test]
    async fn send_calls_sender_once_and_keeps_intent() {
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(AtomicUsize::new(0));
        let intent = stored();
        let expected = intent.clone();
        let sender_calls = Arc::clone(&calls);
        let sender_seen = Arc::clone(&seen);
        let result = send(&intent, move |sent: StoredIntent| {
            let sender_calls = Arc::clone(&sender_calls);
            let sender_seen = Arc::clone(&sender_seen);
            async move {
                sender_calls.fetch_add(1, Ordering::SeqCst);
                if sent == expected {
                    sender_seen.fetch_add(1, Ordering::SeqCst);
                }
                Ok(())
            }
        })
        .await;
        assert_eq!(result, Ok(()));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        assert_eq!(intent, stored());
    }

    #[tokio::test]
    async fn send_failure_is_returned_without_retry() {
        let calls = Arc::new(AtomicUsize::new(0));
        let intent = stored();
        let sender_calls = Arc::clone(&calls);
        let result = send(&intent, move |_sent: StoredIntent| {
            let sender_calls = Arc::clone(&sender_calls);
            async move {
                sender_calls.fetch_add(1, Ordering::SeqCst);
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "SENDER_DOWN",
                    "The sender is unavailable.",
                ))
            }
        })
        .await;
        let error = result.unwrap_err();
        assert_eq!(error.code, "SENDER_DOWN");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(intent, stored());
    }

    #[test]
    fn sender_view_preserves_command_key_across_reclaim() {
        let mut row = claimed("tok-1", 500);
        let first = sender_view(&row);
        assert_eq!(first.command_id, "cmd-1");
        assert_eq!(first.claim_token, None);
        assert_eq!(first.claim_until, None);
        assert_eq!(first.claim_fence, 1);
        row.claim_token = None;
        row.claim_until = None;
        row.claim_token = Some("tok-2".into());
        row.claim_until = Some(900);
        row.claim_fence = 2;
        let retry = sender_view(&row);
        assert_eq!(retry.command_id, first.command_id);
        assert_eq!(retry.id, first.id);
        assert_eq!(retry.event_type, first.event_type);
        assert_eq!(retry.payload, first.payload);
        assert_eq!(retry.claim_token, None);
        assert_eq!(retry.claim_until, None);
        assert_eq!(retry.claim_fence, 2);
    }

    fn claimed(token: &str, until: i64) -> StoredIntent {
        let mut intent = stored();
        intent.claim_token = Some(token.into());
        intent.claim_until = Some(until);
        intent.claim_fence = 1;
        intent
    }

    #[test]
    fn gate_ready_only_at_current_version_without_receipt() {
        assert_eq!(gate(&stored(), false, 3, 100), Ok(Gate::Ready));
        for current in [2, 4] {
            let error = gate(&stored(), false, current, 100).unwrap_err();
            assert_eq!(
                error.code, "GRAPH_OUTBOX_STALE_VERSION",
                "current={current}"
            );
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn gate_duplicate_when_receipt_exists() {
        assert_eq!(gate(&stored(), true, 3, 100), Ok(Gate::Duplicate));
        assert_eq!(gate(&stored(), true, 9, 100), Ok(Gate::Duplicate));
        let mut uncertain = claimed("tok-1", 30);
        uncertain.uncertain_at = Some(50);
        assert_eq!(gate(&uncertain, true, 3, 100), Ok(Gate::Duplicate));
    }

    #[test]
    fn gate_rejects_foreign_aggregate() {
        let mut foreign = stored();
        foreign.aggregate_type = "invoice".into();
        let error = gate(&foreign, false, 3, 100).unwrap_err();
        assert_eq!(error.code, "GRAPH_OUTBOX_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            gate(&foreign, true, 3, 100).unwrap_err().code,
            "GRAPH_OUTBOX_SOURCE_INVALID"
        );
    }

    #[test]
    fn gate_claimed_while_claim_is_live() {
        assert_eq!(
            gate(&claimed("tok-1", 101), false, 3, 100),
            Ok(Gate::Claimed)
        );
        assert_eq!(
            gate(&claimed("tok-1", 100), false, 3, 100),
            Ok(Gate::Claimed)
        );
        assert_eq!(
            gate(&claimed("tok-1", 101), false, 9, 100),
            Ok(Gate::Claimed)
        );
    }

    #[test]
    fn gate_ready_when_claim_expired_unmarked_and_uncertain_when_marked() {
        assert_eq!(gate(&claimed("tok-1", 99), false, 3, 100), Ok(Gate::Ready));
        assert_eq!(claim_of(&claimed("tok-1", 99), 100), Claim::Ready);
        let mut marked = claimed("tok-1", 500);
        marked.uncertain_at = Some(120);
        assert_eq!(gate(&marked, false, 3, 100), Ok(Gate::Uncertain));
        let mut marked_expired = claimed("tok-1", 99);
        marked_expired.uncertain_at = Some(120);
        assert_eq!(gate(&marked_expired, false, 3, 100), Ok(Gate::Uncertain));
        let mut no_until = stored();
        no_until.claim_token = Some("tok-1".into());
        assert_eq!(claim_of(&no_until, 100), Claim::Uncertain);
        assert_eq!(gate(&no_until, false, 3, 100), Ok(Gate::Uncertain));
        assert_eq!(claim_of(&stored(), 100), Claim::Ready);
    }

    #[test]
    fn partial_claim_without_token_is_uncertain_never_ready() {
        for until in [99, 100, 500] {
            let mut partial = stored();
            partial.claim_until = Some(until);
            assert_eq!(claim_of(&partial, 100), Claim::Uncertain, "until={until}");
            assert_eq!(gate(&partial, false, 3, 100), Ok(Gate::Uncertain));
            assert_eq!(
                pending_outcome(&partial, false, 3, 100),
                Ok(Some(PendingOutcome::Uncertain))
            );
        }
        assert_eq!(claim_of(&stored(), 100), Claim::Ready);
        assert_eq!(gate(&stored(), false, 3, 100), Ok(Gate::Ready));
    }

    #[test]
    fn gate_expired_unmarked_claim_reclaims_at_current_version_but_terminal_wins() {
        assert_eq!(gate(&claimed("tok-1", 99), false, 3, 100), Ok(Gate::Ready));
        let error = gate(&claimed("tok-1", 99), false, 9, 100).unwrap_err();
        assert_eq!(error.code, "GRAPH_OUTBOX_STALE_VERSION");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            gate(&claimed("tok-1", 99), true, 3, 100),
            Ok(Gate::Duplicate)
        );
        assert_eq!(claim_of(&claimed("tok-1", 99), 100), Claim::Ready);
        assert_eq!(
            reconcile_gate(&claimed("tok-1", 99), "tok-1", 1, 100, true),
            Ok(ReconcileGate::Deliver)
        );
        assert_eq!(
            reconcile_gate(&claimed("tok-1", 99), "tok-1", 1, 100, false),
            Ok(ReconcileGate::Release)
        );
        let mut no_token = stored();
        no_token.claim_until = Some(500);
        assert_eq!(gate(&no_token, false, 3, 100), Ok(Gate::Uncertain));
    }

    #[test]
    fn claim_deadline_never_overflows_the_clock_bound() {
        assert_eq!(claim_deadline(100), Ok(100 + CLAIM_LEASE_MS));
        assert_eq!(
            claim_deadline(MAX_CLOCK).unwrap_err().code,
            "GRAPH_OUTBOX_INVALID"
        );
        assert_eq!(
            claim_deadline(MAX_CLOCK - CLAIM_LEASE_MS + 1)
                .unwrap_err()
                .code,
            "GRAPH_OUTBOX_INVALID"
        );
        assert_eq!(claim_deadline(MAX_CLOCK - CLAIM_LEASE_MS), Ok(MAX_CLOCK));
    }

    #[test]
    fn reconcile_gate_requires_the_uncertain_claim_token_and_fence() {
        let mut uncertain = claimed("tok-1", 500);
        uncertain.uncertain_at = Some(120);
        assert_eq!(
            reconcile_gate(&uncertain, "tok-1", 1, 200, true),
            Ok(ReconcileGate::Deliver)
        );
        assert_eq!(
            reconcile_gate(&uncertain, "tok-1", 1, 200, false),
            Ok(ReconcileGate::Release)
        );
        let error = reconcile_gate(&uncertain, "tok-2", 1, 200, true).unwrap_err();
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = reconcile_gate(&uncertain, "tok-1", 2, 200, true).unwrap_err();
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
        let expired = claimed("tok-1", 10);
        assert_eq!(
            reconcile_gate(&expired, "tok-1", 1, 200, false),
            Ok(ReconcileGate::Release)
        );
        assert_eq!(
            reconcile_gate(&expired, "tok-1", 1, 200, true),
            Ok(ReconcileGate::Deliver)
        );
    }

    #[test]
    fn reconcile_version_fence_denies_superseded_intent() {
        assert_eq!(version_fence(3, 3), Ok(()));
        for (recorded, run) in [(2, 3), (3, 4), (2, 4)] {
            let error = version_fence(recorded, run).unwrap_err();
            assert_eq!(
                error.code, "GRAPH_OUTBOX_STALE_VERSION",
                "recorded={recorded} run={run}"
            );
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        let mut superseded = claimed("tok-1", 500);
        superseded.uncertain_at = Some(120);
        superseded.aggregate_version = 2;
        assert_eq!(
            version_fence(superseded.aggregate_version, 3).unwrap_err().code,
            "GRAPH_OUTBOX_STALE_VERSION"
        );
        assert_eq!(
            reconcile_gate(&superseded, "tok-1", 1, 200, true),
            Ok(ReconcileGate::Deliver)
        );
        assert_eq!(
            reconcile_gate(&superseded, "tok-1", 1, 200, false),
            Ok(ReconcileGate::Release)
        );
    }

    #[test]
    fn reconcile_gate_rejects_live_or_absent_claims() {
        let error = reconcile_gate(&claimed("tok-1", 500), "tok-1", 1, 200, true).unwrap_err();
        assert_eq!(error.code, "GRAPH_OUTBOX_DISPATCH_CLAIMED");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = reconcile_gate(&stored(), "tok-1", 0, 200, true).unwrap_err();
        assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST");
    }

    #[test]
    fn reconcile_gate_rejects_stale_attempt_after_claim_turnover() {
        let mut current = claimed("tok-2", 500);
        current.claim_fence = 2;
        current.uncertain_at = Some(120);
        for delivered in [true, false] {
            let error = reconcile_gate(&current, "tok-1", 1, 200, delivered).unwrap_err();
            assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST", "{delivered}");
            assert_eq!(error.kind, FailureKind::Conflict, "{delivered}");
            let error = reconcile_gate(&current, "tok-2", 1, 200, delivered).unwrap_err();
            assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST", "{delivered}");
        }
        let mut expired = claimed("tok-2", 10);
        expired.claim_fence = 2;
        for delivered in [true, false] {
            let error = reconcile_gate(&expired, "tok-1", 1, 200, delivered).unwrap_err();
            assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST", "{delivered}");
        }
        assert_eq!(
            reconcile_gate(&current, "tok-2", 2, 200, true),
            Ok(ReconcileGate::Deliver)
        );
        assert_eq!(
            reconcile_gate(&expired, "tok-2", 2, 200, false),
            Ok(ReconcileGate::Release)
        );
    }

    #[test]
    fn pending_outcome_ready_only_at_current_version() {
        assert_eq!(
            pending_outcome(&stored(), false, 3, 100),
            Ok(Some(PendingOutcome::Ready))
        );
        for current in [2, 4] {
            assert_eq!(
                pending_outcome(&stored(), false, current, 100),
                Ok(None),
                "current={current}"
            );
        }
        assert_eq!(pending_outcome(&stored(), true, 3, 100), Ok(None));
        assert_eq!(pending_outcome(&stored(), true, 9, 100), Ok(None));
    }

    #[test]
    fn pending_outcome_skips_stale_ready_so_discovery_progresses() {
        let mut stale = stored();
        stale.aggregate_version = 2;
        let rows = [stale, stored()];
        let mut found = Vec::new();
        for row in &rows {
            if let Some(outcome) = pending_outcome(row, false, 3, 100).unwrap() {
                found.push(outcome);
            }
        }
        assert_eq!(found, vec![PendingOutcome::Ready]);
    }

    #[test]
    fn pending_outcome_ready_for_expired_unmarked_but_never_for_marked_or_live() {
        assert_eq!(
            pending_outcome(&claimed("tok-1", 99), false, 3, 100),
            Ok(Some(PendingOutcome::Ready))
        );
        assert_eq!(
            pending_outcome(&claimed("tok-1", 99), false, 9, 100),
            Ok(None)
        );
        let mut marked = claimed("tok-1", 500);
        marked.uncertain_at = Some(120);
        assert_eq!(
            pending_outcome(&marked, false, 3, 200),
            Ok(Some(PendingOutcome::Uncertain))
        );
        let mut no_until = stored();
        no_until.claim_token = Some("tok-1".into());
        assert_eq!(
            pending_outcome(&no_until, false, 3, 100),
            Ok(Some(PendingOutcome::Uncertain))
        );
        assert_eq!(
            pending_outcome(&claimed("tok-1", 101), false, 3, 100),
            Ok(Some(PendingOutcome::Claimed))
        );
        assert_eq!(
            pending_outcome(&claimed("tok-1", 100), false, 3, 100),
            Ok(Some(PendingOutcome::Claimed))
        );
        let mut foreign = stored();
        foreign.aggregate_type = "invoice".into();
        let error = pending_outcome(&foreign, false, 3, 100).unwrap_err();
        assert_eq!(error.code, "GRAPH_OUTBOX_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn discovery_validation_bounds_limit_dedupes_and_rejects_tenant() {
        assert_eq!(
            code(validate_discovery(&[scope()], 0, 100)),
            "GRAPH_OUTBOX_INVALID"
        );
        assert_eq!(
            code(validate_discovery(&[scope()], MAX_DISCOVERY_LIMIT + 1, 100)),
            "GRAPH_OUTBOX_INVALID"
        );
        assert_eq!(
            code(validate_discovery(&[scope()], 100, 0)),
            "GRAPH_OUTBOX_INVALID"
        );
        assert_eq!(
            validate_discovery(&[scope(), scope()], 1, 100).unwrap(),
            vec![scope()]
        );
        assert_eq!(validate_discovery(&[], 1, 100).unwrap(), vec![]);
        let mut bad = scope();
        bad.workflow = String::new();
        assert_eq!(
            code(validate_discovery(&[bad], 1, 100)),
            "GRAPH_OUTBOX_INVALID"
        );
        let mut bad = scope();
        bad.product = "bad\tproduct".into();
        assert_eq!(
            code(validate_discovery(&[bad], 1, 100)),
            "GRAPH_OUTBOX_INVALID"
        );
        let mut other = scope();
        other.run_key = "run-key-2".into();
        assert_eq!(
            validate_discovery(&[scope(), other.clone(), scope()], 100, 100).unwrap(),
            vec![scope(), other]
        );
    }

    #[test]
    fn plan_preserves_native_owned_event_types_for_reconciliation() {
        for event_type in [
            "inventory.count.created",
            "flow.assign",
            "field.order.created",
            "field.agreement.signed",
            "operations.exception.opened",
            "operations.policy.updated",
            "collaboration.action.posted",
            "collaboration.relation.linked",
        ] {
            let mut kept = intent();
            kept.event_type = event_type.into();
            assert!(plan(&kept).is_ok(), "{event_type}");
        }
        for event_type in [
            "field.order",
            "field.orders.created",
            "inventory.count",
            "flow.assignx",
            "operations.exception",
            "graph.retry_attempt",
        ] {
            let mut ok = intent();
            ok.event_type = event_type.into();
            assert!(plan(&ok).is_ok(), "{event_type}");
        }
    }

    #[test]
    fn generic_dispatch_sql_never_manufactures_runtime_role() {
        for sql in [CLAIM_SQL, UNCERTAIN_SQL, UNCERTAIN_NOW_SQL, PUBLISHED_SQL] {
            assert!(sql.contains("UPDATE outbox_events"), "{sql}");
            assert!(!sql.contains("erpx.outbox_runtime"), "{sql}");
            assert!(!sql.contains("runtime_owner"), "{sql}");
            assert!(!sql.contains("DISABLE TRIGGER"), "{sql}");
        }
    }

    #[test]
    fn reconcile_sql_marks_native_runtime_transaction_locally() {
        for sql in [RECONCILE_DELIVER_SQL, RECONCILE_RELEASE_SQL] {
            assert!(
                sql.starts_with("WITH runtime_owner AS MATERIALIZED ("),
                "{sql}"
            );
            assert!(
                sql.contains("set_config('erpx.outbox_runtime','native-rust',true)"),
                "{sql}"
            );
            assert!(sql.contains("UPDATE outbox_events"), "{sql}");
            assert!(sql.contains("FROM runtime_owner"), "{sql}");
            assert!(!sql.contains("DISABLE TRIGGER"), "{sql}");
        }
    }

    #[test]
    fn acknowledge_sql_binds_both_claim_token_and_fence() {
        for (sql, fence) in [
            (PUBLISHED_SQL, "graph_claim_fence=$4"),
            (UNCERTAIN_SQL, "graph_claim_fence=$4"),
            (UNCERTAIN_NOW_SQL, "graph_claim_fence=$3"),
            (RECONCILE_DELIVER_SQL, "graph_claim_fence=$3"),
            (RECONCILE_RELEASE_SQL, "graph_claim_fence=$3"),
        ] {
            assert!(sql.contains("graph_claim_token=$2"), "{sql}");
            assert!(sql.contains(fence), "{sql}");
            assert!(sql.contains("published_at IS NULL"), "{sql}");
        }
        assert!(PUBLISHED_SQL.contains("graph_claim_until>=$3"));
        assert!(PUBLISHED_SQL.contains("aggregate_version=$5"));
        for sql in [RECONCILE_DELIVER_SQL, RECONCILE_RELEASE_SQL] {
            assert!(sql.contains("graph_uncertain_at IS NOT NULL OR graph_claim_until<"));
        }
        assert!(RECONCILE_DELIVER_SQL.contains("aggregate_version=$6"));
        assert!(RECONCILE_RELEASE_SQL.contains("aggregate_version=$5"));
        assert!(UNCERTAIN_SQL.contains("aggregate_version=$5"));
        assert!(UNCERTAIN_NOW_SQL.contains("aggregate_version=$4"));
    }

    #[test]
    fn discovery_sql_filters_pending_and_asks_migration_1080() {
        assert!(PENDING_SQL.contains("erpx_native_outbox_owned(o) AS native_owned"));
        assert!(PENDING_SQL.contains("o.published_at IS NULL"));
        assert!(PENDING_SQL.contains("o.processed_at IS NULL"));
        assert!(PENDING_SQL.contains("o.dead_letter_at IS NULL"));
        assert!(PENDING_SQL.contains("ORDER BY o.created_at,o.id LIMIT $3"));
        assert!(PENDING_SQL.contains("o.aggregate_type=$1 AND o.aggregate_id=$2"));
        assert!(PENDING_SQL.contains("(o.created_at,o.id)>($4,$5)"));
        assert!(PENDING_SQL.contains("NOT $6 OR"));
    }

    #[test]
    fn stored_shape_rejects_malformed_tenant_rows() {
        assert!(stored_shape_ok(&stored()));
        let mut bad = stored();
        bad.id = String::new();
        assert!(!stored_shape_ok(&bad));
        let mut bad = stored();
        bad.command_id = "c".repeat(201);
        assert!(!stored_shape_ok(&bad));
        let mut bad = stored();
        bad.event_type = "bad\treading".into();
        assert!(!stored_shape_ok(&bad));
        let mut bad = stored();
        bad.created_at = 0;
        assert!(!stored_shape_ok(&bad));
        let mut bad = stored();
        bad.aggregate_version = -1;
        assert!(!stored_shape_ok(&bad));
        let mut bad = stored();
        bad.claim_fence = -1;
        assert!(!stored_shape_ok(&bad));
    }

    #[test]
    fn malformed_row_does_not_poison_pending_listing() {
        let mut valid = stored();
        valid.payload = serde_json::json!({"a": 2, "b": 1, "target_company_id": "company-1"});
        let listed = listed_pending(&scope(), valid.clone(), false, 3, 100).unwrap();
        assert_eq!(listed.outcome, PendingOutcome::Ready);
        assert!(!listed.native_owned);
        assert_eq!(listed.intent.claim_token, None);
        assert!(
            listed_pending(&scope(), valid.clone(), true, 3, 100)
                .unwrap()
                .native_owned
        );
        let mut unbound = valid.clone();
        unbound.payload = serde_json::json!({"a": 2, "b": 1});
        assert_eq!(
            graph_entitlement::bound_target(&unbound.payload)
                .unwrap_err()
                .code,
            "GRAPH_ENTITLEMENT_BINDING_MISSING"
        );
        assert!(listed_pending(&scope(), unbound.clone(), false, 3, 100).is_none());
        let mut malformed_binding = valid.clone();
        malformed_binding.payload = serde_json::json!({"target_company_id": 2});
        assert!(listed_pending(&scope(), malformed_binding, false, 3, 100).is_none());
        let mut foreign = valid.clone();
        let mut other = scope();
        other.run_key = "run-key-2".into();
        foreign.aggregate_id = scope_key(&other);
        assert!(listed_pending(&scope(), foreign, false, 3, 100).is_none());
        let mut shapeless = valid.clone();
        shapeless.created_at = 0;
        assert!(listed_pending(&scope(), shapeless, false, 3, 100).is_none());
        let mut wrong_type = valid.clone();
        wrong_type.aggregate_type = "invoice".into();
        assert!(listed_pending(&scope(), wrong_type, false, 3, 100).is_none());
        let mut stale = valid.clone();
        stale.aggregate_version = 2;
        assert!(listed_pending(&scope(), stale, false, 3, 100).is_none());
        let mut held = claimed("tok-1", 500);
        held.id = "gxo:second".into();
        held.payload = valid.payload.clone();
        let rows = vec![unbound, valid, held];
        let listed: Vec<PendingIntent> = rows
            .into_iter()
            .filter_map(|row| listed_pending(&scope(), row, false, 3, 100))
            .collect();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].intent.id, "gxo:stored");
        assert_eq!(listed[0].outcome, PendingOutcome::Ready);
        assert_eq!(listed[1].intent.id, "gxo:second");
        assert_eq!(listed[1].outcome, PendingOutcome::Claimed);
        assert_eq!(listed[1].intent.claim_token, None);
        assert_eq!(listed[1].intent.claim_until, None);
        assert_eq!(listed[1].intent.claim_fence, 1);
        let mut cross = stored();
        cross.id = "gxo:cross".into();
        cross.payload = serde_json::json!({"target_company_id": "company-2"});
        assert_eq!(
            graph_entitlement::bound_target(&cross.payload).unwrap(),
            company("company-2")
        );
        let listed_cross = listed_pending(&scope(), cross, false, 3, 100).unwrap();
        assert_eq!(listed_cross.outcome, PendingOutcome::Ready);
        assert_eq!(
            listed_cross.intent.payload,
            serde_json::json!({"target_company_id": "company-2"})
        );
    }

    #[test]
    fn discovery_window_advances_past_skipped_rows_to_valid_intent() {
        let mut stale = stored();
        stale.id = "gxo:stale".into();
        stale.aggregate_version = 2;
        stale.payload = serde_json::json!({"target_company_id": "company-1"});
        let mut unbound = stored();
        unbound.id = "gxo:unbound".into();
        unbound.created_at = 101;
        let mut valid = stored();
        valid.id = "gxo:valid".into();
        valid.created_at = 102;
        valid.payload = serde_json::json!({"target_company_id": "company-1"});
        assert!(listed_pending(&scope(), stale.clone(), false, 3, 100).is_none());
        assert!(listed_pending(&scope(), unbound.clone(), false, 3, 100).is_none());
        let rows = [stale, unbound, valid];
        let mut cursor: Option<PendingCursor> = None;
        let mut found: Vec<PendingIntent> = Vec::new();
        let mut start = 0;
        while found.len() < 1 && start < rows.len() {
            let page = &rows[start..usize::min(start + 1, rows.len())];
            for row in page {
                if let Some(pending) = listed_pending(&scope(), row.clone(), false, 3, 100) {
                    found.push(pending);
                }
            }
            let Some(last) = page.last() else {
                break;
            };
            cursor = pending_cursor(None, Some(last.created_at), Some(last.id.clone()), false);
            assert!(cursor.is_some());
            start += page.len();
        }
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].intent.id, "gxo:valid");
        assert_eq!(found[0].outcome, PendingOutcome::Ready);
        assert_eq!(
            pending_cursor(None, Some(100), Some("gxo:stale".into()), true),
            None
        );
        assert_eq!(
            pending_cursor(Some(1), Some(100), Some("gxo:stale".into()), true),
            Some(PendingCursor {
                rank: 1,
                created_at: 100,
                id: "gxo:stale".into(),
            })
        );
        assert_eq!(pending_cursor(Some(0), None, Some("x".into()), false), None);
    }

    #[test]
    fn claim_sql_reclaims_only_expired_unmarked_rows_and_fences_prior_holder() {
        assert!(CLAIM_SQL.contains("(graph_claim_token IS NULL OR graph_claim_until<$6)"));
        assert!(!CLAIM_SQL.contains("graph_claim_until<=$6"));
        assert!(CLAIM_SQL.contains("graph_uncertain_at IS NULL"));
        assert!(CLAIM_SQL.contains("graph_claim_fence=graph_claim_fence+1"));
        assert!(CLAIM_SQL.contains("graph_claim_fence<$4"));
        assert!(CLAIM_SQL.contains("aggregate_version=$5"));
        assert_eq!(gate(&claimed("tok-1", 99), false, 3, 100), Ok(Gate::Ready));
        assert_eq!(
            gate(&claimed("tok-1", 100), false, 3, 100),
            Ok(Gate::Claimed)
        );
        assert_eq!(gate(&stored(), false, 3, 100), Ok(Gate::Ready));
        let mut marked = claimed("tok-1", 99);
        marked.uncertain_at = Some(90);
        assert_eq!(gate(&marked, false, 3, 100), Ok(Gate::Uncertain));
        assert_eq!(
            pending_outcome(&marked, false, 3, 100),
            Ok(Some(PendingOutcome::Uncertain))
        );
        let mut current = claimed("tok-2", 500);
        current.claim_fence = 2;
        for delivered in [true, false] {
            let error = reconcile_gate(&current, "tok-1", 1, 100, delivered).unwrap_err();
            assert_eq!(error.code, "GRAPH_OUTBOX_CLAIM_LOST", "{delivered}");
            assert_eq!(error.kind, FailureKind::Conflict, "{delivered}");
        }
    }

    #[test]
    fn pending_action_dispatches_only_ready_unknown_never_resends() {
        assert_eq!(
            pending_action(PendingOutcome::Ready, false),
            PendingAction::Dispatch
        );
        assert_eq!(
            pending_action(PendingOutcome::Claimed, false),
            PendingAction::SkipClaimed
        );
        assert_eq!(
            pending_action(PendingOutcome::Uncertain, false),
            PendingAction::SkipUncertain
        );
        for outcome in [
            PendingOutcome::Ready,
            PendingOutcome::Claimed,
            PendingOutcome::Uncertain,
        ] {
            assert_eq!(
                pending_action(outcome, true),
                PendingAction::SkipNativeOwned,
                "{outcome:?}"
            );
        }
    }

    #[test]
    fn generic_pending_sql_excludes_native_owned_and_prioritizes_ready() {
        assert!(PENDING_GENERIC_SQL.contains("AND NOT erpx_native_outbox_owned(o)"));
        assert!(PENDING_GENERIC_SQL.contains("ORDER BY q.pending_rank,q.created_at,q.id LIMIT $3"));
        assert!(PENDING_GENERIC_SQL.contains("(q.pending_rank,q.created_at,q.id)>($5,$6,$7)"));
        assert!(PENDING_GENERIC_SQL.contains("NOT $8 OR"));
        assert!(PENDING_GENERIC_SQL.contains("o.graph_uncertain_at IS NOT NULL"));
        assert!(
            PENDING_GENERIC_SQL
                .contains("(o.graph_claim_token IS NULL) <> (o.graph_claim_until IS NULL)")
        );
        assert!(PENDING_GENERIC_SQL.contains("o.graph_claim_until>=$4"));
        assert!(PENDING_GENERIC_SQL.contains("q.created_at,q.id LIMIT $3"));
        assert!(!PENDING_GENERIC_SQL.contains("erpx.outbox_runtime"));
        assert!(!PENDING_GENERIC_SQL.contains("set_config"));
        assert!(!PENDING_GENERIC_SQL.contains("DISABLE TRIGGER"));
        assert!(!PENDING_SQL.contains("AND NOT erpx_native_outbox_owned(o)"));
    }

    #[test]
    fn settled_maps_dispatch_outcomes_and_isolates_row_failure() {
        let row = stored();
        for (dispatched, status) in [
            (Dispatch::Sent(row.clone()), PendingDispatchStatus::Sent),
            (
                Dispatch::Duplicate(row.clone()),
                PendingDispatchStatus::Duplicate,
            ),
            (
                Dispatch::Claimed(row.clone()),
                PendingDispatchStatus::Claimed,
            ),
            (
                Dispatch::Uncertain(row.clone()),
                PendingDispatchStatus::Uncertain,
            ),
        ] {
            let settled_row = settled(row.id.clone(), Ok(dispatched));
            assert_eq!(settled_row.id, row.id);
            assert_eq!(settled_row.status, status);
            assert_eq!(settled_row.code, None);
        }
        let failed = settled(
            row.id.clone(),
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "GRAPH_ENTITLEMENT_REQUIRED",
                "Cross-company automated effects require an Enterprise organization entitlement.",
            )
            .into()),
        );
        assert_eq!(failed.id, row.id);
        assert_eq!(failed.status, PendingDispatchStatus::Failed);
        assert_eq!(failed.code, Some("GRAPH_ENTITLEMENT_REQUIRED"));
        let failed = settled(
            row.id.clone(),
            Err(PgTransactionError::Persistence(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "TRANSACTION_COMMIT_AMBIGUOUS",
                ),
            )),
        );
        assert_eq!(failed.id, row.id);
        assert_eq!(failed.status, PendingDispatchStatus::Failed);
        assert_eq!(failed.code, Some("TRANSACTION_COMMIT_AMBIGUOUS"));
    }
}

use crate::domain::default_workflow::MAX_VERSION;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

const MAX_CLAIM: i64 = 512;
const MAX_PAYLOAD: usize = 524288;
const TIMER_BY_KEY: &str = "SELECT company_id,product,workflow,run_key,timer_key,node_id,due_at,payload,status,claim_token,claim_fence,claim_until,claim_count,version,created_at,updated_at,fired_at,cancelled_at \
 FROM workflow_graph_timers WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND timer_key=$5";
const TIMER_FOR_UPDATE: &str = "SELECT company_id,product,workflow,run_key,timer_key,node_id,due_at,payload,status,claim_token,claim_fence,claim_until,claim_count,version,created_at,updated_at,fired_at,cancelled_at \
 FROM workflow_graph_timers WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND timer_key=$5 FOR UPDATE";
const RUN_FOR_UPDATE: &str = "SELECT status,cursor_node FROM workflow_graph_runs \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 FOR UPDATE";
const INSERT_TIMER: &str = "WITH clock AS MATERIALIZED (SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint AS now_ms) \
 INSERT INTO workflow_graph_timers(company_id,product,workflow,run_key,timer_key,node_id,due_at,payload,status,claim_token,claim_fence,claim_until,claim_count,version,created_at,updated_at,fired_at,cancelled_at) \
 SELECT $1,$2,$3,$4,$5,$6,$7,$8,'pending',NULL,0,NULL,0,1,clock.now_ms,clock.now_ms,NULL,NULL FROM clock \
 ON CONFLICT(company_id,product,workflow,run_key,timer_key) DO NOTHING RETURNING created_at,updated_at";
const TIMERS_BY_RUN: &str = "SELECT company_id,product,workflow,run_key,timer_key,node_id,due_at,payload,status,claim_token,claim_fence,claim_until,claim_count,version,created_at,updated_at,fired_at,cancelled_at \
 FROM workflow_graph_timers WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY due_at,timer_key";
const CLAIM_DUE: &str = "WITH clock AS MATERIALIZED (SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint AS now_ms) \
 UPDATE workflow_graph_timers t SET status='claimed',claim_token=$1,claim_fence=t.claim_fence+1,claim_until=clock.now_ms+($2::bigint-$3::bigint),claim_count=t.claim_count+1,version=t.version+1,updated_at=clock.now_ms \
 FROM clock \
 WHERE (t.company_id,t.product,t.workflow,t.run_key,t.timer_key) IN (SELECT s.company_id,s.product,s.workflow,s.run_key,s.timer_key FROM workflow_graph_timers s \
 WHERE (s.status='pending' OR (s.status='claimed' AND s.claim_until<=(SELECT now_ms FROM clock))) AND s.due_at<=(SELECT now_ms FROM clock) AND s.version<9007199254740991 AND s.claim_fence<9007199254740991 AND s.claim_count<9007199254740991 AND s.updated_at<=(SELECT now_ms FROM clock) \
 AND EXISTS(SELECT 1 FROM workflow_graph_runs r WHERE r.company_id=s.company_id AND r.product=s.product \
 AND r.workflow=s.workflow AND r.run_key=s.run_key AND r.status IN ('pending','running','paused')) \
 AND NOT EXISTS(SELECT 1 FROM workflow_graph_migrations m WHERE m.company_id=s.company_id AND m.product=s.product \
 AND m.workflow=s.workflow AND m.run_key=s.run_key AND m.created_at>=s.updated_at) \
 ORDER BY s.due_at,s.company_id,s.product,s.workflow,s.run_key,s.timer_key LIMIT $4 FOR UPDATE SKIP LOCKED) \
 AND (t.status='pending' OR (t.status='claimed' AND t.claim_until<=clock.now_ms)) AND t.due_at<=clock.now_ms AND t.version<9007199254740991 AND t.claim_fence<9007199254740991 AND t.claim_count<9007199254740991 AND t.updated_at<=clock.now_ms \
 AND NOT EXISTS(SELECT 1 FROM workflow_graph_migrations m WHERE m.company_id=t.company_id AND m.product=t.product \
 AND m.workflow=t.workflow AND m.run_key=t.run_key AND m.created_at>=t.updated_at) \
 RETURNING t.company_id,t.product,t.workflow,t.run_key,t.timer_key,t.node_id,t.due_at,t.payload,t.status,t.claim_token,t.claim_fence,t.claim_until,t.claim_count,t.version,t.created_at,t.updated_at,t.fired_at,t.cancelled_at";
const UPDATE_TIMER: &str = "WITH clock AS MATERIALIZED (SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint AS now_ms) \
 UPDATE workflow_graph_timers t SET status=$6,claim_token=$7,claim_until=$8, \
 fired_at=CASE WHEN $9::boolean THEN clock.now_ms ELSE t.fired_at END, \
 cancelled_at=CASE WHEN $10::boolean THEN clock.now_ms ELSE t.cancelled_at END, \
 due_at=$11,version=$12,updated_at=clock.now_ms \
 FROM clock \
 WHERE t.company_id=$1 AND t.product=$2 AND t.workflow=$3 AND t.run_key=$4 AND t.timer_key=$5 AND t.version=$13 AND t.claim_fence=$14 AND t.updated_at<=clock.now_ms AND t.claim_token IS NOT DISTINCT FROM $15 \
 AND ($16::boolean IS FALSE OR (t.status='claimed' AND t.claim_until>clock.now_ms AND t.due_at<=clock.now_ms)) \
 AND ($17::boolean IS FALSE OR EXISTS(SELECT 1 FROM workflow_graph_runs r \
 WHERE r.company_id=$1 AND r.product=$2 AND r.workflow=$3 AND r.run_key=$4 \
 AND r.status IN ('pending','running','paused') AND (r.cursor_node IS NULL OR r.cursor_node=$18))) \
 RETURNING t.fired_at,t.cancelled_at,t.updated_at,t.version";
const CANCEL_RUN_TIMERS: &str = "WITH clock AS MATERIALIZED (SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint AS now_ms) \
 UPDATE workflow_graph_timers t SET status='cancelled',claim_until=NULL,cancelled_at=clock.now_ms,version=t.version+1,updated_at=clock.now_ms \
 FROM clock \
 WHERE t.company_id=$1 AND t.product=$2 AND t.workflow=$3 AND t.run_key=$4 AND t.status IN ('pending','claimed') \
 AND t.version<9007199254740991 AND t.updated_at<=clock.now_ms";
const ACTIVE_FOR_RUN: &str = "SELECT count(*) FROM workflow_graph_timers \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND status IN ('pending','claimed')";
const LATEST_MIGRATION_AT: &str = "SELECT max(created_at) FROM workflow_graph_migrations \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4";
const DB_NOW: &str = "SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint";

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TIMER_INVALID",
        "A scoped graph timer with a valid run, key, node, due time, and time is required.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_TIMER_NOT_FOUND",
        "The graph timer does not exist in this scope.",
    )
}

fn run_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_TIMER_RUN_NOT_FOUND",
        "The graph run does not exist in this scope.",
    )
}

fn run_terminal() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TIMER_RUN_TERMINATED",
        "The graph run has already finished; no timer can be scheduled or fired for it.",
    )
}

fn fired() -> BusinessError {
    BusinessError::invalid("GRAPH_TIMER_FIRED", "The graph timer has already fired.")
}

fn cancelled() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TIMER_CANCELLED",
        "The graph timer has been cancelled.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_TIMER_CONFLICT",
        "A different graph timer already exists for this timer key.",
    )
}

fn claim_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_TIMER_CLAIM_STALE",
        "The caller does not hold the current graph timer claim.",
    )
}

fn revision_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_TIMER_REVISION_CONFLICT",
        "The graph timer changed; reload it and retry the transition.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_TIMER_SOURCE_INVALID",
        "The stored graph timer is invalid.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn valid_version(version: i64) -> bool {
    (1..=MAX_VERSION).contains(&version)
}

fn valid_count(count: i64) -> bool {
    (0..=MAX_VERSION).contains(&count)
}

fn valid_status(status: &str) -> bool {
    matches!(status, "pending" | "claimed" | "fired" | "cancelled")
}

fn is_terminal_run(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "cancelled")
}

fn is_active_run(status: &str) -> bool {
    matches!(status, "pending" | "running" | "paused")
}

fn next_version(expected: i64) -> Result<i64, BusinessError> {
    if (1..MAX_VERSION).contains(&expected) {
        Ok(expected + 1)
    } else {
        Err(invalid())
    }
}

fn valid_payload(payload: &Value) -> bool {
    payload.to_string().len() <= MAX_PAYLOAD
}

async fn db_now(connection: &mut PgConnection) -> Result<i64, Error> {
    sqlx::query_scalar(DB_NOW)
        .fetch_one(&mut *connection)
        .await
        .map_err(Error::from)
}

async fn latest_migration_at(
    connection: &mut PgConnection,
    scope: &GraphTimerScope,
) -> Result<Option<i64>, Error> {
    let latest: Option<i64> = sqlx::query_scalar(LATEST_MIGRATION_AT)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_one(&mut *connection)
        .await?;
    if latest.is_some_and(|at| at <= 0) {
        return Err(source_invalid().into());
    }
    Ok(latest)
}

fn epoch_stale(updated_at: i64, latest_migration_at: Option<i64>) -> bool {
    latest_migration_at.is_some_and(|at| updated_at <= at)
}

fn require_transaction(connection: &PgConnection) -> Result<(), Error> {
    if connection.is_in_transaction() {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "GRAPH_TIMER_TRANSACTION_REQUIRED",
            "A caller transaction is required.",
        )
        .into())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphTimerScope {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
}

impl GraphTimerScope {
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

#[derive(Clone, Debug, PartialEq)]
pub struct GraphTimer {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub timer_key: String,
    pub node_id: String,
    pub due_at: i64,
    pub payload: Value,
    pub status: String,
    pub claim_token: Option<String>,
    pub claim_fence: i64,
    pub claim_until: Option<i64>,
    pub claim_count: i64,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub fired_at: Option<i64>,
    pub cancelled_at: Option<i64>,
}

impl GraphTimer {
    pub fn scope(&self) -> GraphTimerScope {
        GraphTimerScope {
            company: self.company.clone(),
            product: self.product.clone(),
            workflow: self.workflow.clone(),
            run_key: self.run_key.clone(),
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.scope().validate().is_err()
            || !valid_id(&self.timer_key)
            || self.node_id.is_empty()
            || self.node_id.encode_utf16().count() > 128
            || self.node_id.chars().any(char::is_control)
            || self.due_at <= 0
            || self.due_at > MAX_VERSION
            || !valid_payload(&self.payload)
            || !valid_status(&self.status)
            || !valid_count(self.claim_fence)
            || !valid_count(self.claim_count)
            || self.claim_count > self.claim_fence
            || !valid_version(self.version)
            || self.created_at <= 0
            || self.updated_at < self.created_at
            || self.fired_at.is_some_and(|at| at < self.created_at)
            || self.cancelled_at.is_some_and(|at| at < self.created_at)
            || !claim_coherent(
                &self.status,
                self.claim_token.as_deref(),
                self.claim_fence,
                self.claim_until,
                self.fired_at,
                self.cancelled_at,
            )
        {
            return Err(invalid());
        }
        Ok(())
    }
}

fn claim_coherent(
    status: &str,
    claim_token: Option<&str>,
    claim_fence: i64,
    claim_until: Option<i64>,
    fired_at: Option<i64>,
    cancelled_at: Option<i64>,
) -> bool {
    let token_ok = claim_token.is_none_or(valid_id);
    if !token_ok {
        return false;
    }
    match status {
        "pending" => {
            claim_token.is_none()
                && claim_until.is_none()
                && fired_at.is_none()
                && cancelled_at.is_none()
        }
        "claimed" => {
            claim_token.is_some()
                && claim_until.is_some_and(|until| until > 0)
                && claim_fence >= 1
                && fired_at.is_none()
                && cancelled_at.is_none()
        }
        "fired" => {
            claim_token.is_some()
                && claim_until.is_none()
                && claim_fence >= 1
                && fired_at.is_some_and(|at| at > 0)
                && cancelled_at.is_none()
        }
        "cancelled" => {
            claim_until.is_none() && fired_at.is_none() && cancelled_at.is_some_and(|at| at > 0)
        }
        _ => false,
    }
}

fn same_timer(existing: &GraphTimer, node_id: &str, due_at: i64, payload: &Value) -> bool {
    existing.node_id == node_id && existing.due_at == due_at && existing.payload == *payload
}

#[allow(clippy::too_many_arguments)]
fn timer_from_stored(
    company: &str,
    product: &str,
    workflow: &str,
    run_key: &str,
    timer_key: &str,
    node_id: &str,
    due_at: i64,
    payload: &Value,
    status: &str,
    claim_token: Option<&str>,
    claim_fence: i64,
    claim_until: Option<i64>,
    claim_count: i64,
    version: i64,
    created_at: i64,
    updated_at: i64,
    fired_at: Option<i64>,
    cancelled_at: Option<i64>,
) -> Result<GraphTimer, Error> {
    if !valid_status(status)
        || !valid_version(version)
        || !valid_count(claim_fence)
        || !valid_count(claim_count)
        || claim_count > claim_fence
        || due_at <= 0
        || due_at > MAX_VERSION
        || created_at <= 0
        || updated_at < created_at
        || !valid_payload(payload)
        || !claim_coherent(
            status,
            claim_token,
            claim_fence,
            claim_until,
            fired_at,
            cancelled_at,
        )
    {
        return Err(source_invalid().into());
    }
    let timer = GraphTimer {
        company: CompanyId::new(company.to_owned()).map_err(|_| source_invalid())?,
        product: product.to_owned(),
        workflow: workflow.to_owned(),
        run_key: run_key.to_owned(),
        timer_key: timer_key.to_owned(),
        node_id: node_id.to_owned(),
        due_at,
        payload: payload.clone(),
        status: status.to_owned(),
        claim_token: claim_token.map(str::to_owned),
        claim_fence,
        claim_until,
        claim_count,
        version,
        created_at,
        updated_at,
        fired_at,
        cancelled_at,
    };
    timer.validate().map_err(|_| source_invalid())?;
    Ok(timer)
}

fn timer_from_row(row: &PgRow) -> Result<GraphTimer, Error> {
    let company: String = row.try_get("company_id")?;
    let product: String = row.try_get("product")?;
    let workflow: String = row.try_get("workflow")?;
    let run_key: String = row.try_get("run_key")?;
    let timer_key: String = row.try_get("timer_key")?;
    let node_id: String = row.try_get("node_id")?;
    let due_at: i64 = row.try_get("due_at")?;
    let payload: Value = row.try_get("payload")?;
    let status: String = row.try_get("status")?;
    let claim_token: Option<String> = row.try_get("claim_token")?;
    let claim_fence: i64 = row.try_get("claim_fence")?;
    let claim_until: Option<i64> = row.try_get("claim_until")?;
    let claim_count: i64 = row.try_get("claim_count")?;
    let version: i64 = row.try_get("version")?;
    let created_at: i64 = row.try_get("created_at")?;
    let updated_at: i64 = row.try_get("updated_at")?;
    let fired_at: Option<i64> = row.try_get("fired_at")?;
    let cancelled_at: Option<i64> = row.try_get("cancelled_at")?;
    timer_from_stored(
        &company,
        &product,
        &workflow,
        &run_key,
        &timer_key,
        &node_id,
        due_at,
        &payload,
        &status,
        claim_token.as_deref(),
        claim_fence,
        claim_until,
        claim_count,
        version,
        created_at,
        updated_at,
        fired_at,
        cancelled_at,
    )
}

fn scoped(timer: &GraphTimer, scope: &GraphTimerScope, timer_key: &str) -> Result<(), Error> {
    if timer.company.as_str() == scope.company.as_str()
        && timer.product == scope.product
        && timer.workflow == scope.workflow
        && timer.run_key == scope.run_key
        && timer.timer_key == timer_key
    {
        Ok(())
    } else {
        Err(source_invalid().into())
    }
}

async fn fetch_timer(
    connection: &mut PgConnection,
    scope: &GraphTimerScope,
    timer_key: &str,
    lock: bool,
) -> Result<Option<GraphTimer>, Error> {
    let query = if lock { TIMER_FOR_UPDATE } else { TIMER_BY_KEY };
    let row = sqlx::query(query)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(timer_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let timer = timer_from_row(&row)?;
    scoped(&timer, scope, timer_key)?;
    Ok(Some(timer))
}

fn require_fire_cursor(cursor: Option<&str>, node_id: &str) -> Result<(), Error> {
    if cursor.is_none_or(|cursor| cursor == node_id) {
        Ok(())
    } else {
        Err(claim_stale().into())
    }
}

async fn require_run(
    connection: &mut PgConnection,
    scope: &GraphTimerScope,
    active_only: bool,
) -> Result<(String, Option<String>), Error> {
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
    let status: String = row.try_get("status")?;
    let cursor: Option<String> = row.try_get("cursor_node")?;
    if active_only && !is_active_run(&status) {
        return Err(run_terminal().into());
    }
    if !is_terminal_run(&status) && !is_active_run(&status) {
        return Err(source_invalid().into());
    }
    Ok((status, cursor))
}

fn settled_replay(
    timer: &GraphTimer,
    claim_token: &str,
    claim_fence: i64,
    expected_version: i64,
    now: i64,
) -> bool {
    timer.status == "fired"
        && timer.claim_token.as_deref() == Some(claim_token)
        && timer.claim_fence == claim_fence
        && (expected_version == timer.version
            || expected_version.checked_add(1) == Some(timer.version))
        && timer.due_at <= now
        && timer.fired_at.is_some_and(|at| at <= now)
}

fn require_terminal_claim(
    timer: &GraphTimer,
    claim_token: &str,
    claim_fence: i64,
    expected_version: i64,
    now: i64,
) -> Result<(), Error> {
    let version_ok = expected_version == timer.version
        || expected_version.checked_add(1) == Some(timer.version);
    let holder_ok = match timer.claim_token.as_deref() {
        Some(held) => held == claim_token && timer.claim_fence == claim_fence,
        None => timer.claim_fence == 0 || timer.claim_fence == claim_fence,
    };
    let settled_ok = timer
        .fired_at
        .or(timer.cancelled_at)
        .is_some_and(|at| at <= now);
    if holder_ok && version_ok && settled_ok {
        Ok(())
    } else {
        Err(claim_stale().into())
    }
}

fn require_claim(
    timer: &GraphTimer,
    claim_token: &str,
    claim_fence: i64,
    expected_version: i64,
    now: i64,
) -> Result<(), Error> {
    let held = timer.claim_until.is_some_and(|until| until > now);
    if timer.status == "claimed"
        && timer.claim_token.as_deref() == Some(claim_token)
        && timer.claim_fence == claim_fence
        && timer.version == expected_version
        && timer.due_at <= now
        && held
    {
        Ok(())
    } else {
        Err(claim_stale().into())
    }
}

#[allow(clippy::too_many_arguments)]
async fn update_timer(
    connection: &mut PgConnection,
    timer: &GraphTimer,
    status: &str,
    claim_token: Option<&str>,
    claim_until: Option<i64>,
    set_fired: bool,
    set_cancelled: bool,
    due_at: i64,
    new_version: i64,
    expected_token: Option<&str>,
    expected_version: i64,
    expected_fence: i64,
    require_lease: bool,
    require_cursor: bool,
) -> Result<Option<(Option<i64>, Option<i64>, i64, i64)>, Error> {
    let row = sqlx::query(UPDATE_TIMER)
        .bind(timer.company.as_str())
        .bind(&timer.product)
        .bind(&timer.workflow)
        .bind(&timer.run_key)
        .bind(&timer.timer_key)
        .bind(status)
        .bind(claim_token)
        .bind(claim_until)
        .bind(set_fired)
        .bind(set_cancelled)
        .bind(due_at)
        .bind(new_version)
        .bind(expected_version)
        .bind(expected_fence)
        .bind(expected_token)
        .bind(require_lease)
        .bind(require_cursor)
        .bind(&timer.node_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some((
        row.try_get("fired_at")?,
        row.try_get("cancelled_at")?,
        row.try_get("updated_at")?,
        row.try_get("version")?,
    )))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphTimerSchedule {
    Scheduled,
    Replayed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphTimerComplete {
    Fired,
    Replayed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphTimerCancel {
    Cancelled,
    Replayed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgGraphTimerStore;

pub struct ScheduleArgs<'a> {
    pub scope: &'a GraphTimerScope,
    pub timer_key: &'a str,
    pub node_id: &'a str,
    pub due_at: i64,
    pub payload: &'a Value,
    pub now: i64,
}

pub struct TimerCompleteArgs<'a> {
    pub scope: &'a GraphTimerScope,
    pub timer_key: &'a str,
    pub claim_token: &'a str,
    pub claim_fence: i64,
    pub expected_version: i64,
    pub now: i64,
}

pub struct ReleaseArgs<'a> {
    pub scope: &'a GraphTimerScope,
    pub timer_key: &'a str,
    pub claim_token: &'a str,
    pub claim_fence: i64,
    pub expected_version: i64,
    pub now: i64,
    pub new_due_at: Option<i64>,
}

async fn schedule_existing(
    connection: &mut PgConnection,
    scope: &GraphTimerScope,
    mut existing: GraphTimer,
    run_status: &str,
    node_id: &str,
    due_at: i64,
    payload: &Value,
) -> Result<(GraphTimer, GraphTimerSchedule), Error> {
    if !same_timer(&existing, node_id, due_at, payload) {
        return Err(conflict().into());
    }
    if existing.status == "fired" {
        return Ok((existing, GraphTimerSchedule::Replayed));
    }
    let Some(latest) = latest_migration_at(connection, scope).await? else {
        return Ok((existing, GraphTimerSchedule::Replayed));
    };
    if !epoch_stale(existing.updated_at, Some(latest)) {
        return Ok((existing, GraphTimerSchedule::Replayed));
    }
    if existing.status == "cancelled" {
        return Err(revision_conflict().into());
    }
    if !is_active_run(run_status) {
        return Err(run_terminal().into());
    }
    if db_now(connection).await? <= latest {
        return Err(revision_conflict().into());
    }
    let new_version = next_version(existing.version)?;
    let Some((fired_at, cancelled_at, updated_at, version)) = update_timer(
        connection,
        &existing,
        "pending",
        None,
        None,
        false,
        false,
        existing.due_at,
        new_version,
        existing.claim_token.as_deref(),
        existing.version,
        existing.claim_fence,
        false,
        false,
    )
    .await?
    else {
        return Err(revision_conflict().into());
    };
    existing.status = "pending".to_owned();
    existing.claim_token = None;
    existing.claim_until = None;
    existing.fired_at = fired_at;
    existing.cancelled_at = cancelled_at;
    existing.version = version;
    existing.updated_at = updated_at;
    existing.validate()?;
    Ok((existing, GraphTimerSchedule::Scheduled))
}

impl PgGraphTimerStore {
    pub const fn new() -> Self {
        Self
    }

    pub async fn schedule(
        &self,
        connection: &mut PgConnection,
        args: ScheduleArgs<'_>,
    ) -> Result<(GraphTimer, GraphTimerSchedule), Error> {
        let ScheduleArgs {
            scope,
            timer_key,
            node_id,
            due_at,
            payload,
            now,
        } = args;
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_id(timer_key)
            || node_id.is_empty()
            || node_id.encode_utf16().count() > 128
            || node_id.chars().any(char::is_control)
            || due_at <= 0
            || due_at > MAX_VERSION
            || !valid_payload(payload)
            || now <= 0
        {
            return Err(invalid().into());
        }
        let (run_status, _) = require_run(connection, scope, false).await?;
        if let Some(existing) = fetch_timer(connection, scope, timer_key, true).await? {
            return schedule_existing(
                connection,
                scope,
                existing,
                &run_status,
                node_id,
                due_at,
                payload,
            )
            .await;
        }
        if !is_active_run(&run_status) {
            return Err(run_terminal().into());
        }
        let inserted = sqlx::query(INSERT_TIMER)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .bind(timer_key)
            .bind(node_id)
            .bind(due_at)
            .bind(payload)
            .fetch_optional(&mut *connection)
            .await?;
        if let Some(row) = inserted {
            let created_at: i64 = row.try_get("created_at")?;
            let updated_at: i64 = row.try_get("updated_at")?;
            let timer = GraphTimer {
                company: scope.company.clone(),
                product: scope.product.clone(),
                workflow: scope.workflow.clone(),
                run_key: scope.run_key.clone(),
                timer_key: timer_key.to_owned(),
                node_id: node_id.to_owned(),
                due_at,
                payload: payload.clone(),
                status: "pending".to_owned(),
                claim_token: None,
                claim_fence: 0,
                claim_until: None,
                claim_count: 0,
                version: 1,
                created_at,
                updated_at,
                fired_at: None,
                cancelled_at: None,
            };
            timer.validate()?;
            return Ok((timer, GraphTimerSchedule::Scheduled));
        }
        let Some(existing) = fetch_timer(connection, scope, timer_key, true).await? else {
            return Err(source_invalid().into());
        };
        schedule_existing(
            connection,
            scope,
            existing,
            &run_status,
            node_id,
            due_at,
            payload,
        )
        .await
    }

    pub async fn load(
        &self,
        connection: &mut PgConnection,
        scope: &GraphTimerScope,
        timer_key: &str,
    ) -> Result<Option<GraphTimer>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_id(timer_key) {
            return Err(invalid().into());
        }
        fetch_timer(connection, scope, timer_key, false).await
    }

    pub async fn list_for_run(
        &self,
        connection: &mut PgConnection,
        scope: &GraphTimerScope,
    ) -> Result<Vec<GraphTimer>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        let rows = sqlx::query(TIMERS_BY_RUN)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .fetch_all(&mut *connection)
            .await?;
        let mut timers = Vec::with_capacity(rows.len());
        for row in &rows {
            let timer = timer_from_row(row)?;
            if timer.company.as_str() != scope.company.as_str()
                || timer.product != scope.product
                || timer.workflow != scope.workflow
                || timer.run_key != scope.run_key
            {
                return Err(source_invalid().into());
            }
            timers.push(timer);
        }
        Ok(timers)
    }

    pub async fn claim_due(
        &self,
        connection: &mut PgConnection,
        claim_token: &str,
        now: i64,
        claim_until: i64,
        limit: i64,
    ) -> Result<Vec<GraphTimer>, Error> {
        require_transaction(connection)?;
        if !valid_id(claim_token)
            || now <= 0
            || !claim_until
                .checked_sub(now)
                .is_some_and(|span| (1..=MAX_VERSION).contains(&span))
            || !(1..=MAX_CLAIM).contains(&limit)
        {
            return Err(invalid().into());
        }
        let rows = sqlx::query(CLAIM_DUE)
            .bind(claim_token)
            .bind(claim_until)
            .bind(now)
            .bind(limit)
            .fetch_all(&mut *connection)
            .await?;
        let mut timers = Vec::with_capacity(rows.len());
        for row in &rows {
            timers.push(timer_from_row(row)?);
        }
        timers.sort_by(|left, right| {
            (
                left.due_at,
                &left.company,
                &left.product,
                &left.workflow,
                &left.run_key,
                &left.timer_key,
            )
                .cmp(&(
                    right.due_at,
                    &right.company,
                    &right.product,
                    &right.workflow,
                    &right.run_key,
                    &right.timer_key,
                ))
        });
        Ok(timers)
    }

    pub async fn complete(
        &self,
        connection: &mut PgConnection,
        args: TimerCompleteArgs<'_>,
    ) -> Result<(GraphTimer, GraphTimerComplete), Error> {
        let TimerCompleteArgs {
            scope,
            timer_key,
            claim_token,
            claim_fence,
            expected_version,
            now,
        } = args;
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_id(timer_key)
            || !valid_id(claim_token)
            || now <= 0
            || !valid_count(claim_fence)
            || claim_fence < 1
            || !valid_version(expected_version)
        {
            return Err(invalid().into());
        }
        if fetch_timer(connection, scope, timer_key, false)
            .await?
            .is_none()
        {
            return Err(not_found().into());
        }
        let (run_status, run_cursor) = require_run(connection, scope, false).await?;
        let Some(mut timer) = fetch_timer(connection, scope, timer_key, true).await? else {
            return Err(not_found().into());
        };
        let authoritative = db_now(connection).await?;
        if timer.status == "fired" {
            return if settled_replay(
                &timer,
                claim_token,
                claim_fence,
                expected_version,
                authoritative,
            ) {
                Ok((timer, GraphTimerComplete::Replayed))
            } else {
                Err(claim_stale().into())
            };
        }
        if timer.status == "cancelled" {
            require_terminal_claim(
                &timer,
                claim_token,
                claim_fence,
                expected_version,
                authoritative,
            )?;
            return Err(cancelled().into());
        }
        if !is_active_run(&run_status) {
            return Err(run_terminal().into());
        }
        if epoch_stale(
            timer.updated_at,
            latest_migration_at(connection, scope).await?,
        ) {
            return Err(claim_stale().into());
        }
        require_claim(
            &timer,
            claim_token,
            claim_fence,
            expected_version,
            authoritative,
        )?;
        require_fire_cursor(run_cursor.as_deref(), &timer.node_id)?;
        let new_version = next_version(timer.version)?;
        let Some((fired_at, cancelled_at, updated_at, version)) = update_timer(
            connection,
            &timer,
            "fired",
            Some(claim_token),
            None,
            true,
            false,
            timer.due_at,
            new_version,
            Some(claim_token),
            expected_version,
            claim_fence,
            true,
            true,
        )
        .await?
        else {
            return Err(claim_stale().into());
        };
        timer.status = "fired".to_owned();
        timer.claim_until = None;
        timer.fired_at = fired_at;
        timer.cancelled_at = cancelled_at;
        timer.version = version;
        timer.updated_at = updated_at;
        timer.validate()?;
        Ok((timer, GraphTimerComplete::Fired))
    }

    pub async fn release(
        &self,
        connection: &mut PgConnection,
        args: ReleaseArgs<'_>,
    ) -> Result<GraphTimer, Error> {
        let ReleaseArgs {
            scope,
            timer_key,
            claim_token,
            claim_fence,
            expected_version,
            now,
            new_due_at,
        } = args;
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_id(timer_key)
            || !valid_id(claim_token)
            || now <= 0
            || !valid_count(claim_fence)
            || claim_fence < 1
            || !valid_version(expected_version)
            || new_due_at.is_some_and(|due| due <= 0 || due > MAX_VERSION)
        {
            return Err(invalid().into());
        }
        if fetch_timer(connection, scope, timer_key, false)
            .await?
            .is_none()
        {
            return Err(not_found().into());
        }
        let (run_status, _) = require_run(connection, scope, false).await?;
        let Some(mut timer) = fetch_timer(connection, scope, timer_key, true).await? else {
            return Err(not_found().into());
        };
        let authoritative = db_now(connection).await?;
        if timer.status == "cancelled" {
            require_terminal_claim(
                &timer,
                claim_token,
                claim_fence,
                expected_version,
                authoritative,
            )?;
            return Err(cancelled().into());
        }
        if timer.status == "fired" {
            require_terminal_claim(
                &timer,
                claim_token,
                claim_fence,
                expected_version,
                authoritative,
            )?;
            return Err(fired().into());
        }
        require_claim(
            &timer,
            claim_token,
            claim_fence,
            expected_version,
            authoritative,
        )?;
        if !is_active_run(&run_status) {
            return Err(run_terminal().into());
        }
        if epoch_stale(
            timer.updated_at,
            latest_migration_at(connection, scope).await?,
        ) {
            return Err(claim_stale().into());
        }
        let due_at = new_due_at.unwrap_or(timer.due_at);
        let new_version = next_version(timer.version)?;
        let Some((fired_at, cancelled_at, updated_at, version)) = update_timer(
            connection,
            &timer,
            "pending",
            None,
            None,
            false,
            false,
            due_at,
            new_version,
            Some(claim_token),
            expected_version,
            claim_fence,
            true,
            false,
        )
        .await?
        else {
            return Err(claim_stale().into());
        };
        timer.status = "pending".to_owned();
        timer.claim_token = None;
        timer.claim_until = None;
        timer.due_at = due_at;
        timer.fired_at = fired_at;
        timer.cancelled_at = cancelled_at;
        timer.version = version;
        timer.updated_at = updated_at;
        timer.validate()?;
        Ok(timer)
    }

    pub async fn cancel(
        &self,
        connection: &mut PgConnection,
        scope: &GraphTimerScope,
        timer_key: &str,
        now: i64,
    ) -> Result<(GraphTimer, GraphTimerCancel), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_id(timer_key) || now <= 0 {
            return Err(invalid().into());
        }
        let Some(mut timer) = fetch_timer(connection, scope, timer_key, true).await? else {
            return Err(not_found().into());
        };
        if timer.status == "cancelled" {
            return Ok((timer, GraphTimerCancel::Replayed));
        }
        if timer.status == "fired" {
            return Err(fired().into());
        }
        let new_version = next_version(timer.version)?;
        let Some((fired_at, cancelled_at, updated_at, version)) = update_timer(
            connection,
            &timer,
            "cancelled",
            timer.claim_token.as_deref(),
            None,
            false,
            true,
            timer.due_at,
            new_version,
            timer.claim_token.as_deref(),
            timer.version,
            timer.claim_fence,
            false,
            false,
        )
        .await?
        else {
            return Err(revision_conflict().into());
        };
        timer.status = "cancelled".to_owned();
        timer.claim_until = None;
        timer.fired_at = fired_at;
        timer.cancelled_at = cancelled_at;
        timer.version = version;
        timer.updated_at = updated_at;
        timer.validate()?;
        Ok((timer, GraphTimerCancel::Cancelled))
    }

    pub async fn cancel_run(
        &self,
        connection: &mut PgConnection,
        scope: &GraphTimerScope,
        now: i64,
    ) -> Result<u64, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if now <= 0 {
            return Err(invalid().into());
        }
        require_run(connection, scope, false).await?;
        let result = sqlx::query(CANCEL_RUN_TIMERS)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .execute(&mut *connection)
            .await?;
        let remaining: i64 = sqlx::query_scalar(ACTIVE_FOR_RUN)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .fetch_one(&mut *connection)
            .await?;
        if remaining != 0 {
            return Err(revision_conflict().into());
        }
        Ok(result.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn company() -> CompanyId {
        CompanyId::new("company-1").unwrap()
    }

    fn scope() -> GraphTimerScope {
        GraphTimerScope {
            company: company(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
        }
    }

    fn pending() -> GraphTimer {
        GraphTimer {
            company: company(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-key-1".into(),
            timer_key: "timer-1".into(),
            node_id: "wait".into(),
            due_at: 500,
            payload: json!({"wake": true}),
            status: "pending".to_owned(),
            claim_token: None,
            claim_fence: 0,
            claim_until: None,
            claim_count: 0,
            version: 1,
            created_at: 100,
            updated_at: 100,
            fired_at: None,
            cancelled_at: None,
        }
    }

    fn stored(timer: &GraphTimer) -> Result<GraphTimer, Error> {
        timer_from_stored(
            timer.company.as_str(),
            &timer.product,
            &timer.workflow,
            &timer.run_key,
            &timer.timer_key,
            &timer.node_id,
            timer.due_at,
            &timer.payload,
            &timer.status,
            timer.claim_token.as_deref(),
            timer.claim_fence,
            timer.claim_until,
            timer.claim_count,
            timer.version,
            timer.created_at,
            timer.updated_at,
            timer.fired_at,
            timer.cancelled_at,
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
    fn pending_timer_round_trips_and_replays_schedule() {
        let timer = pending();
        assert!(timer.validate().is_ok());
        assert_eq!(stored(&timer).unwrap(), timer);
        assert!(same_timer(&timer, "wait", 500, &json!({"wake": true})));
        assert!(!same_timer(&timer, "wait", 501, &json!({"wake": true})));
        assert!(!same_timer(&timer, "other", 500, &json!({"wake": true})));
        assert!(!same_timer(&timer, "wait", 500, &json!({"wake": false})));
    }

    #[test]
    fn claimed_timer_requires_held_lease_fence_and_version() {
        let mut timer = pending();
        timer.status = "claimed".to_owned();
        timer.claim_token = Some("owner-1".into());
        timer.claim_fence = 1;
        timer.claim_until = Some(900);
        timer.claim_count = 1;
        timer.version = 2;
        timer.updated_at = 150;
        assert!(stored(&timer).is_ok());
        assert!(require_claim(&timer, "owner-1", 1, 2, 899).is_ok());
        assert_eq!(
            code(require_claim(&timer, "owner-1", 1, 2, 499)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_claim(&timer, "owner-2", 1, 2, 150)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_claim(&timer, "owner-1", 2, 2, 150)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_claim(&timer, "owner-1", 1, 1, 150)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_claim(&timer, "owner-1", 1, 2, 900)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        let mut expired_reclaim = timer.clone();
        expired_reclaim.claim_token = Some("owner-2".into());
        expired_reclaim.claim_fence = 2;
        expired_reclaim.claim_count = 2;
        expired_reclaim.version = 3;
        assert!(stored(&expired_reclaim).is_ok());
        assert_eq!(
            code(require_claim(&expired_reclaim, "owner-1", 1, 2, 950)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
    }

    #[test]
    fn settled_replay_requires_matching_owner_version_and_time() {
        let mut timer = pending();
        timer.status = "fired".to_owned();
        timer.claim_token = Some("owner-1".into());
        timer.claim_fence = 1;
        timer.claim_count = 1;
        timer.version = 3;
        timer.fired_at = Some(600);
        timer.updated_at = 600;
        assert!(stored(&timer).is_ok());
        assert!(settled_replay(&timer, "owner-1", 1, 2, 1000));
        assert!(settled_replay(&timer, "owner-1", 1, 3, 600));
        assert!(!settled_replay(&timer, "owner-2", 1, 2, 1000));
        assert!(!settled_replay(&timer, "owner-1", 2, 2, 1000));
        assert!(!settled_replay(&timer, "owner-1", 1, 1, 1000));
        assert!(!settled_replay(&timer, "owner-1", 1, 4, 1000));
        assert!(!settled_replay(&timer, "owner-1", 1, 2, 599));
        let mut unsettled = timer.clone();
        unsettled.status = "claimed".to_owned();
        unsettled.claim_until = Some(900);
        unsettled.fired_at = None;
        assert!(!settled_replay(&unsettled, "owner-1", 1, 2, 1000));
    }

    #[test]
    fn incoherent_statuses_are_source_invalid() {
        let mut timer = pending();
        timer.claim_until = Some(900);
        assert_eq!(code(stored(&timer)), "GRAPH_TIMER_SOURCE_INVALID");
        let mut timer = pending();
        timer.status = "claimed".to_owned();
        assert_eq!(code(stored(&timer)), "GRAPH_TIMER_SOURCE_INVALID");
        let mut timer = pending();
        timer.status = "fired".to_owned();
        timer.claim_token = Some("owner-1".into());
        timer.claim_fence = 1;
        timer.claim_count = 1;
        assert_eq!(code(stored(&timer)), "GRAPH_TIMER_SOURCE_INVALID");
        let mut timer = pending();
        timer.status = "cancelled".to_owned();
        assert_eq!(code(stored(&timer)), "GRAPH_TIMER_SOURCE_INVALID");
        let mut timer = pending();
        timer.version = 0;
        assert_eq!(code(stored(&timer)), "GRAPH_TIMER_SOURCE_INVALID");
        let mut timer = pending();
        timer.claim_count = 1;
        assert_eq!(code(stored(&timer)), "GRAPH_TIMER_SOURCE_INVALID");
    }

    #[test]
    fn fired_and_cancelled_timers_are_terminal_coherent() {
        let mut fired_timer = pending();
        fired_timer.status = "fired".to_owned();
        fired_timer.claim_token = Some("owner-1".into());
        fired_timer.claim_fence = 1;
        fired_timer.claim_count = 1;
        fired_timer.version = 3;
        fired_timer.fired_at = Some(600);
        fired_timer.updated_at = 600;
        assert!(stored(&fired_timer).is_ok());
        let mut cancelled_timer = pending();
        cancelled_timer.status = "cancelled".to_owned();
        cancelled_timer.version = 2;
        cancelled_timer.cancelled_at = Some(200);
        cancelled_timer.updated_at = 200;
        assert!(stored(&cancelled_timer).is_ok());
        assert!(is_terminal_run("completed"));
        assert!(is_terminal_run("failed"));
        assert!(is_terminal_run("cancelled"));
        assert!(!is_terminal_run("running"));
        assert!(is_active_run("paused"));
        assert!(!is_active_run("completed"));
        assert_eq!(next_version(1).unwrap(), 2);
        assert!(next_version(MAX_VERSION).is_err());
        assert!(next_version(0).is_err());
    }

    #[test]
    fn sql_is_scoped_due_bound_and_cas_bound() {
        assert!(TIMER_BY_KEY.contains("timer_key=$5"), "{TIMER_BY_KEY}");
        assert!(
            TIMER_FOR_UPDATE.ends_with("FOR UPDATE"),
            "{TIMER_FOR_UPDATE}"
        );
        assert!(RUN_FOR_UPDATE.ends_with("FOR UPDATE"), "{RUN_FOR_UPDATE}");
        assert!(
            INSERT_TIMER
                .contains("ON CONFLICT(company_id,product,workflow,run_key,timer_key) DO NOTHING"),
            "{INSERT_TIMER}"
        );
        assert!(
            INSERT_TIMER.contains("clock.now_ms,clock.now_ms,NULL,NULL FROM clock"),
            "{INSERT_TIMER}"
        );
        assert!(
            INSERT_TIMER.contains("RETURNING created_at,updated_at"),
            "{INSERT_TIMER}"
        );
        assert!(CLAIM_DUE.contains("FOR UPDATE SKIP LOCKED"), "{CLAIM_DUE}");
        assert!(
            CLAIM_DUE.contains("status IN ('pending','running','paused')"),
            "{CLAIM_DUE}"
        );
        assert!(
            CLAIM_DUE.contains("s.status='claimed' AND s.claim_until<=(SELECT now_ms FROM clock)"),
            "{CLAIM_DUE}"
        );
        assert!(
            CLAIM_DUE.contains("s.due_at<=(SELECT now_ms FROM clock)"),
            "{CLAIM_DUE}"
        );
        assert!(
            CLAIM_DUE.contains("claim_until=clock.now_ms+($2::bigint-$3::bigint)"),
            "{CLAIM_DUE}"
        );
        assert!(CLAIM_DUE.contains("updated_at=clock.now_ms"), "{CLAIM_DUE}");
        assert!(
            CLAIM_DUE.contains("claim_fence=t.claim_fence+1"),
            "{CLAIM_DUE}"
        );
        assert!(CLAIM_DUE.contains("version=t.version+1"), "{CLAIM_DUE}");
        assert!(
            CLAIM_DUE.contains(
                "t.status='pending' OR (t.status='claimed' AND t.claim_until<=clock.now_ms)"
            ),
            "{CLAIM_DUE}"
        );
        assert!(CLAIM_DUE.contains("t.due_at<=clock.now_ms"), "{CLAIM_DUE}");
        assert!(
            CLAIM_DUE.contains("t.version<9007199254740991"),
            "{CLAIM_DUE}"
        );
        assert!(
            CLAIM_DUE.contains("t.updated_at<=clock.now_ms"),
            "{CLAIM_DUE}"
        );
        assert!(UPDATE_TIMER.contains("version=$13"), "{UPDATE_TIMER}");
        assert!(UPDATE_TIMER.contains("claim_fence=$14"), "{UPDATE_TIMER}");
        assert!(
            UPDATE_TIMER.contains("claim_token IS NOT DISTINCT FROM $15"),
            "{UPDATE_TIMER}"
        );
        assert!(
            UPDATE_TIMER.contains("$16::boolean IS FALSE"),
            "{UPDATE_TIMER}"
        );
        assert!(
            UPDATE_TIMER.contains("t.updated_at<=clock.now_ms"),
            "{UPDATE_TIMER}"
        );
        assert!(
            UPDATE_TIMER.contains("t.claim_until>clock.now_ms"),
            "{UPDATE_TIMER}"
        );
        assert!(
            UPDATE_TIMER.contains("t.due_at<=clock.now_ms"),
            "{UPDATE_TIMER}"
        );
        assert!(
            UPDATE_TIMER
                .contains("fired_at=CASE WHEN $9::boolean THEN clock.now_ms ELSE t.fired_at END"),
            "{UPDATE_TIMER}"
        );
        assert!(
            UPDATE_TIMER.contains(
                "cancelled_at=CASE WHEN $10::boolean THEN clock.now_ms ELSE t.cancelled_at END"
            ),
            "{UPDATE_TIMER}"
        );
        assert!(
            UPDATE_TIMER.contains("updated_at=clock.now_ms"),
            "{UPDATE_TIMER}"
        );
        assert!(
            UPDATE_TIMER.contains("RETURNING t.fired_at,t.cancelled_at,t.updated_at,t.version"),
            "{UPDATE_TIMER}"
        );
        assert!(
            CANCEL_RUN_TIMERS.contains("status IN ('pending','claimed')"),
            "{CANCEL_RUN_TIMERS}"
        );
        assert!(
            CANCEL_RUN_TIMERS.contains("cancelled_at=clock.now_ms"),
            "{CANCEL_RUN_TIMERS}"
        );
        assert!(
            CANCEL_RUN_TIMERS.contains("t.updated_at<=clock.now_ms"),
            "{CANCEL_RUN_TIMERS}"
        );
        assert!(
            CANCEL_RUN_TIMERS.contains("version=t.version+1"),
            "{CANCEL_RUN_TIMERS}"
        );
        for statement in [INSERT_TIMER, CLAIM_DUE, UPDATE_TIMER, CANCEL_RUN_TIMERS] {
            assert!(statement.contains("clock_timestamp()"), "{statement}");
            assert!(statement.contains("AS MATERIALIZED"), "{statement}");
        }
    }

    #[test]
    fn claim_due_lease_span_params_infer_bigint() {
        assert!(
            CLAIM_DUE.contains("clock.now_ms+($2::bigint-$3::bigint)"),
            "{CLAIM_DUE}"
        );
        assert!(!CLAIM_DUE.contains("($2-$3)"), "{CLAIM_DUE}");
        assert!(
            CLAIM_DUE.contains("s.updated_at<=(SELECT now_ms FROM clock)"),
            "{CLAIM_DUE}"
        );
        assert!(
            CLAIM_DUE.contains("t.updated_at<=clock.now_ms"),
            "{CLAIM_DUE}"
        );
        assert!(
            CLAIM_DUE.contains("LIMIT $4 FOR UPDATE SKIP LOCKED"),
            "{CLAIM_DUE}"
        );
    }

    #[test]
    fn claim_due_skips_rows_at_increment_bounds() {
        for guard in [
            "version<9007199254740991",
            "claim_fence<9007199254740991",
            "claim_count<9007199254740991",
        ] {
            assert!(
                CLAIM_DUE.contains(&format!("s.{guard}")),
                "{CLAIM_DUE}"
            );
            assert!(
                CLAIM_DUE.contains(&format!("t.{guard}")),
                "{CLAIM_DUE}"
            );
        }
        assert!(
            CLAIM_DUE.contains("claim_fence=t.claim_fence+1"),
            "{CLAIM_DUE}"
        );
        assert!(
            CLAIM_DUE.contains("claim_count=t.claim_count+1"),
            "{CLAIM_DUE}"
        );
    }

    #[test]
    fn store_constructs_as_default() {
        assert_eq!(PgGraphTimerStore::new(), PgGraphTimerStore);
        assert!(scope().validate().is_ok());
    }

    #[test]
    fn stale_holder_cannot_acknowledge_released_timer() {
        let mut reclaimed = pending();
        reclaimed.status = "claimed".to_owned();
        reclaimed.claim_token = Some("owner-2".into());
        reclaimed.claim_fence = 2;
        reclaimed.claim_until = Some(2000);
        reclaimed.claim_count = 2;
        reclaimed.version = 3;
        reclaimed.updated_at = 950;
        assert!(stored(&reclaimed).is_ok());
        assert!(require_claim(&reclaimed, "owner-2", 2, 3, 1500).is_ok());
        assert_eq!(
            code(require_claim(&reclaimed, "owner-1", 1, 2, 1500)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_claim(&reclaimed, "owner-1", 1, 2, 800)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_claim(&reclaimed, "owner-2", 2, 3, 2000)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        let mut fired_timer = reclaimed.clone();
        fired_timer.status = "fired".to_owned();
        fired_timer.claim_until = None;
        fired_timer.fired_at = Some(1600);
        fired_timer.version = 4;
        fired_timer.updated_at = 1600;
        assert!(stored(&fired_timer).is_ok());
        assert!(settled_replay(&fired_timer, "owner-2", 2, 3, 1700));
        assert!(!settled_replay(&fired_timer, "owner-1", 1, 2, 1700));
        assert!(!settled_replay(&fired_timer, "owner-1", 2, 3, 1700));
    }

    #[test]
    fn terminal_paths_reject_stale_previous_lease() {
        let mut fired_timer = pending();
        fired_timer.status = "fired".to_owned();
        fired_timer.claim_token = Some("owner-2".into());
        fired_timer.claim_fence = 2;
        fired_timer.claim_count = 2;
        fired_timer.version = 5;
        fired_timer.fired_at = Some(600);
        fired_timer.updated_at = 600;
        assert!(stored(&fired_timer).is_ok());
        assert!(require_terminal_claim(&fired_timer, "owner-2", 2, 4, 700).is_ok());
        assert!(require_terminal_claim(&fired_timer, "owner-2", 2, 5, 700).is_ok());
        for (token, fence, version) in [
            ("owner-1", 1, 2),
            ("owner-2", 1, 4),
            ("owner-2", 2, 3),
            ("owner-2", 2, 6),
        ] {
            assert_eq!(
                code(require_terminal_claim(
                    &fired_timer,
                    token,
                    fence,
                    version,
                    700
                )),
                "GRAPH_TIMER_CLAIM_STALE"
            );
            assert!(!settled_replay(&fired_timer, token, fence, version, 700));
        }
        assert_eq!(
            code(require_terminal_claim(&fired_timer, "owner-2", 2, 4, 599)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        let mut cancelled_timer = pending();
        cancelled_timer.status = "cancelled".to_owned();
        cancelled_timer.claim_token = Some("owner-1".into());
        cancelled_timer.claim_fence = 1;
        cancelled_timer.claim_count = 1;
        cancelled_timer.version = 3;
        cancelled_timer.cancelled_at = Some(300);
        cancelled_timer.updated_at = 300;
        assert!(stored(&cancelled_timer).is_ok());
        assert!(require_terminal_claim(&cancelled_timer, "owner-1", 1, 2, 400).is_ok());
        assert!(require_terminal_claim(&cancelled_timer, "owner-1", 1, 3, 400).is_ok());
        for (token, fence, version, now) in [
            ("owner-2", 1, 2, 400),
            ("owner-1", 2, 2, 400),
            ("owner-1", 1, 1, 400),
            ("owner-1", 1, 2, 299),
        ] {
            assert_eq!(
                code(require_terminal_claim(
                    &cancelled_timer,
                    token,
                    fence,
                    version,
                    now
                )),
                "GRAPH_TIMER_CLAIM_STALE"
            );
        }
        let mut unclaimed = pending();
        unclaimed.status = "cancelled".to_owned();
        unclaimed.version = 2;
        unclaimed.cancelled_at = Some(200);
        unclaimed.updated_at = 200;
        assert!(stored(&unclaimed).is_ok());
        assert!(require_terminal_claim(&unclaimed, "worker-a", 1, 2, 300).is_ok());
        assert_eq!(
            code(require_terminal_claim(&unclaimed, "worker-a", 1, 99, 300)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_terminal_claim(&unclaimed, "worker-a", 1, 2, 199)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
    }

    #[test]
    fn terminal_claim_without_holder_requires_current_version() {
        let mut released_then_cancelled = pending();
        released_then_cancelled.status = "cancelled".to_owned();
        released_then_cancelled.claim_fence = 1;
        released_then_cancelled.claim_count = 1;
        released_then_cancelled.version = 4;
        released_then_cancelled.cancelled_at = Some(300);
        released_then_cancelled.updated_at = 300;
        assert!(stored(&released_then_cancelled).is_ok());
        assert!(require_terminal_claim(&released_then_cancelled, "owner-1", 1, 4, 400).is_ok());
        assert!(require_terminal_claim(&released_then_cancelled, "owner-1", 1, 3, 400).is_ok());
        assert_eq!(
            code(require_terminal_claim(
                &released_then_cancelled,
                "owner-1",
                1,
                2,
                400
            )),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_terminal_claim(
                &released_then_cancelled,
                "owner-1",
                1,
                4,
                299
            )),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        let mut never_claimed = pending();
        never_claimed.status = "cancelled".to_owned();
        never_claimed.version = 2;
        never_claimed.cancelled_at = Some(200);
        never_claimed.updated_at = 200;
        assert!(stored(&never_claimed).is_ok());
        assert!(require_terminal_claim(&never_claimed, "worker-a", 1, 2, 300).is_ok());
        assert!(require_terminal_claim(&never_claimed, "worker-a", 1, 1, 300).is_ok());
        assert_eq!(
            code(require_terminal_claim(&never_claimed, "worker-a", 1, 99, 300)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_terminal_claim(&never_claimed, "worker-a", 1, 2, 199)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
    }

    #[test]
    fn released_terminal_rejects_wrong_fence_acknowledgement() {
        let mut released_then_cancelled = pending();
        released_then_cancelled.status = "cancelled".to_owned();
        released_then_cancelled.claim_fence = 1;
        released_then_cancelled.claim_count = 1;
        released_then_cancelled.version = 4;
        released_then_cancelled.cancelled_at = Some(300);
        released_then_cancelled.updated_at = 300;
        assert!(stored(&released_then_cancelled).is_ok());
        assert!(require_terminal_claim(&released_then_cancelled, "owner-1", 1, 4, 400).is_ok());
        assert!(require_terminal_claim(&released_then_cancelled, "owner-1", 1, 3, 400).is_ok());
        for (token, fence, version) in [("owner-2", 2, 4), ("owner-1", 2, 4), ("owner-2", 2, 3)] {
            assert_eq!(
                code(require_terminal_claim(
                    &released_then_cancelled,
                    token,
                    fence,
                    version,
                    400
                )),
                "GRAPH_TIMER_CLAIM_STALE"
            );
        }
        let mut never_claimed = pending();
        never_claimed.status = "cancelled".to_owned();
        never_claimed.version = 2;
        never_claimed.cancelled_at = Some(200);
        never_claimed.updated_at = 200;
        assert!(stored(&never_claimed).is_ok());
        assert!(require_terminal_claim(&never_claimed, "worker-a", 99, 2, 300).is_ok());
        assert_eq!(
            code(require_terminal_claim(&never_claimed, "worker-a", 99, 99, 300)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
    }

    #[test]
    fn lease_expired_during_lock_wait_is_stale_at_authoritative_time() {
        let mut timer = pending();
        timer.status = "claimed".to_owned();
        timer.claim_token = Some("owner-1".into());
        timer.claim_fence = 1;
        timer.claim_until = Some(900);
        timer.claim_count = 1;
        timer.version = 2;
        timer.updated_at = 150;
        assert!(stored(&timer).is_ok());
        assert!(require_claim(&timer, "owner-1", 1, 2, 800).is_ok());
        assert_eq!(
            code(require_claim(&timer, "owner-1", 1, 2, 900)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_claim(&timer, "owner-1", 1, 2, 950)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert!(DB_NOW.contains("clock_timestamp()"), "{DB_NOW}");
    }

    #[test]
    fn fire_cursor_allows_unset_or_waiting_node_and_rejects_moved_cursor() {
        assert!(require_fire_cursor(None, "wait").is_ok());
        assert!(require_fire_cursor(Some("wait"), "wait").is_ok());
        assert_eq!(
            code(require_fire_cursor(Some("other"), "wait")),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_fire_cursor(Some(""), "wait")),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert!(RUN_FOR_UPDATE.contains("status,cursor_node"), "{RUN_FOR_UPDATE}");
        assert!(UPDATE_TIMER.contains("$17::boolean IS FALSE"), "{UPDATE_TIMER}");
        assert!(
            UPDATE_TIMER.contains("r.cursor_node IS NULL OR r.cursor_node=$18"),
            "{UPDATE_TIMER}"
        );
        assert!(
            UPDATE_TIMER.contains("r.status IN ('pending','running','paused')"),
            "{UPDATE_TIMER}"
        );
    }

    #[test]
    fn cancelled_after_lease_expiry_is_not_reclaimable() {
        let mut timer = pending();
        timer.status = "cancelled".to_owned();
        timer.claim_token = Some("owner-1".into());
        timer.claim_fence = 1;
        timer.claim_count = 1;
        timer.version = 3;
        timer.cancelled_at = Some(950);
        timer.updated_at = 950;
        assert!(stored(&timer).is_ok());
        let reclaimable = |status: &str, claim_until: Option<i64>| {
            status == "pending"
                || (status == "claimed" && claim_until.is_some_and(|until| until <= 1000))
        };
        assert!(!reclaimable(&timer.status, timer.claim_until));
        assert!(reclaimable("pending", None));
        assert!(reclaimable("claimed", Some(900)));
        assert!(!reclaimable("claimed", Some(1500)));
        assert_eq!(
            code(require_claim(&timer, "owner-1", 1, 2, 1000)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_claim(&timer, "owner-2", 2, 3, 1000)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert!(require_terminal_claim(&timer, "owner-1", 1, 2, 1000).is_ok());
        assert!(!settled_replay(&timer, "owner-1", 1, 2, 1000));
    }

    #[test]
    fn never_claimed_cancelled_acknowledges_terminal() {
        let mut timer = pending();
        timer.status = "cancelled".to_owned();
        timer.version = 2;
        timer.cancelled_at = Some(200);
        timer.updated_at = 200;
        assert!(stored(&timer).is_ok());
        for (token, fence) in [("worker-a", 1), ("worker-a", 99), ("owner-9", 7)] {
            assert!(require_terminal_claim(&timer, token, fence, 2, 300).is_ok());
            assert!(require_terminal_claim(&timer, token, fence, 1, 300).is_ok());
        }
        assert_eq!(
            code(require_terminal_claim(&timer, "worker-a", 1, 99, 300)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_terminal_claim(&timer, "worker-a", 1, 2, 199)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        assert_eq!(
            code(require_claim(&timer, "worker-a", 1, 2, 300)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
    }

    #[test]
    fn released_then_reacquired_lease_rejects_stale_wake_and_preserves_evidence() {
        let mut timer = pending();
        timer.status = "claimed".to_owned();
        timer.claim_token = Some("owner-1".into());
        timer.claim_fence = 1;
        timer.claim_until = Some(900);
        timer.claim_count = 1;
        timer.version = 2;
        timer.updated_at = 150;
        assert!(stored(&timer).is_ok());
        timer.status = "pending".to_owned();
        timer.claim_token = None;
        timer.claim_until = None;
        timer.version = 3;
        timer.updated_at = 200;
        assert!(stored(&timer).is_ok());
        assert_eq!(timer.claim_fence, 1);
        assert_eq!(
            code(require_claim(&timer, "owner-1", 1, 2, 300)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        let mut cancelled = timer.clone();
        cancelled.status = "cancelled".to_owned();
        cancelled.version = 4;
        cancelled.cancelled_at = Some(300);
        cancelled.updated_at = 300;
        assert!(stored(&cancelled).is_ok());
        assert_eq!(
            code(require_terminal_claim(&cancelled, "owner-1", 1, 2, 400)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        timer.status = "claimed".to_owned();
        timer.claim_token = Some("owner-2".into());
        timer.claim_fence = 2;
        timer.claim_until = Some(2000);
        timer.claim_count = 2;
        timer.version = 4;
        timer.updated_at = 250;
        assert!(stored(&timer).is_ok());
        assert!(require_claim(&timer, "owner-2", 2, 4, 1500).is_ok());
        assert_eq!(
            code(require_claim(&timer, "owner-1", 1, 2, 1500)),
            "GRAPH_TIMER_CLAIM_STALE"
        );
        timer.status = "fired".to_owned();
        timer.claim_until = None;
        timer.fired_at = Some(600);
        timer.version = 5;
        timer.updated_at = 600;
        assert!(stored(&timer).is_ok());
        assert!(settled_replay(&timer, "owner-2", 2, 4, 700));
        assert!(require_terminal_claim(&timer, "owner-2", 2, 4, 700).is_ok());
        for (token, fence, version) in [("owner-1", 1, 2), ("owner-1", 2, 4)] {
            assert!(!settled_replay(&timer, token, fence, version, 700));
            assert_eq!(
                code(require_terminal_claim(&timer, token, fence, version, 700)),
                "GRAPH_TIMER_CLAIM_STALE"
            );
        }
        assert_eq!(timer.status, "fired");
        assert_eq!(timer.fired_at, Some(600));
    }

    #[test]
    fn epoch_stale_timer_never_reclaims_across_revision() {
        assert!(!epoch_stale(100, None));
        assert!(!epoch_stale(500, None));
        assert!(epoch_stale(399, Some(400)));
        assert!(epoch_stale(400, Some(400)));
        assert!(!epoch_stale(401, Some(400)));
        assert!(!epoch_stale(1000, Some(400)));
        assert!(
            CLAIM_DUE.contains(
                "m.workflow=s.workflow AND m.run_key=s.run_key AND m.created_at>=s.updated_at"
            ),
            "{CLAIM_DUE}"
        );
        assert!(
            CLAIM_DUE.contains(
                "m.workflow=t.workflow AND m.run_key=t.run_key AND m.created_at>=t.updated_at"
            ),
            "{CLAIM_DUE}"
        );
        assert!(
            LATEST_MIGRATION_AT.contains("max(created_at)"),
            "{LATEST_MIGRATION_AT}"
        );
        assert!(
            LATEST_MIGRATION_AT.contains("workflow_graph_migrations"),
            "{LATEST_MIGRATION_AT}"
        );
        let mut timer = pending();
        timer.status = "claimed".to_owned();
        timer.claim_token = Some("owner-1".into());
        timer.claim_fence = 1;
        timer.claim_until = Some(900);
        timer.claim_count = 1;
        timer.version = 2;
        timer.updated_at = 150;
        assert!(stored(&timer).is_ok());
        assert!(epoch_stale(timer.created_at, Some(400)));
        assert!(!epoch_stale(timer.created_at, Some(50)));
        assert!(require_claim(&timer, "owner-1", 1, 2, 800).is_ok());
        assert!(!CLAIM_DUE.contains("m.created_at>=s.created_at"), "{CLAIM_DUE}");
        assert!(!CLAIM_DUE.contains("m.created_at>=t.created_at"), "{CLAIM_DUE}");
        assert!(epoch_stale(timer.updated_at, Some(400)));
        let mut renewed = timer.clone();
        renewed.status = "pending".to_owned();
        renewed.claim_token = None;
        renewed.claim_until = None;
        renewed.version = 3;
        renewed.updated_at = 400;
        assert!(stored(&renewed).is_ok());
        assert!(epoch_stale(renewed.updated_at, Some(400)));
        renewed.updated_at = 401;
        assert!(stored(&renewed).is_ok());
        assert!(!epoch_stale(renewed.updated_at, Some(400)));
        assert!(epoch_stale(renewed.updated_at, Some(401)));
    }
}

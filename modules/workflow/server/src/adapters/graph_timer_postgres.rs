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
const RUN_FOR_UPDATE: &str = "SELECT status FROM workflow_graph_runs \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 FOR UPDATE";
const INSERT_TIMER: &str = "INSERT INTO workflow_graph_timers(company_id,product,workflow,run_key,timer_key,node_id,due_at,payload,status,claim_token,claim_fence,claim_until,claim_count,version,created_at,updated_at,fired_at,cancelled_at) \
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,'pending',NULL,0,NULL,0,1,$9,$9,NULL,NULL) \
 ON CONFLICT(company_id,product,workflow,run_key,timer_key) DO NOTHING";
const TIMERS_BY_RUN: &str = "SELECT company_id,product,workflow,run_key,timer_key,node_id,due_at,payload,status,claim_token,claim_fence,claim_until,claim_count,version,created_at,updated_at,fired_at,cancelled_at \
 FROM workflow_graph_timers WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 ORDER BY due_at,timer_key";
const CLAIM_DUE: &str = "UPDATE workflow_graph_timers SET status='claimed',claim_token=$1,claim_fence=claim_fence+1,claim_until=$2,claim_count=claim_count+1,version=version+1,updated_at=$3 \
 WHERE (company_id,product,workflow,run_key,timer_key) IN (SELECT company_id,product,workflow,run_key,timer_key FROM workflow_graph_timers \
 WHERE (status='pending' OR (status='claimed' AND claim_until<=$3)) AND due_at<=$3 AND version<9007199254740991 \
 AND EXISTS(SELECT 1 FROM workflow_graph_runs WHERE company_id=workflow_graph_timers.company_id AND product=workflow_graph_timers.product \
 AND workflow=workflow_graph_timers.workflow AND run_key=workflow_graph_timers.run_key AND status IN ('pending','running','paused')) \
 ORDER BY due_at,company_id,product,workflow,run_key,timer_key LIMIT $4 FOR UPDATE SKIP LOCKED) \
 RETURNING company_id,product,workflow,run_key,timer_key,node_id,due_at,payload,status,claim_token,claim_fence,claim_until,claim_count,version,created_at,updated_at,fired_at,cancelled_at";
const UPDATE_TIMER: &str = "UPDATE workflow_graph_timers SET status=$6,claim_token=$7,claim_until=$8,fired_at=$9,cancelled_at=$10,due_at=$11,version=$12,updated_at=$13 \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND timer_key=$5 AND version=$14 AND claim_fence=$15 AND updated_at<=$13";
const CANCEL_RUN_TIMERS: &str = "UPDATE workflow_graph_timers SET status='cancelled',claim_until=NULL,cancelled_at=$5,version=version+1,updated_at=$5 \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND status IN ('pending','claimed') \
 AND version<9007199254740991 AND updated_at<=$5";
const ACTIVE_FOR_RUN: &str = "SELECT count(*) FROM workflow_graph_timers \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND status IN ('pending','claimed')";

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
    if expected >= 1 && expected < MAX_VERSION {
        Ok(expected + 1)
    } else {
        Err(invalid())
    }
}

fn valid_payload(payload: &Value) -> bool {
    payload.to_string().len() <= MAX_PAYLOAD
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
    let token_ok = claim_token.is_none_or(|token| valid_id(token));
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

async fn require_run(
    connection: &mut PgConnection,
    scope: &GraphTimerScope,
    active_only: bool,
) -> Result<String, Error> {
    let status: Option<String> = sqlx::query_scalar(RUN_FOR_UPDATE)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(status) = status else {
        return Err(run_not_found().into());
    };
    if active_only && !is_active_run(&status) {
        return Err(run_terminal().into());
    }
    if !is_terminal_run(&status) && !is_active_run(&status) {
        return Err(source_invalid().into());
    }
    Ok(status)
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
    fired_at: Option<i64>,
    cancelled_at: Option<i64>,
    due_at: i64,
    new_version: i64,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(UPDATE_TIMER)
        .bind(timer.company.as_str())
        .bind(&timer.product)
        .bind(&timer.workflow)
        .bind(&timer.run_key)
        .bind(&timer.timer_key)
        .bind(status)
        .bind(claim_token)
        .bind(claim_until)
        .bind(fired_at)
        .bind(cancelled_at)
        .bind(due_at)
        .bind(new_version)
        .bind(now)
        .bind(timer.version)
        .bind(timer.claim_fence)
        .execute(&mut *connection)
        .await?;
    if result.rows_affected() == 1 {
        Ok(())
    } else {
        Err(revision_conflict().into())
    }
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

impl PgGraphTimerStore {
    pub const fn new() -> Self {
        Self
    }

    pub async fn schedule(
        &self,
        connection: &mut PgConnection,
        scope: &GraphTimerScope,
        timer_key: &str,
        node_id: &str,
        due_at: i64,
        payload: &Value,
        now: i64,
    ) -> Result<(GraphTimer, GraphTimerSchedule), Error> {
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
        if let Some(existing) = fetch_timer(connection, scope, timer_key, false).await? {
            return if same_timer(&existing, node_id, due_at, payload) {
                Ok((existing, GraphTimerSchedule::Replayed))
            } else {
                Err(conflict().into())
            };
        }
        require_run(connection, scope, true).await?;
        let result = sqlx::query(INSERT_TIMER)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .bind(timer_key)
            .bind(node_id)
            .bind(due_at)
            .bind(payload)
            .bind(now)
            .execute(&mut *connection)
            .await?;
        if result.rows_affected() == 1 {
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
                created_at: now,
                updated_at: now,
                fired_at: None,
                cancelled_at: None,
            };
            timer.validate()?;
            return Ok((timer, GraphTimerSchedule::Scheduled));
        }
        let Some(existing) = fetch_timer(connection, scope, timer_key, true).await? else {
            return Err(source_invalid().into());
        };
        if !same_timer(&existing, node_id, due_at, payload) {
            return Err(conflict().into());
        }
        Ok((existing, GraphTimerSchedule::Replayed))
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
            || claim_until <= now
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
        scope: &GraphTimerScope,
        timer_key: &str,
        claim_token: &str,
        claim_fence: i64,
        expected_version: i64,
        now: i64,
    ) -> Result<(GraphTimer, GraphTimerComplete), Error> {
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
        let Some(mut timer) = fetch_timer(connection, scope, timer_key, true).await? else {
            return Err(not_found().into());
        };
        if timer.status == "fired" {
            return if timer.claim_token.as_deref() == Some(claim_token)
                && timer.claim_fence == claim_fence
            {
                Ok((timer, GraphTimerComplete::Replayed))
            } else {
                Err(claim_stale().into())
            };
        }
        if timer.status == "cancelled" {
            return Err(cancelled().into());
        }
        require_claim(&timer, claim_token, claim_fence, expected_version, now)?;
        require_run(connection, scope, true).await?;
        let new_version = next_version(timer.version)?;
        update_timer(
            connection,
            &timer,
            "fired",
            Some(claim_token),
            None,
            Some(now),
            None,
            timer.due_at,
            new_version,
            now,
        )
        .await?;
        timer.status = "fired".to_owned();
        timer.claim_until = None;
        timer.fired_at = Some(now);
        timer.version = new_version;
        timer.updated_at = now;
        timer.validate()?;
        Ok((timer, GraphTimerComplete::Fired))
    }

    pub async fn release(
        &self,
        connection: &mut PgConnection,
        scope: &GraphTimerScope,
        timer_key: &str,
        claim_token: &str,
        claim_fence: i64,
        expected_version: i64,
        now: i64,
        new_due_at: Option<i64>,
    ) -> Result<GraphTimer, Error> {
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
        let Some(mut timer) = fetch_timer(connection, scope, timer_key, true).await? else {
            return Err(not_found().into());
        };
        if timer.status == "cancelled" {
            return Err(cancelled().into());
        }
        if timer.status == "fired" {
            return Err(fired().into());
        }
        require_claim(&timer, claim_token, claim_fence, expected_version, now)?;
        require_run(connection, scope, true).await?;
        let due_at = new_due_at.unwrap_or(timer.due_at);
        let new_version = next_version(timer.version)?;
        update_timer(
            connection,
            &timer,
            "pending",
            None,
            None,
            None,
            None,
            due_at,
            new_version,
            now,
        )
        .await?;
        timer.status = "pending".to_owned();
        timer.claim_token = None;
        timer.claim_until = None;
        timer.due_at = due_at;
        timer.version = new_version;
        timer.updated_at = now;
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
        update_timer(
            connection,
            &timer,
            "cancelled",
            timer.claim_token.as_deref(),
            None,
            None,
            Some(now),
            timer.due_at,
            new_version,
            now,
        )
        .await?;
        timer.status = "cancelled".to_owned();
        timer.claim_until = None;
        timer.cancelled_at = Some(now);
        timer.version = new_version;
        timer.updated_at = now;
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
            .bind(now)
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
            INSERT_TIMER.contains("'pending',NULL,0,NULL,0,1,$9,$9,NULL,NULL"),
            "{INSERT_TIMER}"
        );
        assert!(CLAIM_DUE.contains("FOR UPDATE SKIP LOCKED"), "{CLAIM_DUE}");
        assert!(
            CLAIM_DUE.contains("status IN ('pending','running','paused')"),
            "{CLAIM_DUE}"
        );
        assert!(
            CLAIM_DUE.contains("status='claimed' AND claim_until<=$3"),
            "{CLAIM_DUE}"
        );
        assert!(CLAIM_DUE.contains("due_at<=$3"), "{CLAIM_DUE}");
        assert!(
            CLAIM_DUE.contains("claim_fence=claim_fence+1"),
            "{CLAIM_DUE}"
        );
        assert!(CLAIM_DUE.contains("version=version+1"), "{CLAIM_DUE}");
        assert!(UPDATE_TIMER.contains("version=$14"), "{UPDATE_TIMER}");
        assert!(UPDATE_TIMER.contains("claim_fence=$15"), "{UPDATE_TIMER}");
        assert!(UPDATE_TIMER.contains("updated_at<=$13"), "{UPDATE_TIMER}");
        assert!(
            CANCEL_RUN_TIMERS.contains("status IN ('pending','claimed')"),
            "{CANCEL_RUN_TIMERS}"
        );
        assert!(
            CANCEL_RUN_TIMERS.contains("version=version+1"),
            "{CANCEL_RUN_TIMERS}"
        );
    }

    #[test]
    fn store_constructs_as_default() {
        assert_eq!(PgGraphTimerStore::new(), PgGraphTimerStore::default());
        assert!(scope().validate().is_ok());
    }
}

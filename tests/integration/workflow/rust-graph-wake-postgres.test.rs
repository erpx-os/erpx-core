#[path = "../../support/rust-postgres.rs"]
mod fixture;
#[path = "graph_timer_cases.rs"]
mod graph_timer_cases;
use erpx_platform_composition::graph_wake::{
    CancelReason, DeferredReason, WakeConfig, WakeKind, WakeReport, cancel_run, resume_claimed,
    wake_due,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::graph_revision::{
    ActivateArgs, GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::{
    GraphRun, GraphRunScope, PgGraphRunStore, RunCompleteStepArgs,
};
use erpx_workflow_server::public::graph_timer::{
    GraphTimer, GraphTimerSchedule, GraphTimerScope, PgGraphTimerStore, ScheduleArgs,
};
use serde_json::json;
use sqlx::Connection;
use std::path::Path;

type Error = PgTransactionError<BusinessError>;
type TimerRow = (
    String,
    i64,
    Option<String>,
    Option<i64>,
    i64,
    i64,
    i64,
    Option<i64>,
    Option<i64>,
);
type RunRow = (String, Option<String>, i64, i64, Option<i64>, bool);
type StepRow = (
    i64,
    String,
    String,
    Option<String>,
    String,
    serde_json::Value,
    i64,
);

const OWNER: &str = "owner-1-token-0001";
const OTHER: &str = "owner-2-token-0002";
const WAKE_OWNER: &str = "wake-owner-token-0001";
const WORKER: &str = "worker-wake-a";
const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"wait\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"wait\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"wait\",\"to\":\"e\",\"kind\":\"next\"}]}";
const VALID_GRAPH_DOC: &str = DOC;
const LEASE_SPAN: i64 = 600_000;

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(error) => panic!("expected business error, got {error:?}"),
    }
}

fn code_of<T: std::fmt::Debug>(result: Result<T, Error>) -> (FailureKind, &'static str) {
    match result {
        Ok(value) => panic!("unexpected success: {value:?}"),
        Err(error) => {
            let error = business(error);
            (error.kind, error.code)
        }
    }
}

fn cfg() -> WakeConfig {
    WakeConfig {
        worker_id: WORKER.to_owned(),
        owner_token: WAKE_OWNER.to_owned(),
        limit: 10,
        claim_span_ms: 60_000,
        lease_span_ms: LEASE_SPAN,
    }
}

fn run_scope(run_key: &str) -> GraphRunScope {
    GraphRunScope {
        company: CompanyId::new("company-1").unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn timer_scope(run_key: &str) -> GraphTimerScope {
    GraphTimerScope {
        company: CompanyId::new("company-1").unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

async fn migrate(pool: &DatabasePool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

async fn db_now(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

fn assert_bracket(at: Option<i64>, before: i64, after: i64) {
    let at = at.unwrap();
    assert!(
        before <= at && at <= after,
        "{at} outside [{before}, {after}]"
    );
}

async fn insert_valid_graph_revision(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
    version: i64,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(
        "INSERT INTO workflow_graph_revisions(company_id,product,workflow,version,schema_version,graph_doc,created_by,created_at) \
         VALUES($1,$2,$3,$4,1,$5::jsonb,'tester',100)",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(version)
    .bind(VALID_GRAPH_DOC)
    .execute(pool.raw())
    .await
}

async fn insert_pending_run(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
    run_key: &str,
    version: i64,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(
        "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,version,lease_fence,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$5,1,100,100)",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(run_key)
    .bind(version)
    .execute(pool.raw())
    .await
}

async fn seed(pool: &DatabasePool) {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_revisions \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND version=1",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    if count != 0 {
        return;
    }
    let company = CompanyId::new("company-1").unwrap();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let revisions = PgGraphRevisionStore::new();
    let revision = GraphRevision {
        company: company.clone(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        version: 1,
        document: GraphDocument::parse(DOC).unwrap(),
        created_by: UserId::new("user-1").unwrap(),
        created_at: 100,
    };
    assert_eq!(
        revisions
            .insert_revision(&mut *tx, &revision)
            .await
            .unwrap(),
        GraphRevisionInsert::Inserted
    );
    revisions
        .activate(
            &mut *tx,
            ActivateArgs {
                company: &company,
                product: "finance",
                workflow: "approve",
                target_version: 1,
                expected_pointer: 0,
                now: 100,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn run_row(pool: &DatabasePool, run_key: &str) -> Option<RunRow> {
    sqlx::query_as(
        "SELECT status,cursor_node,cursor_seq,lease_fence,lease_until,lease_token IS NOT NULL \
         FROM workflow_graph_runs \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1",
    )
    .bind(run_key)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn timer_row(pool: &DatabasePool, run_key: &str, timer_key: &str) -> Option<TimerRow> {
    sqlx::query_as(
        "SELECT status,due_at,claim_token,claim_until,claim_fence,claim_count,version,fired_at,cancelled_at \
         FROM workflow_graph_timers \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1 AND timer_key=$2",
    )
    .bind(run_key)
    .bind(timer_key)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn step_rows(pool: &DatabasePool, run_key: &str) -> Vec<StepRow> {
    sqlx::query_as(
        "SELECT seq,step_key,node_id,next_node,status,output,lease_fence \
         FROM workflow_graph_run_steps \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1 ORDER BY seq",
    )
    .bind(run_key)
    .fetch_all(pool.raw())
    .await
    .unwrap()
}

async fn load_timer(pool: &DatabasePool, run_key: &str, timer_key: &str) -> GraphTimer {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let timer = PgGraphTimerStore::new()
        .load(&mut *tx, &timer_scope(run_key), timer_key)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    timer
}

async fn complete_downstream(pool: &DatabasePool, scope: &GraphRunScope) -> GraphRun {
    complete_downstream_as(pool, scope, WAKE_OWNER).await
}

async fn complete_downstream_as(
    pool: &DatabasePool,
    scope: &GraphRunScope,
    owner_token: &str,
) -> GraphRun {
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphRunStore::new();
    let revision = store
        .load(&mut *tx, scope)
        .await
        .unwrap()
        .unwrap()
        .checkpoint
        .revision();
    let run = store
        .complete_step(
            &mut *tx,
            RunCompleteStepArgs {
                scope,
                owner_token,
                expected_revision: revision,
                node_id: "wait",
                step_key: "k-wait",
                output: "out-wait",
                next_node: Some("e"),
                now,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    run
}

async fn attempt_downstream(
    pool: &DatabasePool,
    scope: &GraphRunScope,
    output: &str,
) -> Result<GraphRun, Error> {
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphRunStore::new();
    let revision = store
        .load(&mut *tx, scope)
        .await
        .unwrap()
        .unwrap()
        .checkpoint
        .revision();
    let result = store
        .complete_step(
            &mut *tx,
            RunCompleteStepArgs {
                scope,
                owner_token: WAKE_OWNER,
                expected_revision: revision,
                node_id: "wait",
                step_key: "k-wait",
                output,
                next_node: Some("e"),
                now,
            },
        )
        .await;
    match result {
        Ok(run) => {
            tx.commit().await.unwrap();
            Ok(run)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn advance(pool: &DatabasePool, scope: &GraphRunScope) {
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut *tx, scope, OWNER, now, now + LEASE_SPAN)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .complete_step(
                &mut *tx,
                RunCompleteStepArgs {
                    scope,
                    owner_token: OWNER,
                    expected_revision: leased.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some("wait"),
                    now,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    release_lease(pool, scope, OWNER).await;
}

async fn release_lease(pool: &DatabasePool, scope: &GraphRunScope, owner: &str) {
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .release_lease(&mut *tx, scope, owner, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn acquire(pool: &DatabasePool, scope: &GraphRunScope, owner: &str) -> GraphRun {
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let run = PgGraphRunStore::new()
        .acquire_lease(&mut *tx, scope, owner, now, now + LEASE_SPAN)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    run
}

async fn start_at_wait(pool: &DatabasePool, run_key: &str) -> (GraphRunScope, i64) {
    seed(pool).await;
    let scope = run_scope(run_key);
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .start(&mut *tx, &scope, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    advance(pool, &scope).await;
    let row = run_row(pool, run_key).await.unwrap();
    assert_eq!(row.0, "paused");
    assert_eq!(row.1.as_deref(), Some("wait"));
    assert_eq!(row.4, None);
    assert!(!row.5);
    (scope, row.3)
}

async fn start_only(pool: &DatabasePool, run_key: &str) -> GraphRunScope {
    seed(pool).await;
    let scope = run_scope(run_key);
    let now = db_now(pool).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    PgGraphRunStore::new()
        .start(&mut *tx, &scope, "s", now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    scope
}

async fn schedule(pool: &DatabasePool, run_key: &str, timer_key: &str, due_at: i64, now: i64) {
    let scope = timer_scope(run_key);
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let (_, outcome) = PgGraphTimerStore::new()
        .schedule(
            &mut *tx,
            ScheduleArgs {
                scope: &scope,
                timer_key,
                node_id: "wait",
                due_at,
                payload: &json!({"wake": true}),
                now,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(outcome, GraphTimerSchedule::Scheduled);
}

async fn claim(pool: &DatabasePool, worker: &str, now: i64, until: i64) -> Vec<GraphTimer> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let timers = PgGraphTimerStore::new()
        .claim_due(&mut *tx, worker, now, until, 10)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    timers
}

async fn expire_claim(pool: &DatabasePool, run_key: &str, timer_key: &str) -> i64 {
    let expired: Option<i64> = sqlx::query_scalar(
        "UPDATE workflow_graph_timers \
         SET claim_until=(extract(epoch FROM clock_timestamp()) * 1000)::bigint - 1, \
         version=version+1, \
         updated_at=(extract(epoch FROM clock_timestamp()) * 1000)::bigint \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
         AND run_key=$1 AND timer_key=$2 AND status='claimed' \
         RETURNING claim_until",
    )
    .bind(run_key)
    .bind(timer_key)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    expired.unwrap()
}

async fn committed_wake(
    pool: &DatabasePool,
    config: &WakeConfig,
    now: i64,
) -> Result<Vec<WakeReport>, Error> {
    let timers = PgGraphTimerStore::new();
    let runs = PgGraphRunStore::new();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = wake_due(&timers, &runs, &mut *tx, config, now).await;
    match result {
        Ok(reports) => {
            tx.commit().await.unwrap();
            Ok(reports)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn committed_resume(
    pool: &DatabasePool,
    config: &WakeConfig,
    timer: &GraphTimer,
    now: i64,
) -> Result<WakeReport, Error> {
    let timers = PgGraphTimerStore::new();
    let runs = PgGraphRunStore::new();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = resume_claimed(&timers, &runs, &mut *tx, config, timer, now).await;
    match result {
        Ok(report) => {
            tx.commit().await.unwrap();
            Ok(report)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn committed_cancel_run(pool: &DatabasePool, run_key: &str, now: i64) -> Result<u64, Error> {
    let timers = PgGraphTimerStore::new();
    let scope = timer_scope(run_key);
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = cancel_run(&timers, &mut *tx, &scope, now).await;
    match result {
        Ok(count) => {
            tx.commit().await.unwrap();
            Ok(count)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

fn run_scope_in(company: &str, run_key: &str) -> GraphRunScope {
    GraphRunScope {
        company: CompanyId::new(company).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn timer_scope_in(company: &str, run_key: &str) -> GraphTimerScope {
    GraphTimerScope {
        company: CompanyId::new(company).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

async fn seed_in(pool: &DatabasePool, company_id: &str) {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_revisions \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND version=1",
    )
    .bind(company_id)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    if count != 0 {
        return;
    }
    let company = CompanyId::new(company_id).unwrap();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let revisions = PgGraphRevisionStore::new();
    let revision = GraphRevision {
        company: company.clone(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        version: 1,
        document: GraphDocument::parse(DOC).unwrap(),
        created_by: UserId::new("user-1").unwrap(),
        created_at: 100,
    };
    assert_eq!(
        revisions
            .insert_revision(&mut *tx, &revision)
            .await
            .unwrap(),
        GraphRevisionInsert::Inserted
    );
    revisions
        .activate(
            &mut *tx,
            ActivateArgs {
                company: &company,
                product: "finance",
                workflow: "approve",
                target_version: 1,
                expected_pointer: 0,
                now: 100,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn run_row_in(pool: &DatabasePool, company_id: &str, run_key: &str) -> Option<RunRow> {
    sqlx::query_as(
        "SELECT status,cursor_node,cursor_seq,lease_fence,lease_until,lease_token IS NOT NULL \
         FROM workflow_graph_runs \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2",
    )
    .bind(company_id)
    .bind(run_key)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn timer_row_in(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    timer_key: &str,
) -> Option<TimerRow> {
    sqlx::query_as(
        "SELECT status,due_at,claim_token,claim_until,claim_fence,claim_count,version,fired_at,cancelled_at \
         FROM workflow_graph_timers \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 AND timer_key=$3",
    )
    .bind(company_id)
    .bind(run_key)
    .bind(timer_key)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn step_rows_in(pool: &DatabasePool, company_id: &str, run_key: &str) -> Vec<StepRow> {
    sqlx::query_as(
        "SELECT seq,step_key,node_id,next_node,status,output,lease_fence \
         FROM workflow_graph_run_steps \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 ORDER BY seq",
    )
    .bind(company_id)
    .bind(run_key)
    .fetch_all(pool.raw())
    .await
    .unwrap()
}

async fn start_at_wait_in(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
) -> (GraphRunScope, i64) {
    seed_in(pool, company_id).await;
    let scope = run_scope_in(company_id, run_key);
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .start(&mut *tx, &scope, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    advance(pool, &scope).await;
    let row = run_row_in(pool, company_id, run_key).await.unwrap();
    assert_eq!(row.0, "paused");
    assert_eq!(row.1.as_deref(), Some("wait"));
    assert_eq!(row.4, None);
    assert!(!row.5);
    (scope, row.3)
}

async fn schedule_in(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    timer_key: &str,
    due_at: i64,
    now: i64,
) {
    let scope = timer_scope_in(company_id, run_key);
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let (_, outcome) = PgGraphTimerStore::new()
        .schedule(
            &mut *tx,
            ScheduleArgs {
                scope: &scope,
                timer_key,
                node_id: "wait",
                due_at,
                payload: &json!({"wake": true}),
                now,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(outcome, GraphTimerSchedule::Scheduled);
}

#[tokio::test]
async fn wake_due_resumes_due_timer_and_leases_run() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (_, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        schedule(&pool, "run-1", "timer-future", t0 + LEASE_SPAN, t0).await;
        let now = db_now(&pool).await;
        let before = db_now(&pool).await;
        let reports = committed_wake(&pool, &cfg(), now).await.unwrap();
        let after = db_now(&pool).await;
        assert_eq!(reports.len(), 1);
        let report = &reports[0];
        assert_eq!(report.company, "company-1");
        assert_eq!(report.product, "finance");
        assert_eq!(report.workflow, "approve");
        assert_eq!(report.run_key, "run-1");
        assert_eq!(report.timer_key, "timer-1");
        assert_eq!(report.node_id, "wait");
        assert_eq!(report.kind, WakeKind::Resumed);
        assert_eq!(report.claim_fence, 1);
        assert_eq!(report.lease_fence, Some(fence + 1));
        let fired = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(fired.0, "fired");
        assert_eq!(fired.1, t0 - 1_000);
        assert_eq!(fired.2.as_deref(), Some(WORKER));
        assert_eq!(fired.3, None);
        assert_eq!(fired.4, 1);
        assert_eq!(fired.5, 1);
        assert_eq!(fired.6, 3);
        assert_bracket(fired.7, before, after);
        assert_eq!(fired.8, None);
        assert_eq!(
            timer_row(&pool, "run-1", "timer-future").await,
            Some((
                "pending".to_owned(),
                t0 + LEASE_SPAN,
                None,
                None,
                0,
                0,
                1,
                None,
                None,
            ))
        );
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "running");
        assert_eq!(run.1.as_deref(), Some("wait"));
        assert_eq!(run.3, fence + 1);
        assert_bracket(run.4, before + LEASE_SPAN, after + LEASE_SPAN);
        assert!(run.5);
        let again = committed_wake(&pool, &cfg(), db_now(&pool).await + 1_000)
            .await
            .unwrap();
        assert!(again.is_empty(), "{again:?}");
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await.unwrap().6, 3);
    })
    .await;
}

#[tokio::test]
async fn duplicate_resume_replays_without_refiring() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        assert_eq!(snapshot.claim_fence, 1);
        assert_eq!(snapshot.version, 2);
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let first = committed_resume(&pool, &cfg(), &snapshot, t1)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(first.kind, WakeKind::Resumed);
        assert_eq!(first.claim_fence, 1);
        assert_eq!(first.lease_fence, Some(fence + 1));
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await.unwrap().6, 3);
        let durable = timer_row(&pool, "run-1", "timer-1").await.unwrap().7;
        assert_bracket(durable, before, after);
        release_lease(&pool, &scope, WAKE_OWNER).await;
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        let t2 = db_now(&pool).await + 30_000;
        let before = db_now(&pool).await;
        let replayed = committed_resume(&pool, &cfg(), &snapshot, t2)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(replayed.kind, WakeKind::ResumedReplayed);
        assert_eq!(replayed.claim_fence, 1);
        assert_eq!(replayed.lease_fence, Some(fence + 2));
        let fired = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(fired.0, "fired");
        assert_eq!(fired.1, t0 - 1_000);
        assert_eq!(fired.2.as_deref(), Some(WORKER));
        assert_eq!(fired.3, None);
        assert_eq!(fired.4, 1);
        assert_eq!(fired.5, 1);
        assert_eq!(fired.6, 3);
        assert_eq!(fired.7, durable);
        assert_eq!(fired.8, None);
        let leased = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(leased.0, "running");
        assert_eq!(leased.3, fence + 2);
        assert_bracket(leased.4, before + LEASE_SPAN, after + LEASE_SPAN);
        let duplicate = committed_resume(&pool, &cfg(), &snapshot, db_now(&pool).await + 1_000)
            .await
            .unwrap();
        assert_eq!(
            duplicate.kind,
            WakeKind::Deferred {
                reason: DeferredReason::LeaseHeld,
            }
        );
        assert_eq!(duplicate.claim_fence, 1);
        assert_eq!(duplicate.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await.unwrap().6, 3);
        assert_eq!(
            timer_row(&pool, "run-1", "timer-1").await.unwrap().7,
            durable
        );
        assert_eq!(run_row(&pool, "run-1").await.unwrap().3, fence + 2);
        let swept = committed_wake(&pool, &cfg(), db_now(&pool).await + 2_000)
            .await
            .unwrap();
        assert!(swept.is_empty(), "{swept:?}");
    })
    .await;
}

#[tokio::test]
async fn duplicate_wake_after_release_and_consumer_advance_cannot_steal_lease() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        assert_eq!(snapshot.claim_fence, 1);
        assert_eq!(snapshot.version, 2);
        let first = committed_resume(&pool, &cfg(), &snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(first.kind, WakeKind::Resumed);
        assert_eq!(first.claim_fence, 1);
        assert_eq!(first.lease_fence, Some(fence + 1));
        let durable = timer_row(&pool, "run-1", "timer-1").await.unwrap().7;
        release_lease(&pool, &scope, WAKE_OWNER).await;
        let released = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(released.0, "paused");
        assert_eq!(released.1.as_deref(), Some("wait"));
        assert_eq!(released.3, fence + 1);
        assert_eq!(released.4, None);
        assert!(!released.5);
        let resumed = acquire(&pool, &scope, OTHER).await;
        assert_eq!(resumed.lease_fence, fence + 2);
        let stepped = complete_downstream_as(&pool, &scope, OTHER).await;
        assert_eq!(stepped.cursor_node.as_deref(), Some("e"));
        let committed_run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(committed_run.0, "running");
        assert_eq!(committed_run.1.as_deref(), Some("e"));
        assert_eq!(committed_run.3, fence + 2);
        assert!(committed_run.5);
        let committed_steps = step_rows(&pool, "run-1").await;
        assert_eq!(committed_steps.len(), 2);
        assert_eq!(committed_steps[0].1, "k-s");
        assert_eq!(committed_steps[0].2, "s");
        assert_eq!(committed_steps[0].3.as_deref(), Some("wait"));
        assert_eq!(committed_steps[1].1, "k-wait");
        assert_eq!(committed_steps[1].2, "wait");
        assert_eq!(committed_steps[1].3.as_deref(), Some("e"));
        assert_eq!(committed_steps[1].4, "completed");
        assert_eq!(committed_steps[1].5, json!("out-wait"));
        let fired_row = Some((
            "fired".to_owned(),
            t0 - 1_000,
            Some(WORKER.to_owned()),
            None,
            1,
            1,
            3,
            durable,
            None,
        ));
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        let stale = committed_resume(&pool, &cfg(), &snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(
            stale.kind,
            WakeKind::Deferred {
                reason: DeferredReason::CursorMismatch,
            }
        );
        assert_eq!(stale.claim_fence, 1);
        assert_eq!(stale.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(committed_run.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, committed_steps);
        let reloaded = load_timer(&pool, "run-1", "timer-1").await;
        assert_eq!(reloaded.status, "fired");
        assert_eq!(reloaded.claim_fence, 1);
        assert_eq!(reloaded.version, 3);
        assert_eq!(reloaded.fired_at, durable);
        let replayed = committed_resume(&pool, &cfg(), &reloaded, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(replayed.kind, WakeKind::ResumedReplayed);
        assert_eq!(replayed.claim_fence, 1);
        assert_eq!(replayed.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(committed_run.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, committed_steps);
        let swept = committed_wake(&pool, &cfg(), db_now(&pool).await + 1_000)
            .await
            .unwrap();
        assert!(swept.is_empty(), "{swept:?}");
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(committed_run));
        assert_eq!(step_rows(&pool, "run-1").await, committed_steps);
    })
    .await;
}

#[tokio::test]
async fn duplicate_wake_retry_replays_after_run_terminates() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        assert_eq!(snapshot.claim_fence, 1);
        assert_eq!(snapshot.version, 2);
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let first = committed_resume(&pool, &cfg(), &snapshot, t1)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(first.kind, WakeKind::Resumed);
        assert_eq!(first.claim_fence, 1);
        assert_eq!(first.lease_fence, Some(fence + 1));
        let durable = timer_row(&pool, "run-1", "timer-1").await.unwrap().7;
        assert_bracket(durable, before, after);
        let stepped = complete_downstream(&pool, &scope).await;
        assert_eq!(stepped.cursor_node.as_deref(), Some("e"));
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let revision = store
                .load(&mut *tx, &scope)
                .await
                .unwrap()
                .unwrap()
                .checkpoint
                .revision();
            store
                .finish(&mut *tx, &scope, WAKE_OWNER, revision, "fin-1", now)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let finished = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(finished.0, "completed");
        assert_eq!(finished.1, None);
        assert_eq!(finished.4, None);
        assert!(!finished.5);
        let steps_before = step_rows(&pool, "run-1").await;
        assert_eq!(steps_before.len(), 2);
        let fired_row = Some((
            "fired".to_owned(),
            t0 - 1_000,
            Some(WORKER.to_owned()),
            None,
            1,
            1,
            3,
            durable,
            None,
        ));
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        let retry = committed_resume(&pool, &cfg(), &snapshot, db_now(&pool).await + 1_000)
            .await
            .unwrap();
        assert_eq!(retry.kind, WakeKind::ResumedReplayed);
        assert_eq!(retry.claim_fence, 1);
        assert_eq!(retry.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(finished));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
    })
    .await;
}

#[tokio::test]
async fn wake_defers_until_cursor_reaches_timer_node() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let scope = start_only(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let t1 = db_now(&pool).await;
        let reports = committed_wake(&pool, &cfg(), t1).await.unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(
            reports[0].kind,
            WakeKind::Deferred {
                reason: DeferredReason::CursorMismatch,
            }
        );
        assert_eq!(reports[0].claim_fence, 1);
        assert_eq!(reports[0].lease_fence, None);
        assert_eq!(
            timer_row(&pool, "run-1", "timer-1").await,
            Some((
                "pending".to_owned(),
                t0 - 1_000,
                None,
                None,
                1,
                1,
                3,
                None,
                None,
            ))
        );
        let pending = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(pending.0, "pending");
        assert_eq!(pending.1, None);
        advance(&pool, &scope).await;
        let advanced = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(advanced.0, "paused");
        assert_eq!(advanced.1.as_deref(), Some("wait"));
        let t2 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let reports = committed_wake(&pool, &cfg(), t2).await.unwrap();
        let after = db_now(&pool).await;
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, WakeKind::Resumed);
        assert_eq!(reports[0].claim_fence, 2);
        assert_eq!(reports[0].lease_fence, Some(advanced.3 + 1));
        let fired = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(fired.0, "fired");
        assert_eq!(fired.1, t0 - 1_000);
        assert_eq!(fired.2.as_deref(), Some(WORKER));
        assert_eq!(fired.3, None);
        assert_eq!(fired.4, 2);
        assert_eq!(fired.5, 2);
        assert_eq!(fired.6, 5);
        assert_bracket(fired.7, before, after);
        assert_eq!(fired.8, None);
    })
    .await;
}

#[tokio::test]
async fn wake_defers_when_run_lease_held_then_resumes() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, fence) = start_at_wait(&pool, "run-1").await;
        let held = acquire(&pool, &scope, OTHER).await;
        assert_eq!(held.lease_fence, fence + 1);
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let t1 = db_now(&pool).await;
        let reports = committed_wake(&pool, &cfg(), t1).await.unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(
            reports[0].kind,
            WakeKind::Deferred {
                reason: DeferredReason::LeaseHeld,
            }
        );
        assert_eq!(reports[0].claim_fence, 1);
        assert_eq!(reports[0].lease_fence, None);
        assert_eq!(
            timer_row(&pool, "run-1", "timer-1").await,
            Some((
                "pending".to_owned(),
                t0 - 1_000,
                None,
                None,
                1,
                1,
                3,
                None,
                None,
            ))
        );
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "running");
        assert_eq!(run.1.as_deref(), Some("wait"));
        assert_eq!(run.3, fence + 1);
        assert_eq!(run.4, held.lease_until);
        assert!(run.5);
        release_lease(&pool, &scope, OTHER).await;
        let t2 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let reports = committed_wake(&pool, &cfg(), t2).await.unwrap();
        let after = db_now(&pool).await;
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, WakeKind::Resumed);
        assert_eq!(reports[0].claim_fence, 2);
        assert_eq!(reports[0].lease_fence, Some(fence + 2));
        let fired = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(fired.0, "fired");
        assert_eq!(fired.1, t0 - 1_000);
        assert_eq!(fired.2.as_deref(), Some(WORKER));
        assert_eq!(fired.3, None);
        assert_eq!(fired.4, 2);
        assert_eq!(fired.5, 2);
        assert_eq!(fired.6, 5);
        assert_bracket(fired.7, before, after);
        assert_eq!(fired.8, None);
    })
    .await;
}

#[tokio::test]
async fn wake_cancels_timer_when_run_terminates_or_is_missing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        let leased = acquire(&pool, &scope, WAKE_OWNER).await;
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .finish(
                    &mut *tx,
                    &scope,
                    WAKE_OWNER,
                    leased.checkpoint.revision(),
                    "fin-1",
                    now,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let finished = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(finished.0, "completed");
        assert_eq!(finished.1, None);
        assert!(finished.3 > fence);
        assert_eq!(finished.4, None);
        assert!(!finished.5);
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let cancelled = committed_resume(&pool, &cfg(), &snapshot, t1)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(
            cancelled.kind,
            WakeKind::Cancelled {
                reason: CancelReason::RunTerminated,
            }
        );
        assert_eq!(cancelled.claim_fence, 1);
        assert_eq!(cancelled.lease_fence, None);
        let row = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(row.0, "cancelled");
        assert_eq!(row.1, t0 - 1_000);
        assert_eq!(row.2.as_deref(), Some(WORKER));
        assert_eq!(row.3, None);
        assert_eq!(row.4, 1);
        assert_eq!(row.5, 1);
        assert_eq!(row.6, 3);
        assert_eq!(row.7, None);
        assert_bracket(row.8, before, after);
        let mut ghost = snapshot.clone();
        ghost.run_key = "run-ghost".to_owned();
        let missing = committed_resume(&pool, &cfg(), &ghost, db_now(&pool).await + 1_000)
            .await
            .unwrap();
        assert_eq!(missing.run_key, "run-ghost");
        assert_eq!(missing.timer_key, "timer-1");
        assert_eq!(
            missing.kind,
            WakeKind::Cancelled {
                reason: CancelReason::RunMissing,
            }
        );
        assert_eq!(missing.claim_fence, 1);
        assert_eq!(missing.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await.unwrap().6, 3);
        assert_eq!(timer_row(&pool, "run-ghost", "timer-1").await, None);
        let swept = committed_wake(&pool, &cfg(), db_now(&pool).await + 2_000)
            .await
            .unwrap();
        assert!(swept.is_empty(), "{swept:?}");
    })
    .await;
}

#[tokio::test]
async fn wake_cancels_when_timer_cancelled_after_claim() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (_, fence) = start_at_wait(&pool, "run-1").await;
        let scope = timer_scope("run-1");
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphTimerStore::new()
                .cancel(&mut *tx, &scope, "timer-1", t1)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let after = db_now(&pool).await;
        let cancelled_at = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(cancelled_at.0, "cancelled");
        assert_eq!(cancelled_at.6, 3);
        assert_bracket(cancelled_at.8, before, after);
        let t2 = db_now(&pool).await;
        let report = committed_resume(&pool, &cfg(), &snapshot, t2)
            .await
            .unwrap();
        assert_eq!(
            report.kind,
            WakeKind::Cancelled {
                reason: CancelReason::TimerCancelled,
            }
        );
        assert_eq!(report.claim_fence, 1);
        assert_eq!(report.lease_fence, None);
        let row = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(row.0, "cancelled");
        assert_eq!(row.1, t0 - 1_000);
        assert_eq!(row.2.as_deref(), Some(WORKER));
        assert_eq!(row.3, None);
        assert_eq!(row.4, 1);
        assert_eq!(row.5, 1);
        assert_eq!(row.6, 3);
        assert_eq!(row.7, None);
        assert_eq!(row.8, cancelled_at.8);
        assert_bracket(row.8, before, after);
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "paused");
        assert_eq!(run.1.as_deref(), Some("wait"));
        assert_eq!(run.3, fence);
        assert_eq!(run.4, None);
        assert!(!run.5);
    })
    .await;
}

#[tokio::test]
async fn cancel_run_cancels_pending_and_claimed_timers() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 2_000, t0).await;
        schedule(&pool, "run-1", "timer-2", t0 - 1_000, t0).await;
        schedule(&pool, "run-1", "timer-3", t0 + LEASE_SPAN, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(
            claimed
                .iter()
                .map(|timer| timer.timer_key.as_str())
                .collect::<Vec<_>>(),
            vec!["timer-1", "timer-2"]
        );
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let count = committed_cancel_run(&pool, "run-1", t1).await.unwrap();
        let after = db_now(&pool).await;
        assert_eq!(count, 3);
        let row1 = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(row1.0, "cancelled");
        assert_eq!(row1.1, t0 - 2_000);
        assert_eq!(row1.2.as_deref(), Some(WORKER));
        assert_eq!(row1.3, None);
        assert_eq!(row1.4, 1);
        assert_eq!(row1.5, 1);
        assert_eq!(row1.6, 3);
        assert_eq!(row1.7, None);
        assert_bracket(row1.8, before, after);
        let row2 = timer_row(&pool, "run-1", "timer-2").await.unwrap();
        assert_eq!(row2.0, "cancelled");
        assert_eq!(row2.1, t0 - 1_000);
        assert_eq!(row2.2.as_deref(), Some(WORKER));
        assert_eq!(row2.3, None);
        assert_eq!(row2.4, 1);
        assert_eq!(row2.5, 1);
        assert_eq!(row2.6, 3);
        assert_eq!(row2.7, None);
        assert_eq!(row2.8, row1.8);
        let row3 = timer_row(&pool, "run-1", "timer-3").await.unwrap();
        assert_eq!(row3.0, "cancelled");
        assert_eq!(row3.1, t0 + LEASE_SPAN);
        assert_eq!(row3.2, None);
        assert_eq!(row3.3, None);
        assert_eq!(row3.4, 0);
        assert_eq!(row3.5, 0);
        assert_eq!(row3.6, 2);
        assert_eq!(row3.7, None);
        assert_eq!(row3.8, row1.8);
        let again = committed_cancel_run(&pool, "run-1", db_now(&pool).await + 1_000)
            .await
            .unwrap();
        assert_eq!(again, 0);
        let swept = committed_wake(&pool, &cfg(), db_now(&pool).await + 2_000)
            .await
            .unwrap();
        assert!(swept.is_empty(), "{swept:?}");
        let t2 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-4", t2 + LEASE_SPAN, t2).await;
        let count = committed_cancel_run(&pool, "run-1", db_now(&pool).await + 3_000)
            .await
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(
            timer_row(&pool, "run-1", "timer-4").await.unwrap().0,
            "cancelled"
        );
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "paused");
        assert_eq!(run.1.as_deref(), Some("wait"));
    })
    .await;
}

#[tokio::test]
async fn wake_rejects_stale_not_due_and_invalid_attempts() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (_, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        let due = t0 - 1_000;
        schedule(&pool, "run-1", "timer-1", due, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        let claimed_after = db_now(&pool).await;
        let held_until = snapshot.claim_until.unwrap();
        assert!(t0 + LEASE_SPAN <= held_until && held_until <= claimed_after + LEASE_SPAN);
        let held_row = Some((
            "claimed".to_owned(),
            due,
            Some(WORKER.to_owned()),
            Some(held_until),
            1,
            1,
            2,
            None,
            None,
        ));
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, held_row);
        let foreign = WakeConfig {
            worker_id: "worker-wake-b".to_owned(),
            ..cfg()
        };
        let t1 = db_now(&pool).await;
        let stale = committed_resume(&pool, &foreign, &snapshot, t1)
            .await
            .unwrap();
        assert_eq!(stale.kind, WakeKind::Stale);
        assert_eq!(stale.claim_fence, 1);
        assert_eq!(stale.lease_fence, None);
        let expired_until = expire_claim(&pool, "run-1", "timer-1").await;
        let mut expired_snapshot = snapshot.clone();
        expired_snapshot.claim_until = Some(expired_until);
        let expired = committed_resume(&pool, &cfg(), &expired_snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(expired.kind, WakeKind::Stale);
        assert_eq!(expired.claim_fence, 1);
        assert_eq!(expired.lease_fence, None);
        let expired_row = Some((
            "claimed".to_owned(),
            due,
            Some(WORKER.to_owned()),
            Some(expired_until),
            1,
            1,
            3,
            None,
            None,
        ));
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, expired_row);
        let mut future = snapshot.clone();
        future.due_at = t1 + 60_000;
        let deferred = committed_resume(&pool, &cfg(), &future, t1).await.unwrap();
        assert_eq!(
            deferred.kind,
            WakeKind::Deferred {
                reason: DeferredReason::NotDue,
            }
        );
        assert_eq!(deferred.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, expired_row);
        let weak = WakeConfig {
            owner_token: "short".to_owned(),
            ..cfg()
        };
        assert_eq!(
            code_of(committed_wake(&pool, &weak, t1).await),
            (FailureKind::InvalidInput, "GRAPH_WAKE_INVALID")
        );
        assert_eq!(
            code_of(committed_resume(&pool, &cfg(), &snapshot, 0).await),
            (FailureKind::InvalidInput, "GRAPH_WAKE_INVALID")
        );
        assert_eq!(
            code_of(committed_cancel_run(&pool, "run-1", 0).await),
            (FailureKind::InvalidInput, "GRAPH_WAKE_INVALID")
        );
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, expired_row);
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "paused");
        assert_eq!(run.3, fence);
        assert_eq!(run.4, None);
        assert!(!run.5);
    })
    .await;
}

#[tokio::test]
async fn wake_reclaims_expired_claim_once() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (_, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let expiry = t0 + 60_000;
        let claimed = claim(&pool, WORKER, t0, expiry).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        assert_eq!(snapshot.claim_fence, 1);
        let claimed_after = db_now(&pool).await;
        let held_until = snapshot.claim_until.unwrap();
        assert!(expiry <= held_until && held_until <= claimed_after + 60_000);
        assert_eq!(snapshot.version, 2);
        let held = committed_wake(&pool, &cfg(), db_now(&pool).await)
            .await
            .unwrap();
        assert!(held.is_empty(), "{held:?}");
        assert_eq!(
            timer_row(&pool, "run-1", "timer-1").await,
            Some((
                "claimed".to_owned(),
                t0 - 1_000,
                Some(WORKER.to_owned()),
                Some(held_until),
                1,
                1,
                2,
                None,
                None,
            ))
        );
        let expired_until = expire_claim(&pool, "run-1", "timer-1").await;
        let mut expired_snapshot = snapshot.clone();
        expired_snapshot.claim_until = Some(expired_until);
        let stale = committed_resume(&pool, &cfg(), &expired_snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(stale.kind, WakeKind::Stale);
        assert_eq!(stale.claim_fence, 1);
        assert_eq!(stale.lease_fence, None);
        assert_eq!(
            timer_row(&pool, "run-1", "timer-1").await,
            Some((
                "claimed".to_owned(),
                t0 - 1_000,
                Some(WORKER.to_owned()),
                Some(expired_until),
                1,
                1,
                3,
                None,
                None,
            ))
        );
        assert_eq!(run_row(&pool, "run-1").await.unwrap().3, fence);
        let before = db_now(&pool).await;
        let reports = committed_wake(&pool, &cfg(), db_now(&pool).await)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, WakeKind::Resumed);
        assert_eq!(reports[0].claim_fence, 2);
        assert_eq!(reports[0].lease_fence, Some(fence + 1));
        let fired = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(fired.0, "fired");
        assert_eq!(fired.1, t0 - 1_000);
        assert_eq!(fired.2.as_deref(), Some(WORKER));
        assert_eq!(fired.3, None);
        assert_eq!(fired.4, 2);
        assert_eq!(fired.5, 2);
        assert_eq!(fired.6, 5);
        assert_bracket(fired.7, before, after);
        assert_eq!(fired.8, None);
        let run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run.0, "running");
        assert_eq!(run.3, fence + 1);
        assert_bracket(run.4, before + LEASE_SPAN, after + LEASE_SPAN);
        assert!(run.5);
        let again = committed_wake(&pool, &cfg(), db_now(&pool).await)
            .await
            .unwrap();
        assert!(again.is_empty(), "{again:?}");
        let late = committed_resume(&pool, &cfg(), &expired_snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(late.kind, WakeKind::Stale);
        assert_eq!(late.claim_fence, 1);
        assert_eq!(late.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await.unwrap().6, 5);
        assert_eq!(run_row(&pool, "run-1").await.unwrap().3, fence + 1);
    })
    .await;
}

#[tokio::test]
async fn expired_claim_takeover_by_other_worker_blocks_stale_resume() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (_, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + 60_000).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        assert_eq!(snapshot.claim_fence, 1);
        assert_eq!(snapshot.version, 2);
        expire_claim(&pool, "run-1", "timer-1").await;
        let takeover_now = db_now(&pool).await;
        let claimed_b = claim(&pool, "worker-wake-b", takeover_now, takeover_now + 60_000).await;
        assert_eq!(claimed_b.len(), 1);
        let held_by_b = claimed_b[0].clone();
        assert_eq!(held_by_b.claim_token.as_deref(), Some("worker-wake-b"));
        assert_eq!(held_by_b.claim_fence, 2);
        assert_eq!(held_by_b.claim_count, 2);
        assert_eq!(held_by_b.version, 4);
        let timer_before = timer_row(&pool, "run-1", "timer-1").await;
        let run_before = run_row(&pool, "run-1").await;
        let steps_before = step_rows(&pool, "run-1").await;
        let stale = committed_resume(&pool, &cfg(), &snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(stale.kind, WakeKind::Stale);
        assert_eq!(stale.claim_fence, 1);
        assert_eq!(stale.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, timer_before);
        assert_eq!(run_row(&pool, "run-1").await, run_before);
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        let mut cfg_b = cfg();
        cfg_b.worker_id = "worker-wake-b".to_owned();
        let before = db_now(&pool).await;
        let resumed = committed_resume(&pool, &cfg_b, &held_by_b, db_now(&pool).await)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(resumed.kind, WakeKind::Resumed);
        assert_eq!(resumed.claim_fence, 2);
        assert_eq!(resumed.lease_fence, Some(fence + 1));
        let fired = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(fired.0, "fired");
        assert_eq!(fired.2.as_deref(), Some("worker-wake-b"));
        assert_eq!(fired.3, None);
        assert_eq!(fired.4, 2);
        assert_eq!(fired.5, 2);
        assert_eq!(fired.6, 5);
        assert_bracket(fired.7, before, after);
        assert_eq!(fired.8, None);
        let fired_row = timer_row(&pool, "run-1", "timer-1").await;
        let run_after_b = run_row(&pool, "run-1").await;
        let late = committed_resume(&pool, &cfg(), &snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(late.kind, WakeKind::Stale);
        assert_eq!(late.claim_fence, 1);
        assert_eq!(late.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, run_after_b);
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
    })
    .await;
}

#[tokio::test]
async fn fired_replay_denied_for_foreign_or_early_attempts() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let first = committed_resume(&pool, &cfg(), &snapshot, t1)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(first.kind, WakeKind::Resumed);
        let durable = timer_row(&pool, "run-1", "timer-1").await.unwrap().7;
        assert_bracket(durable, before, after);
        release_lease(&pool, &scope, WAKE_OWNER).await;
        let fired_row = Some((
            "fired".to_owned(),
            t0 - 1_000,
            Some(WORKER.to_owned()),
            None,
            1,
            1,
            3,
            durable,
            None,
        ));
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        let mut fired = snapshot.clone();
        fired.status = "fired".to_owned();
        fired.claim_until = None;
        fired.fired_at = durable;
        fired.version = 3;
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some("wait"));
        assert_eq!(paused.3, fence + 1);
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        let t2 = db_now(&pool).await;
        let foreign = WakeConfig {
            worker_id: "worker-wake-b".to_owned(),
            ..cfg()
        };
        let denied = committed_resume(&pool, &foreign, &fired, t2).await.unwrap();
        assert_eq!(denied.kind, WakeKind::Stale);
        assert_eq!(denied.claim_fence, 1);
        assert_eq!(denied.lease_fence, None);
        let mut expired_snapshot = snapshot.clone();
        expired_snapshot.claim_until = Some(db_now(&pool).await - 1);
        let expired = committed_resume(&pool, &cfg(), &expired_snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(expired.kind, WakeKind::Stale);
        assert_eq!(expired.claim_fence, 1);
        assert_eq!(expired.lease_fence, None);
        let mut early = fired.clone();
        early.fired_at = Some(t2 + 60_000);
        let premature = committed_resume(&pool, &cfg(), &early, t2).await.unwrap();
        assert_eq!(premature.kind, WakeKind::Stale);
        assert_eq!(premature.claim_fence, 1);
        assert_eq!(premature.lease_fence, None);
        let mut early_due = fired.clone();
        early_due.due_at = t2 + 60_000;
        let undue = committed_resume(&pool, &cfg(), &early_due, t2)
            .await
            .unwrap();
        assert_eq!(undue.kind, WakeKind::Stale);
        assert_eq!(undue.claim_fence, 1);
        assert_eq!(undue.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(paused.clone()));
        let replayed = committed_resume(&pool, &cfg(), &fired, t2).await.unwrap();
        assert_eq!(replayed.kind, WakeKind::ResumedReplayed);
        assert_eq!(replayed.claim_fence, 1);
        assert_eq!(replayed.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(paused));
    })
    .await;
}

#[tokio::test]
async fn restart_wake_replay_returns_committed_result_without_rerunning_downstream() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let first = committed_resume(&pool, &cfg(), &snapshot, t1)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(first.kind, WakeKind::Resumed);
        assert_eq!(first.claim_fence, 1);
        assert_eq!(first.lease_fence, Some(fence + 1));
        let durable = timer_row(&pool, "run-1", "timer-1").await.unwrap().7;
        assert_bracket(durable, before, after);
        let before_step = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(before_step.1.as_deref(), Some("wait"));
        let stepped = complete_downstream(&pool, &scope).await;
        assert_eq!(stepped.cursor_node.as_deref(), Some("e"));
        assert!(stepped.cursor_seq > before_step.2);
        let committed_run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(committed_run.0, "running");
        assert_eq!(committed_run.1.as_deref(), Some("e"));
        assert_eq!(committed_run.2, stepped.cursor_seq);
        assert_bracket(committed_run.4, before + LEASE_SPAN, after + LEASE_SPAN);
        assert!(committed_run.5);
        let committed_steps = step_rows(&pool, "run-1").await;
        assert_eq!(committed_steps.len(), 2);
        assert_eq!(committed_steps[0].1, "k-s");
        assert_eq!(committed_steps[0].2, "s");
        assert_eq!(committed_steps[0].3.as_deref(), Some("wait"));
        assert_eq!(committed_steps[0].4, "completed");
        assert_eq!(committed_steps[0].5, json!("out-s"));
        assert_eq!(committed_steps[1].1, "k-wait");
        assert_eq!(committed_steps[1].2, "wait");
        assert_eq!(committed_steps[1].3.as_deref(), Some("e"));
        assert_eq!(committed_steps[1].4, "completed");
        assert_eq!(committed_steps[1].5, json!("out-wait"));
        assert_eq!(committed_steps.iter().filter(|row| row.2 == "e").count(), 0);
        let fired_row = Some((
            "fired".to_owned(),
            t0 - 1_000,
            Some(WORKER.to_owned()),
            None,
            1,
            1,
            3,
            durable,
            None,
        ));
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        let reloaded = load_timer(&pool, "run-1", "timer-1").await;
        assert_eq!(reloaded.status, "fired");
        assert_eq!(reloaded.claim_fence, 1);
        assert_eq!(reloaded.version, 3);
        assert_eq!(reloaded.fired_at, durable);
        let t2 = db_now(&pool).await;
        let replayed = committed_resume(&pool, &cfg(), &reloaded, t2)
            .await
            .unwrap();
        assert_eq!(replayed.company, "company-1");
        assert_eq!(replayed.product, "finance");
        assert_eq!(replayed.workflow, "approve");
        assert_eq!(replayed.run_key, "run-1");
        assert_eq!(replayed.timer_key, "timer-1");
        assert_eq!(replayed.node_id, "wait");
        assert_eq!(replayed.kind, WakeKind::ResumedReplayed);
        assert_eq!(replayed.claim_fence, first.claim_fence);
        assert_eq!(replayed.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(committed_run.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, committed_steps);
        let stale_claim = committed_resume(&pool, &cfg(), &snapshot, t2 + 1_000)
            .await
            .unwrap();
        assert_eq!(
            stale_claim.kind,
            WakeKind::Deferred {
                reason: DeferredReason::CursorMismatch,
            }
        );
        assert_eq!(stale_claim.claim_fence, 1);
        assert_eq!(stale_claim.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(committed_run.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, committed_steps);
        assert_eq!(
            code_of(attempt_downstream(&pool, &scope, "out-wait-changed").await),
            (FailureKind::Conflict, "GRAPH_RUN_STEP_CONFLICT")
        );
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(committed_run.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, committed_steps);
        let swept = committed_wake(&pool, &cfg(), db_now(&pool).await + 2_000)
            .await
            .unwrap();
        assert!(swept.is_empty(), "{swept:?}");
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(committed_run));
        assert_eq!(step_rows(&pool, "run-1").await, committed_steps);
    })
    .await;
}

#[tokio::test]
async fn timer_resume_cannot_bypass_edge_validation() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let reports = committed_wake(&pool, &cfg(), db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, WakeKind::Resumed);
        assert_eq!(reports[0].lease_fence, Some(fence + 1));
        let fired_row = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(fired_row.0, "fired");
        let leased_run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(leased_run.0, "running");
        assert_eq!(leased_run.1.as_deref(), Some("wait"));
        assert_eq!(leased_run.3, fence + 1);
        let steps_before = step_rows(&pool, "run-1").await;
        assert_eq!(steps_before.len(), 1);
        assert_eq!(steps_before[0].1, "k-s");
        assert_eq!(steps_before[0].2, "s");
        assert_eq!(steps_before[0].3.as_deref(), Some("wait"));
        assert_eq!(steps_before[0].4, "completed");
        let result = {
            let now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let revision = store
                .load(&mut *tx, &scope)
                .await
                .unwrap()
                .unwrap()
                .checkpoint
                .revision();
            let result = store
                .complete_step(
                    &mut *tx,
                    RunCompleteStepArgs {
                        scope: &scope,
                        owner_token: WAKE_OWNER,
                        expected_revision: revision,
                        node_id: "wait",
                        step_key: "k-wait-bad-edge",
                        output: "out-wait-bad-edge",
                        next_node: Some("s"),
                        now,
                    },
                )
                .await;
            match result {
                Ok(run) => {
                    tx.commit().await.unwrap();
                    Ok(run)
                }
                Err(error) => {
                    tx.rollback().await.unwrap();
                    Err(error)
                }
            }
        };
        assert_eq!(
            code_of(result),
            (FailureKind::InvalidInput, "GRAPH_RUN_INVALID")
        );
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, Some(fired_row));
        assert_eq!(run_row(&pool, "run-1").await, Some(leased_run));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        let stepped = complete_downstream(&pool, &scope).await;
        assert_eq!(stepped.cursor_node.as_deref(), Some("e"));
        let steps_after = step_rows(&pool, "run-1").await;
        assert_eq!(steps_after.len(), 2);
        assert_eq!(steps_after[1].1, "k-wait");
        assert_eq!(steps_after[1].2, "wait");
        assert_eq!(steps_after[1].3.as_deref(), Some("e"));
        assert_eq!(steps_after[1].4, "completed");
    })
    .await;
}

#[tokio::test]
async fn wake_same_identity_is_isolated_per_tenant() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (_, fence1) = start_at_wait(&pool, "run-1").await;
        let (_, fence2) = start_at_wait_in(&pool, "company-2", "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        schedule_in(&pool, "company-2", "run-1", "timer-1", t0 - 1_000, t0).await;
        let before = db_now(&pool).await;
        let reports = committed_wake(&pool, &cfg(), db_now(&pool).await)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(reports.len(), 2);
        let report1 = reports
            .iter()
            .find(|report| report.company == "company-1")
            .unwrap();
        let report2 = reports
            .iter()
            .find(|report| report.company == "company-2")
            .unwrap();
        assert_eq!(report1.product, "finance");
        assert_eq!(report1.workflow, "approve");
        assert_eq!(report1.run_key, "run-1");
        assert_eq!(report1.timer_key, "timer-1");
        assert_eq!(report1.kind, WakeKind::Resumed);
        assert_eq!(report1.claim_fence, 1);
        assert_eq!(report1.lease_fence, Some(fence1 + 1));
        assert_eq!(report2.product, "finance");
        assert_eq!(report2.workflow, "approve");
        assert_eq!(report2.run_key, "run-1");
        assert_eq!(report2.timer_key, "timer-1");
        assert_eq!(report2.kind, WakeKind::Resumed);
        assert_eq!(report2.claim_fence, 1);
        assert_eq!(report2.lease_fence, Some(fence2 + 1));
        let fired1 = timer_row_in(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(fired1.0, "fired");
        assert_eq!(fired1.1, t0 - 1_000);
        assert_eq!(fired1.2.as_deref(), Some(WORKER));
        assert_eq!(fired1.3, None);
        assert_eq!(fired1.4, 1);
        assert_eq!(fired1.5, 1);
        assert_eq!(fired1.6, 3);
        assert_bracket(fired1.7, before, after);
        assert_eq!(fired1.8, None);
        let fired2 = timer_row_in(&pool, "company-2", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(fired2.0, "fired");
        assert_eq!(fired2.1, t0 - 1_000);
        assert_eq!(fired2.2.as_deref(), Some(WORKER));
        assert_eq!(fired2.3, None);
        assert_eq!(fired2.4, 1);
        assert_eq!(fired2.5, 1);
        assert_eq!(fired2.6, 3);
        assert_bracket(fired2.7, before, after);
        assert_eq!(fired2.8, None);
        let run1 = run_row_in(&pool, "company-1", "run-1").await.unwrap();
        assert_eq!(run1.0, "running");
        assert_eq!(run1.1.as_deref(), Some("wait"));
        assert_eq!(run1.3, fence1 + 1);
        assert_bracket(run1.4, before + LEASE_SPAN, after + LEASE_SPAN);
        assert!(run1.5);
        let run2 = run_row_in(&pool, "company-2", "run-1").await.unwrap();
        assert_eq!(run2.0, "running");
        assert_eq!(run2.1.as_deref(), Some("wait"));
        assert_eq!(run2.3, fence2 + 1);
        assert_bracket(run2.4, before + LEASE_SPAN, after + LEASE_SPAN);
        assert!(run2.5);
        let steps1 = step_rows_in(&pool, "company-1", "run-1").await;
        assert_eq!(steps1.len(), 1);
        assert_eq!(steps1[0].1, "k-s");
        assert_eq!(steps1[0].2, "s");
        assert_eq!(steps1[0].4, "completed");
        let steps2 = step_rows_in(&pool, "company-2", "run-1").await;
        assert_eq!(steps2.len(), 1);
        assert_eq!(steps2[0].1, "k-s");
        assert_eq!(steps2[0].2, "s");
        assert_eq!(steps2[0].4, "completed");
        let fired_timer = load_timer(&pool, "run-1", "timer-1").await;
        assert_eq!(fired_timer.status, "fired");
        assert_eq!(fired_timer.claim_fence, 1);
        assert_eq!(fired_timer.version, 3);
        let timer1 = timer_row_in(&pool, "company-1", "run-1", "timer-1").await;
        let timer2 = timer_row_in(&pool, "company-2", "run-1", "timer-1").await;
        let held1 = run_row_in(&pool, "company-1", "run-1").await;
        let held2 = run_row_in(&pool, "company-2", "run-1").await;
        let mut foreign_tenant = fired_timer.clone();
        foreign_tenant.company = CompanyId::new("company-3").unwrap();
        let missing = committed_resume(&pool, &cfg(), &foreign_tenant, db_now(&pool).await + 1_000)
            .await
            .unwrap();
        assert_eq!(missing.company, "company-3");
        assert_eq!(missing.product, "finance");
        assert_eq!(missing.run_key, "run-1");
        assert_eq!(missing.timer_key, "timer-1");
        assert_eq!(
            missing.kind,
            WakeKind::Cancelled {
                reason: CancelReason::RunMissing,
            }
        );
        assert_eq!(missing.claim_fence, 1);
        assert_eq!(missing.lease_fence, None);
        assert_eq!(
            timer_row_in(&pool, "company-1", "run-1", "timer-1").await,
            timer1
        );
        assert_eq!(
            timer_row_in(&pool, "company-2", "run-1", "timer-1").await,
            timer2
        );
        assert_eq!(run_row_in(&pool, "company-1", "run-1").await, held1);
        assert_eq!(run_row_in(&pool, "company-2", "run-1").await, held2);
        assert_eq!(step_rows_in(&pool, "company-1", "run-1").await, steps1);
        assert_eq!(step_rows_in(&pool, "company-2", "run-1").await, steps2);
        assert_eq!(run_row_in(&pool, "company-3", "run-1").await, None);
        assert_eq!(
            timer_row_in(&pool, "company-3", "run-1", "timer-1").await,
            None
        );
        let mut foreign_product = fired_timer;
        foreign_product.product = "other-product".to_owned();
        let missing =
            committed_resume(&pool, &cfg(), &foreign_product, db_now(&pool).await + 2_000)
                .await
                .unwrap();
        assert_eq!(missing.company, "company-1");
        assert_eq!(missing.product, "other-product");
        assert_eq!(missing.run_key, "run-1");
        assert_eq!(missing.timer_key, "timer-1");
        assert_eq!(
            missing.kind,
            WakeKind::Cancelled {
                reason: CancelReason::RunMissing,
            }
        );
        assert_eq!(missing.claim_fence, 1);
        assert_eq!(missing.lease_fence, None);
        assert_eq!(
            timer_row_in(&pool, "company-1", "run-1", "timer-1").await,
            timer1
        );
        assert_eq!(
            timer_row_in(&pool, "company-2", "run-1", "timer-1").await,
            timer2
        );
        assert_eq!(run_row_in(&pool, "company-1", "run-1").await, held1);
        assert_eq!(run_row_in(&pool, "company-2", "run-1").await, held2);
        assert_eq!(step_rows_in(&pool, "company-1", "run-1").await, steps1);
        assert_eq!(step_rows_in(&pool, "company-2", "run-1").await, steps2);
    })
    .await;
}

#[tokio::test]
async fn wake_denies_stale_source_pin_without_mutating_timer() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        assert_eq!(snapshot.claim_fence, 1);
        assert_eq!(snapshot.version, 2);
        let claimed_row = timer_row(&pool, "run-1", "timer-1").await;
        let steps_before = step_rows(&pool, "run-1").await;
        assert_eq!(steps_before.len(), 1);
        let mut stale_version = snapshot.clone();
        stale_version.version = snapshot.version - 1;
        let denied = committed_resume(&pool, &cfg(), &stale_version, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(denied.kind, WakeKind::Stale);
        assert_eq!(denied.claim_fence, 1);
        assert_eq!(denied.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, claimed_row);
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        let rolled_back = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(rolled_back.0, "paused");
        assert_eq!(rolled_back.1.as_deref(), Some("wait"));
        assert_eq!(rolled_back.3, fence);
        assert_eq!(rolled_back.4, None);
        assert!(!rolled_back.5);
        let mut stale_fence = snapshot.clone();
        stale_fence.claim_fence = snapshot.claim_fence + 1;
        let denied = committed_resume(&pool, &cfg(), &stale_fence, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(denied.kind, WakeKind::Stale);
        assert_eq!(denied.claim_fence, 2);
        assert_eq!(denied.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, claimed_row);
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        let rolled_back = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(rolled_back.0, "paused");
        assert_eq!(rolled_back.1.as_deref(), Some("wait"));
        assert_eq!(rolled_back.3, fence);
        assert_eq!(rolled_back.4, None);
        assert!(!rolled_back.5);
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let resumed = committed_resume(&pool, &cfg(), &snapshot, t1)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(resumed.kind, WakeKind::Resumed);
        assert_eq!(resumed.claim_fence, 1);
        assert_eq!(resumed.lease_fence, Some(fence + 1));
        let fired = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(fired.0, "fired");
        assert_eq!(fired.1, t0 - 1_000);
        assert_eq!(fired.2.as_deref(), Some(WORKER));
        assert_eq!(fired.3, None);
        assert_eq!(fired.4, 1);
        assert_eq!(fired.5, 1);
        assert_eq!(fired.6, 3);
        assert_bracket(fired.7, before, after);
        assert_eq!(fired.8, None);
        let leased_run = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(leased_run.0, "running");
        assert_eq!(leased_run.1.as_deref(), Some("wait"));
        assert_eq!(leased_run.3, fence + 1);
        assert!(leased_run.5);
        let mut fired_snapshot = snapshot.clone();
        fired_snapshot.status = "fired".to_owned();
        fired_snapshot.claim_until = None;
        fired_snapshot.fired_at = fired.7;
        fired_snapshot.version = 3;
        let mut stale_pin = fired_snapshot.clone();
        stale_pin.version = 99;
        let denied = committed_resume(&pool, &cfg(), &stale_pin, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(denied.kind, WakeKind::Stale);
        assert_eq!(denied.claim_fence, 1);
        assert_eq!(denied.lease_fence, None);
        assert_eq!(
            timer_row(&pool, "run-1", "timer-1").await,
            Some(fired.clone())
        );
        assert_eq!(run_row(&pool, "run-1").await, Some(leased_run.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        let mut stale_fence_pin = fired_snapshot.clone();
        stale_fence_pin.claim_fence = 99;
        let denied = committed_resume(&pool, &cfg(), &stale_fence_pin, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(denied.kind, WakeKind::Stale);
        assert_eq!(denied.claim_fence, 99);
        assert_eq!(denied.lease_fence, None);
        assert_eq!(
            timer_row(&pool, "run-1", "timer-1").await,
            Some(fired.clone())
        );
        assert_eq!(run_row(&pool, "run-1").await, Some(leased_run.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        let replayed = committed_resume(&pool, &cfg(), &fired_snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(replayed.kind, WakeKind::ResumedReplayed);
        assert_eq!(replayed.claim_fence, 1);
        assert_eq!(replayed.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, Some(fired));
        assert_eq!(run_row(&pool, "run-1").await, Some(leased_run));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        release_lease(&pool, &scope, WAKE_OWNER).await;
    })
    .await;
}

#[tokio::test]
async fn missing_stored_timer_is_stale_without_acquiring_lease() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (_, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        assert_eq!(snapshot.claim_fence, 1);
        assert_eq!(snapshot.version, 2);
        let claimed_after = db_now(&pool).await;
        let held_until = snapshot.claim_until.unwrap();
        assert!(t0 + LEASE_SPAN <= held_until && held_until <= claimed_after + LEASE_SPAN);
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some("wait"));
        assert_eq!(paused.3, fence);
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        let steps_before = step_rows(&pool, "run-1").await;
        let held_row = Some((
            "claimed".to_owned(),
            t0 - 1_000,
            Some(WORKER.to_owned()),
            Some(held_until),
            1,
            1,
            2,
            None,
            None,
        ));
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, held_row);
        let mut absent = snapshot.clone();
        absent.timer_key = "timer-absent".to_owned();
        assert_eq!(timer_row(&pool, "run-1", "timer-absent").await, None);
        let stale = committed_resume(&pool, &cfg(), &absent, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(stale.company, "company-1");
        assert_eq!(stale.product, "finance");
        assert_eq!(stale.workflow, "approve");
        assert_eq!(stale.run_key, "run-1");
        assert_eq!(stale.timer_key, "timer-absent");
        assert_eq!(stale.node_id, "wait");
        assert_eq!(stale.kind, WakeKind::Stale);
        assert_eq!(stale.claim_fence, 1);
        assert_eq!(stale.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-absent").await, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, held_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(paused.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        let swept = committed_wake(&pool, &cfg(), db_now(&pool).await)
            .await
            .unwrap();
        assert!(swept.is_empty(), "{swept:?}");
        assert_eq!(run_row(&pool, "run-1").await, Some(paused));
        let before = db_now(&pool).await;
        let resumed = committed_resume(&pool, &cfg(), &snapshot, before)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(resumed.kind, WakeKind::Resumed);
        assert_eq!(resumed.claim_fence, 1);
        assert_eq!(resumed.lease_fence, Some(fence + 1));
        let fired = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(fired.0, "fired");
        assert_eq!(fired.1, t0 - 1_000);
        assert_eq!(fired.2.as_deref(), Some(WORKER));
        assert_eq!(fired.3, None);
        assert_eq!(fired.4, 1);
        assert_eq!(fired.5, 1);
        assert_eq!(fired.6, 3);
        assert_bracket(fired.7, before, after);
        assert_eq!(fired.8, None);
        let leased = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(leased.0, "running");
        assert_eq!(leased.1.as_deref(), Some("wait"));
        assert_eq!(leased.3, fence + 1);
        assert_bracket(leased.4, before + LEASE_SPAN, after + LEASE_SPAN);
        assert!(leased.5);
    })
    .await;
}

#[tokio::test]
async fn absent_fired_snapshot_is_stale_without_acquiring_lease() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, fence) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        assert_eq!(snapshot.claim_fence, 1);
        assert_eq!(snapshot.version, 2);
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let first = committed_resume(&pool, &cfg(), &snapshot, t1)
            .await
            .unwrap();
        let after = db_now(&pool).await;
        assert_eq!(first.kind, WakeKind::Resumed);
        assert_eq!(first.claim_fence, 1);
        assert_eq!(first.lease_fence, Some(fence + 1));
        let durable = timer_row(&pool, "run-1", "timer-1").await.unwrap().7;
        assert_bracket(durable, before, after);
        let fired_row = timer_row(&pool, "run-1", "timer-1").await;
        assert_eq!(
            fired_row,
            Some((
                "fired".to_owned(),
                t0 - 1_000,
                Some(WORKER.to_owned()),
                None,
                1,
                1,
                3,
                durable,
                None,
            ))
        );
        release_lease(&pool, &scope, WAKE_OWNER).await;
        let paused = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some("wait"));
        assert_eq!(paused.3, fence + 1);
        assert_eq!(paused.4, None);
        assert!(!paused.5);
        let steps_before = step_rows(&pool, "run-1").await;
        let mut fired = snapshot.clone();
        fired.status = "fired".to_owned();
        fired.claim_until = None;
        fired.fired_at = durable;
        fired.version = 3;
        let mut absent = fired.clone();
        absent.timer_key = "timer-absent".to_owned();
        assert_eq!(absent.status, "fired");
        assert_eq!(absent.claim_token.as_deref(), Some(WORKER));
        assert_eq!(absent.claim_fence, 1);
        assert_eq!(absent.version, 3);
        assert_eq!(absent.fired_at, durable);
        assert_eq!(timer_row(&pool, "run-1", "timer-absent").await, None);
        let t2 = db_now(&pool).await;
        let stale = committed_resume(&pool, &cfg(), &absent, t2).await.unwrap();
        assert_eq!(stale.company, "company-1");
        assert_eq!(stale.product, "finance");
        assert_eq!(stale.workflow, "approve");
        assert_eq!(stale.run_key, "run-1");
        assert_eq!(stale.timer_key, "timer-absent");
        assert_eq!(stale.node_id, "wait");
        assert_eq!(stale.kind, WakeKind::Stale);
        assert_eq!(stale.claim_fence, 1);
        assert_eq!(stale.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-absent").await, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(paused.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        let replayed = committed_resume(&pool, &cfg(), &fired, t2).await.unwrap();
        assert_eq!(replayed.kind, WakeKind::ResumedReplayed);
        assert_eq!(replayed.claim_fence, 1);
        assert_eq!(replayed.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(timer_row(&pool, "run-1", "timer-absent").await, None);
        assert_eq!(run_row(&pool, "run-1").await, Some(paused.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        let swept = committed_wake(&pool, &cfg(), db_now(&pool).await)
            .await
            .unwrap();
        assert!(swept.is_empty(), "{swept:?}");
        assert_eq!(timer_row(&pool, "run-1", "timer-absent").await, None);
        assert_eq!(timer_row(&pool, "run-1", "timer-1").await, fired_row);
        assert_eq!(run_row(&pool, "run-1").await, Some(paused));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
    })
    .await;
}

#[tokio::test]
async fn cancelled_and_superseded_stale_timers_cannot_resume_or_advance() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope1, fence1) = start_at_wait(&pool, "run-1").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        assert_eq!(snapshot.claim_fence, 1);
        assert_eq!(snapshot.version, 2);
        let run_before = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run_before.0, "paused");
        assert_eq!(run_before.1.as_deref(), Some("wait"));
        assert_eq!(run_before.3, fence1);
        assert_eq!(run_before.4, None);
        assert!(!run_before.5);
        let steps_before = step_rows(&pool, "run-1").await;
        assert_eq!(steps_before.len(), 1);
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let count = committed_cancel_run(&pool, "run-1", t1).await.unwrap();
        let after = db_now(&pool).await;
        assert_eq!(count, 1);
        let cancelled_row = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(cancelled_row.0, "cancelled");
        assert_eq!(cancelled_row.1, t0 - 1_000);
        assert_eq!(cancelled_row.2.as_deref(), Some(WORKER));
        assert_eq!(cancelled_row.3, None);
        assert_eq!(cancelled_row.4, 1);
        assert_eq!(cancelled_row.5, 1);
        assert_eq!(cancelled_row.6, 3);
        assert_eq!(cancelled_row.7, None);
        assert_bracket(cancelled_row.8, before, after);
        let denied = committed_resume(&pool, &cfg(), &snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(denied.run_key, "run-1");
        assert_eq!(denied.timer_key, "timer-1");
        assert_eq!(denied.node_id, "wait");
        assert_eq!(
            denied.kind,
            WakeKind::Cancelled {
                reason: CancelReason::TimerCancelled,
            }
        );
        assert_eq!(denied.claim_fence, 1);
        assert_eq!(denied.lease_fence, None);
        assert_eq!(
            timer_row(&pool, "run-1", "timer-1").await,
            Some(cancelled_row.clone())
        );
        assert_eq!(run_row(&pool, "run-1").await, Some(run_before.clone()));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        assert_eq!(
            code_of(attempt_downstream(&pool, &scope1, "out-wait").await),
            (FailureKind::Conflict, "GRAPH_RUN_LEASE_STALE")
        );
        assert_eq!(
            timer_row(&pool, "run-1", "timer-1").await,
            Some(cancelled_row)
        );
        assert_eq!(run_row(&pool, "run-1").await, Some(run_before));
        assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        let swept = committed_wake(&pool, &cfg(), db_now(&pool).await)
            .await
            .unwrap();
        assert!(swept.is_empty(), "{swept:?}");
        let (scope2, fence2) = start_at_wait(&pool, "run-2").await;
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-2", "timer-1", t0 - 1_000, t0).await;
        let claimed_a = claim(&pool, WORKER, t0, t0 + 60_000).await;
        assert_eq!(claimed_a.len(), 1);
        let snap_a = claimed_a[0].clone();
        assert_eq!(snap_a.claim_fence, 1);
        assert_eq!(snap_a.version, 2);
        expire_claim(&pool, "run-2", "timer-1").await;
        let takeover_now = db_now(&pool).await;
        let claimed_b = claim(&pool, "worker-wake-b", takeover_now, takeover_now + 60_000).await;
        assert_eq!(claimed_b.len(), 1);
        let snap_b = claimed_b[0].clone();
        assert_eq!(snap_b.claim_token.as_deref(), Some("worker-wake-b"));
        assert_eq!(snap_b.claim_fence, 2);
        assert_eq!(snap_b.version, 4);
        let timer_before = timer_row(&pool, "run-2", "timer-1").await;
        let run_before = run_row(&pool, "run-2").await;
        let steps_before = step_rows(&pool, "run-2").await;
        let stale = committed_resume(&pool, &cfg(), &snap_a, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(stale.kind, WakeKind::Stale);
        assert_eq!(stale.claim_fence, 1);
        assert_eq!(stale.lease_fence, None);
        assert_eq!(timer_row(&pool, "run-2", "timer-1").await, timer_before);
        assert_eq!(run_row(&pool, "run-2").await, run_before);
        assert_eq!(step_rows(&pool, "run-2").await, steps_before);
        assert_eq!(
            code_of(attempt_downstream(&pool, &scope2, "out-wait").await),
            (FailureKind::Conflict, "GRAPH_RUN_LEASE_STALE")
        );
        assert_eq!(timer_row(&pool, "run-2", "timer-1").await, timer_before);
        assert_eq!(run_row(&pool, "run-2").await, run_before);
        assert_eq!(step_rows(&pool, "run-2").await, steps_before);
        let mut cfg_b = cfg();
        cfg_b.worker_id = "worker-wake-b".to_owned();
        let resumed = committed_resume(&pool, &cfg_b, &snap_b, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(resumed.kind, WakeKind::Resumed);
        assert_eq!(resumed.claim_fence, 2);
        assert_eq!(resumed.lease_fence, Some(fence2 + 1));
        let stepped = complete_downstream(&pool, &scope2).await;
        assert_eq!(stepped.cursor_node.as_deref(), Some("e"));
        let steps_after = step_rows(&pool, "run-2").await;
        assert_eq!(steps_after.len(), 2);
        assert_eq!(steps_after[1].1, "k-wait");
        assert_eq!(steps_after[1].2, "wait");
        assert_eq!(steps_after[1].3.as_deref(), Some("e"));
        assert_eq!(steps_after[1].4, "completed");
    })
    .await;
}

#[tokio::test]
async fn late_wake_after_cancel_run_cannot_resurrect_or_duplicate() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (_, fence) = start_at_wait(&pool, "run-1").await;
        let run_before = run_row(&pool, "run-1").await.unwrap();
        assert_eq!(run_before.0, "paused");
        assert_eq!(run_before.1.as_deref(), Some("wait"));
        assert_eq!(run_before.3, fence);
        assert_eq!(run_before.4, None);
        assert!(!run_before.5);
        let steps_before = step_rows(&pool, "run-1").await;
        assert_eq!(steps_before.len(), 1);
        let t0 = db_now(&pool).await;
        schedule(&pool, "run-1", "timer-1", t0 - 1_000, t0).await;
        let claimed = claim(&pool, WORKER, t0, t0 + LEASE_SPAN).await;
        assert_eq!(claimed.len(), 1);
        let snapshot = claimed[0].clone();
        assert_eq!(snapshot.timer_key, "timer-1");
        assert_eq!(snapshot.claim_fence, 1);
        assert_eq!(snapshot.version, 2);
        schedule(&pool, "run-1", "timer-2", t0 - 500, t0).await;
        let t1 = db_now(&pool).await;
        let before = db_now(&pool).await;
        let count = committed_cancel_run(&pool, "run-1", t1).await.unwrap();
        let after = db_now(&pool).await;
        assert_eq!(count, 2);
        let cancelled1 = timer_row(&pool, "run-1", "timer-1").await.unwrap();
        assert_eq!(cancelled1.0, "cancelled");
        assert_eq!(cancelled1.1, t0 - 1_000);
        assert_eq!(cancelled1.2.as_deref(), Some(WORKER));
        assert_eq!(cancelled1.3, None);
        assert_eq!(cancelled1.4, 1);
        assert_eq!(cancelled1.5, 1);
        assert_eq!(cancelled1.6, 3);
        assert_eq!(cancelled1.7, None);
        assert_bracket(cancelled1.8, before, after);
        let cancelled2 = timer_row(&pool, "run-1", "timer-2").await.unwrap();
        assert_eq!(cancelled2.0, "cancelled");
        assert_eq!(cancelled2.1, t0 - 500);
        assert_eq!(cancelled2.2, None);
        assert_eq!(cancelled2.3, None);
        assert_eq!(cancelled2.4, 0);
        assert_eq!(cancelled2.5, 0);
        assert_eq!(cancelled2.6, 2);
        assert_eq!(cancelled2.7, None);
        assert_eq!(cancelled2.8, cancelled1.8);
        for _ in 0..2 {
            let late = committed_resume(&pool, &cfg(), &snapshot, db_now(&pool).await)
                .await
                .unwrap();
            assert_eq!(late.run_key, "run-1");
            assert_eq!(late.timer_key, "timer-1");
            assert_eq!(late.node_id, "wait");
            assert_eq!(
                late.kind,
                WakeKind::Cancelled {
                    reason: CancelReason::TimerCancelled,
                }
            );
            assert_eq!(late.claim_fence, 1);
            assert_eq!(late.lease_fence, None);
            assert_eq!(timer_row(&pool, "run-1", "timer-1").await.unwrap(), cancelled1);
            assert_eq!(timer_row(&pool, "run-1", "timer-2").await.unwrap(), cancelled2);
            assert_eq!(run_row(&pool, "run-1").await, Some(run_before.clone()));
            assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        }
        let cancelled_snapshot = load_timer(&pool, "run-1", "timer-1").await;
        assert_eq!(cancelled_snapshot.status, "cancelled");
        assert_eq!(cancelled_snapshot.version, 3);
        let late = committed_resume(&pool, &cfg(), &cancelled_snapshot, db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(
            late.kind,
            WakeKind::Cancelled {
                reason: CancelReason::TimerCancelled,
            }
        );
        assert_eq!(late.claim_fence, 1);
        assert_eq!(late.lease_fence, None);
        let pending_snapshot = load_timer(&pool, "run-1", "timer-2").await;
        assert_eq!(pending_snapshot.status, "cancelled");
        assert_eq!(pending_snapshot.version, 2);
        assert_eq!(pending_snapshot.claim_fence, 0);
        let late_pending =
            committed_resume(&pool, &cfg(), &pending_snapshot, db_now(&pool).await)
                .await
                .unwrap();
        assert_eq!(late_pending.timer_key, "timer-2");
        assert_eq!(
            late_pending.kind,
            WakeKind::Cancelled {
                reason: CancelReason::TimerCancelled,
            }
        );
        assert_eq!(late_pending.claim_fence, 0);
        assert_eq!(late_pending.lease_fence, None);
        for _ in 0..2 {
            let swept = committed_wake(&pool, &cfg(), db_now(&pool).await)
                .await
                .unwrap();
            assert!(swept.is_empty(), "{swept:?}");
            assert_eq!(timer_row(&pool, "run-1", "timer-1").await.unwrap(), cancelled1);
            assert_eq!(timer_row(&pool, "run-1", "timer-2").await.unwrap(), cancelled2);
            assert_eq!(run_row(&pool, "run-1").await, Some(run_before.clone()));
            assert_eq!(step_rows(&pool, "run-1").await, steps_before);
        }
    })
    .await;
}

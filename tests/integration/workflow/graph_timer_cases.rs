use super::{
    DatabasePool, FailureKind, business, fixture, insert_pending_run, insert_valid_graph_revision,
    migrate,
};
use erpx_platform_shared_server::public::CompanyId;
use erpx_workflow_server::public::graph_timer::{
    GraphTimerCancel, GraphTimerComplete, GraphTimerSchedule, GraphTimerScope, PgGraphTimerStore,
};

use erpx_workflow_server::public::graph_timer::{ReleaseArgs, ScheduleArgs, TimerCompleteArgs};
use serde_json::{Value, json};
use sqlx::Connection;

fn timer_scope(company_id: &str, run_key: &str) -> GraphTimerScope {
    GraphTimerScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

async fn seed_timer_revision(pool: &DatabasePool, company_id: &str) {
    insert_valid_graph_revision(pool, company_id, "finance", "approve", 1)
        .await
        .unwrap();
}

async fn seed_timer_run(pool: &DatabasePool, company_id: &str, run_key: &str) {
    insert_pending_run(pool, company_id, "finance", "approve", run_key, 1)
        .await
        .unwrap();
}

#[derive(Clone, Debug, PartialEq)]
struct GraphTimerRow {
    node_id: String,
    due_at: i64,
    payload: Value,
    status: String,
    claim_token: Option<String>,
    claim_fence: i64,
    claim_until: Option<i64>,
    claim_count: i64,
    version: i64,
    created_at: i64,
    updated_at: i64,
    fired_at: Option<i64>,
    cancelled_at: Option<i64>,
}

async fn graph_timer_row(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    timer_key: &str,
) -> Option<GraphTimerRow> {
    let row = sqlx::query_as::<_, (
        String,
        i64,
        Value,
        String,
        Option<String>,
        i64,
        Option<i64>,
        i64,
        i64,
        i64,
        i64,
        Option<i64>,
        Option<i64>,
    )>(
        "SELECT node_id,due_at,payload,status,claim_token,claim_fence,claim_until,claim_count,version,created_at,updated_at,fired_at,cancelled_at \
         FROM workflow_graph_timers \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 AND timer_key=$3",
    )
    .bind(company_id)
    .bind(run_key)
    .bind(timer_key)
    .fetch_optional(pool.raw())
    .await
    .unwrap();
    row.map(|value| GraphTimerRow {
        node_id: value.0,
        due_at: value.1,
        payload: value.2,
        status: value.3,
        claim_token: value.4,
        claim_fence: value.5,
        claim_until: value.6,
        claim_count: value.7,
        version: value.8,
        created_at: value.9,
        updated_at: value.10,
        fired_at: value.11,
        cancelled_at: value.12,
    })
}

async fn graph_timer_count(pool: &DatabasePool, company_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM workflow_graph_timers WHERE company_id=$1")
        .bind(company_id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

const LEASE_MS: i64 = 3_600_000;

async fn db_now(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

fn in_range(value: i64, lo: i64, hi: i64) {
    assert!(
        lo <= value && value <= hi,
        "{value} not in trusted range {lo}..={hi}"
    );
}

async fn expire_claim(pool: &DatabasePool, company_id: &str, run_key: &str, timer_key: &str) {
    sqlx::query(
        "UPDATE workflow_graph_timers SET claim_until=(extract(epoch FROM clock_timestamp()) * 1000)::bigint - 1000,version=version+1,updated_at=(extract(epoch FROM clock_timestamp()) * 1000)::bigint \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 AND timer_key=$3",
    )
    .bind(company_id)
    .bind(run_key)
    .bind(timer_key)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn set_due(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    timer_key: &str,
    due_at: i64,
) {
    sqlx::query(
        "UPDATE workflow_graph_timers SET due_at=$4,version=version+1,updated_at=(extract(epoch FROM clock_timestamp()) * 1000)::bigint \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 AND timer_key=$3",
    )
    .bind(company_id)
    .bind(run_key)
    .bind(timer_key)
    .bind(due_at)
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn graph_timer_schedule_loads_pending_timer() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let created_before = db_now(&pool).await;
        let due_at = created_before + LEASE_MS;
        let (timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        node_id: "wait",
                        due_at,
                        payload: &json!({"wake": true}),
                        now: created_before,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let created_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerSchedule::Scheduled);
        assert_eq!(timer.company, CompanyId::new("company-1").unwrap());
        assert_eq!(timer.product, "finance");
        assert_eq!(timer.workflow, "approve");
        assert_eq!(timer.run_key, "run-1");
        assert_eq!(timer.timer_key, "timer-1");
        assert_eq!(timer.node_id, "wait");
        assert_eq!(timer.due_at, due_at);
        assert_eq!(timer.payload, json!({"wake": true}));
        assert_eq!(timer.status, "pending");
        assert_eq!(timer.claim_token, None);
        assert_eq!(timer.claim_fence, 0);
        assert_eq!(timer.claim_until, None);
        assert_eq!(timer.claim_count, 0);
        assert_eq!(timer.version, 1);
        in_range(timer.created_at, created_before, created_after);
        in_range(timer.updated_at, created_before, created_after);
        assert_eq!(timer.fired_at, None);
        assert_eq!(timer.cancelled_at, None);
        let row = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(row.node_id, "wait");
        assert_eq!(row.due_at, due_at);
        assert_eq!(row.payload, json!({"wake": true}));
        assert_eq!(row.status, "pending");
        assert_eq!(row.claim_token, None);
        assert_eq!(row.claim_fence, 0);
        assert_eq!(row.claim_until, None);
        assert_eq!(row.claim_count, 0);
        assert_eq!(row.version, 1);
        in_range(row.created_at, created_before, created_after);
        in_range(row.updated_at, created_before, created_after);
        assert_eq!(row.fired_at, None);
        assert_eq!(row.cancelled_at, None);
        let second_now = db_now(&pool).await;
        let second_due = second_now + LEASE_MS / 2;
        let (second, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-2",
                        node_id: "escalate",
                        due_at: second_due,
                        payload: &json!({"level": 1}),
                        now: second_now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerSchedule::Scheduled);
        assert_eq!(second.timer_key, "timer-2");
        assert_eq!(second.due_at, second_due);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            assert_eq!(
                store.load(&mut tx, &scope, "timer-1").await.unwrap(),
                Some(timer.clone())
            );
            assert_eq!(
                store.load(&mut tx, &scope, "timer-ghost").await.unwrap(),
                None
            );
            assert_eq!(
                store.list_for_run(&mut tx, &scope).await.unwrap(),
                vec![second.clone(), timer.clone()]
            );
            let claim_now = db_now(&pool).await;
            let claimed = store
                .claim_due(&mut tx, "worker-a", claim_now, claim_now + LEASE_MS, 10)
                .await
                .unwrap();
            assert!(claimed.is_empty(), "{claimed:?}");
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_timer_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_missed_wake_claimed_after_restart() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let created_before = db_now(&pool).await;
        let due_at = created_before;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        node_id: "wait",
                        due_at,
                        payload: &json!({"wake": true}),
                        now: created_before,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.status, "pending");
            tx.commit().await.unwrap();
        }
        let created_after = db_now(&pool).await;
        let claim_before = db_now(&pool).await;
        let claim_until = claim_before + LEASE_MS;
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut tx, "worker-restarted", claim_before, claim_until, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let claim_after = db_now(&pool).await;
        assert_eq!(claimed.len(), 1);
        let timer = &claimed[0];
        assert_eq!(timer.timer_key, "timer-1");
        assert_eq!(timer.node_id, "wait");
        assert_eq!(timer.due_at, due_at);
        assert_eq!(timer.payload, json!({"wake": true}));
        assert_eq!(timer.status, "claimed");
        assert_eq!(timer.claim_token.as_deref(), Some("worker-restarted"));
        assert_eq!(timer.claim_fence, 1);
        in_range(
            timer.claim_until.unwrap(),
            claim_before + LEASE_MS,
            claim_after + LEASE_MS,
        );
        assert_eq!(timer.claim_count, 1);
        assert_eq!(timer.version, 2);
        in_range(timer.created_at, created_before, created_after);
        in_range(timer.updated_at, claim_before, claim_after);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let held_now = db_now(&pool).await;
            let timers = store
                .claim_due(&mut tx, "worker-b", held_now, held_now + LEASE_MS, 10)
                .await
                .unwrap();
            assert!(timers.is_empty(), "{timers:?}");
            tx.rollback().await.unwrap();
        }
        expire_claim(&pool, "company-1", "run-1", "timer-1").await;
        let reclaim_before = db_now(&pool).await;
        let reclaim_until = reclaim_before + LEASE_MS;
        let reclaimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut tx, "worker-b", reclaim_before, reclaim_until, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let reclaim_after = db_now(&pool).await;
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].timer_key, "timer-1");
        assert_eq!(reclaimed[0].status, "claimed");
        assert_eq!(reclaimed[0].claim_token.as_deref(), Some("worker-b"));
        assert_eq!(reclaimed[0].claim_fence, 2);
        in_range(
            reclaimed[0].claim_until.unwrap(),
            reclaim_before + LEASE_MS,
            reclaim_after + LEASE_MS,
        );
        assert_eq!(reclaimed[0].claim_count, 2);
        assert_eq!(reclaimed[0].version, 4);
        in_range(reclaimed[0].updated_at, reclaim_before, reclaim_after);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let stale_now = db_now(&pool).await;
            let error = business(
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-restarted",
                            claim_fence: 1,
                            expected_version: 2,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        let fired_before = db_now(&pool).await;
        let (fired_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-b",
                        claim_fence: 2,
                        expected_version: 4,
                        now: fired_before,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let fired_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerComplete::Fired);
        assert_eq!(fired_timer.status, "fired");
        assert_eq!(fired_timer.claim_token.as_deref(), Some("worker-b"));
        assert_eq!(fired_timer.claim_fence, 2);
        assert_eq!(fired_timer.claim_until, None);
        assert_eq!(fired_timer.claim_count, 2);
        assert_eq!(fired_timer.version, 5);
        in_range(fired_timer.fired_at.unwrap(), fired_before, fired_after);
        in_range(fired_timer.updated_at, fired_before, fired_after);
        let row = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(row.node_id, "wait");
        assert_eq!(row.due_at, due_at);
        assert_eq!(row.payload, json!({"wake": true}));
        assert_eq!(row.status, "fired");
        assert_eq!(row.claim_token.as_deref(), Some("worker-b"));
        assert_eq!(row.claim_fence, 2);
        assert_eq!(row.claim_until, None);
        assert_eq!(row.claim_count, 2);
        assert_eq!(row.version, 5);
        in_range(row.created_at, created_before, created_after);
        in_range(row.updated_at, fired_before, fired_after);
        in_range(row.fired_at.unwrap(), fired_before, fired_after);
        assert_eq!(row.cancelled_at, None);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_claim_release_complete_and_stale_fencing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let start_now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        node_id: "wait",
                        due_at: start_now,
                        payload: &json!({"wake": true}),
                        now: start_now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let claim_before = db_now(&pool).await;
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-a",
                    claim_before,
                    claim_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let claim_after = db_now(&pool).await;
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].claim_fence, 1);
        assert_eq!(claimed[0].claim_count, 1);
        assert_eq!(claimed[0].version, 2);
        in_range(
            claimed[0].claim_until.unwrap(),
            claim_before + LEASE_MS,
            claim_after + LEASE_MS,
        );
        for (token, fence, version) in [("worker-b", 1, 2), ("worker-a", 2, 2), ("worker-a", 1, 1)]
        {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: token,
                            claim_fence: fence,
                            expected_version: version,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        let release_before = db_now(&pool).await;
        let release_due = release_before + LEASE_MS / 60;
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timer = store
                .release(
                    &mut tx,
                    ReleaseArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-a",
                        claim_fence: 1,
                        expected_version: 2,
                        now: release_before,
                        new_due_at: Some(release_due),
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timer
        };
        let release_after = db_now(&pool).await;
        assert_eq!(released.status, "pending");
        assert_eq!(released.claim_token, None);
        assert_eq!(released.claim_until, None);
        assert_eq!(released.claim_fence, 1);
        assert_eq!(released.claim_count, 1);
        assert_eq!(released.due_at, release_due);
        assert_eq!(released.version, 3);
        in_range(released.updated_at, release_before, release_after);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let early_now = db_now(&pool).await;
            assert!(
                store
                    .claim_due(&mut tx, "worker-a", early_now, early_now + LEASE_MS, 10)
                    .await
                    .unwrap()
                    .is_empty()
            );
            tx.rollback().await.unwrap();
        }
        set_due(&pool, "company-1", "run-1", "timer-1", db_now(&pool).await).await;
        let reclaim_before = db_now(&pool).await;
        let reclaimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-a",
                    reclaim_before,
                    reclaim_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let reclaim_after = db_now(&pool).await;
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].claim_fence, 2);
        assert_eq!(reclaimed[0].claim_count, 2);
        assert_eq!(reclaimed[0].version, 5);
        in_range(
            reclaimed[0].claim_until.unwrap(),
            reclaim_before + LEASE_MS,
            reclaim_after + LEASE_MS,
        );
        expire_claim(&pool, "company-1", "run-1", "timer-1").await;
        {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 2,
                            expected_version: 5,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            tx.rollback().await.unwrap();
        }
        let renew_before = db_now(&pool).await;
        let renewed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-a",
                    renew_before,
                    renew_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let renew_after = db_now(&pool).await;
        assert_eq!(renewed.len(), 1);
        assert_eq!(renewed[0].claim_fence, 3);
        assert_eq!(renewed[0].claim_count, 3);
        assert_eq!(renewed[0].version, 7);
        in_range(
            renewed[0].claim_until.unwrap(),
            renew_before + LEASE_MS,
            renew_after + LEASE_MS,
        );
        let fired_before = db_now(&pool).await;
        let (fired_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-a",
                        claim_fence: 3,
                        expected_version: 7,
                        now: fired_before,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let fired_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerComplete::Fired);
        assert_eq!(fired_timer.status, "fired");
        assert_eq!(fired_timer.claim_fence, 3);
        assert_eq!(fired_timer.version, 8);
        in_range(fired_timer.fired_at.unwrap(), fired_before, fired_after);
        in_range(fired_timer.updated_at, fired_before, fired_after);
        let replay_now = db_now(&pool).await;
        let (replayed_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-a",
                        claim_fence: 3,
                        expected_version: 7,
                        now: replay_now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerComplete::Replayed);
        assert_eq!(replayed_timer, fired_timer);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let end_now = db_now(&pool).await;
            assert!(
                store
                    .claim_due(&mut tx, "worker-b", end_now, end_now + LEASE_MS, 10)
                    .await
                    .unwrap()
                    .is_empty()
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_timer_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_duplicate_schedule_replays_or_conflicts() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let created_before = db_now(&pool).await;
        let due_at = created_before + LEASE_MS;
        let (timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        node_id: "wait",
                        due_at,
                        payload: &json!({"wake": true}),
                        now: created_before,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let created_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerSchedule::Scheduled);
        let replay_now = db_now(&pool).await;
        let (replayed, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        node_id: "wait",
                        due_at,
                        payload: &json!({"wake": true}),
                        now: replay_now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerSchedule::Replayed);
        assert_eq!(replayed, timer);
        assert_eq!(graph_timer_count(&pool, "company-1").await, 1);
        for (node_id, due_at, payload) in [
            ("wait", due_at, json!({"wake": false})),
            ("wait", due_at + 1, json!({"wake": true})),
            ("other", due_at, json!({"wake": true})),
        ] {
            let conflict_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .schedule(
                        &mut tx,
                        ScheduleArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            node_id,
                            due_at,
                            payload: &payload,
                            now: conflict_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        {
            let invalid_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .schedule(
                        &mut tx,
                        ScheduleArgs {
                            scope: &scope,
                            timer_key: "timer-2",
                            node_id: "wait",
                            due_at: 0,
                            payload: &json!({"wake": true}),
                            now: invalid_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_INVALID");
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_timer_count(&pool, "company-1").await, 1);
        let row = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(row.node_id, "wait");
        assert_eq!(row.due_at, due_at);
        assert_eq!(row.payload, json!({"wake": true}));
        assert_eq!(row.status, "pending");
        assert_eq!(row.claim_token, None);
        assert_eq!(row.claim_fence, 0);
        assert_eq!(row.claim_until, None);
        assert_eq!(row.claim_count, 0);
        assert_eq!(row.version, 1);
        in_range(row.created_at, created_before, created_after);
        in_range(row.updated_at, created_before, created_after);
        assert_eq!(row.fired_at, None);
        assert_eq!(row.cancelled_at, None);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_isolation_between_scopes() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        seed_timer_run(&pool, "company-1", "run-2").await;
        seed_timer_revision(&pool, "company-2").await;
        seed_timer_run(&pool, "company-2", "run-1").await;
        let scope_a = timer_scope("company-1", "run-1");
        let scope_b = timer_scope("company-1", "run-2");
        let scope_c = timer_scope("company-2", "run-1");
        for (scope, payload) in [
            (&scope_a, json!({"scope": "a1"})),
            (&scope_b, json!({"scope": "a2"})),
            (&scope_c, json!({"scope": "b1"})),
        ] {
            let now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope,
                        timer_key: "timer-1",
                        node_id: "wait",
                        due_at: now,
                        payload: &payload,
                        now,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.payload, payload);
            tx.commit().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let loaded_a = store
                .load(&mut tx, &scope_a, "timer-1")
                .await
                .unwrap()
                .unwrap();
            let loaded_b = store
                .load(&mut tx, &scope_b, "timer-1")
                .await
                .unwrap()
                .unwrap();
            let loaded_c = store
                .load(&mut tx, &scope_c, "timer-1")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(loaded_a.payload, json!({"scope": "a1"}));
            assert_eq!(loaded_a.run_key, "run-1");
            assert_eq!(loaded_b.payload, json!({"scope": "a2"}));
            assert_eq!(loaded_b.run_key, "run-2");
            assert_eq!(loaded_c.company, CompanyId::new("company-2").unwrap());
            assert_eq!(loaded_c.payload, json!({"scope": "b1"}));
            assert_eq!(
                store.list_for_run(&mut tx, &scope_a).await.unwrap(),
                vec![loaded_a]
            );
            assert_eq!(
                store.list_for_run(&mut tx, &scope_b).await.unwrap(),
                vec![loaded_b]
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_timer_count(&pool, "company-1").await, 2);
        assert_eq!(graph_timer_count(&pool, "company-2").await, 1);
        let ghost_now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let ghost = timer_scope("company-1", "run-ghost");
            let error = business(
                store
                    .schedule(
                        &mut tx,
                        ScheduleArgs {
                            scope: &ghost,
                            timer_key: "timer-1",
                            node_id: "wait",
                            due_at: ghost_now,
                            payload: &json!({"scope": "a1"}),
                            now: ghost_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_RUN_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
            tx.rollback().await.unwrap();
        }
        let cancel_before = db_now(&pool).await;
        let (cancelled, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut tx, &scope_a, "timer-1", cancel_before)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let cancel_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerCancel::Cancelled);
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(cancelled.version, 2);
        in_range(cancelled.cancelled_at.unwrap(), cancel_before, cancel_after);
        in_range(cancelled.updated_at, cancel_before, cancel_after);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            assert_eq!(
                store
                    .load(&mut tx, &scope_b, "timer-1")
                    .await
                    .unwrap()
                    .unwrap()
                    .status,
                "pending"
            );
            assert_eq!(
                store
                    .load(&mut tx, &scope_c, "timer-1")
                    .await
                    .unwrap()
                    .unwrap()
                    .status,
                "pending"
            );
            tx.rollback().await.unwrap();
        }
        let claim_before = db_now(&pool).await;
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-a",
                    claim_before,
                    claim_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let claim_after = db_now(&pool).await;
        assert_eq!(claimed.len(), 2);
        for timer in &claimed {
            in_range(
                timer.claim_until.unwrap(),
                claim_before + LEASE_MS,
                claim_after + LEASE_MS,
            );
            in_range(timer.updated_at, claim_before, claim_after);
        }
        let mut scopes: Vec<(String, String, String)> = claimed
            .iter()
            .map(|timer| {
                (
                    timer.company.as_str().to_owned(),
                    timer.run_key.clone(),
                    timer.payload.to_string(),
                )
            })
            .collect();
        scopes.sort();
        assert_eq!(
            scopes,
            vec![
                (
                    "company-1".to_owned(),
                    "run-2".to_owned(),
                    json!({"scope": "a2"}).to_string()
                ),
                (
                    "company-2".to_owned(),
                    "run-1".to_owned(),
                    json!({"scope": "b1"}).to_string()
                ),
            ]
        );
        assert!(claimed.iter().all(|timer| timer.status == "claimed"));
        assert!(claimed.iter().all(|timer| timer.claim_fence == 1));
        assert_eq!(graph_timer_count(&pool, "company-1").await, 2);
        assert_eq!(graph_timer_count(&pool, "company-2").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_cancellation_transitions() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        for timer_key in ["timer-1", "timer-2", "timer-3"] {
            let now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key,
                        node_id: "wait",
                        due_at: now,
                        payload: &json!({"wake": true}),
                        now,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.timer_key, timer_key);
            tx.commit().await.unwrap();
        }
        let cancel_before = db_now(&pool).await;
        let (cancelled, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut tx, &scope, "timer-1", cancel_before)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let cancel_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerCancel::Cancelled);
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(cancelled.version, 2);
        in_range(cancelled.cancelled_at.unwrap(), cancel_before, cancel_after);
        in_range(cancelled.updated_at, cancel_before, cancel_after);
        let replay_now = db_now(&pool).await;
        let (replayed, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut tx, &scope, "timer-1", replay_now)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerCancel::Replayed);
        assert_eq!(replayed, cancelled);
        let claim_before = db_now(&pool).await;
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-a",
                    claim_before,
                    claim_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let claim_after = db_now(&pool).await;
        for timer in &claimed {
            in_range(
                timer.claim_until.unwrap(),
                claim_before + LEASE_MS,
                claim_after + LEASE_MS,
            );
            in_range(timer.updated_at, claim_before, claim_after);
        }
        assert_eq!(
            claimed
                .iter()
                .map(|timer| timer.timer_key.as_str())
                .collect::<Vec<_>>(),
            vec!["timer-2", "timer-3"]
        );
        assert!(claimed.iter().all(|timer| timer.claim_fence == 1));
        assert!(claimed.iter().all(|timer| timer.version == 2));
        {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: 2,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CANCELLED");
            tx.rollback().await.unwrap();
        }
        let cancel2_before = db_now(&pool).await;
        let (cancelled_claimed, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut tx, &scope, "timer-2", cancel2_before)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let cancel2_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerCancel::Cancelled);
        assert_eq!(cancelled_claimed.status, "cancelled");
        assert_eq!(cancelled_claimed.claim_token.as_deref(), Some("worker-a"));
        assert_eq!(cancelled_claimed.claim_until, None);
        assert_eq!(cancelled_claimed.version, 3);
        in_range(
            cancelled_claimed.cancelled_at.unwrap(),
            cancel2_before,
            cancel2_after,
        );
        let fired_before = db_now(&pool).await;
        let (fired_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-3",
                        claim_token: "worker-a",
                        claim_fence: 1,
                        expected_version: 2,
                        now: fired_before,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let fired_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerComplete::Fired);
        assert_eq!(fired_timer.version, 3);
        assert_eq!(fired_timer.claim_fence, 1);
        in_range(fired_timer.fired_at.unwrap(), fired_before, fired_after);
        {
            let late_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .cancel(&mut tx, &scope, "timer-3", late_now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_FIRED");
            tx.rollback().await.unwrap();
        }
        {
            let ghost_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .cancel(&mut tx, &scope, "timer-ghost", ghost_now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
            tx.rollback().await.unwrap();
        }
        {
            let later_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-4",
                        node_id: "wait",
                        due_at: later_now,
                        payload: &json!({"wake": true}),
                        now: later_now,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
        }
        let run_before = db_now(&pool).await;
        let cancelled_run = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let count = store.cancel_run(&mut tx, &scope, run_before).await.unwrap();
            tx.commit().await.unwrap();
            count
        };
        let run_after = db_now(&pool).await;
        assert_eq!(cancelled_run, 1);
        let again_now = db_now(&pool).await;
        let cancelled_run = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let count = store.cancel_run(&mut tx, &scope, again_now).await.unwrap();
            tx.commit().await.unwrap();
            count
        };
        assert_eq!(cancelled_run, 0);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store.list_for_run(&mut tx, &scope).await.unwrap();
            assert_eq!(
                timers
                    .iter()
                    .map(|timer| (timer.timer_key.as_str(), timer.status.as_str()))
                    .collect::<Vec<_>>(),
                vec![
                    ("timer-1", "cancelled"),
                    ("timer-2", "cancelled"),
                    ("timer-3", "fired"),
                    ("timer-4", "cancelled"),
                ]
            );
            assert_eq!(timers[2], fired_timer);
            assert_eq!(timers[3].version, 2);
            in_range(timers[3].cancelled_at.unwrap(), run_before, run_after);
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_timer_count(&pool, "company-1").await, 4);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_lease_expiry_rejects_stale_ack_after_reclaim() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let created_before = db_now(&pool).await;
        let due_at = created_before;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        node_id: "wait",
                        due_at,
                        payload: &json!({"wake": true}),
                        now: created_before,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.version, 1);
            in_range(timer.created_at, created_before, db_now(&pool).await);
            tx.commit().await.unwrap();
        }
        let created_after = db_now(&pool).await;
        let claim_before = db_now(&pool).await;
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-a",
                    claim_before,
                    claim_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let claim_after = db_now(&pool).await;
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].claim_token.as_deref(), Some("worker-a"));
        assert_eq!(claimed[0].claim_fence, 1);
        in_range(
            claimed[0].claim_until.unwrap(),
            claim_before + LEASE_MS,
            claim_after + LEASE_MS,
        );
        assert_eq!(claimed[0].version, 2);
        expire_claim(&pool, "company-1", "run-1", "timer-1").await;
        for kind in ["complete", "release"] {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let stale = if kind == "complete" {
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: 2,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err()
            } else {
                store
                    .release(
                        &mut tx,
                        ReleaseArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: 2,
                            now: stale_now,
                            new_due_at: None,
                        },
                    )
                    .await
                    .unwrap_err()
            };
            let error = business(stale);
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        let reclaim_before = db_now(&pool).await;
        let reclaimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-b",
                    reclaim_before,
                    reclaim_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let reclaim_after = db_now(&pool).await;
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].claim_token.as_deref(), Some("worker-b"));
        assert_eq!(reclaimed[0].claim_fence, 2);
        in_range(
            reclaimed[0].claim_until.unwrap(),
            reclaim_before + LEASE_MS,
            reclaim_after + LEASE_MS,
        );
        assert_eq!(reclaimed[0].claim_count, 2);
        assert_eq!(reclaimed[0].version, 4);
        for kind in ["complete", "release"] {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let stale = if kind == "complete" {
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: 2,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err()
            } else {
                store
                    .release(
                        &mut tx,
                        ReleaseArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: 2,
                            now: stale_now,
                            new_due_at: None,
                        },
                    )
                    .await
                    .unwrap_err()
            };
            let error = business(stale);
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        let claimed_row = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(claimed_row.node_id, "wait");
        assert_eq!(claimed_row.due_at, due_at);
        assert_eq!(claimed_row.payload, json!({"wake": true}));
        assert_eq!(claimed_row.status, "claimed");
        assert_eq!(claimed_row.claim_token.as_deref(), Some("worker-b"));
        assert_eq!(claimed_row.claim_fence, 2);
        in_range(
            claimed_row.claim_until.unwrap(),
            reclaim_before + LEASE_MS,
            reclaim_after + LEASE_MS,
        );
        assert_eq!(claimed_row.claim_count, 2);
        assert_eq!(claimed_row.version, 4);
        in_range(claimed_row.created_at, created_before, created_after);
        in_range(claimed_row.updated_at, reclaim_before, reclaim_after);
        assert_eq!(claimed_row.fired_at, None);
        assert_eq!(claimed_row.cancelled_at, None);
        let fired_before = db_now(&pool).await;
        let (fired_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-b",
                        claim_fence: 2,
                        expected_version: 4,
                        now: fired_before,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let fired_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerComplete::Fired);
        assert_eq!(fired_timer.status, "fired");
        assert_eq!(fired_timer.claim_token.as_deref(), Some("worker-b"));
        assert_eq!(fired_timer.claim_fence, 2);
        assert_eq!(fired_timer.version, 5);
        in_range(fired_timer.fired_at.unwrap(), fired_before, fired_after);
        in_range(fired_timer.updated_at, fired_before, fired_after);
        for (token, fence, version) in [
            ("worker-a", 1, 2),
            ("worker-a", 1, 3),
            ("worker-a", 1, 4),
            ("worker-a", 2, 3),
            ("worker-b", 1, 3),
        ] {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: token,
                            claim_fence: fence,
                            expected_version: version,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        let replay_now = db_now(&pool).await;
        let (replayed_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-b",
                        claim_fence: 2,
                        expected_version: 4,
                        now: replay_now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerComplete::Replayed);
        assert_eq!(replayed_timer, fired_timer);
        let fired_row = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(fired_row.node_id, "wait");
        assert_eq!(fired_row.due_at, due_at);
        assert_eq!(fired_row.payload, json!({"wake": true}));
        assert_eq!(fired_row.status, "fired");
        assert_eq!(fired_row.claim_token.as_deref(), Some("worker-b"));
        assert_eq!(fired_row.claim_fence, 2);
        assert_eq!(fired_row.claim_until, None);
        assert_eq!(fired_row.claim_count, 2);
        assert_eq!(fired_row.version, 5);
        in_range(fired_row.created_at, created_before, created_after);
        in_range(fired_row.updated_at, fired_before, fired_after);
        in_range(fired_row.fired_at.unwrap(), fired_before, fired_after);
        assert_eq!(fired_row.cancelled_at, None);
        assert_eq!(graph_timer_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_complete_after_lock_wait_past_lease_deadline_rejects() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let created_before = db_now(&pool).await;
        {
            let scope = timer_scope("company-1", "run-1");
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(&mut tx, ScheduleArgs { scope: &scope, timer_key: "timer-1", node_id: "wait", due_at: created_before, payload: &json!({"wake": true}), now: created_before })
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
        }
        let created_after = db_now(&pool).await;
        let (handshake_tx, handshake_rx) = tokio::sync::oneshot::channel::<i64>();
        let (go_tx, go_rx) = tokio::sync::oneshot::channel::<()>();
        let completer_pool = pool.clone();
        let completer = tokio::spawn(async move {
            let mut connection = completer_pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let scope = timer_scope("company-1", "run-1");
            let now = db_now(&completer_pool).await;
            let _ = handshake_tx.send(now);
            let _ = go_rx.await;
            let result = store
                .complete(&mut tx, TimerCompleteArgs { scope: &scope, timer_key: "timer-1", claim_token: "worker-a", claim_fence: 1, expected_version: 2, now })
                .await;
            match result {
                Ok((timer, outcome)) => {
                    tx.rollback().await.unwrap();
                    (now, format!("fired:{outcome:?}:{}", timer.status))
                }
                Err(error) => {
                    let error = business(error);
                    let text = format!("{}:{:?}", error.code, error.kind);
                    tx.rollback().await.unwrap();
                    (now, text)
                }
            }
        });
        let completer_now = tokio::time::timeout(std::time::Duration::from_secs(10), handshake_rx)
            .await
            .expect("completer clock handshake timed out")
            .expect("completer clock handshake closed");
        let claim_before = db_now(&pool).await;
        let lease_ms = 3_000;
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-a",
                    claim_before,
                    claim_before + lease_ms,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let claim_after = db_now(&pool).await;
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].claim_token.as_deref(), Some("worker-a"));
        assert_eq!(claimed[0].claim_fence, 1);
        assert_eq!(claimed[0].claim_count, 1);
        assert_eq!(claimed[0].version, 2);
        let deadline = claimed[0].claim_until.unwrap();
        in_range(deadline, claim_before + lease_ms, claim_after + lease_ms);
        assert!(
            completer_now < deadline && deadline - completer_now >= 1_000,
            "completer clock {completer_now} lacks margin before deadline {deadline}"
        );
        in_range(claimed[0].created_at, created_before, created_after);
        in_range(claimed[0].updated_at, claim_before, claim_after);
        let mut holder = pool.raw().acquire().await.unwrap();
        let holder_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *holder)
            .await
            .unwrap();
        let mut holder_tx = holder.begin().await.unwrap();
        sqlx::query(
            "SELECT 1 FROM workflow_graph_timers \
             WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 AND timer_key='timer-1' \
             FOR UPDATE",
        )
        .bind("company-1")
        .bind("run-1")
        .fetch_one(&mut *holder_tx)
        .await
        .unwrap();
        let _ = go_tx.send(());
        let waited = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let waiting: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM pg_stat_activity \
                     WHERE datname=current_database() AND pid<>pg_backend_pid() \
                     AND wait_event_type='Lock' AND $1=ANY(pg_blocking_pids(pid)))",
                )
                .bind(holder_pid)
                .fetch_one(pool.raw())
                .await
                .unwrap();
                if waiting {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(waited.is_ok(), "completer never blocked on holder row lock");
        let crossed = tokio::time::timeout(std::time::Duration::from_secs(15), async {
            loop {
                if db_now(&pool).await > deadline {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(crossed.is_ok(), "lease deadline never crossed during lock wait");
        let held_until = db_now(&pool).await;
        assert!(
            held_until > deadline,
            "lock released at {held_until} not after deadline {deadline}"
        );
        holder_tx.commit().await.unwrap();
        let (returned_now, outcome) =
            tokio::time::timeout(std::time::Duration::from_secs(10), completer)
                .await
                .expect("completer did not finish after holder commit")
                .unwrap();
        assert_eq!(returned_now, completer_now);
        assert!(
            returned_now < deadline && deadline < held_until,
            "completer clock {returned_now} deadline {deadline} held_until {held_until}"
        );
        assert_eq!(outcome, "GRAPH_TIMER_CLAIM_STALE:Conflict");
        let row = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(row.node_id, "wait");
        assert_eq!(row.due_at, created_before);
        assert_eq!(row.payload, json!({"wake": true}));
        assert_eq!(row.status, "claimed");
        assert_eq!(row.claim_token.as_deref(), Some("worker-a"));
        assert_eq!(row.claim_fence, 1);
        assert_eq!(row.claim_until, Some(deadline));
        assert_eq!(row.claim_count, 1);
        assert_eq!(row.version, 2);
        in_range(row.created_at, created_before, created_after);
        in_range(row.updated_at, claim_before, claim_after);
        assert_eq!(row.fired_at, None);
        assert_eq!(row.cancelled_at, None);
        assert_eq!(graph_timer_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_wake_stale_lease_duplicate_after_restart_keeps_schedules() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let start_now = db_now(&pool).await;
        let due_at = start_now;
        let later_due = start_now + LEASE_MS;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        node_id: "wait",
                        due_at,
                        payload: &json!({"wake": true}),
                        now: start_now,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
        }
        let timer2 = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-2",
                        node_id: "escalate",
                        due_at: later_due,
                        payload: &json!({"control": true}),
                        now: start_now,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.status, "pending");
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
            timer
        };
        let claim_now = db_now(&pool).await;
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut tx, "worker-a", claim_now, claim_now + LEASE_MS, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].timer_key, "timer-1");
        assert_eq!(claimed[0].claim_fence, 1);
        assert_eq!(claimed[0].version, 2);
        expire_claim(&pool, "company-1", "run-1", "timer-1").await;
        let reclaim_now = db_now(&pool).await;
        let reclaimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-restarted",
                    reclaim_now,
                    reclaim_now + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].timer_key, "timer-1");
        assert_eq!(
            reclaimed[0].claim_token.as_deref(),
            Some("worker-restarted")
        );
        assert_eq!(reclaimed[0].claim_fence, 2);
        assert_eq!(reclaimed[0].claim_count, 2);
        assert_eq!(reclaimed[0].version, 4);
        let claimed_t1 = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        let claimed_t2 = graph_timer_row(&pool, "company-1", "run-1", "timer-2")
            .await
            .unwrap();
        assert_eq!(claimed_t1.status, "claimed");
        assert_eq!(claimed_t1.version, 4);
        assert_eq!(claimed_t2.status, "pending");
        assert_eq!(claimed_t2.version, 1);
        {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: 2,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(claimed_t1.clone())
        );
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-2").await,
            Some(claimed_t2.clone())
        );
        {
            let ghost_now = db_now(&pool).await;
            let ghost = timer_scope("company-1", "run-ghost");
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &ghost,
                            timer_key: "timer-1",
                            claim_token: "worker-restarted",
                            claim_fence: 2,
                            expected_version: 3,
                            now: ghost_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(claimed_t1.clone())
        );
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-2").await,
            Some(claimed_t2.clone())
        );
        let fired_before = db_now(&pool).await;
        let (fired_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-restarted",
                        claim_fence: 2,
                        expected_version: 4,
                        now: fired_before,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let fired_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerComplete::Fired);
        assert_eq!(fired_timer.status, "fired");
        assert_eq!(fired_timer.claim_fence, 2);
        assert_eq!(fired_timer.claim_count, 2);
        assert_eq!(fired_timer.version, 5);
        in_range(fired_timer.fired_at.unwrap(), fired_before, fired_after);
        in_range(fired_timer.updated_at, fired_before, fired_after);
        let fired_t1 = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(fired_t1.status, "fired");
        assert_eq!(fired_t1.version, 5);
        assert_eq!(fired_t1.fired_at, fired_timer.fired_at);
        let replay_now = db_now(&pool).await;
        let (replayed_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-restarted",
                        claim_fence: 2,
                        expected_version: 4,
                        now: replay_now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerComplete::Replayed);
        assert_eq!(replayed_timer, fired_timer);
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(fired_t1.clone())
        );
        {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: 2,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(fired_t1.clone())
        );
        {
            let fresh_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut tx, "worker-fresh", fresh_now, fresh_now + LEASE_MS, 10)
                .await
                .unwrap();
            assert!(timers.is_empty(), "{timers:?}");
            tx.rollback().await.unwrap();
        }
        {
            let ghost_now = db_now(&pool).await;
            let ghost = timer_scope("company-1", "run-ghost");
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .schedule(
                        &mut tx,
                        ScheduleArgs {
                            scope: &ghost,
                            timer_key: "timer-3",
                            node_id: "wait",
                            due_at: ghost_now,
                            payload: &json!({"wake": true}),
                            now: ghost_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_RUN_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(fired_t1)
        );
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-2").await,
            Some(claimed_t2)
        );
        assert_eq!(graph_timer_count(&pool, "company-1").await, 2);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            assert_eq!(
                store.list_for_run(&mut tx, &scope).await.unwrap(),
                vec![fired_timer, timer2]
            );
            tx.rollback().await.unwrap();
        }
    })
    .await;
}

#[tokio::test]
async fn graph_timer_stale_wake_after_takeover_rejected_with_current_version() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let created_before = db_now(&pool).await;
        let due_at = created_before;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        node_id: "wait",
                        due_at,
                        payload: &json!({"wake": true}),
                        now: created_before,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.status, "pending");
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
        }
        let claim_before = db_now(&pool).await;
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-a",
                    claim_before,
                    claim_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let claim_after = db_now(&pool).await;
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].claim_token.as_deref(), Some("worker-a"));
        assert_eq!(claimed[0].claim_fence, 1);
        assert_eq!(claimed[0].claim_count, 1);
        assert_eq!(claimed[0].version, 2);
        in_range(
            claimed[0].claim_until.unwrap(),
            claim_before + LEASE_MS,
            claim_after + LEASE_MS,
        );
        expire_claim(&pool, "company-1", "run-1", "timer-1").await;
        let takeover_before = db_now(&pool).await;
        let taken = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-b",
                    takeover_before,
                    takeover_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let takeover_after = db_now(&pool).await;
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].timer_key, "timer-1");
        assert_eq!(taken[0].claim_token.as_deref(), Some("worker-b"));
        assert_eq!(taken[0].claim_fence, 2);
        assert_eq!(taken[0].claim_count, 2);
        assert_eq!(taken[0].version, 4);
        in_range(
            taken[0].claim_until.unwrap(),
            takeover_before + LEASE_MS,
            takeover_after + LEASE_MS,
        );
        let taken_row = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(taken_row.node_id, "wait");
        assert_eq!(taken_row.due_at, due_at);
        assert_eq!(taken_row.payload, json!({"wake": true}));
        assert_eq!(taken_row.status, "claimed");
        assert_eq!(taken_row.claim_token.as_deref(), Some("worker-b"));
        assert_eq!(taken_row.claim_fence, 2);
        assert_eq!(taken_row.claim_count, 2);
        assert_eq!(taken_row.version, 4);
        assert_eq!(taken_row.fired_at, None);
        let stale_due = takeover_after + LEASE_MS;
        for (kind, version) in [
            ("complete", 2),
            ("complete", 4),
            ("release", 2),
            ("release", 4),
        ] {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let stale = if kind == "complete" {
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: version,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err()
            } else {
                store
                    .release(
                        &mut tx,
                        ReleaseArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: version,
                            now: stale_now,
                            new_due_at: Some(stale_due),
                        },
                    )
                    .await
                    .unwrap_err()
            };
            let error = business(stale);
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
            assert_eq!(
                graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
                Some(taken_row.clone())
            );
        }
        let fired_before = db_now(&pool).await;
        let (fired_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-b",
                        claim_fence: 2,
                        expected_version: 4,
                        now: fired_before,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let fired_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerComplete::Fired);
        assert_eq!(fired_timer.status, "fired");
        assert_eq!(fired_timer.claim_token.as_deref(), Some("worker-b"));
        assert_eq!(fired_timer.claim_fence, 2);
        assert_eq!(fired_timer.claim_until, None);
        assert_eq!(fired_timer.claim_count, 2);
        assert_eq!(fired_timer.version, 5);
        in_range(fired_timer.fired_at.unwrap(), fired_before, fired_after);
        in_range(fired_timer.updated_at, fired_before, fired_after);
        let fired_row = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(fired_row.node_id, "wait");
        assert_eq!(fired_row.due_at, due_at);
        assert_eq!(fired_row.payload, json!({"wake": true}));
        assert_eq!(fired_row.status, "fired");
        assert_eq!(fired_row.claim_token.as_deref(), Some("worker-b"));
        assert_eq!(fired_row.claim_fence, 2);
        assert_eq!(fired_row.claim_until, None);
        assert_eq!(fired_row.claim_count, 2);
        assert_eq!(fired_row.version, 5);
        assert_eq!(fired_row.fired_at, fired_timer.fired_at);
        assert_eq!(fired_row.cancelled_at, None);
        for (kind, version) in [("complete", 2), ("complete", 5), ("release", 5)] {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let stale = if kind == "complete" {
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: version,
                            now: stale_now,
                        },
                    )
                    .await
                    .unwrap_err()
            } else {
                store
                    .release(
                        &mut tx,
                        ReleaseArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: version,
                            now: stale_now,
                            new_due_at: Some(stale_due),
                        },
                    )
                    .await
                    .unwrap_err()
            };
            let error = business(stale);
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
            assert_eq!(
                graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
                Some(fired_row.clone())
            );
        }
        let replay_now = db_now(&pool).await;
        let (replayed_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-b",
                        claim_fence: 2,
                        expected_version: 4,
                        now: replay_now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerComplete::Replayed);
        assert_eq!(replayed_timer, fired_timer);
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(fired_row)
        );
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let fresh_now = db_now(&pool).await;
            assert!(
                store
                    .claim_due(&mut tx, "worker-fresh", fresh_now, fresh_now + LEASE_MS, 10)
                    .await
                    .unwrap()
                    .is_empty()
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_timer_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_cancel_races_expired_lease_claim_skip_locked() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let created_before = db_now(&pool).await;
        let due_at = created_before;
        let future_due = created_before + LEASE_MS;
        for (timer_key, node_id, due) in [
            ("timer-1", "wait", due_at),
            ("timer-2", "escalate", future_due),
        ] {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(&mut tx, ScheduleArgs { scope: &scope, timer_key, node_id, due_at: due, payload: &json!({"wake": true}), now: created_before })
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.timer_key, timer_key);
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
        }
        let created_after = db_now(&pool).await;
        let claim_before = db_now(&pool).await;
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-a",
                    claim_before,
                    claim_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        let claim_after = db_now(&pool).await;
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].timer_key, "timer-1");
        assert_eq!(claimed[0].claim_token.as_deref(), Some("worker-a"));
        assert_eq!(claimed[0].claim_fence, 1);
        assert_eq!(claimed[0].claim_count, 1);
        assert_eq!(claimed[0].version, 2);
        in_range(
            claimed[0].claim_until.unwrap(),
            claim_before + LEASE_MS,
            claim_after + LEASE_MS,
        );
        expire_claim(&pool, "company-1", "run-1", "timer-1").await;
        let expired_row = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(expired_row.status, "claimed");
        assert_eq!(expired_row.claim_token.as_deref(), Some("worker-a"));
        assert_eq!(expired_row.claim_fence, 1);
        assert_eq!(expired_row.version, 3);
        assert!(expired_row.claim_until.unwrap() < db_now(&pool).await);
        let mut holder = pool.raw().acquire().await.unwrap();
        let holder_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *holder)
            .await
            .unwrap();
        let mut holder_tx = holder.begin().await.unwrap();
        sqlx::query(
            "SELECT 1 FROM workflow_graph_timers \
             WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 AND timer_key='timer-1' \
             FOR UPDATE",
        )
        .bind("company-1")
        .bind("run-1")
        .fetch_one(&mut *holder_tx)
        .await
        .unwrap();
        let (cancel_handshake_tx, cancel_handshake_rx) =
            tokio::sync::oneshot::channel::<i64>();
        let (cancel_go_tx, cancel_go_rx) = tokio::sync::oneshot::channel::<()>();
        let (claim_handshake_tx, claim_handshake_rx) =
            tokio::sync::oneshot::channel::<i64>();
        let (claim_go_tx, claim_go_rx) = tokio::sync::oneshot::channel::<()>();
        let cancel_pool = pool.clone();
        let canceler = tokio::spawn(async move {
            let mut connection = cancel_pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let scope = timer_scope("company-1", "run-1");
            let now = db_now(&cancel_pool).await;
            let _ = cancel_handshake_tx.send(now);
            let _ = cancel_go_rx.await;
            let result = store.cancel(&mut tx, &scope, "timer-1", now).await;
            match result {
                Ok((timer, outcome)) => {
                    let text = format!(
                        "{outcome:?}:{}:{}:{}:{}",
                        timer.status,
                        timer.version,
                        timer.claim_fence,
                        timer.claim_token.as_deref().unwrap_or("-")
                    );
                    tx.commit().await.unwrap();
                    (now, text)
                }
                Err(error) => {
                    let error = business(error);
                    let text = format!("{}:{:?}", error.code, error.kind);
                    tx.rollback().await.unwrap();
                    (now, text)
                }
            }
        });
        let claim_pool = pool.clone();
        let claimer = tokio::spawn(async move {
            let mut connection = claim_pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let now = db_now(&claim_pool).await;
            let _ = claim_handshake_tx.send(now);
            let _ = claim_go_rx.await;
            let result = store
                .claim_due(&mut tx, "worker-b", now, now + LEASE_MS, 10)
                .await;
            match result {
                Ok(timers) => {
                    let text = if timers.is_empty() {
                        "empty".to_owned()
                    } else {
                        format!(
                            "claimed:{}",
                            timers
                                .iter()
                                .map(|timer| timer.timer_key.as_str())
                                .collect::<Vec<_>>()
                                .join(",")
                        )
                    };
                    tx.commit().await.unwrap();
                    (now, text)
                }
                Err(error) => {
                    let error = business(error);
                    let text = format!("{}:{:?}", error.code, error.kind);
                    tx.rollback().await.unwrap();
                    (now, text)
                }
            }
        });
        let cancel_now = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            cancel_handshake_rx,
        )
        .await
        .expect("canceler clock handshake timed out")
        .expect("canceler clock handshake closed");
        let claim_now = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            claim_handshake_rx,
        )
        .await
        .expect("claimer clock handshake timed out")
        .expect("claimer clock handshake closed");
        let _ = cancel_go_tx.send(());
        let blocked = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let waiting: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM pg_stat_activity \
                     WHERE datname=current_database() AND pid<>pg_backend_pid() \
                     AND wait_event_type='Lock' AND $1=ANY(pg_blocking_pids(pid)))",
                )
                .bind(holder_pid)
                .fetch_one(pool.raw())
                .await
                .unwrap();
                if waiting {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(blocked.is_ok(), "canceler never blocked on holder row lock");
        let _ = claim_go_tx.send(());
        let (returned_claim_now, claim_outcome) = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            claimer,
        )
        .await
        .expect("claimer did not finish while holder held row lock")
        .unwrap();
        assert_eq!(returned_claim_now, claim_now);
        assert_eq!(claim_outcome, "empty");
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(expired_row.clone())
        );
        holder_tx.commit().await.unwrap();
        let (returned_cancel_now, cancel_outcome) = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            canceler,
        )
        .await
        .expect("canceler did not finish after holder commit")
        .unwrap();
        assert_eq!(returned_cancel_now, cancel_now);
        assert_eq!(cancel_outcome, "Cancelled:cancelled:4:1:worker-a");
        let cancel_after = db_now(&pool).await;
        let row = graph_timer_row(&pool, "company-1", "run-1", "timer-1")
            .await
            .unwrap();
        assert_eq!(row.node_id, "wait");
        assert_eq!(row.due_at, due_at);
        assert_eq!(row.payload, json!({"wake": true}));
        assert_eq!(row.status, "cancelled");
        assert_eq!(row.claim_token.as_deref(), Some("worker-a"));
        assert_eq!(row.claim_fence, 1);
        assert_eq!(row.claim_until, None);
        assert_eq!(row.claim_count, 1);
        assert_eq!(row.version, 4);
        in_range(row.created_at, created_before, created_after);
        in_range(row.updated_at, cancel_now, cancel_after);
        in_range(row.cancelled_at.unwrap(), cancel_now, cancel_after);
        assert_eq!(row.fired_at, None);
        let control = graph_timer_row(&pool, "company-1", "run-1", "timer-2")
            .await
            .unwrap();
        assert_eq!(control.node_id, "escalate");
        assert_eq!(control.due_at, future_due);
        assert_eq!(control.payload, json!({"wake": true}));
        assert_eq!(control.status, "pending");
        assert_eq!(control.claim_token, None);
        assert_eq!(control.claim_fence, 0);
        assert_eq!(control.claim_until, None);
        assert_eq!(control.claim_count, 0);
        assert_eq!(control.version, 1);
        assert_eq!(control.fired_at, None);
        assert_eq!(control.cancelled_at, None);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let fresh_now = db_now(&pool).await;
            assert!(
                store
                    .claim_due(&mut tx, "worker-b", fresh_now, fresh_now + LEASE_MS, 10)
                    .await
                    .unwrap()
                    .is_empty()
            );
            tx.rollback().await.unwrap();
        }
        {
            let stale_now = db_now(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(&mut tx, TimerCompleteArgs { scope: &scope, timer_key: "timer-1", claim_token: "worker-a", claim_fence: 1, expected_version: 3, now: stale_now })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CANCELLED");
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(row.clone())
        );
        let replay_now = db_now(&pool).await;
        let (replayed, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut tx, &scope, "timer-1", replay_now)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerCancel::Replayed);
        assert_eq!(replayed.status, "cancelled");
        assert_eq!(replayed.version, 4);
        assert_eq!(replayed.cancelled_at, row.cancelled_at);
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(row)
        );
        assert_eq!(graph_timer_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_missing_transaction_and_stale_caller_clock() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let start_now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .schedule(
                        &mut connection,
                        ScheduleArgs {
                            scope: &scope,
                            timer_key: "timer-1",
                            node_id: "wait",
                            due_at: start_now,
                            payload: &json!({"wake": true}),
                            now: start_now,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_TRANSACTION_REQUIRED");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        assert_eq!(graph_timer_count(&pool, "company-1").await, 0);
        for timer_key in ["timer-1", "timer-2"] {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key,
                        node_id: "wait",
                        due_at: start_now,
                        payload: &json!({"wake": true}),
                        now: start_now,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
        }
        let claim_before = db_now(&pool).await;
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(
                    &mut tx,
                    "worker-a",
                    claim_before,
                    claim_before + LEASE_MS,
                    10,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        assert_eq!(claimed.len(), 2);
        let future_now = claimed[0].claim_until.unwrap() + LEASE_MS;
        let fired_before = db_now(&pool).await;
        let (fired_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(
                    &mut tx,
                    TimerCompleteArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        claim_token: "worker-a",
                        claim_fence: 1,
                        expected_version: 2,
                        now: future_now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        let fired_after = db_now(&pool).await;
        assert_eq!(outcome, GraphTimerComplete::Fired);
        assert_eq!(fired_timer.status, "fired");
        assert_eq!(fired_timer.version, 3);
        in_range(fired_timer.fired_at.unwrap(), fired_before, fired_after);
        assert!(fired_timer.fired_at.unwrap() < future_now);
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timer = store
                .release(
                    &mut tx,
                    ReleaseArgs {
                        scope: &scope,
                        timer_key: "timer-2",
                        claim_token: "worker-a",
                        claim_fence: 1,
                        expected_version: 2,
                        now: 1,
                        new_due_at: None,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timer
        };
        assert_eq!(released.status, "pending");
        assert_eq!(released.claim_token, None);
        assert_eq!(released.due_at, start_now);
        assert_eq!(released.version, 3);
        assert_eq!(graph_timer_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_timer_cancelled_deadline_cannot_rearm_on_stale_release() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let start_now = db_now(&pool).await;
        let rearmed_due = start_now + LEASE_MS / 60;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-1",
                        node_id: "wait",
                        due_at: start_now,
                        payload: &json!({"wake": true}),
                        now: start_now,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
        }
        let (cancelled, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut tx, &scope, "timer-1", db_now(&pool).await)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerCancel::Cancelled);
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(cancelled.claim_token, None);
        assert_eq!(cancelled.version, 2);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-2",
                        node_id: "wait",
                        due_at: start_now,
                        payload: &json!({"wake": true}),
                        now: start_now,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
        }
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let now = db_now(&pool).await;
            let timers = store
                .claim_due(&mut tx, "worker-a", now, now + LEASE_MS, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].timer_key, "timer-2");
        assert_eq!(claimed[0].version, 2);
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timer = store
                .release(
                    &mut tx,
                    ReleaseArgs {
                        scope: &scope,
                        timer_key: "timer-2",
                        claim_token: "worker-a",
                        claim_fence: 1,
                        expected_version: 2,
                        now: db_now(&pool).await,
                        new_due_at: None,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timer
        };
        assert_eq!(released.status, "pending");
        assert_eq!(released.claim_token, None);
        assert_eq!(released.version, 3);
        let (cancelled, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut tx, &scope, "timer-2", db_now(&pool).await)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerCancel::Cancelled);
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(cancelled.claim_token, None);
        assert_eq!(cancelled.claim_fence, 1);
        assert_eq!(cancelled.version, 4);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-3",
                        node_id: "wait",
                        due_at: start_now,
                        payload: &json!({"wake": true}),
                        now: start_now,
                    },
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
        }
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let now = db_now(&pool).await;
            let timers = store
                .claim_due(&mut tx, "worker-a", now, now + LEASE_MS, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].timer_key, "timer-3");
        assert_eq!(claimed[0].version, 2);
        let (cancelled, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut tx, &scope, "timer-3", db_now(&pool).await)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerCancel::Cancelled);
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(cancelled.claim_token.as_deref(), Some("worker-a"));
        assert_eq!(cancelled.version, 3);
        let rows_before = [
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            graph_timer_row(&pool, "company-1", "run-1", "timer-2").await,
            graph_timer_row(&pool, "company-1", "run-1", "timer-3").await,
        ];
        for (timer_key, token, fence, version, code) in [
            ("timer-1", "worker-a", 1, 2, "GRAPH_TIMER_CANCELLED"),
            ("timer-1", "worker-a", 1, 1, "GRAPH_TIMER_CANCELLED"),
            ("timer-2", "worker-a", 1, 2, "GRAPH_TIMER_CLAIM_STALE"),
            ("timer-2", "worker-a", 1, 4, "GRAPH_TIMER_CANCELLED"),
            ("timer-3", "worker-b", 1, 3, "GRAPH_TIMER_CLAIM_STALE"),
            ("timer-3", "worker-a", 1, 3, "GRAPH_TIMER_CANCELLED"),
        ] {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .release(
                        &mut tx,
                        ReleaseArgs {
                            scope: &scope,
                            timer_key,
                            claim_token: token,
                            claim_fence: fence,
                            expected_version: version,
                            now: db_now(&pool).await,
                            new_due_at: Some(rearmed_due),
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, code, "{timer_key} {token} {version}");
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(
                        &mut tx,
                        TimerCompleteArgs {
                            scope: &scope,
                            timer_key: "timer-2",
                            claim_token: "worker-a",
                            claim_fence: 1,
                            expected_version: 2,
                            now: db_now(&pool).await,
                        },
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            tx.rollback().await.unwrap();
        }
        let (replayed, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .schedule(
                    &mut tx,
                    ScheduleArgs {
                        scope: &scope,
                        timer_key: "timer-3",
                        node_id: "wait",
                        due_at: start_now,
                        payload: &json!({"wake": true}),
                        now: db_now(&pool).await,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerSchedule::Replayed);
        assert_eq!(replayed.status, "cancelled");
        assert_eq!(replayed.version, 3);
        assert_eq!(replayed.due_at, start_now);
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            rows_before[0]
        );
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-2").await,
            rows_before[1]
        );
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-3").await,
            rows_before[2]
        );
        assert_eq!(graph_timer_count(&pool, "company-1").await, 3);
    })
    .await;
}

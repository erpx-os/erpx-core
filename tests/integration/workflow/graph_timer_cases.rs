use super::{
    DatabasePool, FailureKind, business, fixture, insert_pending_run, insert_valid_graph_revision,
    migrate,
};
use erpx_platform_shared_server::public::CompanyId;
use erpx_workflow_server::public::graph_timer::{
    GraphTimerCancel, GraphTimerComplete, GraphTimerSchedule, GraphTimerScope, PgGraphTimerStore,
};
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

#[derive(Debug, PartialEq)]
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

#[tokio::test]
async fn graph_timer_schedule_loads_pending_timer() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_timer_revision(&pool, "company-1").await;
        seed_timer_run(&pool, "company-1", "run-1").await;
        let scope = timer_scope("company-1", "run-1");
        let (timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .schedule(
                    &mut *tx,
                    &scope,
                    "timer-1",
                    "wait",
                    500,
                    &json!({"wake": true}),
                    200,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerSchedule::Scheduled);
        assert_eq!(timer.company, CompanyId::new("company-1").unwrap());
        assert_eq!(timer.product, "finance");
        assert_eq!(timer.workflow, "approve");
        assert_eq!(timer.run_key, "run-1");
        assert_eq!(timer.timer_key, "timer-1");
        assert_eq!(timer.node_id, "wait");
        assert_eq!(timer.due_at, 500);
        assert_eq!(timer.payload, json!({"wake": true}));
        assert_eq!(timer.status, "pending");
        assert_eq!(timer.claim_token, None);
        assert_eq!(timer.claim_fence, 0);
        assert_eq!(timer.claim_until, None);
        assert_eq!(timer.claim_count, 0);
        assert_eq!(timer.version, 1);
        assert_eq!(timer.created_at, 200);
        assert_eq!(timer.updated_at, 200);
        assert_eq!(timer.fired_at, None);
        assert_eq!(timer.cancelled_at, None);
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(GraphTimerRow {
                node_id: "wait".to_owned(),
                due_at: 500,
                payload: json!({"wake": true}),
                status: "pending".to_owned(),
                claim_token: None,
                claim_fence: 0,
                claim_until: None,
                claim_count: 0,
                version: 1,
                created_at: 200,
                updated_at: 200,
                fired_at: None,
                cancelled_at: None,
            })
        );
        let (second, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .schedule(
                    &mut *tx,
                    &scope,
                    "timer-2",
                    "escalate",
                    400,
                    &json!({"level": 1}),
                    210,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerSchedule::Scheduled);
        assert_eq!(second.timer_key, "timer-2");
        assert_eq!(second.due_at, 400);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            assert_eq!(
                store.load(&mut *tx, &scope, "timer-1").await.unwrap(),
                Some(timer.clone())
            );
            assert_eq!(
                store.load(&mut *tx, &scope, "timer-ghost").await.unwrap(),
                None
            );
            assert_eq!(
                store.list_for_run(&mut *tx, &scope).await.unwrap(),
                vec![second.clone(), timer.clone()]
            );
            let claimed = store
                .claim_due(&mut *tx, "worker-a", 399, 900, 10)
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
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut *tx,
                    &scope,
                    "timer-1",
                    "wait",
                    500,
                    &json!({"wake": true}),
                    200,
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.status, "pending");
            tx.commit().await.unwrap();
        }
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut *tx, "worker-restarted", 5000, 6000, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        assert_eq!(claimed.len(), 1);
        let timer = &claimed[0];
        assert_eq!(timer.timer_key, "timer-1");
        assert_eq!(timer.node_id, "wait");
        assert_eq!(timer.due_at, 500);
        assert_eq!(timer.payload, json!({"wake": true}));
        assert_eq!(timer.status, "claimed");
        assert_eq!(timer.claim_token.as_deref(), Some("worker-restarted"));
        assert_eq!(timer.claim_fence, 1);
        assert_eq!(timer.claim_until, Some(6000));
        assert_eq!(timer.claim_count, 1);
        assert_eq!(timer.version, 2);
        assert_eq!(timer.created_at, 200);
        assert_eq!(timer.updated_at, 5000);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut *tx, "worker-b", 5100, 7000, 10)
                .await
                .unwrap();
            assert!(timers.is_empty(), "{timers:?}");
            tx.rollback().await.unwrap();
        }
        let reclaimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut *tx, "worker-b", 6001, 7000, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].timer_key, "timer-1");
        assert_eq!(reclaimed[0].status, "claimed");
        assert_eq!(reclaimed[0].claim_token.as_deref(), Some("worker-b"));
        assert_eq!(reclaimed[0].claim_fence, 2);
        assert_eq!(reclaimed[0].claim_until, Some(7000));
        assert_eq!(reclaimed[0].claim_count, 2);
        assert_eq!(reclaimed[0].version, 3);
        assert_eq!(reclaimed[0].updated_at, 6001);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(&mut *tx, &scope, "timer-1", "worker-restarted", 1, 2, 6100)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        let (fired_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(&mut *tx, &scope, "timer-1", "worker-b", 2, 3, 6200)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerComplete::Fired);
        assert_eq!(fired_timer.status, "fired");
        assert_eq!(fired_timer.claim_token.as_deref(), Some("worker-b"));
        assert_eq!(fired_timer.claim_fence, 2);
        assert_eq!(fired_timer.claim_until, None);
        assert_eq!(fired_timer.claim_count, 2);
        assert_eq!(fired_timer.version, 4);
        assert_eq!(fired_timer.fired_at, Some(6200));
        assert_eq!(fired_timer.updated_at, 6200);
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(GraphTimerRow {
                node_id: "wait".to_owned(),
                due_at: 500,
                payload: json!({"wake": true}),
                status: "fired".to_owned(),
                claim_token: Some("worker-b".to_owned()),
                claim_fence: 2,
                claim_until: None,
                claim_count: 2,
                version: 4,
                created_at: 200,
                updated_at: 6200,
                fired_at: Some(6200),
                cancelled_at: None,
            })
        );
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
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            store
                .schedule(
                    &mut *tx,
                    &scope,
                    "timer-1",
                    "wait",
                    300,
                    &json!({"wake": true}),
                    200,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut *tx, "worker-a", 300, 900, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].claim_fence, 1);
        assert_eq!(claimed[0].claim_count, 1);
        assert_eq!(claimed[0].version, 2);
        for (token, fence, version) in [("worker-b", 1, 2), ("worker-a", 2, 2), ("worker-a", 1, 1)]
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(&mut *tx, &scope, "timer-1", token, fence, version, 350)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timer = store
                .release(
                    &mut *tx,
                    &scope,
                    "timer-1",
                    "worker-a",
                    1,
                    2,
                    360,
                    Some(400),
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timer
        };
        assert_eq!(released.status, "pending");
        assert_eq!(released.claim_token, None);
        assert_eq!(released.claim_until, None);
        assert_eq!(released.claim_fence, 1);
        assert_eq!(released.claim_count, 1);
        assert_eq!(released.due_at, 400);
        assert_eq!(released.version, 3);
        assert_eq!(released.updated_at, 360);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            assert!(
                store
                    .claim_due(&mut *tx, "worker-a", 399, 900, 10)
                    .await
                    .unwrap()
                    .is_empty()
            );
            tx.rollback().await.unwrap();
        }
        let reclaimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut *tx, "worker-a", 400, 900, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].claim_fence, 2);
        assert_eq!(reclaimed[0].claim_count, 2);
        assert_eq!(reclaimed[0].version, 4);
        assert_eq!(reclaimed[0].claim_until, Some(900));
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(&mut *tx, &scope, "timer-1", "worker-a", 2, 4, 900)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CLAIM_STALE");
            tx.rollback().await.unwrap();
        }
        let (fired_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(&mut *tx, &scope, "timer-1", "worker-a", 2, 4, 450)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerComplete::Fired);
        assert_eq!(fired_timer.status, "fired");
        assert_eq!(fired_timer.version, 5);
        assert_eq!(fired_timer.fired_at, Some(450));
        let (replayed_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(&mut *tx, &scope, "timer-1", "worker-a", 2, 4, 460)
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
            assert!(
                store
                    .claim_due(&mut *tx, "worker-b", 500, 1000, 10)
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
        let (timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .schedule(
                    &mut *tx,
                    &scope,
                    "timer-1",
                    "wait",
                    500,
                    &json!({"wake": true}),
                    200,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerSchedule::Scheduled);
        let (replayed, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .schedule(
                    &mut *tx,
                    &scope,
                    "timer-1",
                    "wait",
                    500,
                    &json!({"wake": true}),
                    210,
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
            ("wait", 500, json!({"wake": false})),
            ("wait", 501, json!({"wake": true})),
            ("other", 500, json!({"wake": true})),
        ] {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .schedule(&mut *tx, &scope, "timer-1", node_id, due_at, &payload, 220)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .schedule(
                        &mut *tx,
                        &scope,
                        "timer-2",
                        "wait",
                        0,
                        &json!({"wake": true}),
                        230,
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_INVALID");
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_timer_count(&pool, "company-1").await, 1);
        assert_eq!(
            graph_timer_row(&pool, "company-1", "run-1", "timer-1").await,
            Some(GraphTimerRow {
                node_id: "wait".to_owned(),
                due_at: 500,
                payload: json!({"wake": true}),
                status: "pending".to_owned(),
                claim_token: None,
                claim_fence: 0,
                claim_until: None,
                claim_count: 0,
                version: 1,
                created_at: 200,
                updated_at: 200,
                fired_at: None,
                cancelled_at: None,
            })
        );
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
        for (scope, payload, now) in [
            (&scope_a, json!({"scope": "a1"}), 200),
            (&scope_b, json!({"scope": "a2"}), 210),
            (&scope_c, json!({"scope": "b1"}), 220),
        ] {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(&mut *tx, scope, "timer-1", "wait", 500, &payload, now)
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
                .load(&mut *tx, &scope_a, "timer-1")
                .await
                .unwrap()
                .unwrap();
            let loaded_b = store
                .load(&mut *tx, &scope_b, "timer-1")
                .await
                .unwrap()
                .unwrap();
            let loaded_c = store
                .load(&mut *tx, &scope_c, "timer-1")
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
                store.list_for_run(&mut *tx, &scope_a).await.unwrap(),
                vec![loaded_a]
            );
            assert_eq!(
                store.list_for_run(&mut *tx, &scope_b).await.unwrap(),
                vec![loaded_b]
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_timer_count(&pool, "company-1").await, 2);
        assert_eq!(graph_timer_count(&pool, "company-2").await, 1);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let ghost = timer_scope("company-1", "run-ghost");
            let error = business(
                store
                    .schedule(
                        &mut *tx,
                        &ghost,
                        "timer-1",
                        "wait",
                        500,
                        &json!({"scope": "a1"}),
                        230,
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_RUN_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
            tx.rollback().await.unwrap();
        }
        let (cancelled, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut *tx, &scope_a, "timer-1", 300)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerCancel::Cancelled);
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(cancelled.version, 2);
        assert_eq!(cancelled.cancelled_at, Some(300));
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            assert_eq!(
                store
                    .load(&mut *tx, &scope_b, "timer-1")
                    .await
                    .unwrap()
                    .unwrap()
                    .status,
                "pending"
            );
            assert_eq!(
                store
                    .load(&mut *tx, &scope_c, "timer-1")
                    .await
                    .unwrap()
                    .unwrap()
                    .status,
                "pending"
            );
            tx.rollback().await.unwrap();
        }
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut *tx, "worker-a", 500, 900, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
        assert_eq!(claimed.len(), 2);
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
        for (timer_key, due_at, now) in [
            ("timer-1", 500, 200),
            ("timer-2", 600, 210),
            ("timer-3", 700, 220),
        ] {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut *tx,
                    &scope,
                    timer_key,
                    "wait",
                    due_at,
                    &json!({"wake": true}),
                    now,
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.timer_key, timer_key);
            tx.commit().await.unwrap();
        }
        let (cancelled, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut *tx, &scope, "timer-1", 300)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerCancel::Cancelled);
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(cancelled.version, 2);
        assert_eq!(cancelled.cancelled_at, Some(300));
        assert_eq!(cancelled.updated_at, 300);
        let (replayed, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut *tx, &scope, "timer-1", 310)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerCancel::Replayed);
        assert_eq!(replayed, cancelled);
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store
                .claim_due(&mut *tx, "worker-a", 1000, 2000, 10)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            timers
        };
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
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .complete(&mut *tx, &scope, "timer-1", "worker-a", 1, 2, 1010)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_CANCELLED");
            tx.rollback().await.unwrap();
        }
        let (cancelled_claimed, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .cancel(&mut *tx, &scope, "timer-2", 1100)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerCancel::Cancelled);
        assert_eq!(cancelled_claimed.status, "cancelled");
        assert_eq!(cancelled_claimed.claim_token.as_deref(), Some("worker-a"));
        assert_eq!(cancelled_claimed.claim_until, None);
        assert_eq!(cancelled_claimed.version, 3);
        assert_eq!(cancelled_claimed.cancelled_at, Some(1100));
        let (fired_timer, outcome) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let result = store
                .complete(&mut *tx, &scope, "timer-3", "worker-a", 1, 2, 1200)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(outcome, GraphTimerComplete::Fired);
        assert_eq!(fired_timer.version, 3);
        assert_eq!(fired_timer.fired_at, Some(1200));
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .cancel(&mut *tx, &scope, "timer-3", 1300)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_FIRED");
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let error = business(
                store
                    .cancel(&mut *tx, &scope, "timer-ghost", 1310)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_TIMER_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let (timer, outcome) = store
                .schedule(
                    &mut *tx,
                    &scope,
                    "timer-4",
                    "wait",
                    8000,
                    &json!({"wake": true}),
                    1350,
                )
                .await
                .unwrap();
            assert_eq!(outcome, GraphTimerSchedule::Scheduled);
            assert_eq!(timer.version, 1);
            tx.commit().await.unwrap();
        }
        let cancelled_run = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let count = store.cancel_run(&mut *tx, &scope, 1400).await.unwrap();
            tx.commit().await.unwrap();
            count
        };
        assert_eq!(cancelled_run, 1);
        let cancelled_run = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let count = store.cancel_run(&mut *tx, &scope, 1500).await.unwrap();
            tx.commit().await.unwrap();
            count
        };
        assert_eq!(cancelled_run, 0);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphTimerStore::new();
            let timers = store.list_for_run(&mut *tx, &scope).await.unwrap();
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
            assert_eq!(timers[3].cancelled_at, Some(1400));
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_timer_count(&pool, "company-1").await, 4);
    })
    .await;
}

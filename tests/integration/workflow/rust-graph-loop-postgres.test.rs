#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::graph_loop::{
    GraphLoop, GraphLoopAdvance, GraphLoopComplete, GraphLoopScope, LoopOperation, LoopStatus,
    PgGraphLoopStore,
};
use erpx_workflow_server::public::graph_revision::{
    GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::{GraphRunScope, PgGraphRunStore};
use sqlx::Connection;
use std::path::Path;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

const OWNER: &str = "owner-1-token-0001";
const OTHER: &str = "owner-2-token-0002";
const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(error) => panic!("expected business error, got {error:?}"),
    }
}

fn loop_scope(company_id: &str, run_key: &str) -> GraphLoopScope {
    GraphLoopScope {
        company: CompanyId::new(company_id).unwrap(),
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

async fn prepare(pool: &DatabasePool, run_key: &str) -> (GraphLoopScope, u64) {
    let scope = loop_scope("company-1", run_key);
    let company = CompanyId::new("company-1").unwrap();
    {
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
            .activate(&mut *tx, &company, "finance", "approve", 1, 0, 100)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        store
            .start(
                &mut *tx,
                &GraphRunScope {
                    company: company.clone(),
                    product: "finance".to_owned(),
                    workflow: "approve".to_owned(),
                    run_key: run_key.to_owned(),
                },
                "s",
                now,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .acquire_lease(
                &mut *tx,
                &GraphRunScope {
                    company,
                    product: "finance".to_owned(),
                    workflow: "approve".to_owned(),
                    run_key: run_key.to_owned(),
                },
                OWNER,
                now,
                now + 600_000,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    (scope, leased.checkpoint.revision())
}

async fn add_attempt(
    pool: &DatabasePool,
    scope: &GraphLoopScope,
    owner: &str,
    expected: u64,
    loop_id: &str,
    limit: u32,
    now: i64,
) -> Result<GraphLoop, Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphLoopStore::new();
    let result = store
        .add_loop(&mut *tx, scope, owner, expected, loop_id, limit, now)
        .await;
    match result {
        Ok(restored) => {
            tx.commit().await.unwrap();
            Ok(restored)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn advance_attempt(
    pool: &DatabasePool,
    scope: &GraphLoopScope,
    owner: &str,
    expected: u64,
    loop_id: &str,
    key: &str,
    now: i64,
) -> Result<(GraphLoop, GraphLoopAdvance), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphLoopStore::new();
    let result = store
        .advance_loop(&mut *tx, scope, owner, expected, loop_id, key, now)
        .await;
    match result {
        Ok(restored) => {
            tx.commit().await.unwrap();
            Ok(restored)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn complete_attempt(
    pool: &DatabasePool,
    scope: &GraphLoopScope,
    owner: &str,
    expected: u64,
    loop_id: &str,
    key: &str,
    now: i64,
) -> Result<(GraphLoop, GraphLoopComplete), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphLoopStore::new();
    let result = store
        .complete_loop(&mut *tx, scope, owner, expected, loop_id, key, now)
        .await;
    match result {
        Ok(restored) => {
            tx.commit().await.unwrap();
            Ok(restored)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn load_attempt(
    pool: &DatabasePool,
    scope: &GraphLoopScope,
    loop_id: &str,
) -> Option<GraphLoop> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphLoopStore::new();
    let restored = store.load_loop(&mut *tx, scope, loop_id).await.unwrap();
    tx.rollback().await.unwrap();
    restored
}

async fn list_attempt(pool: &DatabasePool, scope: &GraphLoopScope) -> Option<Vec<GraphLoop>> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphLoopStore::new();
    let restored = store.list_loops(&mut *tx, scope).await.unwrap();
    tx.rollback().await.unwrap();
    restored
}

async fn loop_row(pool: &DatabasePool, run_key: &str) -> (i64, i64, String, String, String) {
    sqlx::query_as(
        "SELECT cursor_seq,lease_fence,output->'loops'->0->>'iteration',\
         output->'loops'->0->>'limit',output->>'status' \
         FROM workflow_graph_runs \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1",
    )
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn loop_counter_restores_from_stored_checkpoint_after_restart() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, leased_revision) = prepare(&pool, "run-1").await;
        assert_eq!(leased_revision, 1);
        let now = db_now(&pool).await;
        let added = add_attempt(&pool, &scope, OWNER, 1, "loop-1", 3, now)
            .await
            .unwrap();
        assert_eq!(added.company, CompanyId::new("company-1").unwrap());
        assert_eq!(added.product, "finance");
        assert_eq!(added.workflow, "approve");
        assert_eq!(added.run_key, "run-1");
        assert_eq!(added.loop_id, "loop-1");
        assert_eq!(added.iteration, 0);
        assert_eq!(added.limit, 3);
        assert_eq!(added.revision, 0);
        assert_eq!(added.status, LoopStatus::Active);
        assert_eq!(added.last_key, None);
        assert_eq!(added.last_operation, None);
        assert_eq!(added.run_revision, 3);
        assert_eq!(added.cursor_node.as_deref(), Some("s"));
        assert_eq!(added.lease_fence, 2);
        assert_eq!(added.run_status, "running");
        assert_eq!(added.remaining(), 3);
        let now = db_now(&pool).await;
        let (first, outcome) = advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k1", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(first.iteration, 1);
        assert_eq!(first.revision, 1);
        assert_eq!(first.run_revision, 5);
        assert_eq!(first.lease_fence, 3);
        assert_eq!(first.last_key.as_deref(), Some("k1"));
        assert_eq!(first.last_operation, Some(LoopOperation::Advance));
        assert_eq!(first.remaining(), 2);
        let now = db_now(&pool).await;
        let (second, outcome) = advance_attempt(&pool, &scope, OWNER, 5, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(second.iteration, 2);
        assert_eq!(second.revision, 2);
        assert_eq!(second.run_revision, 7);
        assert_eq!(second.lease_fence, 4);
        assert_eq!(second.remaining(), 1);
        let restored = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(restored, second);
        assert_eq!(
            list_attempt(&pool, &scope).await.unwrap(),
            vec![second.clone()]
        );
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (7, 4, "2".to_owned(), "3".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let (third, outcome) = advance_attempt(&pool, &scope, OWNER, 7, "loop-1", "k3", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(third.iteration, 3);
        assert_eq!(third.status, LoopStatus::Exhausted);
        assert_eq!(third.run_revision, 9);
        assert_eq!(third.remaining(), 0);
        let restored = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(restored, third);
        assert_eq!(restored.iteration, 3);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 9, "loop-1", "k4", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let now = db_now(&pool).await;
        let error = business(
            complete_attempt(&pool, &scope, OWNER, 9, "loop-1", "k-done", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), third);
    })
    .await;
}

#[tokio::test]
async fn loop_retry_replays_without_reset_and_complete_is_terminal() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, _) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        add_attempt(&pool, &scope, OWNER, 1, "loop-1", 10, now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k1", now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        let (second, outcome) = advance_attempt(&pool, &scope, OWNER, 5, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(second.iteration, 2);
        let now = db_now(&pool).await;
        let (replayed, outcome) = advance_attempt(&pool, &scope, OWNER, 5, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Replayed);
        assert_eq!(replayed, second);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (7, 4, "2".to_owned(), "10".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k1", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let error = business(
            add_attempt(&pool, &scope, OWNER, 7, "loop-1", 99, now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_CHECKPOINT_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let current = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(current.iteration, 2);
        assert_eq!(current.limit, 10);
        let now = db_now(&pool).await;
        let (third, outcome) = advance_attempt(&pool, &scope, OWNER, 7, "loop-1", "k3", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(third.iteration, 3);
        assert_eq!(third.run_revision, 9);
        let now = db_now(&pool).await;
        let (done, outcome) = complete_attempt(&pool, &scope, OWNER, 9, "loop-1", "k-done", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopComplete::Completed);
        assert_eq!(done.status, LoopStatus::Completed);
        assert_eq!(done.iteration, 3);
        assert_eq!(done.revision, 4);
        assert_eq!(done.run_revision, 11);
        assert_eq!(done.last_operation, Some(LoopOperation::Complete));
        let now = db_now(&pool).await;
        let (replayed, outcome) =
            complete_attempt(&pool, &scope, OWNER, 9, "loop-1", "k-done", now)
                .await
                .unwrap();
        assert_eq!(outcome, GraphLoopComplete::Replayed);
        assert_eq!(replayed, done);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 11, "loop-1", "k9", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), done);
    })
    .await;
}

#[tokio::test]
async fn loop_fencing_rejects_stale_owner_revision_scope_and_expiry() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let (scope, _) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        let error = business(
            add_attempt(&pool, &scope, OWNER, 1, "loop-1", 0, now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let now = db_now(&pool).await;
        add_attempt(&pool, &scope, OWNER, 1, "loop-1", 10, now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        let (first, _) = advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k1", now)
            .await
            .unwrap();
        assert_eq!(first.iteration, 1);
        assert_eq!(first.run_revision, 5);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OTHER, 5, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 5, "loop-1", "has space", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_INVALID");
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 5, "loop-9", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_CHECKPOINT_LOOP_UNKNOWN");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let foreign = loop_scope("company-2", "run-1");
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &foreign, OWNER, 5, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_RUN_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(load_attempt(&pool, &foreign, "loop-1").await, None);
        assert_eq!(list_attempt(&pool, &foreign).await, None);
        assert_eq!(load_attempt(&pool, &scope, "loop-9").await, None);
        sqlx::query(
            "UPDATE workflow_graph_runs \
             SET lease_until=(extract(epoch FROM clock_timestamp()) * 1000)::bigint - 1000 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 5, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), first);
    })
    .await;
}

#[tokio::test]
async fn concurrent_loop_advance_spends_once() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let (scope, _) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        add_attempt(&pool, &scope, OWNER, 1, "loop-1", 10, now)
            .await
            .unwrap();
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let now = db_now(&pool).await;
        let mut handles = Vec::new();
        for key in ["k-a", "k-b"] {
            let raw = raw.clone();
            let scope = scope.clone();
            let barrier = Arc::clone(&barrier);
            handles.push(tokio::spawn(async move {
                let mut connection = raw.acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                barrier.wait().await;
                let store = PgGraphLoopStore::new();
                let result = store
                    .advance_loop(&mut *tx, &scope, OWNER, 3, "loop-1", key, now)
                    .await;
                match result {
                    Ok((restored, outcome)) => {
                        assert_eq!(outcome, GraphLoopAdvance::Advanced);
                        tx.commit().await.unwrap();
                        Ok(restored.iteration)
                    }
                    Err(error) => {
                        tx.rollback().await.unwrap();
                        Err(business(error).code.to_owned())
                    }
                }
            }));
        }
        let mut advanced = 0;
        let mut conflicts = 0;
        for handle in handles {
            match handle.await.unwrap() {
                Ok(iteration) => {
                    assert_eq!(iteration, 1);
                    advanced += 1;
                }
                Err(code) => {
                    assert_eq!(code, "GRAPH_LOOP_REVISION_CONFLICT");
                    conflicts += 1;
                }
            }
        }
        assert_eq!(advanced, 1);
        assert_eq!(conflicts, 1);
        let restored = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(restored.iteration, 1);
        assert!(matches!(
            restored.last_key.as_deref(),
            Some("k-a") | Some("k-b")
        ));
    })
    .await;
}

#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use erpx_workflow_server::public::graph::GraphDocument;

use erpx_workflow_server::public::graph_loop::{AddLoopArgs, AdvanceLoopArgs, CompleteLoopArgs};
use erpx_workflow_server::public::graph_loop::{
    GraphLoop, GraphLoopAdvance, GraphLoopComplete, GraphLoopScope, LoopOperation, LoopState,
    LoopStatus, PgGraphLoopStore,
};
use erpx_workflow_server::public::graph_revision::ActivateArgs;
use erpx_workflow_server::public::graph_revision::{
    GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::{GraphRunScope, PgGraphRunStore};
use erpx_workflow_server::public::graph_subflow::SubflowCompleteArgs;
use erpx_workflow_server::public::graph_subflow::{
    GraphSubflowScope, GraphSubflowTransition, InputBinding, OutputBinding, PgGraphSubflowStore,
    Port, Privilege, SubflowContract, SubflowInvocation, SubflowOperation, SubflowStack, ValueKind,
};
use serde_json::json;
use sqlx::Connection;
use std::collections::BTreeMap;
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

fn assert_cas_invalid(error: &sqlx::Error) {
    assert_eq!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23514"),
        "{error}"
    );
    assert!(
        format!("{error}").contains("WORKFLOW_GRAPH_RUN_CAS_INVALID"),
        "{error}"
    );
}

fn assert_source_invalid(error: &BusinessError) {
    assert_eq!(error.code, "GRAPH_LOOP_SOURCE_INVALID");
    assert_eq!(error.kind, FailureKind::Unavailable);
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
            revisions.insert_revision(&mut tx, &revision).await.unwrap(),
            GraphRevisionInsert::Inserted
        );
        revisions
            .activate(
                &mut tx,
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
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        store
            .start(
                &mut tx,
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
                &mut tx,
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
    assert_eq!(leased.lease_fence, 1);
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
        .add_loop(
            &mut tx,
            AddLoopArgs {
                scope,
                owner_token: owner,
                expected_revision: expected,
                loop_id,
                limit,
                now,
            },
        )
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
        .advance_loop(
            &mut tx,
            AdvanceLoopArgs {
                scope,
                owner_token: owner,
                expected_revision: expected,
                loop_id,
                key,
                now,
            },
        )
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
        .complete_loop(
            &mut tx,
            CompleteLoopArgs {
                scope,
                owner_token: owner,
                expected_revision: expected,
                loop_id,
                key,
                now,
            },
        )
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
    let restored = store.load_loop(&mut tx, scope, loop_id).await.unwrap();
    tx.rollback().await.unwrap();
    restored
}

async fn try_load_attempt(
    pool: &DatabasePool,
    scope: &GraphLoopScope,
    loop_id: &str,
) -> Result<Option<GraphLoop>, Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphLoopStore::new();
    let restored = store.load_loop(&mut tx, scope, loop_id).await;
    tx.rollback().await.unwrap();
    restored
}

async fn list_attempt(pool: &DatabasePool, scope: &GraphLoopScope) -> Option<Vec<GraphLoop>> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphLoopStore::new();
    let restored = store.list_loops(&mut tx, scope).await.unwrap();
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
        assert_eq!(added.run_revision, 2);
        assert_eq!(added.cursor_node.as_deref(), Some("s"));
        assert_eq!(added.lease_fence, 1);
        assert_eq!(added.run_status, "running");
        assert_eq!(added.remaining(), 3);
        let now = db_now(&pool).await;
        let (first, outcome) = advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(first.iteration, 1);
        assert_eq!(first.revision, 1);
        assert_eq!(first.run_revision, 3);
        assert_eq!(first.lease_fence, 1);
        assert_eq!(first.last_key.as_deref(), Some("k1"));
        assert_eq!(first.last_operation, Some(LoopOperation::Advance));
        assert_eq!(first.remaining(), 2);
        let now = db_now(&pool).await;
        let (second, outcome) = advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(second.iteration, 2);
        assert_eq!(second.revision, 2);
        assert_eq!(second.run_revision, 4);
        assert_eq!(second.lease_fence, 1);
        assert_eq!(second.remaining(), 1);
        let restored = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(restored, second);
        assert_eq!(
            list_attempt(&pool, &scope).await.unwrap(),
            vec![second.clone()]
        );
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (4, 1, "2".to_owned(), "3".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let (third, outcome) = advance_attempt(&pool, &scope, OWNER, 4, "loop-1", "k3", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(third.iteration, 3);
        assert_eq!(third.status, LoopStatus::Exhausted);
        assert_eq!(third.run_revision, 5);
        assert_eq!(third.lease_fence, 1);
        assert_eq!(third.remaining(), 0);
        let restored = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(restored, third);
        assert_eq!(restored.iteration, 3);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 5, "loop-1", "k4", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let now = db_now(&pool).await;
        let error = business(
            complete_attempt(&pool, &scope, OWNER, 5, "loop-1", "k-done", now)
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
        advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        let (second, outcome) = advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(second.iteration, 2);
        assert_eq!(second.run_revision, 4);
        assert_eq!(second.lease_fence, 1);
        let now = db_now(&pool).await;
        let (replayed, outcome) = advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Replayed);
        assert_eq!(replayed, second);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (4, 1, "2".to_owned(), "10".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let error = business(
            add_attempt(&pool, &scope, OWNER, 4, "loop-1", 99, now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_CHECKPOINT_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let current = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(current.iteration, 2);
        assert_eq!(current.limit, 10);
        let now = db_now(&pool).await;
        let (third, outcome) = advance_attempt(&pool, &scope, OWNER, 4, "loop-1", "k3", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(third.iteration, 3);
        assert_eq!(third.run_revision, 5);
        let now = db_now(&pool).await;
        let (done, outcome) = complete_attempt(&pool, &scope, OWNER, 5, "loop-1", "k-done", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopComplete::Completed);
        assert_eq!(done.status, LoopStatus::Completed);
        assert_eq!(done.iteration, 3);
        assert_eq!(done.revision, 4);
        assert_eq!(done.run_revision, 6);
        assert_eq!(done.lease_fence, 1);
        assert_eq!(done.last_operation, Some(LoopOperation::Complete));
        let now = db_now(&pool).await;
        let (replayed, outcome) =
            complete_attempt(&pool, &scope, OWNER, 5, "loop-1", "k-done", now)
                .await
                .unwrap();
        assert_eq!(outcome, GraphLoopComplete::Replayed);
        assert_eq!(replayed, done);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 6, "loop-1", "k9", now)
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
        let (first, _) = advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
            .await
            .unwrap();
        assert_eq!(first.iteration, 1);
        assert_eq!(first.run_revision, 3);
        assert_eq!(first.lease_fence, 1);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OTHER, 3, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "has space", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_INVALID");
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 3, "loop-9", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_CHECKPOINT_LOOP_UNKNOWN");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let foreign = loop_scope("company-2", "run-1");
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &foreign, OWNER, 3, "loop-1", "k2", now)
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
            advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), first);
        let now = db_now(&pool).await;
        let transferred = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .acquire_lease(
                    &mut tx,
                    &GraphRunScope {
                        company: CompanyId::new("company-1").unwrap(),
                        product: "finance".to_owned(),
                        workflow: "approve".to_owned(),
                        run_key: "run-1".to_owned(),
                    },
                    OTHER,
                    now,
                    now + 600_000,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(transferred.checkpoint.revision(), 5);
        assert_eq!(transferred.lease_fence, 2);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (5, 2, "1".to_owned(), "10".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 5, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let (transferred_loop, outcome) =
            advance_attempt(&pool, &scope, OTHER, 5, "loop-1", "k2", now)
                .await
                .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(transferred_loop.iteration, 2);
        assert_eq!(transferred_loop.run_revision, 6);
        assert_eq!(transferred_loop.lease_fence, 2);
        assert_eq!(
            load_attempt(&pool, &scope, "loop-1").await.unwrap(),
            transferred_loop
        );
    })
    .await;
}

#[tokio::test]
async fn loop_bound_survives_owner_release_and_transfer() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, _) = prepare(&pool, "run-1").await;
        let run_scope = GraphRunScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-1".to_owned(),
        };
        let now = db_now(&pool).await;
        add_attempt(&pool, &scope, OWNER, 1, "loop-1", 3, now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        let (first, outcome) = advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(first.iteration, 1);
        assert_eq!(first.limit, 3);
        assert_eq!(first.revision, 1);
        assert_eq!(first.run_revision, 3);
        assert_eq!(first.lease_fence, 1);
        assert_eq!(first.remaining(), 2);
        let now = db_now(&pool).await;
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .release_lease(&mut tx, &run_scope, OWNER, now)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(released.status, "paused");
        assert_eq!(released.checkpoint.revision(), 4);
        assert_eq!(released.lease_fence, 1);
        assert_eq!(released.lease_token, None);
        assert_eq!(released.lease_until, None);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (4, 1, "1".to_owned(), "3".to_owned(), "waiting".to_owned())
        );
        let paused = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(paused.iteration, 1);
        assert_eq!(paused.limit, 3);
        assert_eq!(paused.revision, 1);
        assert_eq!(paused.status, LoopStatus::Active);
        assert_eq!(paused.last_key.as_deref(), Some("k1"));
        assert_eq!(paused.last_operation, Some(LoopOperation::Advance));
        assert_eq!(paused.run_revision, 4);
        assert_eq!(paused.lease_fence, 1);
        assert_eq!(paused.run_status, "paused");
        assert_eq!(paused.remaining(), 2);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 4, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k1", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_LEASE_STALE");
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), paused);
        let now = db_now(&pool).await;
        let transferred = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .acquire_lease(&mut tx, &run_scope, OTHER, now, now + 600_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(transferred.status, "running");
        assert_eq!(transferred.checkpoint.revision(), 5);
        assert_eq!(transferred.lease_fence, 2);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (5, 2, "1".to_owned(), "3".to_owned(), "running".to_owned())
        );
        let held = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(held.iteration, 1);
        assert_eq!(held.limit, 3);
        assert_eq!(held.revision, 1);
        assert_eq!(held.last_key.as_deref(), Some("k1"));
        assert_eq!(held.run_revision, 5);
        assert_eq!(held.lease_fence, 2);
        assert_eq!(held.run_status, "running");
        assert_eq!(held.remaining(), 2);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 5, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_LEASE_STALE");
        let now = db_now(&pool).await;
        let (replayed, outcome) = advance_attempt(&pool, &scope, OTHER, 3, "loop-1", "k1", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Replayed);
        assert_eq!(replayed, held);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (5, 2, "1".to_owned(), "3".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let error = business(
            add_attempt(&pool, &scope, OTHER, 5, "loop-1", 99, now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_CHECKPOINT_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), held);
        let now = db_now(&pool).await;
        let (second, outcome) = advance_attempt(&pool, &scope, OTHER, 5, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(second.iteration, 2);
        assert_eq!(second.limit, 3);
        assert_eq!(second.revision, 2);
        assert_eq!(second.run_revision, 6);
        assert_eq!(second.lease_fence, 2);
        assert_eq!(second.remaining(), 1);
        let now = db_now(&pool).await;
        let (third, outcome) = advance_attempt(&pool, &scope, OTHER, 6, "loop-1", "k3", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(third.iteration, 3);
        assert_eq!(third.limit, 3);
        assert_eq!(third.status, LoopStatus::Exhausted);
        assert_eq!(third.run_revision, 7);
        assert_eq!(third.lease_fence, 2);
        assert_eq!(third.remaining(), 0);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), third);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (7, 2, "3".to_owned(), "3".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OTHER, 7, "loop-1", "k4", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 7, "loop-1", "k4", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_LEASE_STALE");
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), third);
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
                    .advance_loop(
                        &mut tx,
                        AdvanceLoopArgs {
                            scope: &scope,
                            owner_token: OWNER,
                            expected_revision: 2,
                            loop_id: "loop-1",
                            key,
                            now,
                        },
                    )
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

#[tokio::test]
async fn persisted_iteration_budget_never_resets_after_duplicate_recovery() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, _) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        add_attempt(&pool, &scope, OWNER, 1, "loop-1", 3, now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        let (second, outcome) = advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(second.iteration, 2);
        assert_eq!(second.limit, 3);
        assert_eq!(second.run_revision, 4);
        assert_eq!(second.lease_fence, 1);
        assert_eq!(second.remaining(), 1);
        let now = db_now(&pool).await;
        let (replayed, outcome) = advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Replayed);
        assert_eq!(replayed, second);
        assert_eq!(replayed.iteration, 2);
        assert_eq!(replayed.remaining(), 1);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (4, 1, "2".to_owned(), "3".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let error = business(
            add_attempt(&pool, &scope, OWNER, 4, "loop-1", 99, now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_CHECKPOINT_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let recovered = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(recovered, second);
        assert_eq!(recovered.iteration, 2);
        assert_eq!(recovered.limit, 3);
        assert_eq!(recovered.remaining(), 1);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (4, 1, "2".to_owned(), "3".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let (third, outcome) = advance_attempt(&pool, &scope, OWNER, 4, "loop-1", "k3", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(third.iteration, 3);
        assert_eq!(third.limit, 3);
        assert_eq!(third.run_revision, 5);
        assert_eq!(third.status, LoopStatus::Exhausted);
        assert_eq!(third.remaining(), 0);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), third);
    })
    .await;
}

fn sub_scope(run_key: &str) -> GraphSubflowScope {
    GraphSubflowScope {
        company: CompanyId::new("company-1").unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn port(name: &str, kind: ValueKind, required: bool) -> Port {
    Port::new(name, kind, required).unwrap()
}

fn contract(
    workflow: &str,
    version: u32,
    digest: &str,
    inputs: Vec<Port>,
    outputs: Vec<Port>,
) -> SubflowContract {
    SubflowContract::new(
        workflow,
        version,
        digest,
        "company-1",
        Privilege::Operator,
        inputs,
        outputs,
    )
    .unwrap()
}

fn root_contract(digest: &str) -> SubflowContract {
    SubflowContract::new(
        "approve",
        1,
        digest,
        "company-1",
        Privilege::Administrator,
        vec![],
        vec![],
    )
    .unwrap()
}

fn child_contract(digest: &str) -> SubflowContract {
    contract(
        "child",
        3,
        digest,
        vec![
            port("title", ValueKind::Text, true),
            port("count", ValueKind::Integer, true),
        ],
        vec![
            port("result", ValueKind::Text, true),
            port("done", ValueKind::Boolean, true),
        ],
    )
}

fn grand_contract(digest: &str) -> SubflowContract {
    contract(
        "grandchild",
        1,
        digest,
        vec![port("title", ValueKind::Text, true)],
        vec![port("result", ValueKind::Text, true)],
    )
}

fn invocation(
    workflow: &str,
    version: u32,
    digest: &str,
    inputs: &[&str],
    outputs: &[(&str, &str)],
) -> SubflowInvocation {
    SubflowInvocation {
        workflow_id: workflow.to_owned(),
        version,
        digest: digest.to_owned(),
        tenant_id: "company-1".to_owned(),
        privilege: Privilege::Operator,
        caller_node: "s".to_owned(),
        input_bindings: inputs
            .iter()
            .map(|name| InputBinding {
                from: name.to_string(),
                to: name.to_string(),
            })
            .collect(),
        output_bindings: outputs
            .iter()
            .map(|(from, to)| OutputBinding {
                from: from.to_string(),
                to: to.to_string(),
            })
            .collect(),
    }
}

async fn pin_digest(pool: &DatabasePool, workflow: &str, version: i64) -> String {
    let company = CompanyId::new("company-1").unwrap();
    let stored: String = sqlx::query_scalar(
        "SELECT graph_doc::text FROM workflow_graph_revisions \
         WHERE company_id=$1 AND product='finance' AND workflow=$2 AND version=$3",
    )
    .bind(company.as_str())
    .bind(workflow)
    .bind(version)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let digest = PgGraphSubflowStore::pin_digest(&stored).unwrap();
    assert_ne!(stored, DOC);
    assert_eq!(digest, PgGraphSubflowStore::pin_digest(DOC).unwrap());
    digest
}

async fn seed_pinned(pool: &DatabasePool, workflow: &str, version: i64) -> String {
    let company = CompanyId::new("company-1").unwrap();
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let revision = GraphRevision {
            company: company.clone(),
            product: "finance".to_owned(),
            workflow: workflow.to_owned(),
            version,
            document: GraphDocument::parse(DOC).unwrap(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 100,
        };
        assert_eq!(
            PgGraphRevisionStore::new()
                .insert_revision(&mut tx, &revision)
                .await
                .unwrap(),
            GraphRevisionInsert::Inserted
        );
        tx.commit().await.unwrap();
    }
    pin_digest(pool, workflow, version).await
}

#[allow(clippy::too_many_arguments)]
async fn sub_invoke(
    pool: &DatabasePool,
    scope: &GraphSubflowScope,
    root: &SubflowContract,
    encoded: &str,
    key: &str,
    contract: &SubflowContract,
    invocation: &SubflowInvocation,
    values: &BTreeMap<String, serde_json::Value>,
) -> Result<(SubflowStack, GraphSubflowTransition), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphSubflowStore::new()
        .invoke(
            &mut tx, scope, OWNER, root, encoded, key, contract, invocation, values,
        )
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

#[allow(clippy::too_many_arguments)]
async fn sub_complete(
    pool: &DatabasePool,
    scope: &GraphSubflowScope,
    root: &SubflowContract,
    encoded: &str,
    key: &str,
    contract: &SubflowContract,
    outputs: &BTreeMap<String, serde_json::Value>,
) -> Result<
    (
        SubflowStack,
        BTreeMap<String, serde_json::Value>,
        GraphSubflowTransition,
    ),
    Error,
> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphSubflowStore::new()
        .complete(
            &mut tx,
            SubflowCompleteArgs {
                scope,
                owner_token: OWNER,
                root_contract: root,
                encoded_stack: encoded,
                key,
                contract,
                outputs,
            },
        )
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

#[tokio::test]
async fn outer_loop_budget_survives_nested_subflow_return_and_restart() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, _) = prepare(&pool, "run-1").await;
        let sub = sub_scope("run-1");
        let approve_digest = pin_digest(&pool, "approve", 1).await;
        let trusted_root = root_contract(&approve_digest);
        let child_digest = seed_pinned(&pool, "child", 3).await;
        let grand_digest = seed_pinned(&pool, "grandchild", 1).await;
        let now = db_now(&pool).await;
        let added = add_attempt(&pool, &scope, OWNER, 1, "loop-1", 3, now)
            .await
            .unwrap();
        assert_eq!(added.iteration, 0);
        assert_eq!(added.limit, 3);
        assert_eq!(added.run_revision, 2);
        assert_eq!(added.remaining(), 3);
        let now = db_now(&pool).await;
        let (first, outcome) = advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(first.iteration, 1);
        assert_eq!(first.run_revision, 3);
        assert_eq!(first.lease_fence, 1);
        assert_eq!(first.remaining(), 2);
        let root = SubflowStack::new(
            "company-1",
            "approve",
            1,
            &approve_digest,
            Privilege::Administrator,
        )
        .unwrap();
        let root_enc = root.encode().unwrap();
        let child_values = BTreeMap::from([
            ("title".to_owned(), json!("hello")),
            ("count".to_owned(), json!(2)),
        ]);
        let child_inv = invocation(
            "child",
            3,
            &child_digest,
            &["title", "count"],
            &[("result", "outcome"), ("done", "finished")],
        );
        let (in_child, transition) = sub_invoke(
            &pool,
            &sub,
            &trusted_root,
            &root_enc,
            "k-child-invoke",
            &child_contract(&child_digest),
            &child_inv,
            &child_values,
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(in_child.depth(), 2);
        assert_eq!(in_child.revision(), 1);
        assert_eq!(in_child.top().unwrap().workflow_id(), "child");
        assert_eq!(in_child.last_operation(), Some(SubflowOperation::Invoke));
        let child_enc = in_child.encode().unwrap();
        let grand_values = BTreeMap::from([("title".to_owned(), json!("hello"))]);
        let grand_inv = invocation(
            "grandchild",
            1,
            &grand_digest,
            &["title"],
            &[("result", "nested")],
        );
        let (in_grand, transition) = sub_invoke(
            &pool,
            &sub,
            &trusted_root,
            &child_enc,
            "k-grand-invoke",
            &grand_contract(&grand_digest),
            &grand_inv,
            &grand_values,
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(in_grand.depth(), 3);
        assert_eq!(in_grand.revision(), 2);
        assert_eq!(in_grand.top().unwrap().workflow_id(), "grandchild");
        let grand_enc = in_grand.encode().unwrap();
        let (replayed, transition) = sub_invoke(
            &pool,
            &sub,
            &trusted_root,
            &grand_enc,
            "k-grand-invoke",
            &grand_contract(&grand_digest),
            &grand_inv,
            &grand_values,
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Replayed);
        assert_eq!(replayed, in_grand);
        let grand_out = BTreeMap::from([("result".to_owned(), json!("nested-ok"))]);
        let (back_child, mapped, transition) = sub_complete(
            &pool,
            &sub,
            &trusted_root,
            &grand_enc,
            "k-grand-complete",
            &grand_contract(&grand_digest),
            &grand_out,
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(back_child.depth(), 2);
        assert_eq!(back_child.revision(), 3);
        assert_eq!(
            mapped,
            BTreeMap::from([("nested".to_owned(), json!("nested-ok"))])
        );
        assert_eq!(back_child.last_frame().unwrap().workflow_id(), "grandchild");
        assert_eq!(
            back_child.last_operation(),
            Some(SubflowOperation::Complete)
        );
        let back_enc = back_child.encode().unwrap();
        let child_out = BTreeMap::from([
            ("result".to_owned(), json!("ok")),
            ("done".to_owned(), json!(true)),
        ]);
        let (back_root, mapped, transition) = sub_complete(
            &pool,
            &sub,
            &trusted_root,
            &back_enc,
            "k-child-complete",
            &child_contract(&child_digest),
            &child_out,
        )
        .await
        .unwrap();
        assert_eq!(transition, GraphSubflowTransition::Applied);
        assert_eq!(back_root.depth(), 1);
        assert_eq!(back_root.revision(), 4);
        assert_eq!(
            mapped,
            BTreeMap::from([
                ("outcome".to_owned(), json!("ok")),
                ("finished".to_owned(), json!(true)),
            ])
        );
        assert_eq!(back_root.last_frame().unwrap().workflow_id(), "child");
        let restored = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(restored, first);
        assert_eq!(restored.iteration, 1);
        assert_eq!(restored.limit, 3);
        assert_eq!(restored.remaining(), 2);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (3, 1, "1".to_owned(), "3".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let error = business(
            add_attempt(&pool, &scope, OWNER, 3, "loop-1", 99, now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_CHECKPOINT_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let recovered = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(recovered, first);
        assert_eq!(recovered.limit, 3);
        assert_eq!(recovered.remaining(), 2);
        let now = db_now(&pool).await;
        let (second, outcome) = advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(second.iteration, 2);
        assert_eq!(second.limit, 3);
        assert_eq!(second.run_revision, 4);
        assert_eq!(second.remaining(), 1);
        let now = db_now(&pool).await;
        let (third, outcome) = advance_attempt(&pool, &scope, OWNER, 4, "loop-1", "k3", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(third.iteration, 3);
        assert_eq!(third.limit, 3);
        assert_eq!(third.run_revision, 5);
        assert_eq!(third.lease_fence, 1);
        assert_eq!(third.status, LoopStatus::Exhausted);
        assert_eq!(third.remaining(), 0);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), third);
        assert_eq!(
            list_attempt(&pool, &scope).await.unwrap(),
            vec![third.clone()]
        );
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (5, 1, "3".to_owned(), "3".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 5, "loop-1", "k4", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), third);
    })
    .await;
}

#[tokio::test]
async fn cyclic_loop_restart_cannot_reset_bound_or_repeat_terminal_effects() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, _) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        add_attempt(&pool, &scope, OWNER, 1, "loop-1", 2, now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        let (exhausted, outcome) = advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(exhausted.iteration, 2);
        assert_eq!(exhausted.limit, 2);
        assert_eq!(exhausted.status, LoopStatus::Exhausted);
        assert_eq!(exhausted.run_revision, 4);
        assert_eq!(exhausted.lease_fence, 1);
        assert_eq!(exhausted.remaining(), 0);
        assert_eq!(
            load_attempt(&pool, &scope, "loop-1").await.unwrap(),
            exhausted
        );
        let now = db_now(&pool).await;
        let (replayed, outcome) = advance_attempt(&pool, &scope, OWNER, 4, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Replayed);
        assert_eq!(replayed, exhausted);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (4, 1, "2".to_owned(), "2".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let error = business(
            complete_attempt(&pool, &scope, OWNER, 4, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let error = business(
            add_attempt(&pool, &scope, OWNER, 4, "loop-1", 99, now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_CHECKPOINT_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            load_attempt(&pool, &scope, "loop-1").await.unwrap(),
            exhausted
        );
        let now = db_now(&pool).await;
        let added = add_attempt(&pool, &scope, OWNER, 4, "loop-2", 5, now)
            .await
            .unwrap();
        assert_eq!(added.iteration, 0);
        assert_eq!(added.limit, 5);
        assert_eq!(added.run_revision, 5);
        assert_eq!(added.lease_fence, 1);
        assert_eq!(added.remaining(), 5);
        let now = db_now(&pool).await;
        advance_attempt(&pool, &scope, OWNER, 5, "loop-2", "ka", now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        let (done, outcome) = complete_attempt(&pool, &scope, OWNER, 6, "loop-2", "kb", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopComplete::Completed);
        assert_eq!(done.status, LoopStatus::Completed);
        assert_eq!(done.iteration, 1);
        assert_eq!(done.limit, 5);
        assert_eq!(done.run_revision, 7);
        assert_eq!(load_attempt(&pool, &scope, "loop-2").await.unwrap(), done);
        let now = db_now(&pool).await;
        let (replayed, outcome) = complete_attempt(&pool, &scope, OWNER, 7, "loop-2", "kb", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopComplete::Replayed);
        assert_eq!(replayed, done);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 7, "loop-2", "kb", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let error = business(
            add_attempt(&pool, &scope, OWNER, 7, "loop-2", 99, now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_CHECKPOINT_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_attempt(&pool, &scope, "loop-2").await.unwrap(), done);
        let exhausted_final = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(exhausted_final.iteration, exhausted.iteration);
        assert_eq!(exhausted_final.limit, exhausted.limit);
        assert_eq!(exhausted_final.revision, exhausted.revision);
        assert_eq!(exhausted_final.status, exhausted.status);
        assert_eq!(exhausted_final.last_key, exhausted.last_key);
        assert_eq!(
            list_attempt(&pool, &scope).await.unwrap(),
            vec![exhausted_final, done]
        );
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (7, 1, "2".to_owned(), "2".to_owned(), "running".to_owned())
        );
    })
    .await;
}

#[tokio::test]
async fn limit_one_budget_replay_and_forged_persisted_state_cannot_reset_after_restart() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, _) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        let error = business(
            add_attempt(&pool, &scope, OWNER, 1, "loop-1", 100_001, now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await, None);
        let now = db_now(&pool).await;
        let added = add_attempt(&pool, &scope, OWNER, 1, "loop-1", 1, now)
            .await
            .unwrap();
        assert_eq!(added.iteration, 0);
        assert_eq!(added.limit, 1);
        assert_eq!(added.revision, 0);
        assert_eq!(added.run_revision, 2);
        assert_eq!(added.lease_fence, 1);
        assert_eq!(added.status, LoopStatus::Active);
        assert_eq!(added.remaining(), 1);
        let now = db_now(&pool).await;
        let (exhausted, outcome) = advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(exhausted.iteration, 1);
        assert_eq!(exhausted.limit, 1);
        assert_eq!(exhausted.revision, 1);
        assert_eq!(exhausted.run_revision, 3);
        assert_eq!(exhausted.lease_fence, 1);
        assert_eq!(exhausted.status, LoopStatus::Exhausted);
        assert_eq!(exhausted.last_key.as_deref(), Some("k1"));
        assert_eq!(exhausted.last_operation, Some(LoopOperation::Advance));
        assert_eq!(exhausted.remaining(), 0);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), exhausted);
        assert_eq!(
            list_attempt(&pool, &scope).await.unwrap(),
            vec![exhausted.clone()]
        );
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (3, 1, "1".to_owned(), "1".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let (replayed, outcome) = advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Replayed);
        assert_eq!(replayed, exhausted);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (3, 1, "1".to_owned(), "1".to_owned(), "running".to_owned())
        );
        let now = db_now(&pool).await;
        let error = business(
            add_attempt(&pool, &scope, OWNER, 3, "loop-1", 100, now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_CHECKPOINT_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let now = db_now(&pool).await;
        let error = business(
            complete_attempt(&pool, &scope, OWNER, 3, "loop-1", "k-done", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
        let now = db_now(&pool).await;
        let error = business(
            complete_attempt(&pool, &scope, OWNER, 3, "loop-1", "k1", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), exhausted);
        let error = sqlx::query(
            "UPDATE workflow_graph_runs \
             SET output=jsonb_set(output,'{loops,0,iteration}','99'::jsonb) \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_cas_invalid(&error);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (3, 1, "1".to_owned(), "1".to_owned(), "running".to_owned())
        );
        assert_eq!(
            try_load_attempt(&pool, &scope, "loop-1").await.unwrap(),
            Some(exhausted.clone())
        );
        let forged = LoopState::parse(
            r#"{"version":1,"loopId":"loop-1","iteration":99,"limit":1,"revision":1,"status":"exhausted","lastKey":"k1","lastOperation":"advance"}"#,
        )
        .unwrap_err();
        assert_eq!(forged.code, "GRAPH_LOOP_STATE_INVALID");
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), exhausted);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), exhausted);
        sqlx::query(
            "UPDATE workflow_graph_runs \
             SET cursor_seq=cursor_seq+1,output=jsonb_set(output,'{loops,0,iteration}','99'::jsonb) \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (4, 1, "99".to_owned(), "1".to_owned(), "running".to_owned())
        );
        let error = business(try_load_attempt(&pool, &scope, "loop-1").await.unwrap_err());
        assert_source_invalid(&error);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
                .await
                .unwrap_err(),
        );
        assert_source_invalid(&error);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (4, 1, "99".to_owned(), "1".to_owned(), "running".to_owned())
        );
    })
    .await;
}

#[tokio::test]
async fn loop_at_limit_reload_stays_exhausted_and_never_wraps() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, _) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        add_attempt(&pool, &scope, OWNER, 1, "loop-1", 2, now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        advance_attempt(&pool, &scope, OWNER, 2, "loop-1", "k1", now)
            .await
            .unwrap();
        let now = db_now(&pool).await;
        let (exhausted, outcome) = advance_attempt(&pool, &scope, OWNER, 3, "loop-1", "k2", now)
            .await
            .unwrap();
        assert_eq!(outcome, GraphLoopAdvance::Advanced);
        assert_eq!(exhausted.iteration, 2);
        assert_eq!(exhausted.limit, 2);
        assert_eq!(exhausted.status, LoopStatus::Exhausted);
        assert_eq!(exhausted.run_revision, 4);
        assert_eq!(exhausted.lease_fence, 1);
        assert_eq!(exhausted.remaining(), 0);
        let error = sqlx::query(
            "UPDATE workflow_graph_runs \
             SET output=jsonb_set(output,'{loops,0,status}','\"active\"'::jsonb) \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_cas_invalid(&error);
        let forged = LoopState::parse(
            r#"{"version":1,"loopId":"loop-1","iteration":2,"limit":2,"revision":2,"status":"active","lastKey":"k2","lastOperation":"advance"}"#,
        )
        .unwrap();
        assert_eq!(forged.status(), LoopStatus::Exhausted);
        assert_eq!(forged.iteration(), 2);
        assert_eq!(forged.limit(), 2);
        assert_eq!(forged.remaining(), 0);
        assert_eq!(
            forged.advance(2, "k3").unwrap_err().code,
            "GRAPH_LOOP_TERMINATED"
        );
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (4, 1, "2".to_owned(), "2".to_owned(), "running".to_owned())
        );
        let restored = load_attempt(&pool, &scope, "loop-1").await.unwrap();
        assert_eq!(restored, exhausted);
        assert_eq!(restored.status, LoopStatus::Exhausted);
        assert_eq!(restored.iteration, restored.limit);
        assert_eq!(restored.remaining(), 0);
        assert_eq!(
            list_attempt(&pool, &scope).await.unwrap(),
            vec![exhausted.clone()]
        );
        for key in ["k3", "k4", "k5"] {
            let now = db_now(&pool).await;
            let error = business(
                advance_attempt(&pool, &scope, OWNER, 4, "loop-1", key, now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
            let reloaded = load_attempt(&pool, &scope, "loop-1").await.unwrap();
            assert_eq!(reloaded, exhausted);
            assert_eq!(reloaded.iteration, reloaded.limit);
            assert_eq!(reloaded.remaining(), 0);
            assert_eq!(
                loop_row(&pool, "run-1").await,
                (4, 1, "2".to_owned(), "2".to_owned(), "running".to_owned())
            );
        }
        let now = db_now(&pool).await;
        let error = business(
            complete_attempt(&pool, &scope, OWNER, 4, "loop-1", "k-done", now)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_LOOP_TERMINATED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(load_attempt(&pool, &scope, "loop-1").await.unwrap(), exhausted);
        assert_eq!(
            list_attempt(&pool, &scope).await.unwrap(),
            vec![exhausted]
        );
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (4, 1, "2".to_owned(), "2".to_owned(), "running".to_owned())
        );
        sqlx::query(
            "UPDATE workflow_graph_runs \
             SET cursor_seq=cursor_seq+1,output=jsonb_set(output,'{loops,0,status}','\"bogus\"'::jsonb) \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (5, 1, "2".to_owned(), "2".to_owned(), "running".to_owned())
        );
        let error = business(try_load_attempt(&pool, &scope, "loop-1").await.unwrap_err());
        assert_source_invalid(&error);
        let now = db_now(&pool).await;
        let error = business(
            advance_attempt(&pool, &scope, OWNER, 4, "loop-1", "k3", now)
                .await
                .unwrap_err(),
        );
        assert_source_invalid(&error);
        assert_eq!(
            loop_row(&pool, "run-1").await,
            (5, 1, "2".to_owned(), "2".to_owned(), "running".to_owned())
        );
    })
    .await;
}

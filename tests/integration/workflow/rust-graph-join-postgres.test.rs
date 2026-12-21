#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::graph_join::{
    GraphJoin, GraphJoinFork, GraphJoinReceive, GraphJoinScope, PgGraphJoinStore,
};
use sqlx::{Connection, PgPool};
use std::path::Path;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

const VALID_GRAPH_DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"start\"}],\"edges\":[]}";

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(error) => panic!("expected business error, got {error:?}"),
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

fn join_scope(company_id: &str, run_key: &str, node_id: &str, iteration: u32) -> GraphJoinScope {
    GraphJoinScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
        node_id: node_id.to_owned(),
        iteration,
    }
}

async fn seed_run(pool: &DatabasePool, company_id: &str, run_key: &str) {
    sqlx::query(
        "INSERT INTO workflow_graph_revisions(company_id,product,workflow,version,schema_version,graph_doc,created_by,created_at) \
         VALUES($1,'finance','approve',1,1,$2::jsonb,'tester',100) ON CONFLICT DO NOTHING",
    )
    .bind(company_id)
    .bind(VALID_GRAPH_DOC)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,version,lease_fence,created_at,updated_at) \
         VALUES($1,'finance','approve',$2,1,1,100,100)",
    )
    .bind(company_id)
    .bind(run_key)
    .execute(pool.raw())
    .await
    .unwrap();
}

#[derive(Debug, PartialEq)]
struct GraphJoinRow {
    status: String,
    revision: i64,
    version: i64,
    joined_at: Option<i64>,
    updated_at: i64,
    receipts: i64,
}

async fn graph_join_row(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    node_id: &str,
    iteration: i64,
) -> Option<GraphJoinRow> {
    let row = sqlx::query_as::<_, (String, i64, i64, Option<i64>, i64, i64)>(
        "SELECT status,revision,version,joined_at,updated_at,jsonb_array_length(state -> 'receipts')::bigint \
         FROM workflow_graph_joins \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 AND node_id=$3 AND iteration=$4",
    )
    .bind(company_id)
    .bind(run_key)
    .bind(node_id)
    .bind(iteration)
    .fetch_optional(pool.raw())
    .await
    .unwrap();
    row.map(|value| GraphJoinRow {
        status: value.0,
        revision: value.1,
        version: value.2,
        joined_at: value.3,
        updated_at: value.4,
        receipts: value.5,
    })
}

async fn graph_join_count(pool: &DatabasePool, company_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM workflow_graph_joins WHERE company_id=$1")
        .bind(company_id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn fork_attempt(
    pool: &DatabasePool,
    scope: &GraphJoinScope,
    branches: &[&str],
    now: i64,
) -> Result<(GraphJoin, GraphJoinFork), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store.fork(&mut *tx, scope, branches, now).await;
    match result {
        Ok(value) => {
            tx.commit().await.unwrap();
            Ok(value)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn receive_attempt(
    pool: &DatabasePool,
    scope: &GraphJoinScope,
    expected_revision: u64,
    branch: &str,
    key: &str,
    now: i64,
) -> Result<(GraphJoin, GraphJoinReceive), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store
        .receive(&mut *tx, scope, expected_revision, branch, key, now)
        .await;
    match result {
        Ok(value) => {
            tx.commit().await.unwrap();
            Ok(value)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn load_join(pool: &DatabasePool, scope: &GraphJoinScope) -> Option<GraphJoin> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let join = store.load(&mut *tx, scope).await.unwrap();
    tx.rollback().await.unwrap();
    join
}

async fn complete_run(pool: &DatabasePool, company_id: &str, run_key: &str) {
    sqlx::query(
        "UPDATE workflow_graph_runs SET status='completed',updated_at=300 \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2",
    )
    .bind(company_id)
    .bind(run_key)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_forked(pool: &DatabasePool, run_key: &str) -> GraphJoinScope {
    migrate(pool).await;
    seed_run(pool, "company-1", run_key).await;
    let scope = join_scope("company-1", run_key, "join-1", 0);
    let (join, outcome) = fork_attempt(&pool, &scope, &["c", "a", "b"], 200)
        .await
        .unwrap();
    assert_eq!(outcome, GraphJoinFork::Forked);
    assert_eq!(join.revision, 0);
    scope
}

#[tokio::test]
async fn fork_load_receive_joins_exactly_once() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let forked = load_join(&pool, &scope).await.unwrap();
        assert_eq!(forked.company, CompanyId::new("company-1").unwrap());
        assert_eq!(forked.product, "finance");
        assert_eq!(forked.workflow, "approve");
        assert_eq!(forked.run_key, "run-1");
        assert_eq!(forked.node_id, "join-1");
        assert_eq!(forked.iteration, 0);
        assert_eq!(forked.state.expected(), ["a", "b", "c"]);
        assert_eq!(forked.state.revision(), 0);
        assert_eq!(forked.status, "pending");
        assert!(!forked.state.is_joined());
        assert_eq!(forked.revision, 0);
        assert_eq!(forked.version, 1);
        assert_eq!(forked.created_at, 200);
        assert_eq!(forked.updated_at, 200);
        assert_eq!(forked.joined_at, None);
        let (first, outcome) = receive_attempt(&pool, &scope, 0, "b", "k2", 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(first.revision, 1);
        assert_eq!(first.version, 2);
        assert_eq!(first.state.pending_branches(), ["a", "c"]);
        let (second, outcome) = receive_attempt(&pool, &scope, 1, "a", "k1", 220)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(second.revision, 2);
        assert_eq!(second.version, 3);
        assert_eq!(second.state.pending_branches(), ["c"]);
        let (joined, outcome) = receive_attempt(&pool, &scope, 2, "c", "k3", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert_eq!(joined.revision, 3);
        assert_eq!(joined.version, 4);
        assert_eq!(joined.status, "joined");
        assert!(joined.state.is_joined());
        assert_eq!(joined.state.remaining(), 0);
        assert_eq!(joined.joined_at, Some(230));
        assert_eq!(joined.updated_at, 230);
        let branches: Vec<&str> = joined
            .state
            .receipts()
            .iter()
            .map(|receipt| receipt.branch())
            .collect();
        assert_eq!(branches, ["a", "b", "c"]);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 3,
                version: 4,
                joined_at: Some(230),
                updated_at: 230,
                receipts: 3,
            })
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn duplicate_receipts_replay_or_conflict() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let (applied, outcome) = receive_attempt(&pool, &scope, 0, "a", "k1", 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        let (replayed, outcome) = receive_attempt(&pool, &scope, 0, "a", "k1", 215)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, applied);
        let (replayed, outcome) = receive_attempt(&pool, &scope, 999, "a", "k1", 216)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, applied);
        for (branch, key, expected) in [("a", "k9", 1), ("b", "k1", 1), ("b", "k2", 0)] {
            let error = business(
                receive_attempt(&pool, &scope, expected, branch, key, 220)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_REVISION_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert_eq!(load_join(&pool, &scope).await.unwrap(), applied);
        receive_attempt(&pool, &scope, 1, "b", "k2", 230)
            .await
            .unwrap();
        let (joined, outcome) = receive_attempt(&pool, &scope, 2, "c", "k3", 240)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        let (replayed, outcome) = receive_attempt(&pool, &scope, 0, "c", "k3", 250)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, joined);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        let error = business(
            receive_attempt(&pool, &scope, 3, "ghost", "k9", 260)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_TERMINATED");
        assert_eq!(load_join(&pool, &scope).await.unwrap(), joined);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn foreign_receipts_rejected_without_write() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        seed_run(&pool, "company-1", "run-2").await;
        seed_run(&pool, "company-2", "run-1").await;
        let before = load_join(&pool, &scope).await.unwrap();
        let cases = [
            (
                join_scope("company-2", "run-1", "join-1", 0),
                "GRAPH_JOIN_NOT_FOUND",
                FailureKind::NotFound,
            ),
            (
                join_scope("company-1", "run-2", "join-1", 0),
                "GRAPH_JOIN_NOT_FOUND",
                FailureKind::NotFound,
            ),
            (
                join_scope("company-1", "run-1", "other", 0),
                "GRAPH_JOIN_NOT_FOUND",
                FailureKind::NotFound,
            ),
            (
                join_scope("company-1", "run-1", "join-1", 1),
                "GRAPH_JOIN_NOT_FOUND",
                FailureKind::NotFound,
            ),
            (
                join_scope("company-1", "run-ghost", "join-1", 0),
                "GRAPH_JOIN_RUN_NOT_FOUND",
                FailureKind::NotFound,
            ),
        ];
        for (foreign, code_expected, kind) in &cases {
            let error = business(
                receive_attempt(&pool, foreign, 0, "a", "k1", 300)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, *code_expected);
            assert_eq!(error.kind, *kind);
        }
        let error = business(
            receive_attempt(&pool, &scope, 0, "ghost", "k9", 310)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_BRANCH_UNKNOWN");
        let error = business(
            receive_attempt(&pool, &scope, 9, "a", "k1", 320)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_REVISION_CONFLICT");
        assert_eq!(load_join(&pool, &scope).await.unwrap(), before);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        assert_eq!(graph_join_count(&pool, "company-2").await, 0);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            Some(GraphJoinRow {
                status: "pending".to_owned(),
                revision: 0,
                version: 1,
                joined_at: None,
                updated_at: 200,
                receipts: 0,
            })
        );
    })
    .await;
}

#[tokio::test]
async fn fork_replay_conflict_and_ghost_run() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let (replayed, outcome) = fork_attempt(&pool, &scope, &["b", "a", "c"], 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Replayed);
        assert_eq!(replayed.created_at, 200);
        assert_eq!(replayed.updated_at, 200);
        assert_eq!(replayed.version, 1);
        let error = business(
            fork_attempt(&pool, &scope, &["a", "b"], 220)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let ghost = join_scope("company-1", "run-ghost", "join-1", 0);
        let error = business(fork_attempt(&pool, &ghost, &["a"], 230).await.unwrap_err());
        assert_eq!(error.code, "GRAPH_JOIN_RUN_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        let error = business(fork_attempt(&pool, &scope, &[], 240).await.unwrap_err());
        assert_eq!(error.code, "GRAPH_JOIN_LIMIT_INVALID");
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        assert_eq!(load_join(&pool, &scope).await.unwrap().created_at, 200);
    })
    .await;
}

async fn receive_raced(
    raw: PgPool,
    scope: GraphJoinScope,
    expected_revision: u64,
    branch: &'static str,
    key: &'static str,
    now: i64,
    barrier: Arc<tokio::sync::Barrier>,
) -> Result<GraphJoinReceive, Error> {
    barrier.wait().await;
    let mut connection = raw.acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store
        .receive(&mut *tx, &scope, expected_revision, branch, key, now)
        .await;
    match result {
        Ok((_, outcome)) => {
            tx.commit().await.unwrap();
            Ok(outcome)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

fn outcome_name(outcome: &Result<GraphJoinReceive, Error>) -> String {
    match outcome {
        Ok(GraphJoinReceive::Recorded) => "recorded".to_owned(),
        Ok(GraphJoinReceive::Joined) => "joined".to_owned(),
        Ok(GraphJoinReceive::Replayed) => "replayed".to_owned(),
        Err(error) => format!(
            "error:{}",
            match error {
                Error::Business(inner) => inner.code,
                Error::Persistence(inner) => panic!("expected business error, got {inner:?}"),
            }
        ),
    }
}

#[tokio::test]
async fn concurrent_duplicate_receipts_recorded_once() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            handles.push(tokio::spawn(receive_raced(
                raw.clone(),
                scope.clone(),
                0,
                "a",
                "k1",
                300,
                Arc::clone(&barrier),
            )));
        }
        let mut outcomes = Vec::new();
        for handle in handles {
            outcomes.push(outcome_name(&handle.await.unwrap()));
        }
        outcomes.sort();
        assert_eq!(outcomes, ["recorded", "replayed"]);
        let loaded = load_join(&pool, &scope).await.unwrap();
        assert_eq!(loaded.revision, 1);
        assert_eq!(loaded.version, 2);
        assert_eq!(loaded.state.receipts().len(), 1);
        assert_eq!(loaded.state.receipts()[0].branch(), "a");
        assert_eq!(loaded.state.receipts()[0].key(), "k1");
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_final_receipt_joined_once() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        receive_attempt(&pool, &scope, 0, "a", "k1", 210)
            .await
            .unwrap();
        receive_attempt(&pool, &scope, 1, "b", "k2", 220)
            .await
            .unwrap();
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            handles.push(tokio::spawn(receive_raced(
                raw.clone(),
                scope.clone(),
                2,
                "c",
                "k3",
                300,
                Arc::clone(&barrier),
            )));
        }
        let mut outcomes = Vec::new();
        for handle in handles {
            outcomes.push(outcome_name(&handle.await.unwrap()));
        }
        outcomes.sort();
        assert_eq!(outcomes, ["joined", "replayed"]);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 3,
                version: 4,
                joined_at: Some(300),
                updated_at: 300,
                receipts: 3,
            })
        );
        let loaded = load_join(&pool, &scope).await.unwrap();
        assert!(loaded.state.is_joined());
        assert_eq!(loaded.joined_at, Some(300));
    })
    .await;
}

#[tokio::test]
async fn concurrent_different_branches_conflict_then_retry() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let first = tokio::spawn(receive_raced(
            raw.clone(),
            scope.clone(),
            0,
            "a",
            "k1",
            300,
            Arc::clone(&barrier),
        ));
        let second = tokio::spawn(receive_raced(
            raw.clone(),
            scope.clone(),
            0,
            "b",
            "k2",
            300,
            Arc::clone(&barrier),
        ));
        let mut outcomes = vec![
            outcome_name(&first.await.unwrap()),
            outcome_name(&second.await.unwrap()),
        ];
        outcomes.sort();
        assert_eq!(outcomes, ["error:GRAPH_JOIN_REVISION_CONFLICT", "recorded"]);
        let loaded = load_join(&pool, &scope).await.unwrap();
        assert_eq!(loaded.revision, 1);
        assert_eq!(loaded.state.receipts().len(), 1);
        let loser_branch = if loaded.state.branch_received("a") {
            "b"
        } else {
            "a"
        };
        let loser_key = if loser_branch == "b" { "k2" } else { "k1" };
        let (retried, outcome) = receive_attempt(&pool, &scope, 1, loser_branch, loser_key, 310)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(retried.revision, 2);
        assert_eq!(retried.state.receipts().len(), 2);
    })
    .await;
}

#[tokio::test]
async fn resume_after_restart_replays_without_second_release() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        receive_attempt(&pool, &scope, 0, "b", "k2", 210)
            .await
            .unwrap();
        receive_attempt(&pool, &scope, 1, "a", "k1", 220)
            .await
            .unwrap();
        let restarted = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphJoinStore::new();
            let join = store.load(&mut *tx, &scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            join
        };
        assert_eq!(restarted.revision, 2);
        assert_eq!(restarted.status, "pending");
        assert_eq!(restarted.state.pending_branches(), ["c"]);
        let (replayed, outcome) = receive_attempt(&pool, &scope, 0, "b", "k2", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, restarted);
        let (joined, outcome) = receive_attempt(&pool, &scope, 2, "c", "k3", 240)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert_eq!(joined.joined_at, Some(240));
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        let (replayed, outcome) = receive_attempt(&pool, &scope, 2, "c", "k3", 250)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, joined);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
    })
    .await;
}

#[tokio::test]
async fn isolation_between_scopes() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_run(&pool, "company-1", "run-1").await;
        seed_run(&pool, "company-2", "run-1").await;
        let scope_a = join_scope("company-1", "run-1", "join-1", 0);
        let scope_b = join_scope("company-2", "run-1", "join-1", 0);
        for (scope, now) in [(&scope_a, 200), (&scope_b, 210)] {
            let (join, outcome) = fork_attempt(&pool, scope, &["a"], now).await.unwrap();
            assert_eq!(outcome, GraphJoinFork::Forked);
            assert_eq!(join.revision, 0);
        }
        let (joined, outcome) = receive_attempt(&pool, &scope_a, 0, "a", "k1", 220)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        let other = load_join(&pool, &scope_b).await.unwrap();
        assert_eq!(other.revision, 0);
        assert_eq!(other.status, "pending");
        assert!(other.state.receipts().is_empty());
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphJoinStore::new();
            assert_eq!(
                store.list_for_run(&mut *tx, &scope_a).await.unwrap(),
                vec![joined]
            );
            assert_eq!(
                store.list_for_run(&mut *tx, &scope_b).await.unwrap(),
                vec![other]
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        assert_eq!(graph_join_count(&pool, "company-2").await, 1);
    })
    .await;
}

#[tokio::test]
async fn terminal_run_rejects_fork_and_receive() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        sqlx::query(
            "UPDATE workflow_graph_runs SET status='completed',updated_at=150 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let error = business(
            receive_attempt(&pool, &scope, 0, "a", "k1", 300)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        let other = join_scope("company-1", "run-1", "join-2", 0);
        let error = business(
            fork_attempt(&pool, &other, &["a"], 310).await.unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        let loaded = load_join(&pool, &scope).await.unwrap();
        assert_eq!(loaded.revision, 0);
        assert!(loaded.state.receipts().is_empty());
    })
    .await;
}

#[tokio::test]
async fn replay_after_terminal_run() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let (applied, outcome) = receive_attempt(&pool, &scope, 0, "a", "k1", 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        complete_run(&pool, "company-1", "run-1").await;
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        let (replayed, outcome) = fork_attempt(&pool, &scope, &["c", "a", "b"], 220)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Replayed);
        assert_eq!(replayed, applied);
        let (replayed, outcome) = receive_attempt(&pool, &scope, 0, "a", "k1", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, applied);
        let (replayed, outcome) = receive_attempt(&pool, &scope, 999, "a", "k1", 240)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, applied);
        let error = business(
            receive_attempt(&pool, &scope, 1, "b", "k2", 250)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        let other = join_scope("company-1", "run-1", "join-2", 0);
        let error = business(fork_attempt(&pool, &other, &["a"], 260).await.unwrap_err());
        assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        seed_run(&pool, "company-1", "run-2").await;
        let joined_scope = join_scope("company-1", "run-2", "join-1", 0);
        let (forked, outcome) = fork_attempt(&pool, &joined_scope, &["c", "a", "b"], 200)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(forked.revision, 0);
        receive_attempt(&pool, &joined_scope, 0, "a", "k1", 210)
            .await
            .unwrap();
        receive_attempt(&pool, &joined_scope, 1, "b", "k2", 220)
            .await
            .unwrap();
        let (joined, outcome) = receive_attempt(&pool, &joined_scope, 2, "c", "k3", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        complete_run(&pool, "company-1", "run-2").await;
        let joined_row = graph_join_row(&pool, "company-1", "run-2", "join-1", 0).await;
        let (replayed, outcome) = fork_attempt(&pool, &joined_scope, &["b", "a", "c"], 240)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Replayed);
        assert_eq!(replayed, joined);
        let (replayed, outcome) = receive_attempt(&pool, &joined_scope, 0, "c", "k3", 250)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, joined);
        let (replayed, outcome) = receive_attempt(&pool, &joined_scope, 0, "a", "k1", 260)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, joined);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-2", "join-1", 0).await,
            joined_row
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 2);
    })
    .await;
}

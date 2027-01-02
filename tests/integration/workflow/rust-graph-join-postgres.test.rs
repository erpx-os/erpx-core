#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::graph_join::{
    GraphBranchStep, GraphBranchStepAppend, GraphJoin, GraphJoinFork, GraphJoinReceive,
    GraphJoinScope, PgGraphJoinStore,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgPool};
use std::path::Path;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

const OWNER: &str = "owner-1-token-0001";
const OTHER: &str = "owner-2-token-0002";
const LEASE_SPAN: i64 = 600_000;
const VALID_GRAPH_DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"p\",\"kind\":\"split\",\"config\":{\"join\":\"join-1\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"c\",\"kind\":\"task\"},{\"id\":\"join-1\",\"kind\":\"join\"},{\"id\":\"join-2\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"p\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"p\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"p\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"p\",\"to\":\"c\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"a\",\"to\":\"join-1\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"b\",\"to\":\"join-1\",\"kind\":\"next\"},{\"id\":\"e7\",\"from\":\"c\",\"to\":\"join-1\",\"kind\":\"next\"},{\"id\":\"e8\",\"from\":\"join-1\",\"to\":\"join-2\",\"kind\":\"next\"},{\"id\":\"e9\",\"from\":\"join-2\",\"to\":\"e\",\"kind\":\"next\"}]}";

fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn db_now(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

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

fn scoped_join_scope(
    product: &str,
    workflow: &str,
    company_id: &str,
    run_key: &str,
    node_id: &str,
    iteration: u32,
) -> GraphJoinScope {
    GraphJoinScope {
        company: CompanyId::new(company_id).unwrap(),
        product: product.to_owned(),
        workflow: workflow.to_owned(),
        run_key: run_key.to_owned(),
        node_id: node_id.to_owned(),
        iteration,
    }
}

async fn seed_run(pool: &DatabasePool, company_id: &str, run_key: &str) {
    seed_run_in(pool, company_id, "finance", "approve", run_key).await;
}

async fn seed_run_in(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
    run_key: &str,
) {
    GraphDocument::parse(VALID_GRAPH_DOC).unwrap();
    sqlx::query(
        "INSERT INTO workflow_graph_revisions(company_id,product,workflow,version,schema_version,graph_doc,created_by,created_at) \
         VALUES($1,$2,$3,1,1,$4::jsonb,'tester',100) ON CONFLICT DO NOTHING",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(VALID_GRAPH_DOC)
    .execute(pool.raw())
    .await
    .unwrap();
    let lease_until = db_now(pool).await + LEASE_SPAN;
    sqlx::query(
        "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,version,status,lease_fence,lease_token,lease_until,created_at,updated_at) \
         VALUES($1,$2,$3,$4,1,'running',1,$5,$6,100,100)",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(run_key)
    .bind(hash_token(OWNER))
    .bind(lease_until)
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
    graph_join_row_in(
        pool, "finance", "approve", company_id, run_key, node_id, iteration,
    )
    .await
}

async fn graph_join_row_in(
    pool: &DatabasePool,
    product: &str,
    workflow: &str,
    company_id: &str,
    run_key: &str,
    node_id: &str,
    iteration: i64,
) -> Option<GraphJoinRow> {
    let row = sqlx::query_as::<_, (String, i64, i64, Option<i64>, i64, i64)>(
        "SELECT status,revision,version,joined_at,updated_at,jsonb_array_length(state -> 'receipts')::bigint \
         FROM workflow_graph_joins \
         WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND node_id=$5 AND iteration=$6",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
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
    owner_token: &str,
    branches: &[&str],
    now: i64,
) -> Result<(GraphJoin, GraphJoinFork), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store.fork(&mut tx, scope, owner_token, branches, now).await;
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

fn fixture_key(join: &GraphJoin, branch: &str, key: &str) -> String {
    match key {
        "k0" | "k1" | "k2" | "k3" | "k-a" | "k-b" | "kb" => join.state.token(branch),
        _ => key.to_owned(),
    }
}

async fn receive_attempt(
    pool: &DatabasePool,
    scope: &GraphJoinScope,
    owner_token: &str,
    expected_revision: u64,
    branch: &str,
    key: &str,
    now: i64,
) -> Result<(GraphJoin, GraphJoinReceive), Error> {
    let key = match load_attempt(pool, scope).await {
        Ok(Some(join)) => fixture_key(&join, branch, key),
        _ => key.to_owned(),
    };
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store
        .receive(
            &mut tx,
            scope,
            owner_token,
            expected_revision,
            branch,
            &key,
            now,
        )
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
    let join = store.load(&mut tx, scope).await.unwrap();
    tx.rollback().await.unwrap();
    join
}

async fn load_attempt(
    pool: &DatabasePool,
    scope: &GraphJoinScope,
) -> Result<Option<GraphJoin>, Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store.load(&mut tx, scope).await;
    match result {
        Ok(join) => {
            tx.rollback().await.unwrap();
            Ok(join)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn persist_state(pool: &DatabasePool, run_key: &str, state: &str) {
    let updated = sqlx::query(
        "UPDATE workflow_graph_joins \
         SET state=$1::jsonb,revision=revision+1,version=version+1,updated_at=updated_at+1 \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
         AND run_key=$2 AND node_id='join-1' AND iteration=0",
    )
    .bind(state)
    .bind(run_key)
    .execute(pool.raw())
    .await
    .unwrap();
    assert_eq!(updated.rows_affected(), 1);
}

async fn join_snapshot(pool: &DatabasePool, run_key: &str) -> (String, i64, i64, String) {
    sqlx::query_as::<_, (String, i64, i64, String)>(
        "SELECT state::text,revision,version,status FROM workflow_graph_joins \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
         AND run_key=$1 AND node_id='join-1' AND iteration=0",
    )
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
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

async fn seed_direct_steps(
    pool: &DatabasePool,
    scope: &GraphJoinScope,
    branches: &[&str],
    now: i64,
) {
    for branch in branches {
        let key = format!("seed-{}", *branch);
        let (step, outcome) = append_attempt(
            pool,
            scope,
            OWNER,
            branch,
            0,
            &key,
            branch,
            Some(scope.node_id.as_str()),
            &serde_json::json!({"ok": branch}),
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step.branch_id, *branch);
        assert_eq!(step.next_node.as_deref(), Some(scope.node_id.as_str()));
    }
}

async fn seed_parallel_steps(pool: &DatabasePool, scope: &GraphJoinScope, now: i64) {
    for (branch, seq, key, node, next) in [
        ("a", 0, "seed-a1", "a", Some("a2")),
        ("a", 1, "seed-a2", "a2", Some("j")),
        ("b", 0, "seed-b1", "b", Some("j")),
    ] {
        let (step, outcome) = append_attempt(
            pool,
            scope,
            OWNER,
            branch,
            seq,
            key,
            node,
            next,
            &serde_json::json!({"ok": key}),
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step.seq, seq + 1);
        assert_eq!(step.node_id, node);
    }
}

async fn seed_forked(pool: &DatabasePool, run_key: &str) -> GraphJoinScope {
    migrate(pool).await;
    seed_run(pool, "company-1", run_key).await;
    let scope = join_scope("company-1", run_key, "join-1", 0);
    let (join, outcome) = fork_attempt(pool, &scope, OWNER, &["c", "a", "b"], 200)
        .await
        .unwrap();
    assert_eq!(outcome, GraphJoinFork::Forked);
    assert_eq!(join.revision, 0);
    seed_direct_steps(pool, &scope, &["a", "b", "c"], 201).await;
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
        let (first, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "b", "k2", 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(first.revision, 1);
        assert_eq!(first.version, 2);
        assert_eq!(first.state.pending_branches(), ["a", "c"]);
        let (second, outcome) = receive_attempt(&pool, &scope, OWNER, 1, "a", "k1", 220)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(second.revision, 2);
        assert_eq!(second.version, 3);
        assert_eq!(second.state.pending_branches(), ["c"]);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 2, "c", "k3", 230)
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
        let token_a = load_join(&pool, &scope).await.unwrap().state.token("a");
        let (applied, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        let (replayed, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 215)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, applied);
        let (replayed, outcome) = receive_attempt(&pool, &scope, OWNER, 999, "a", "k1", 216)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, applied);
        for (branch, key, expected) in [
            ("a", "k9", 1),
            ("b", token_a.as_str(), 1),
            ("b", "k2", 0),
        ] {
            let error = business(
                receive_attempt(&pool, &scope, OWNER, expected, branch, key, 220)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_REVISION_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert_eq!(load_join(&pool, &scope).await.unwrap(), applied);
        receive_attempt(&pool, &scope, OWNER, 1, "b", "k2", 230)
            .await
            .unwrap();
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 2, "c", "k3", 240)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        let (replayed, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "c", "k3", 250)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, joined);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 3, "ghost", "k9", 260)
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
                receive_attempt(&pool, foreign, OWNER, 0, "a", "k1", 300)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, *code_expected);
            assert_eq!(error.kind, *kind);
        }
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 0, "ghost", "k9", 310)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_BRANCH_UNKNOWN");
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 9, "a", "k1", 320)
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
        let (replayed, outcome) = fork_attempt(&pool, &scope, OWNER, &["b", "a", "c"], 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Replayed);
        assert_eq!(replayed.created_at, 200);
        assert_eq!(replayed.updated_at, 200);
        assert_eq!(replayed.version, 1);
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        let error = business(
            fork_attempt(&pool, &scope, OWNER, &["a", "b"], 220)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let ghost = join_scope("company-1", "run-ghost", "join-1", 0);
        let error = business(
            fork_attempt(&pool, &ghost, OWNER, &["a"], 230)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(load_join(&pool, &ghost).await, None);
        let error = business(
            fork_attempt(&pool, &scope, OWNER, &[], 240)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LIMIT_INVALID");
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        assert_eq!(load_join(&pool, &scope).await.unwrap().created_at, 200);
    })
    .await;
}

struct ReceiveRacedArgs {
    scope: GraphJoinScope,
    owner_token: &'static str,
    expected_revision: u64,
    branch: &'static str,
    key: String,
    now: i64,
    barrier: Arc<tokio::sync::Barrier>,
}

async fn receive_raced(raw: PgPool, args: ReceiveRacedArgs) -> Result<GraphJoinReceive, Error> {
    let ReceiveRacedArgs {
        scope,
        owner_token,
        expected_revision,
        branch,
        key,
        now,
        barrier,
    } = args;
    barrier.wait().await;
    let mut connection = raw.acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store
        .receive(
            &mut tx,
            &scope,
            owner_token,
            expected_revision,
            branch,
            &key,
            now,
        )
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

async fn fork_raced(
    raw: PgPool,
    scope: GraphJoinScope,
    owner_token: &'static str,
    branches: &'static [&'static str],
    now: i64,
    barrier: Arc<tokio::sync::Barrier>,
) -> Result<(GraphJoin, GraphJoinFork), Error> {
    barrier.wait().await;
    let mut connection = raw.acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store
        .fork(&mut tx, &scope, owner_token, branches, now)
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

fn fork_outcome_name(outcome: &Result<(GraphJoin, GraphJoinFork), Error>) -> String {
    match outcome {
        Ok((_, GraphJoinFork::Forked)) => "forked".to_owned(),
        Ok((_, GraphJoinFork::Replayed)) => "replayed".to_owned(),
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
        let token_a = load_join(&pool, &scope).await.unwrap().state.token("a");
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            handles.push(tokio::spawn(receive_raced(
                raw.clone(),
                ReceiveRacedArgs {
                    scope: scope.clone(),
                    owner_token: OWNER,
                    expected_revision: 0,
                    branch: "a",
                    key: token_a.clone(),
                    now: 300,
                    barrier: Arc::clone(&barrier),
                },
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
        assert_eq!(loaded.state.receipts()[0].key(), token_a.as_str());
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_final_receipt_joined_once() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let token_c = load_join(&pool, &scope).await.unwrap().state.token("c");
        receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        receive_attempt(&pool, &scope, OWNER, 1, "b", "k2", 220)
            .await
            .unwrap();
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            handles.push(tokio::spawn(receive_raced(
                raw.clone(),
                ReceiveRacedArgs {
                    scope: scope.clone(),
                    owner_token: OWNER,
                    expected_revision: 2,
                    branch: "c",
                    key: token_c.clone(),
                    now: 300,
                    barrier: Arc::clone(&barrier),
                },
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
async fn concurrent_final_duplicate_and_foreign_receipts_join_once() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let forked = load_join(&pool, &scope).await.unwrap();
        let token_a = forked.state.token("a");
        let token_b = forked.state.token("b");
        let token_c = forked.state.token("c");
        seed_run(&pool, "company-1", "run-2").await;
        receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        receive_attempt(&pool, &scope, OWNER, 1, "b", "k2", 220)
            .await
            .unwrap();
        let foreign_scope = join_scope("company-1", "run-2", "join-1", 0);
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(4));
        let mut handles = Vec::new();
        for (raced_scope, raced_token, expected_revision, branch, key) in [
            (scope.clone(), OWNER, 2, "c", token_c.clone()),
            (scope.clone(), OWNER, 2, "c", token_c.clone()),
            (scope.clone(), OTHER, 2, "c", token_c.clone()),
            (foreign_scope.clone(), OWNER, 0, "a", token_a.clone()),
        ] {
            handles.push(tokio::spawn(receive_raced(
                raw.clone(),
                ReceiveRacedArgs {
                    scope: raced_scope,
                    owner_token: raced_token,
                    expected_revision,
                    branch,
                    key,
                    now: 300,
                    barrier: Arc::clone(&barrier),
                },
            )));
        }
        let mut outcomes = Vec::new();
        for handle in handles {
            outcomes.push(outcome_name(&handle.await.unwrap()));
        }
        outcomes.sort();
        assert_eq!(
            outcomes,
            [
                "error:GRAPH_JOIN_LEASE_STALE",
                "error:GRAPH_JOIN_NOT_FOUND",
                "joined",
                "replayed"
            ]
        );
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
        assert_eq!(
            loaded
                .state
                .receipts()
                .iter()
                .map(|receipt| (receipt.branch(), receipt.key()))
                .collect::<Vec<_>>(),
            [
                ("a", token_a.as_str()),
                ("b", token_b.as_str()),
                ("c", token_c.as_str()),
            ]
        );
        assert_eq!(load_join(&pool, &foreign_scope).await, None);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_different_branches_conflict_then_retry() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let forked = load_join(&pool, &scope).await.unwrap();
        let token_a = forked.state.token("a");
        let token_b = forked.state.token("b");
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let first = tokio::spawn(receive_raced(
            raw.clone(),
            ReceiveRacedArgs {
                scope: scope.clone(),
                owner_token: OWNER,
                expected_revision: 0,
                branch: "a",
                key: token_a.clone(),
                now: 300,
                barrier: Arc::clone(&barrier),
            },
        ));
        let second = tokio::spawn(receive_raced(
            raw.clone(),
            ReceiveRacedArgs {
                scope: scope.clone(),
                owner_token: OWNER,
                expected_revision: 0,
                branch: "b",
                key: token_b.clone(),
                now: 300,
                barrier: Arc::clone(&barrier),
            },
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
        let (retried, outcome) =
            receive_attempt(&pool, &scope, OWNER, 1, loser_branch, loser_key, 310)
                .await
                .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(retried.revision, 2);
        assert_eq!(retried.state.receipts().len(), 2);
    })
    .await;
}

#[tokio::test]
async fn concurrent_same_key_different_branches_conflict_once() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let forked = load_join(&pool, &scope).await.unwrap();
        let token_a = forked.state.token("a");
        let token_b = forked.state.token("b");
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let first = tokio::spawn(receive_raced(
            raw.clone(),
            ReceiveRacedArgs {
                scope: scope.clone(),
                owner_token: OWNER,
                expected_revision: 0,
                branch: "a",
                key: token_a.clone(),
                now: 300,
                barrier: Arc::clone(&barrier),
            },
        ));
        let second = tokio::spawn(receive_raced(
            raw.clone(),
            ReceiveRacedArgs {
                scope: scope.clone(),
                owner_token: OWNER,
                expected_revision: 0,
                branch: "b",
                key: token_b.clone(),
                now: 300,
                barrier: Arc::clone(&barrier),
            },
        ));
        let mut outcomes = vec![
            outcome_name(&first.await.unwrap()),
            outcome_name(&second.await.unwrap()),
        ];
        outcomes.sort();
        assert_eq!(outcomes, ["error:GRAPH_JOIN_REVISION_CONFLICT", "recorded"]);
        let loaded = load_join(&pool, &scope).await.unwrap();
        assert_eq!(loaded.revision, 1);
        assert_eq!(loaded.version, 2);
        assert_eq!(loaded.state.receipts().len(), 1);
        assert_eq!(
            loaded.state.receipts()[0].key(),
            if loaded.state.receipts()[0].branch() == "a" {
                token_a.as_str()
            } else {
                token_b.as_str()
            }
        );
        let winner = if loaded.state.receipts()[0].branch() == "a" {
            "a"
        } else {
            "b"
        };
        let loser = if winner == "a" { "b" } else { "a" };
        let winner_key = if winner == "a" { &token_a } else { &token_b };
        let loser_key = if loser == "a" { &token_a } else { &token_b };
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 1, loser, winner_key, 310)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_REVISION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), loaded);
        let (retried, outcome) = receive_attempt(&pool, &scope, OWNER, 1, loser, loser_key, 320)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(retried.revision, 2);
        assert_eq!(retried.state.receipts().len(), 2);
        assert!(
            retried
                .state
                .receipts()
                .iter()
                .any(|receipt| receipt.branch() == winner && receipt.key() == winner_key.as_str())
        );
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            Some(GraphJoinRow {
                status: "pending".to_owned(),
                revision: 2,
                version: 3,
                joined_at: None,
                updated_at: 320,
                receipts: 2,
            })
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_identical_forks_created_once() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed_run(&pool, "company-1", "run-1").await;
        let scope = join_scope("company-1", "run-1", "join-1", 0);
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let first = tokio::spawn(fork_raced(
            raw.clone(),
            scope.clone(),
            OWNER,
            &["c", "a", "b"],
            300,
            Arc::clone(&barrier),
        ));
        let second = tokio::spawn(fork_raced(
            raw.clone(),
            scope.clone(),
            OWNER,
            &["b", "c", "a"],
            300,
            Arc::clone(&barrier),
        ));
        let first_result = first.await.unwrap();
        let second_result = second.await.unwrap();
        let mut outcomes = vec![
            fork_outcome_name(&first_result),
            fork_outcome_name(&second_result),
        ];
        outcomes.sort();
        assert_eq!(outcomes, ["forked", "replayed"]);
        let first_join = first_result.as_ref().unwrap().0.clone();
        let second_join = second_result.as_ref().unwrap().0.clone();
        assert_eq!(first_join, second_join);
        assert_eq!(first_join.created_at, 300);
        assert_eq!(first_join.updated_at, 300);
        assert_eq!(first_join.version, 1);
        assert_eq!(first_join.revision, 0);
        assert!(first_join.state.receipts().is_empty());
        assert_eq!(load_join(&pool, &scope).await.unwrap(), first_join);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            Some(GraphJoinRow {
                status: "pending".to_owned(),
                revision: 0,
                version: 1,
                joined_at: None,
                updated_at: 300,
                receipts: 0,
            })
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        let (replayed, outcome) = fork_attempt(&pool, &scope, OWNER, &["a", "b", "c"], 310)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Replayed);
        assert_eq!(replayed, first_join);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_conflicting_forks_conflict_once() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed_run(&pool, "company-1", "run-1").await;
        let scope = join_scope("company-1", "run-1", "join-1", 0);
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let first = tokio::spawn(fork_raced(
            raw.clone(),
            scope.clone(),
            OWNER,
            &["a", "b"],
            300,
            Arc::clone(&barrier),
        ));
        let second = tokio::spawn(fork_raced(
            raw.clone(),
            scope.clone(),
            OWNER,
            &["a", "c"],
            300,
            Arc::clone(&barrier),
        ));
        let first_result = first.await.unwrap();
        let second_result = second.await.unwrap();
        let mut outcomes = vec![
            fork_outcome_name(&first_result),
            fork_outcome_name(&second_result),
        ];
        outcomes.sort();
        assert_eq!(outcomes, ["error:GRAPH_JOIN_CONFLICT", "forked"]);
        let loaded = load_join(&pool, &scope).await.unwrap();
        assert_eq!(loaded.version, 1);
        assert_eq!(loaded.revision, 0);
        assert_eq!(loaded.created_at, 300);
        assert_eq!(loaded.updated_at, 300);
        assert!(loaded.state.receipts().is_empty());
        let (winner_branches, loser_branches): ([&str; 2], [&str; 2]) =
            if loaded.state.expected() == ["a", "b"] {
                (["a", "b"], ["a", "c"])
            } else {
                assert_eq!(loaded.state.expected(), ["a", "c"]);
                (["a", "c"], ["a", "b"])
            };
        if let Ok(first) = &first_result {
            assert_eq!(first.0, loaded);
            assert_eq!(first.1, GraphJoinFork::Forked);
        } else if let Ok(second) = &second_result {
            assert_eq!(second.0, loaded);
            assert_eq!(second.1, GraphJoinFork::Forked);
        } else {
            panic!("both forks failed");
        }
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        assert_eq!(
            row_before,
            Some(GraphJoinRow {
                status: "pending".to_owned(),
                revision: 0,
                version: 1,
                joined_at: None,
                updated_at: 300,
                receipts: 0,
            })
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        let (replayed, outcome) = fork_attempt(&pool, &scope, OWNER, &winner_branches, 310)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Replayed);
        assert_eq!(replayed, loaded);
        let error = business(
            fork_attempt(&pool, &scope, OWNER, &loser_branches, 320)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), loaded);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_stale_fork_cannot_change_recorded_receipts() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let forked = load_join(&pool, &scope).await.unwrap();
        let token_a = forked.state.token("a");
        let token_b = forked.state.token("b");
        let token_c = forked.state.token("c");
        receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        let (recorded, outcome) = receive_attempt(&pool, &scope, OWNER, 1, "b", "k2", 220)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(recorded.revision, 2);
        assert_eq!(recorded.status, "pending");
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        assert_eq!(
            row_before,
            Some(GraphJoinRow {
                status: "pending".to_owned(),
                revision: 2,
                version: 3,
                joined_at: None,
                updated_at: 220,
                receipts: 2,
            })
        );
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(4));
        let mut handles = Vec::new();
        for (owner_token, branches) in [
            (OTHER, &["a", "b", "c"] as &[&str]),
            (OTHER, &["a", "b"] as &[&str]),
            (OWNER, &["a", "b", "c"] as &[&str]),
            (OWNER, &["a", "b"] as &[&str]),
        ] {
            handles.push(tokio::spawn(fork_raced(
                raw.clone(),
                scope.clone(),
                owner_token,
                branches,
                300,
                Arc::clone(&barrier),
            )));
        }
        let mut results = Vec::new();
        for handle in handles {
            results.push(handle.await.unwrap());
        }
        let mut outcomes: Vec<String> = results.iter().map(fork_outcome_name).collect();
        outcomes.sort();
        assert_eq!(
            outcomes,
            [
                "error:GRAPH_JOIN_CONFLICT",
                "error:GRAPH_JOIN_LEASE_STALE",
                "error:GRAPH_JOIN_LEASE_STALE",
                "replayed",
            ]
        );
        for result in &results {
            if let Ok((join, outcome)) = result {
                assert_eq!(*outcome, GraphJoinFork::Replayed);
                assert_eq!(join, &recorded);
            }
        }
        let loaded = load_join(&pool, &scope).await.unwrap();
        assert_eq!(loaded, recorded);
        assert_eq!(
            loaded
                .state
                .receipts()
                .iter()
                .map(|receipt| (receipt.branch(), receipt.key()))
                .collect::<Vec<_>>(),
            [("a", token_a.as_str()), ("b", token_b.as_str())]
        );
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 2, "c", "k3", 310)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert_eq!(joined.joined_at, Some(310));
        assert_eq!(
            joined
                .state
                .receipts()
                .iter()
                .map(|receipt| (receipt.branch(), receipt.key()))
                .collect::<Vec<_>>(),
            [
                ("a", token_a.as_str()),
                ("b", token_b.as_str()),
                ("c", token_c.as_str()),
            ]
        );
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 3,
                version: 4,
                joined_at: Some(310),
                updated_at: 310,
                receipts: 3,
            })
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn resume_after_restart_replays_without_second_release() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        receive_attempt(&pool, &scope, OWNER, 0, "b", "k2", 210)
            .await
            .unwrap();
        receive_attempt(&pool, &scope, OWNER, 1, "a", "k1", 220)
            .await
            .unwrap();
        let restarted = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphJoinStore::new();
            let join = store.load(&mut tx, &scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            join
        };
        assert_eq!(restarted.revision, 2);
        assert_eq!(restarted.status, "pending");
        assert_eq!(restarted.state.pending_branches(), ["c"]);
        let (replayed, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "b", "k2", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, restarted);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 2, "c", "k3", 240)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert_eq!(joined.joined_at, Some(240));
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        let (replayed, outcome) = receive_attempt(&pool, &scope, OWNER, 2, "c", "k3", 250)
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
async fn resumed_replayed_final_arrival_releases_join_once() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        receive_attempt(&pool, &scope, OWNER, 1, "b", "k2", 220)
            .await
            .unwrap();
        let steps = load_steps(&pool, &scope, "c").await.unwrap();
        assert_eq!(steps.len(), 1);
        let final_step = steps[0].clone();
        assert_eq!(final_step.seq, 1);
        assert_eq!(final_step.step_key, "seed-c");
        assert_eq!(final_step.lease_fence, 1);
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        let lease_until = db_now(&pool).await + LEASE_SPAN;
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_fence=2,lease_token=$5,lease_until=$6 \
             WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
        )
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(hash_token(OTHER))
        .bind(lease_until)
        .execute(pool.raw())
        .await
        .unwrap();
        let output = serde_json::json!({"ok": "c"});
        let error = business(
            append_attempt(
                &pool, &scope, OWNER, "c", 0, "seed-c", "c", Some("join-1"), &output, 310,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 2, "c", "k3", 311)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        let (replayed_step, outcome) = append_attempt(
            &pool, &scope, OTHER, "c", 0, "seed-c", "c", Some("join-1"), &output, 320,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Replayed);
        assert_eq!(replayed_step, final_step);
        assert_eq!(load_steps(&pool, &scope, "c").await.unwrap(), vec![final_step]);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        let mut releases = 0;
        let (joined, outcome) = receive_attempt(&pool, &scope, OTHER, 2, "c", "k3", 330)
            .await
            .unwrap();
        if outcome == GraphJoinReceive::Joined {
            releases += 1;
        }
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(joined.revision, 3);
        assert_eq!(joined.joined_at, Some(330));
        let joined_row = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        let error = business(
            append_attempt(
                &pool, &scope, OTHER, "c", 0, "seed-c", "c", Some("join-1"), &output, 340,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_BRANCH_RECEIVED");
        assert_eq!(error.kind, FailureKind::Conflict);
        for (expected, branch, key) in [(2u64, "c", "k3"), (0, "a", "k1")] {
            let (replayed, outcome) =
                receive_attempt(&pool, &scope, OTHER, expected, branch, key, 350)
                    .await
                    .unwrap();
            if outcome == GraphJoinReceive::Joined {
                releases += 1;
            }
            assert_eq!(outcome, GraphJoinReceive::Replayed);
            assert_eq!(replayed, joined);
        }
        assert_eq!(releases, 1);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), joined);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            joined_row
        );
        assert_eq!(
            joined_row,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 3,
                version: 4,
                joined_at: Some(330),
                updated_at: 330,
                receipts: 3,
            })
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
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
            let (join, outcome) = fork_attempt(&pool, scope, OWNER, &["a"], now)
                .await
                .unwrap();
            assert_eq!(outcome, GraphJoinFork::Forked);
            assert_eq!(join.revision, 0);
        }
        seed_direct_steps(&pool, &scope_a, &["a"], 211).await;
        seed_direct_steps(&pool, &scope_b, &["a"], 212).await;
        let (joined, outcome) = receive_attempt(&pool, &scope_a, OWNER, 0, "a", "k1", 220)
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
                store.list_for_run(&mut tx, &scope_a).await.unwrap(),
                vec![joined]
            );
            assert_eq!(
                store.list_for_run(&mut tx, &scope_b).await.unwrap(),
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
        let (applied, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        sqlx::query(
            "UPDATE workflow_graph_runs SET status='completed',updated_at=150 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        for caller in [OWNER, OTHER] {
            let error = business(
                receive_attempt(&pool, &scope, caller, 0, "a", "k1", 300)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        }
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 1, "b", "k2", 310)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        for caller in [OWNER, OTHER] {
            let error = business(
                fork_attempt(&pool, &scope, caller, &["c", "a", "b"], 320)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        }
        let other = join_scope("company-1", "run-1", "join-2", 0);
        let error = business(
            fork_attempt(&pool, &other, OWNER, &["a"], 330)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        assert_eq!(load_join(&pool, &other).await, None);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), applied);
    })
    .await;
}

#[tokio::test]
async fn terminal_run_rejects_exact_replay() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let (applied, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        let (replayed, outcome) = fork_attempt(&pool, &scope, OWNER, &["c", "a", "b"], 220)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Replayed);
        assert_eq!(replayed, applied);
        let (replayed, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, applied);
        let (replayed, outcome) = receive_attempt(&pool, &scope, OWNER, 999, "a", "k1", 240)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, applied);
        complete_run(&pool, "company-1", "run-1").await;
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        for caller in [OWNER, OTHER] {
            let error = business(
                fork_attempt(&pool, &scope, caller, &["c", "a", "b"], 250)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        }
        for (caller, expected) in [(OWNER, 0), (OWNER, 999), (OTHER, 0)] {
            let error = business(
                receive_attempt(&pool, &scope, caller, expected, "a", "k1", 260)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        }
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 1, "b", "k2", 270)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        let other = join_scope("company-1", "run-1", "join-2", 0);
        let error = business(
            fork_attempt(&pool, &other, OWNER, &["a"], 280)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        assert_eq!(load_join(&pool, &other).await, None);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        seed_run(&pool, "company-1", "run-2").await;
        let joined_scope = join_scope("company-1", "run-2", "join-1", 0);
        let (forked, outcome) = fork_attempt(&pool, &joined_scope, OWNER, &["c", "a", "b"], 200)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(forked.revision, 0);
        seed_direct_steps(&pool, &joined_scope, &["a", "b", "c"], 201).await;
        receive_attempt(&pool, &joined_scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        receive_attempt(&pool, &joined_scope, OWNER, 1, "b", "k2", 220)
            .await
            .unwrap();
        let (joined, outcome) = receive_attempt(&pool, &joined_scope, OWNER, 2, "c", "k3", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        let (replayed, outcome) = fork_attempt(&pool, &joined_scope, OWNER, &["b", "a", "c"], 235)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Replayed);
        assert_eq!(replayed, joined);
        let (replayed, outcome) = receive_attempt(&pool, &joined_scope, OWNER, 0, "c", "k3", 236)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, joined);
        complete_run(&pool, "company-1", "run-2").await;
        let joined_row = graph_join_row(&pool, "company-1", "run-2", "join-1", 0).await;
        for caller in [OWNER, OTHER] {
            let error = business(
                fork_attempt(&pool, &joined_scope, caller, &["b", "a", "c"], 240)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        }
        for (caller, branch, key) in [(OWNER, "c", "k3"), (OWNER, "a", "k1"), (OTHER, "a", "k1")] {
            let error = business(
                receive_attempt(&pool, &joined_scope, caller, 0, branch, key, 250)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        }
        let error = business(
            receive_attempt(&pool, &joined_scope, "short", 0, "a", "k1", 266)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_INVALID");
        let error = business(
            receive_attempt(&pool, &joined_scope, OWNER, 3, "ghost", "k9", 267)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_TERMINATED");
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-2", "join-1", 0).await,
            joined_row
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn same_key_receipts_isolated_across_workflow_and_product() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_run_in(&pool, "company-1", "finance", "approve", "run-1").await;
        seed_run_in(&pool, "company-1", "finance", "pay", "run-1").await;
        seed_run_in(&pool, "company-1", "billing", "approve", "run-1").await;
        let approve = join_scope("company-1", "run-1", "join-1", 0);
        let pay = scoped_join_scope("finance", "pay", "company-1", "run-1", "join-1", 0);
        let billing = scoped_join_scope("billing", "approve", "company-1", "run-1", "join-1", 0);
        for (scope, now) in [(&approve, 200), (&pay, 210), (&billing, 220)] {
            let (join, outcome) = fork_attempt(&pool, scope, OWNER, &["a", "b"], now)
                .await
                .unwrap();
            assert_eq!(outcome, GraphJoinFork::Forked);
            assert_eq!(join.revision, 0);
            assert_eq!(join.product, scope.product);
            assert_eq!(join.workflow, scope.workflow);
        }
        seed_direct_steps(&pool, &approve, &["a", "b"], 221).await;
        seed_direct_steps(&pool, &pay, &["a", "b"], 222).await;
        seed_direct_steps(&pool, &billing, &["a", "b"], 223).await;
        let (_, outcome) = receive_attempt(&pool, &approve, OWNER, 0, "a", "k1", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        let (pay_first, outcome) = receive_attempt(&pool, &pay, OWNER, 0, "a", "k1", 240)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(pay_first.revision, 1);
        let (billing_first, outcome) = receive_attempt(&pool, &billing, OWNER, 0, "b", "k1", 250)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(billing_first.revision, 1);
        let ghost = scoped_join_scope("billing", "pay", "company-1", "run-1", "join-1", 0);
        let error = business(
            receive_attempt(&pool, &ghost, OWNER, 0, "a", "k1", 260)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        let error = business(
            fork_attempt(&pool, &ghost, OWNER, &["a"], 270)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_RUN_NOT_FOUND");
        assert_eq!(load_join(&pool, &ghost).await, None);
        let (joined, outcome) = receive_attempt(&pool, &approve, OWNER, 1, "b", "k2", 280)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(load_join(&pool, &pay).await.unwrap(), pay_first);
        assert_eq!(load_join(&pool, &billing).await.unwrap(), billing_first);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphJoinStore::new();
            assert_eq!(
                store.list_for_run(&mut tx, &approve).await.unwrap(),
                vec![joined]
            );
            assert_eq!(
                store.list_for_run(&mut tx, &pay).await.unwrap(),
                vec![pay_first]
            );
            assert_eq!(
                store.list_for_run(&mut tx, &billing).await.unwrap(),
                vec![billing_first]
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_join_row_in(
                &pool,
                "finance",
                "approve",
                "company-1",
                "run-1",
                "join-1",
                0
            )
            .await,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 2,
                version: 3,
                joined_at: Some(280),
                updated_at: 280,
                receipts: 2,
            })
        );
        assert_eq!(
            graph_join_row_in(&pool, "finance", "pay", "company-1", "run-1", "join-1", 0).await,
            Some(GraphJoinRow {
                status: "pending".to_owned(),
                revision: 1,
                version: 2,
                joined_at: None,
                updated_at: 240,
                receipts: 1,
            })
        );
        assert_eq!(
            graph_join_row_in(
                &pool,
                "billing",
                "approve",
                "company-1",
                "run-1",
                "join-1",
                0
            )
            .await,
            Some(GraphJoinRow {
                status: "pending".to_owned(),
                revision: 1,
                version: 2,
                joined_at: None,
                updated_at: 250,
                receipts: 1,
            })
        );
        assert_eq!(
            graph_join_row_in(&pool, "billing", "pay", "company-1", "run-1", "join-1", 0).await,
            None
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 3);
    })
    .await;
}

#[tokio::test]
async fn joined_duplicate_branch_conflicting_payload_rejected() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        receive_attempt(&pool, &scope, OWNER, 1, "b", "k2", 220)
            .await
            .unwrap();
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 2, "c", "k3", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(joined.revision, 3);
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        assert_eq!(
            row_before,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 3,
                version: 4,
                joined_at: Some(230),
                updated_at: 230,
                receipts: 3,
            })
        );
        let (replayed, outcome) = receive_attempt(&pool, &scope, OWNER, 3, "a", "k1", 240)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, joined);
        let token_a = joined.state.token("a");
        let token_b = joined.state.token("b");
        for (expected, branch, key) in [
            (3, "a", "k9"),
            (0, "a", "k9"),
            (3, "b", "k9"),
            (3, "c", "k9"),
            (3, "a", token_b.as_str()),
            (3, "b", token_a.as_str()),
            (999, "c", token_a.as_str()),
        ] {
            let error = business(
                receive_attempt(&pool, &scope, OWNER, expected, branch, key, 250)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_REVISION_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(load_join(&pool, &scope).await.unwrap(), joined);
            assert_eq!(
                graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
                row_before
            );
        }
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn duplicate_arrivals_after_join_release_no_second_token() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let forked = load_join(&pool, &scope).await.unwrap();
        let token_a = forked.state.token("a");
        let token_b = forked.state.token("b");
        let token_c = forked.state.token("c");
        let mut releases = 0;
        for (expected, branch, key, now) in [
            (0u64, "a", "k1", 210i64),
            (1, "b", "k2", 220),
            (2, "c", "k3", 230),
        ] {
            let (_, outcome) = receive_attempt(&pool, &scope, OWNER, expected, branch, key, now)
                .await
                .unwrap();
            if outcome == GraphJoinReceive::Joined {
                releases += 1;
            }
        }
        assert_eq!(releases, 1);
        let joined = load_join(&pool, &scope).await.unwrap();
        assert!(joined.state.is_joined());
        assert_eq!(joined.joined_at, Some(230));
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        for (expected, branch, key) in [
            (3u64, "c", "k3"),
            (2, "c", "k3"),
            (3, "a", "k1"),
            (0, "b", "k2"),
            (999, "a", "k1"),
        ] {
            let (replayed, outcome) =
                receive_attempt(&pool, &scope, OWNER, expected, branch, key, 240)
                    .await
                    .unwrap();
            if outcome == GraphJoinReceive::Joined {
                releases += 1;
            }
            assert_eq!(outcome, GraphJoinReceive::Replayed);
            assert_eq!(replayed, joined);
        }
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(4));
        let mut handles = Vec::new();
        for (expected, branch, key) in [
            (2u64, "c", token_c.clone()),
            (3, "c", token_c.clone()),
            (0, "a", token_a.clone()),
            (1, "b", token_b.clone()),
        ] {
            handles.push(tokio::spawn(receive_raced(
                raw.clone(),
                ReceiveRacedArgs {
                    scope: scope.clone(),
                    owner_token: OWNER,
                    expected_revision: expected,
                    branch,
                    key,
                    now: 250,
                    barrier: Arc::clone(&barrier),
                },
            )));
        }
        let mut outcomes = Vec::new();
        for handle in handles {
            outcomes.push(outcome_name(&handle.await.unwrap()));
        }
        outcomes.sort();
        assert_eq!(outcomes, ["replayed", "replayed", "replayed", "replayed"]);
        assert_eq!(releases, 1);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), joined);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn stale_and_foreign_tokens_denied_on_new_and_replay() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let (applied, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(applied.revision, 1);
        let error = business(
            receive_attempt(&pool, &scope, OTHER, 1, "b", "k2", 220)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), applied);
        let error = business(
            receive_attempt(&pool, &scope, OTHER, 0, "a", "k1", 221)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), applied);
        let error = business(
            receive_attempt(&pool, &scope, "short", 1, "b", "k2", 222)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_INVALID");
        let error = business(
            receive_attempt(&pool, &scope, "short", 0, "a", "k1", 223)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_INVALID");
        assert_eq!(load_join(&pool, &scope).await.unwrap(), applied);
        sqlx::query(
            "UPDATE workflow_graph_runs \
             SET lease_until=(extract(epoch FROM clock_timestamp()) * 1000)::bigint - 1000 \
             WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
        )
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .execute(pool.raw())
        .await
        .unwrap();
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 1, "b", "k2", 230)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 231)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), applied);
        let lease_until = db_now(&pool).await + LEASE_SPAN;
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_token=$5,lease_until=$6 \
             WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
        )
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(hash_token(OTHER))
        .bind(lease_until)
        .execute(pool.raw())
        .await
        .unwrap();
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 1, "b", "k2", 240)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 241)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), applied);
        let (replayed, outcome) = receive_attempt(&pool, &scope, OTHER, 0, "a", "k1", 250)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed, applied);
        let (second, outcome) = receive_attempt(&pool, &scope, OTHER, 1, "b", "k2", 260)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(second.revision, 2);
        let (joined, outcome) = receive_attempt(&pool, &scope, OTHER, 2, "c", "k3", 270)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(load_join(&pool, &scope).await.unwrap(), joined);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 3,
                version: 4,
                joined_at: Some(270),
                updated_at: 270,
                receipts: 3,
            })
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn stale_and_foreign_fork_denied_on_create_and_replay() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_run(&pool, "company-1", "run-1").await;
        seed_run(&pool, "company-2", "run-1").await;
        let scope = join_scope("company-1", "run-1", "join-1", 0);
        let foreign_scope = join_scope("company-2", "run-1", "join-1", 0);
        for denied in [&scope, &foreign_scope] {
            let error = business(
                fork_attempt(&pool, denied, OTHER, &["a", "b"], 200)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        let error = business(
            fork_attempt(&pool, &scope, "short", &["a", "b"], 201)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_INVALID");
        assert_eq!(load_join(&pool, &scope).await, None);
        assert_eq!(load_join(&pool, &foreign_scope).await, None);
        assert_eq!(graph_join_count(&pool, "company-1").await, 0);
        assert_eq!(graph_join_count(&pool, "company-2").await, 0);
        let (created, outcome) = fork_attempt(&pool, &scope, OWNER, &["b", "a"], 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(created.revision, 0);
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        let error = business(
            fork_attempt(&pool, &scope, OTHER, &["a", "b"], 220)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = business(
            fork_attempt(&pool, &scope, "short", &["a", "b"], 221)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_INVALID");
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        assert_eq!(load_join(&pool, &scope).await.unwrap(), created);
        sqlx::query(
            "UPDATE workflow_graph_runs \
             SET lease_until=(extract(epoch FROM clock_timestamp()) * 1000)::bigint - 1000 \
             WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
        )
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .execute(pool.raw())
        .await
        .unwrap();
        let second = join_scope("company-1", "run-1", "join-2", 0);
        for denied in [&scope, &second] {
            let error = business(
                fork_attempt(&pool, denied, OWNER, &["a", "b"], 230)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert_eq!(load_join(&pool, &second).await, None);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        let lease_until = db_now(&pool).await + LEASE_SPAN;
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_token=$5,lease_until=$6 \
             WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
        )
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(hash_token(OTHER))
        .bind(lease_until)
        .execute(pool.raw())
        .await
        .unwrap();
        for denied in [&scope, &second] {
            let error = business(
                fork_attempt(&pool, denied, OWNER, &["a", "b"], 240)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert_eq!(load_join(&pool, &second).await, None);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        let (replayed, outcome) = fork_attempt(&pool, &scope, OTHER, &["a", "b"], 250)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Replayed);
        assert_eq!(replayed, created);
        let (_, outcome) = fork_attempt(&pool, &second, OTHER, &["a"], 260)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(graph_join_count(&pool, "company-1").await, 2);
        assert_eq!(graph_join_count(&pool, "company-2").await, 0);
    })
    .await;
}

const PARALLEL_GRAPH_DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"p\",\"kind\":\"split\",\"config\":{\"join\":\"j\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"a2\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"j\",\"kind\":\"join\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"p\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"p\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"p\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"a\",\"to\":\"a2\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"a2\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"b\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e7\",\"from\":\"j\",\"to\":\"e\",\"kind\":\"next\"}]}";

#[tokio::test]
async fn split_revision_parallel_two_branches_one_release_after_restart() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let document = GraphDocument::parse(PARALLEL_GRAPH_DOC).unwrap();
        let canonical = document.encode().unwrap();
        assert_eq!(GraphDocument::parse(&canonical).unwrap(), document);
        assert!(canonical.contains("\"kind\":\"split\""));
        assert!(canonical.contains("\"kind\":\"join\""));
        assert_eq!(document.join_target("p"), Some("j"));
        sqlx::query(
            "INSERT INTO workflow_graph_revisions(company_id,product,workflow,version,schema_version,graph_doc,created_by,created_at) \
             VALUES('company-1','finance','approve',1,1,$1::jsonb,'tester',100)",
        )
        .bind(&canonical)
        .execute(pool.raw())
        .await
        .unwrap();
        let stored: String = sqlx::query_scalar(
            "SELECT graph_doc::text FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND version=1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(GraphDocument::parse(&stored).unwrap(), document);
        let lease_until = db_now(&pool).await + LEASE_SPAN;
        sqlx::query(
            "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,version,status,lease_fence,lease_token,lease_until,created_at,updated_at) \
             VALUES('company-1','finance','approve','run-split',1,'running',1,$1,$2,100,100)",
        )
        .bind(hash_token(OWNER))
        .bind(lease_until)
        .execute(pool.raw())
        .await
        .unwrap();
        let scope = join_scope("company-1", "run-split", "j", 0);
        let (forked, outcome) = fork_attempt(&pool, &scope, OWNER, &["b", "a"], 200)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(forked.state.expected(), ["a", "b"]);
        assert_eq!(forked.revision, 0);
        let error = business(
            fork_attempt(&pool, &scope, OTHER, &["a", "b"], 205)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = business(
            receive_attempt(&pool, &scope, OTHER, 0, "a", "k-a", 206)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), forked);
        seed_parallel_steps(&pool, &scope, 207).await;
        let mut releases = 0;
        let (first, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 210)
            .await
            .unwrap();
        if outcome == GraphJoinReceive::Joined {
            releases += 1;
        }
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(first.revision, 1);
        assert_eq!(first.state.pending_branches(), ["b"]);
        let restarted = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphJoinStore::new();
            let join = store.load(&mut tx, &scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            join
        };
        assert_eq!(restarted, first);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 1, "b", "k-b", 220)
            .await
            .unwrap();
        if outcome == GraphJoinReceive::Joined {
            releases += 1;
        }
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(joined.joined_at, Some(220));
        let row_before = graph_join_row(&pool, "company-1", "run-split", "j", 0).await;
        for (expected, branch, key) in [(1u64, "b", "k-b"), (0, "a", "k-a")] {
            let (replayed, outcome) =
                receive_attempt(&pool, &scope, OWNER, expected, branch, key, 230)
                    .await
                    .unwrap();
            if outcome == GraphJoinReceive::Joined {
                releases += 1;
            }
            assert_eq!(outcome, GraphJoinReceive::Replayed);
            assert_eq!(replayed, joined);
        }
        assert_eq!(releases, 1);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-split", "j", 0).await,
            row_before
        );
        assert_eq!(
            row_before,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 2,
                version: 3,
                joined_at: Some(220),
                updated_at: 220,
                receipts: 2,
            })
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

const DIRECT_GRAPH_DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"p\",\"kind\":\"split\",\"config\":{\"join\":\"j\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"j\",\"kind\":\"join\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"p\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"p\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"p\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"a\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"b\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"j\",\"to\":\"e\",\"kind\":\"next\"}]}";

#[tokio::test]
async fn direct_two_branch_one_step_releases_once_after_restart() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let document = GraphDocument::parse(DIRECT_GRAPH_DOC).unwrap();
        let canonical = document.encode().unwrap();
        assert_eq!(GraphDocument::parse(&canonical).unwrap(), document);
        assert!(canonical.contains("\"kind\":\"split\""));
        assert!(canonical.contains("\"kind\":\"join\""));
        assert_eq!(document.join_target("p"), Some("j"));
        sqlx::query(
            "INSERT INTO workflow_graph_revisions(company_id,product,workflow,version,schema_version,graph_doc,created_by,created_at) \
             VALUES('company-1','finance','approve',1,1,$1::jsonb,'tester',100)",
        )
        .bind(&canonical)
        .execute(pool.raw())
        .await
        .unwrap();
        let stored: String = sqlx::query_scalar(
            "SELECT graph_doc::text FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND version=1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(GraphDocument::parse(&stored).unwrap(), document);
        let lease_until = db_now(&pool).await + LEASE_SPAN;
        sqlx::query(
            "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,version,status,lease_fence,lease_token,lease_until,created_at,updated_at) \
             VALUES('company-1','finance','approve','run-direct',1,'running',1,$1,$2,100,100)",
        )
        .bind(hash_token(OWNER))
        .bind(lease_until)
        .execute(pool.raw())
        .await
        .unwrap();
        let scope = join_scope("company-1", "run-direct", "j", 0);
        let (forked, outcome) = fork_attempt(&pool, &scope, OWNER, &["b", "a"], 200)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(forked.state.expected(), ["a", "b"]);
        assert_eq!(forked.revision, 0);
        let error = business(
            fork_attempt(&pool, &scope, OTHER, &["a", "b"], 205)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = business(
            receive_attempt(&pool, &scope, OTHER, 0, "a", "k-a", 206)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_LEASE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), forked);
        seed_direct_steps(&pool, &scope, &["a", "b"], 207).await;
        let mut releases = 0;
        let (first, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 210)
            .await
            .unwrap();
        if outcome == GraphJoinReceive::Joined {
            releases += 1;
        }
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(first.revision, 1);
        assert_eq!(first.state.pending_branches(), ["b"]);
        let restarted = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphJoinStore::new();
            let join = store.load(&mut tx, &scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            join
        };
        assert_eq!(restarted, first);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 1, "b", "k-b", 220)
            .await
            .unwrap();
        if outcome == GraphJoinReceive::Joined {
            releases += 1;
        }
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(joined.joined_at, Some(220));
        let row_before = graph_join_row(&pool, "company-1", "run-direct", "j", 0).await;
        for (expected, branch, key) in [(1u64, "b", "k-b"), (0, "a", "k-a")] {
            let (replayed, outcome) =
                receive_attempt(&pool, &scope, OWNER, expected, branch, key, 230)
                    .await
                    .unwrap();
            if outcome == GraphJoinReceive::Joined {
                releases += 1;
            }
            assert_eq!(outcome, GraphJoinReceive::Replayed);
            assert_eq!(replayed, joined);
        }
        assert_eq!(releases, 1);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-direct", "j", 0).await,
            row_before
        );
        assert_eq!(
            row_before,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 2,
                version: 3,
                joined_at: Some(220),
                updated_at: 220,
                receipts: 2,
            })
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

async fn seed_parallel(pool: &DatabasePool, company_id: &str, run_key: &str) {
    let document = GraphDocument::parse(PARALLEL_GRAPH_DOC).unwrap();
    let canonical = document.encode().unwrap();
    sqlx::query(
        "INSERT INTO workflow_graph_revisions(company_id,product,workflow,version,schema_version,graph_doc,created_by,created_at) \
         VALUES($1,'finance','approve',1,1,$2::jsonb,'tester',100) ON CONFLICT DO NOTHING",
    )
    .bind(company_id)
    .bind(&canonical)
    .execute(pool.raw())
    .await
    .unwrap();
    let lease_until = db_now(pool).await + LEASE_SPAN;
    sqlx::query(
        "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,version,status,lease_fence,lease_token,lease_until,created_at,updated_at) \
         VALUES($1,'finance','approve',$2,1,'running',1,$3,$4,100,100)",
    )
    .bind(company_id)
    .bind(run_key)
    .bind(hash_token(OWNER))
    .bind(lease_until)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_parallel_fork(pool: &DatabasePool, run_key: &str) -> GraphJoinScope {
    migrate(pool).await;
    seed_parallel(pool, "company-1", run_key).await;
    let scope = join_scope("company-1", run_key, "j", 0);
    let (_, outcome) = fork_attempt(pool, &scope, OWNER, &["b", "a"], 200)
        .await
        .unwrap();
    assert_eq!(outcome, GraphJoinFork::Forked);
    scope
}

#[allow(clippy::too_many_arguments)]
async fn append_attempt(
    pool: &DatabasePool,
    scope: &GraphJoinScope,
    owner_token: &str,
    branch_id: &str,
    expected_seq: i64,
    step_key: &str,
    node_id: &str,
    next_node: Option<&str>,
    output: &Value,
    now: i64,
) -> Result<(GraphBranchStep, GraphBranchStepAppend), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store
        .append_branch_step(
            &mut tx,
            scope,
            owner_token,
            branch_id,
            expected_seq,
            step_key,
            node_id,
            next_node,
            output,
            now,
        )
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

async fn load_steps(
    pool: &DatabasePool,
    scope: &GraphJoinScope,
    branch_id: &str,
) -> Result<Vec<GraphBranchStep>, Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store.load_branch_steps(&mut tx, scope, branch_id).await;
    match result {
        Ok(steps) => {
            tx.rollback().await.unwrap();
            Ok(steps)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

fn assert_business(error: Error, code: &str, kind: FailureKind) {
    let error = business(error);
    assert_eq!(error.code, code);
    assert_eq!(error.kind, kind);
}

fn assert_sql_error(error: &sqlx::Error, code: &str, needle: &str) {
    assert_eq!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some(code),
        "{error}"
    );
    assert!(format!("{error}").contains(needle), "{error}");
}

async fn mutate_step(pool: &DatabasePool, statement: &'static str) -> Result<u64, sqlx::Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = sqlx::query(statement).execute(&mut *tx).await;
    match result {
        Ok(outcome) => {
            tx.rollback().await.unwrap();
            Ok(outcome.rows_affected())
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn append_raw(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    join_id: &str,
    iteration: i64,
    branch_id: &str,
    seq: i64,
    step_key: &str,
    node_id: &str,
    next_node: Option<&str>,
    lease_fence: i64,
    created_at: i64,
) -> Result<u64, sqlx::Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = sqlx::query(
        "INSERT INTO workflow_graph_branch_steps(company_id,product,workflow,run_key,join_id,iteration,branch_id,seq,step_key,node_id,next_node,output,lease_fence,created_at) \
         VALUES($1,'finance','approve',$2,$3,$4,$5,$6,$7,$8,$9,'{}'::jsonb,$10,$11)",
    )
    .bind(company_id)
    .bind(run_key)
    .bind(join_id)
    .bind(iteration)
    .bind(branch_id)
    .bind(seq)
    .bind(step_key)
    .bind(node_id)
    .bind(next_node)
    .bind(lease_fence)
    .bind(created_at)
    .execute(&mut *tx)
    .await;
    match result {
        Ok(outcome) => {
            tx.commit().await.unwrap();
            Ok(outcome.rows_affected())
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn branch_steps(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    join_id: &str,
    iteration: i64,
    branch_id: &str,
) -> Vec<(i64, String, String, Option<String>, i64)> {
    sqlx::query_as::<_, (i64, String, String, Option<String>, i64)>(
        "SELECT seq,step_key,node_id,next_node,lease_fence FROM workflow_graph_branch_steps \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' AND run_key=$2 AND join_id=$3 AND iteration=$4 AND branch_id=$5 \
         ORDER BY seq",
    )
    .bind(company_id)
    .bind(run_key)
    .bind(join_id)
    .bind(iteration)
    .bind(branch_id)
    .fetch_all(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn branch_steps_store_append_load_continuity_foreign_and_stale_denied() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_parallel_fork(&pool, "run-1").await;
        seed_parallel(&pool, "company-1", "run-2").await;
        seed_parallel(&pool, "company-2", "run-1").await;
        let out1 = serde_json::json!({"ok": true});
        let out2 = serde_json::json!({"ok": 2});
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "a",
                0,
                "s1",
                "a",
                Some("j"),
                &out1,
                300,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert!(load_steps(&pool, &scope, "a").await.unwrap().is_empty());
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "a",
                0,
                "s1",
                "a2",
                Some("j"),
                &out1,
                301,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert!(load_steps(&pool, &scope, "a").await.unwrap().is_empty());
        let (first, outcome) = append_attempt(
            &pool,
            &scope,
            OWNER,
            "a",
            0,
            "s1",
            "a",
            Some("a2"),
            &out1,
            310,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(
            first,
            GraphBranchStep {
                company: CompanyId::new("company-1").unwrap(),
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                run_key: "run-1".to_owned(),
                join_id: "j".to_owned(),
                iteration: 0,
                branch_id: "a".to_owned(),
                seq: 1,
                step_key: "s1".to_owned(),
                node_id: "a".to_owned(),
                next_node: Some("a2".to_owned()),
                output: out1.clone(),
                lease_fence: 1,
                created_at: 310,
            }
        );
        let (second, outcome) = append_attempt(
            &pool,
            &scope,
            OWNER,
            "a",
            1,
            "s2",
            "a2",
            Some("j"),
            &out2,
            320,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(second.seq, 2);
        assert_eq!(second.join_id, "j");
        assert_eq!(second.iteration, 0);
        assert_eq!(second.branch_id, "a");
        assert_eq!(
            load_steps(&pool, &scope, "a").await.unwrap(),
            vec![first.clone(), second.clone()]
        );
        assert!(load_steps(&pool, &scope, "b").await.unwrap().is_empty());
        assert_eq!(
            branch_steps(&pool, "company-1", "run-1", "j", 0, "a").await,
            [
                (1, "s1".to_owned(), "a".to_owned(), Some("a2".to_owned()), 1),
                (2, "s2".to_owned(), "a2".to_owned(), Some("j".to_owned()), 1),
            ]
        );
        let (replayed, outcome) = append_attempt(
            &pool,
            &scope,
            OWNER,
            "a",
            0,
            "s1",
            "a",
            Some("a2"),
            &out1,
            330,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Replayed);
        assert_eq!(replayed, first);
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "a",
                0,
                "s1",
                "a",
                Some("a2"),
                &out2,
                331,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_STEP_CONFLICT",
            FailureKind::Conflict,
        );
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "a",
                5,
                "s1",
                "a",
                Some("a2"),
                &out1,
                332,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_STEP_CURSOR_CONFLICT",
            FailureKind::Conflict,
        );
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "a",
                5,
                "s3",
                "a2",
                Some("j"),
                &out1,
                333,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_STEP_CURSOR_CONFLICT",
            FailureKind::Conflict,
        );
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "a",
                2,
                "s3",
                "a",
                Some("a2"),
                &out1,
                334,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert_eq!(
            load_steps(&pool, &scope, "a").await.unwrap(),
            vec![first.clone(), second.clone()]
        );
        let (seeded_b, outcome) = append_attempt(
            &pool,
            &scope,
            OWNER,
            "b",
            0,
            "sb0",
            "b",
            Some("j"),
            &out1,
            339,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(seeded_b.seq, 1);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "b", "kb", 340)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(joined.revision, 1);
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "b",
                0,
                "sb0",
                "b",
                Some("j"),
                &out1,
                341,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_BRANCH_RECEIVED",
            FailureKind::Conflict,
        );
        assert_eq!(
            load_steps(&pool, &scope, "b").await.unwrap(),
            vec![seeded_b.clone()]
        );
        assert_eq!(
            branch_steps(&pool, "company-1", "run-1", "j", 0, "b").await,
            [(1, "sb0".to_owned(), "b".to_owned(), Some("j".to_owned()), 1)]
        );
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "b",
                1,
                "sb1",
                "b",
                Some("j"),
                &out1,
                341,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert_eq!(
            load_steps(&pool, &scope, "b").await.unwrap(),
            vec![seeded_b.clone()]
        );
        let cases = [
            (
                join_scope("company-2", "run-1", "j", 0),
                "GRAPH_JOIN_NOT_FOUND",
                FailureKind::NotFound,
            ),
            (
                join_scope("company-1", "run-2", "j", 0),
                "GRAPH_JOIN_NOT_FOUND",
                FailureKind::NotFound,
            ),
            (
                join_scope("company-1", "run-1", "j", 1),
                "GRAPH_JOIN_NOT_FOUND",
                FailureKind::NotFound,
            ),
            (
                join_scope("company-1", "run-1", "join-1", 0),
                "GRAPH_JOIN_NOT_FOUND",
                FailureKind::NotFound,
            ),
            (
                join_scope("company-1", "run-ghost", "j", 0),
                "GRAPH_JOIN_RUN_NOT_FOUND",
                FailureKind::NotFound,
            ),
            (
                scoped_join_scope("billing", "approve", "company-1", "run-1", "j", 0),
                "GRAPH_JOIN_RUN_NOT_FOUND",
                FailureKind::NotFound,
            ),
        ];
        for (foreign, code, kind) in &cases {
            assert_business(
                append_attempt(
                    &pool,
                    foreign,
                    OWNER,
                    "a",
                    0,
                    "sx",
                    "a",
                    Some("a2"),
                    &out1,
                    350,
                )
                .await
                .unwrap_err(),
                code,
                *kind,
            );
        }
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "ghost",
                0,
                "sx",
                "a",
                Some("a2"),
                &out1,
                351,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert_business(
            load_steps(&pool, &scope, "ghost").await.unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert_business(
            load_steps(&pool, &cases[0].0, "a").await.unwrap_err(),
            "GRAPH_JOIN_NOT_FOUND",
            FailureKind::NotFound,
        );
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OTHER,
                "a",
                2,
                "s3",
                "a2",
                Some("j"),
                &out1,
                360,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_LEASE_STALE",
            FailureKind::Conflict,
        );
        assert_business(
            append_attempt(
                &pool,
                &scope,
                "short",
                "a",
                2,
                "s3",
                "a2",
                Some("j"),
                &out1,
                361,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        sqlx::query(
            "UPDATE workflow_graph_runs \
             SET lease_until=(extract(epoch FROM clock_timestamp()) * 1000)::bigint - 1000 \
             WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
        )
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "a",
                2,
                "s3",
                "a2",
                Some("j"),
                &out1,
                362,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_LEASE_STALE",
            FailureKind::Conflict,
        );
        let lease_until = db_now(&pool).await + LEASE_SPAN;
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_until=$5 \
             WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
        )
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(lease_until)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OTHER,
                "a",
                2,
                "s3",
                "a2",
                Some("j"),
                &out1,
                363,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_LEASE_STALE",
            FailureKind::Conflict,
        );
        assert_eq!(
            load_steps(&pool, &scope, "a").await.unwrap(),
            vec![first.clone(), second.clone()]
        );
        assert_eq!(
            load_steps(&pool, &scope, "b").await.unwrap(),
            vec![seeded_b]
        );
        assert_eq!(load_join(&pool, &scope).await.unwrap(), joined);
        complete_run(&pool, "company-1", "run-1").await;
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "a",
                2,
                "s3",
                "a2",
                Some("j"),
                &out1,
                370,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_RUN_TERMINATED",
            FailureKind::InvalidInput,
        );
        assert_eq!(
            load_steps(&pool, &scope, "a").await.unwrap(),
            vec![first, second]
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn branch_steps_raw_guard_continuity_fence_immutable_and_foreign_denied() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_parallel_fork(&pool, "run-1").await;
        seed_parallel(&pool, "company-1", "run-2").await;
        seed_parallel(&pool, "company-2", "run-1").await;
        assert_eq!(
            append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "a",
                1,
                "s1",
                "a",
                Some("a2"),
                1,
                300
            )
            .await
            .unwrap(),
            1
        );
        assert_eq!(
            append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "a",
                2,
                "s2",
                "a2",
                Some("j"),
                1,
                310
            )
            .await
            .unwrap(),
            1
        );
        let rows = [
            (1, "s1".to_owned(), "a".to_owned(), Some("a2".to_owned()), 1),
            (2, "s2".to_owned(), "a2".to_owned(), Some("j".to_owned()), 1),
        ];
        assert_eq!(
            branch_steps(&pool, "company-1", "run-1", "j", 0, "a").await,
            rows
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "a",
                4,
                "s4",
                "j",
                None,
                1,
                320,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_SEQUENCE_INVALID",
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "a",
                2,
                "sx",
                "a2",
                Some("j"),
                1,
                320,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_SEQUENCE_INVALID",
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "a",
                0,
                "s0",
                "a",
                Some("a2"),
                1,
                320,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_SEQUENCE_INVALID",
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "a",
                3,
                "s1",
                "a2",
                Some("j"),
                1,
                320,
            )
            .await
            .unwrap_err(),
            "23505",
            "duplicate key value violates unique constraint",
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "a",
                3,
                "s3",
                "a2",
                Some("j"),
                2,
                320,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_STALE_FENCE",
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "ghost",
                1,
                "sg",
                "a",
                Some("a2"),
                1,
                320,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_BRANCH_UNKNOWN",
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-2",
                "run-1",
                "j",
                0,
                "a",
                1,
                "s1",
                "a",
                Some("a2"),
                1,
                320,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_JOIN_NOT_FOUND",
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-2",
                "j",
                0,
                "a",
                1,
                "s1",
                "a",
                Some("a2"),
                1,
                320,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_JOIN_NOT_FOUND",
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                1,
                "a",
                1,
                "s1",
                "a",
                Some("a2"),
                1,
                320,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_JOIN_NOT_FOUND",
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-1",
                "ghost",
                0,
                "a",
                1,
                "s1",
                "a",
                Some("a2"),
                1,
                320,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_JOIN_NOT_FOUND",
        );
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-ghost",
                "j",
                0,
                "a",
                1,
                "s1",
                "a",
                Some("a2"),
                1,
                320,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_RUN_NOT_FOUND",
        );
        assert_eq!(
            branch_steps(&pool, "company-1", "run-1", "j", 0, "a").await,
            rows
        );
        sqlx::query(
            "UPDATE workflow_graph_runs \
             SET lease_until=(extract(epoch FROM clock_timestamp()) * 1000)::bigint - 1000 \
             WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
        )
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "a",
                3,
                "s3",
                "a2",
                Some("j"),
                1,
                330,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_LEASE_STALE",
        );
        let lease_until = db_now(&pool).await + LEASE_SPAN;
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_until=$5 \
             WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
        )
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(lease_until)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "b",
                1,
                "sb0",
                "b",
                Some("j"),
                1,
                339
            )
            .await
            .unwrap(),
            1
        );
        receive_attempt(&pool, &scope, OWNER, 0, "b", "kb", 340)
            .await
            .unwrap();
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-1",
                "j",
                0,
                "b",
                2,
                "sb1",
                "b",
                Some("j"),
                1,
                341,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_BRANCH_RECEIVED",
        );
        assert_eq!(
            branch_steps(&pool, "company-1", "run-1", "j", 0, "b").await,
            [(1, "sb0".to_owned(), "b".to_owned(), Some("j".to_owned()), 1)]
        );
        assert!(
            branch_steps(&pool, "company-2", "run-1", "j", 0, "a")
                .await
                .is_empty()
        );
        let update = mutate_step(
            &pool,
            "UPDATE workflow_graph_branch_steps SET node_id='x' \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND join_id='j' AND iteration=0 AND branch_id='a' AND seq=1",
        )
        .await
        .unwrap_err();
        assert_sql_error(&update, "23514", "WORKFLOW_GRAPH_BRANCH_STEP_IMMUTABLE");
        let delete = mutate_step(
            &pool,
            "DELETE FROM workflow_graph_branch_steps \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND join_id='j' AND iteration=0 AND branch_id='a' AND seq=1",
        )
        .await
        .unwrap_err();
        assert_sql_error(&delete, "23514", "WORKFLOW_GRAPH_BRANCH_STEP_IMMUTABLE");
        assert_eq!(
            branch_steps(&pool, "company-1", "run-1", "j", 0, "a").await,
            rows
        );
        assert_eq!(load_steps(&pool, &scope, "a").await.unwrap().len(), 2);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

async fn join_state_snapshot(pool: &DatabasePool, run_key: &str) -> (String, i64, i64, String) {
    sqlx::query_as::<_, (String, i64, i64, String)>(
        "SELECT state::text,revision,version,status FROM workflow_graph_joins \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
         AND run_key=$1 AND node_id='j' AND iteration=0",
    )
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn branch_step_guard_malformed_join_state_appends_roll_back() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let cases = [
            (
                "scope_scalar",
                "run-scope-scalar",
                r#"{"version":1,"scope":"company-1","expected":["a","b"],"receipts":[{"branch":"a","key":"k1"}],"revision":1,"status":"pending"}"#,
            ),
            (
                "scope_tenant_number",
                "run-scope-tenant-number",
                r#"{"version":1,"scope":{"tenantId":42,"runId":"run-scope-tenant-number","nodeId":"j","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1"}],"revision":1,"status":"pending"}"#,
            ),
            (
                "scope_iteration_string",
                "run-scope-iteration-string",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-scope-iteration-string","nodeId":"j","iteration":"0"},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1"}],"revision":1,"status":"pending"}"#,
            ),
            (
                "receipt_scalar",
                "run-receipt-scalar",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-receipt-scalar","nodeId":"j","iteration":0},"expected":["a","b"],"receipts":["k1"],"revision":1,"status":"pending"}"#,
            ),
            (
                "receipt_branch_number",
                "run-receipt-branch-number",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-receipt-branch-number","nodeId":"j","iteration":0},"expected":["a","b"],"receipts":[{"branch":7,"key":"k1"}],"revision":1,"status":"pending"}"#,
            ),
            (
                "receipt_key_object",
                "run-receipt-key-object",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-receipt-key-object","nodeId":"j","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":{"v":"k1"}}],"revision":1,"status":"pending"}"#,
            ),
        ];
        for (label, run_key, state) in cases {
            seed_parallel(&pool, "company-1", run_key).await;
            let scope = join_scope("company-1", run_key, "j", 0);
            let (_, outcome) = fork_attempt(&pool, &scope, OWNER, &["b", "a"], 200)
                .await
                .unwrap();
            assert_eq!(outcome, GraphJoinFork::Forked, "{label}");
            let updated = sqlx::query(
                "UPDATE workflow_graph_joins \
                 SET state=$1::jsonb,revision=revision+1,version=version+1,updated_at=updated_at+1 \
                 WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
                 AND run_key=$2 AND node_id='j' AND iteration=0",
            )
            .bind(state)
            .bind(run_key)
            .execute(pool.raw())
            .await
            .unwrap();
            assert_eq!(updated.rows_affected(), 1, "{label}");
            let before = join_state_snapshot(&pool, run_key).await;
            assert_sql_error(
                &append_raw(
                    &pool, "company-1", run_key, "j", 0, "b", 1, "s1", "b", Some("j"), 1, 300,
                )
                .await
                .unwrap_err(),
                "23514",
                "WORKFLOW_GRAPH_BRANCH_STEP_JOIN_STATE_INVALID",
            );
            assert_eq!(join_state_snapshot(&pool, run_key).await, before, "{label}");
            assert!(
                branch_steps(&pool, "company-1", run_key, "j", 0, "b")
                    .await
                    .is_empty(),
                "{label}"
            );
        }
        assert_eq!(graph_join_count(&pool, "company-1").await, 6);
    })
    .await;
}

#[tokio::test]
async fn receive_without_complete_pinned_branch_steps_denied() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_parallel_fork(&pool, "run-1").await;
        let forked = load_join(&pool, &scope).await.unwrap();
        for branch in ["a", "b"] {
            assert_business(
                receive_attempt(&pool, &scope, OWNER, 0, branch, "k0", 300)
                    .await
                    .unwrap_err(),
                "GRAPH_JOIN_STEP_INVALID",
                FailureKind::InvalidInput,
            );
        }
        assert_eq!(load_join(&pool, &scope).await.unwrap(), forked);
        assert!(load_steps(&pool, &scope, "a").await.unwrap().is_empty());
        assert!(load_steps(&pool, &scope, "b").await.unwrap().is_empty());
        let out = serde_json::json!({"ok": true});
        let (partial, outcome) = append_attempt(
            &pool,
            &scope,
            OWNER,
            "a",
            0,
            "s1",
            "a",
            Some("a2"),
            &out,
            301,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_business(
            receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 302)
                .await
                .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert_business(
            receive_attempt(&pool, &scope, OWNER, 0, "b", "k-b", 303)
                .await
                .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert_eq!(load_join(&pool, &scope).await.unwrap(), forked);
        let (second, outcome) = append_attempt(
            &pool,
            &scope,
            OWNER,
            "a",
            1,
            "s2",
            "a2",
            Some("j"),
            &out,
            304,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(second.seq, 2);
        let (only_b, outcome) = append_attempt(
            &pool,
            &scope,
            OWNER,
            "b",
            0,
            "sb1",
            "b",
            Some("j"),
            &out,
            305,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(only_b.next_node.as_deref(), Some("j"));
        let (first, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 306)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(first.revision, 1);
        assert_eq!(first.state.pending_branches(), ["b"]);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 1, "b", "k-b", 307)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(joined.joined_at, Some(307));
        assert_eq!(
            load_steps(&pool, &scope, "a").await.unwrap(),
            vec![partial, second]
        );
        assert_eq!(load_steps(&pool, &scope, "b").await.unwrap(), vec![only_b]);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn branch_steps_append_after_first_receipt_completes_two_branch_join() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_parallel_fork(&pool, "run-1").await;
        let out = serde_json::json!({"ok": true});
        let (a1, outcome) = append_attempt(
            &pool, &scope, OWNER, "a", 0, "s1", "a", Some("a2"), &out, 301,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        let (a2, outcome) = append_attempt(
            &pool, &scope, OWNER, "a", 1, "s2", "a2", Some("j"), &out, 302,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(a2.seq, 2);
        let (first, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 303)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(first.revision, 1);
        assert_eq!(first.state.pending_branches(), ["b"]);
        assert_eq!(first.state.receipts().len(), 1);
        assert_eq!(first.state.receipts()[0].branch(), "a");
        let (b1, outcome) = append_attempt(
            &pool, &scope, OWNER, "b", 0, "sb1", "b", Some("j"), &out, 304,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(b1.seq, 1);
        assert_eq!(b1.branch_id, "b");
        assert_eq!(b1.next_node.as_deref(), Some("j"));
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 1, "b", "k-b", 305)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(joined.joined_at, Some(305));
        assert_eq!(load_steps(&pool, &scope, "a").await.unwrap(), vec![a1, a2]);
        assert_eq!(load_steps(&pool, &scope, "b").await.unwrap(), vec![b1]);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "j", 0).await,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 2,
                version: 3,
                joined_at: Some(305),
                updated_at: 305,
                receipts: 2,
            })
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn branch_step_guard_foreign_receipt_instance_rejected_in_sql() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let cases = [
            (
                "foreign_distinct_instance",
                "run-foreign-instance",
                ["b", "a"],
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-foreign-instance","nodeId":"j","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1","instance":"instance00000001"},{"branch":"b","key":"k2","instance":"instance00000002"}],"revision":2,"status":"joined"}"#,
                2_i64,
                "a",
            ),
            (
                "instance_with_space",
                "run-instance-space",
                ["b", "a"],
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-instance-space","nodeId":"j","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1","instance":"has space"}],"revision":1,"status":"pending"}"#,
                1_i64,
                "b",
            ),
            (
                "missing_instance",
                "run-instance-missing",
                ["b", "a"],
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-instance-missing","nodeId":"j","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1"}],"revision":1,"status":"pending"}"#,
                1_i64,
                "b",
            ),
        ];
        for (label, run_key, branches, state, revision, append_branch) in cases {
            seed_parallel(&pool, "company-1", run_key).await;
            let scope = join_scope("company-1", run_key, "j", 0);
            let (_, outcome) = fork_attempt(&pool, &scope, OWNER, &branches, 200)
                .await
                .unwrap();
            assert_eq!(outcome, GraphJoinFork::Forked, "{label}");
            for _ in 0..revision {
                let updated = sqlx::query(
                    "UPDATE workflow_graph_joins \
                     SET state=$1::jsonb,revision=revision+1,version=version+1,updated_at=updated_at+1 \
                     WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
                     AND run_key=$2 AND node_id='j' AND iteration=0",
                )
                .bind(state)
                .bind(run_key)
                .execute(pool.raw())
                .await
                .unwrap();
                assert_eq!(updated.rows_affected(), 1, "{label}");
            }
            let before = join_state_snapshot(&pool, run_key).await;
            assert_sql_error(
                &append_raw(
                    &pool,
                    "company-1",
                    run_key,
                    "j",
                    0,
                    append_branch,
                    1,
                    "s1",
                    append_branch,
                    Some("j"),
                    1,
                    300,
                )
                .await
                .unwrap_err(),
                "23514",
                "WORKFLOW_GRAPH_BRANCH_STEP_JOIN_STATE_INVALID",
            );
            assert_eq!(join_state_snapshot(&pool, run_key).await, before, "{label}");
            assert!(
                branch_steps(&pool, "company-1", run_key, "j", 0, append_branch)
                    .await
                    .is_empty(),
                "{label}"
            );
        }
        seed_parallel(&pool, "company-1", "run-instance-other").await;
        let other_scope = join_scope("company-1", "run-instance-other", "j", 0);
        let (_, outcome) = fork_attempt(&pool, &other_scope, OWNER, &["b", "a"], 200)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        let out = serde_json::json!({"ok": true});
        append_attempt(
            &pool, &other_scope, OWNER, "a", 0, "s-a1", "a", Some("a2"), &out, 201,
        )
        .await
        .unwrap();
        append_attempt(
            &pool, &other_scope, OWNER, "a", 1, "s-a2", "a2", Some("j"), &out, 202,
        )
        .await
        .unwrap();
        let (other, outcome) =
            receive_attempt(&pool, &other_scope, OWNER, 0, "a", "k-a", 203)
                .await
                .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        let foreign = other.state.receipts()[0].instance().to_owned();
        assert_eq!(foreign.len(), 16);
        assert!(foreign.chars().all(|ch| ch.is_ascii_hexdigit()));
        seed_parallel(&pool, "company-1", "run-instance-foreign-single").await;
        let scope = join_scope("company-1", "run-instance-foreign-single", "j", 0);
        let (_, outcome) = fork_attempt(&pool, &scope, OWNER, &["b", "a"], 200)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        append_attempt(
            &pool, &scope, OWNER, "a", 0, "s-a1", "a", Some("a2"), &out, 210,
        )
        .await
        .unwrap();
        append_attempt(
            &pool, &scope, OWNER, "a", 1, "s-a2", "a2", Some("j"), &out, 211,
        )
        .await
        .unwrap();
        let (applied, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 212)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        let valid_instance = applied.state.receipts()[0].instance().to_owned();
        let valid_key = applied.state.receipts()[0].key().to_owned();
        assert_ne!(foreign, valid_instance);
        let updated = sqlx::query(
            "UPDATE workflow_graph_joins \
             SET state=$1::jsonb,revision=revision+1,version=version+1,updated_at=updated_at+1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-instance-foreign-single' AND node_id='j' AND iteration=0",
        )
        .bind(
            serde_json::json!({
                "version": 1,
                "scope": {"tenantId": "company-1", "runId": "run-instance-foreign-single", "nodeId": "j", "iteration": 0},
                "expected": ["a", "b"],
                "receipts": [{"branch": "a", "key": valid_key.as_str(), "instance": foreign.as_str()}],
                "revision": 2,
                "status": "pending",
            })
            .to_string(),
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let before = join_state_snapshot(&pool, "run-instance-foreign-single").await;
        assert_sql_error(
            &append_raw(
                &pool,
                "company-1",
                "run-instance-foreign-single",
                "j",
                0,
                "b",
                1,
                "s1",
                "b",
                Some("j"),
                1,
                300,
            )
            .await
            .unwrap_err(),
            "23514",
            "WORKFLOW_GRAPH_BRANCH_STEP_JOIN_STATE_INVALID",
        );
        assert_eq!(
            join_state_snapshot(&pool, "run-instance-foreign-single").await,
            before
        );
        assert!(
            branch_steps(&pool, "company-1", "run-instance-foreign-single", "j", 0, "b")
                .await
                .is_empty()
        );
        seed_parallel(&pool, "company-1", "run-instance-match").await;
        let scope = join_scope("company-1", "run-instance-match", "j", 0);
        let (_, outcome) = fork_attempt(&pool, &scope, OWNER, &["b", "a"], 200)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        append_attempt(
            &pool, &scope, OWNER, "a", 0, "s-a1", "a", Some("a2"), &out, 220,
        )
        .await
        .unwrap();
        append_attempt(
            &pool, &scope, OWNER, "a", 1, "s-a2", "a2", Some("j"), &out, 221,
        )
        .await
        .unwrap();
        let (applied, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 222)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(applied.state.receipts()[0].branch(), "a");
        let instance = applied.state.receipts()[0].instance().to_owned();
        let token = applied.state.token("a");
        assert_eq!(instance.len(), 16);
        assert!(instance.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_eq!(applied.state.receipts()[0].key(), token.as_str());
        assert_eq!(applied.state.receipts()[0].instance(), instance.as_str());
        assert_eq!(
            append_raw(
                &pool, "company-1", "run-instance-match", "j", 0, "b", 1, "s1", "b",
                Some("j"), 1, 300,
            )
            .await
            .unwrap(),
            1
        );
        assert_eq!(
            branch_steps(&pool, "company-1", "run-instance-match", "j", 0, "b").await,
            [(1, "s1".to_owned(), "b".to_owned(), Some("j".to_owned()), 1)]
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 6);
    })
    .await;
}

#[tokio::test]
async fn malformed_branch_state_persisted_rows_rejected_on_load_and_replay() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let malformed = [
            (
                "duplicate_branch",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"a","key":"k1"},{"branch":"a","key":"k2"}],"revision":2,"status":"pending"}"#,
                "a",
                "k1",
            ),
            (
                "duplicate_key",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"a","key":"k1"},{"branch":"b","key":"k1"}],"revision":2,"status":"pending"}"#,
                "b",
                "k1",
            ),
            (
                "ghost_branch",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"ghost","key":"k9"}],"revision":1,"status":"pending"}"#,
                "ghost",
                "k9",
            ),
            (
                "receipts_exceed_expected",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b"],"receipts":[{"branch":"a","key":"k1"},{"branch":"b","key":"k2"},{"branch":"c","key":"k3"}],"revision":3,"status":"joined"}"#,
                "a",
                "k1",
            ),
            (
                "duplicate_expected",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","a","b"],"receipts":[],"revision":0,"status":"pending"}"#,
                "a",
                "k1",
            ),
            (
                "empty_expected",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":[],"receipts":[],"revision":0,"status":"joined"}"#,
                "a",
                "k1",
            ),
            (
                "revision_mismatch",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"a","key":"k1"}],"revision":5,"status":"pending"}"#,
                "a",
                "k1",
            ),
            (
                "invalid_expected_id",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a b","b","c"],"receipts":[],"revision":0,"status":"pending"}"#,
                "a",
                "k1",
            ),
            (
                "invalid_receipt_key",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"a","key":"k 1"}],"revision":1,"status":"pending"}"#,
                "a",
                "k 1",
            ),
            (
                "unknown_top_field",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[],"revision":0,"status":"pending","surprise":true}"#,
                "a",
                "k1",
            ),
            (
                "unknown_receipt_field",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[{"branch":"a","key":"k1","extra":1}],"revision":1,"status":"pending"}"#,
                "a",
                "k1",
            ),
            (
                "unknown_scope_field",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0,"surprise":true},"expected":["a","b","c"],"receipts":[],"revision":0,"status":"pending"}"#,
                "a",
                "k1",
            ),
            (
                "missing_expected",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"receipts":[],"revision":0,"status":"pending"}"#,
                "a",
                "k1",
            ),
            (
                "unsupported_version",
                r#"{"version":99,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[],"revision":0,"status":"pending"}"#,
                "a",
                "k1",
            ),
            (
                "invalid_scope_id",
                r#"{"version":1,"scope":{"tenantId":"has space","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[],"revision":0,"status":"pending"}"#,
                "a",
                "k1",
            ),
            (
                "tenant_drift",
                r#"{"version":1,"scope":{"tenantId":"company-2","runId":"run-1","nodeId":"join-1","iteration":0},"expected":["a","b","c"],"receipts":[],"revision":0,"status":"pending"}"#,
                "a",
                "k1",
            ),
            (
                "iteration_drift",
                r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1","nodeId":"join-1","iteration":1},"expected":["a","b","c"],"receipts":[],"revision":0,"status":"pending"}"#,
                "a",
                "k1",
            ),
        ];
        for (label, state, branch, key) in malformed {
            persist_state(&pool, "run-1", state).await;
            let before = join_snapshot(&pool, "run-1").await;
            assert_business(
                load_attempt(&pool, &scope).await.unwrap_err(),
                "GRAPH_JOIN_SOURCE_INVALID",
                FailureKind::Unavailable,
            );
            assert_business(
                receive_attempt(&pool, &scope, OWNER, 0, branch, key, 400)
                    .await
                    .unwrap_err(),
                "GRAPH_JOIN_SOURCE_INVALID",
                FailureKind::Unavailable,
            );
            assert_eq!(join_snapshot(&pool, "run-1").await, before, "{label}");
        }
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn canonical_branch_state_persisted_row_loads_and_replays() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let (applied, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(applied.revision, 1);
        let instance = applied.state.receipts()[0].instance().to_owned();
        let token_a = applied.state.token("a");
        let token_b = applied.state.token("b");
        persist_state(
            &pool,
            "run-1",
            &serde_json::json!({
                "version": 1,
                "scope": {"tenantId": "company-1", "runId": "run-1", "nodeId": "join-1", "iteration": 0},
                "expected": ["a", "b", "c"],
                "receipts": [
                    {"branch": "a", "key": token_a.as_str(), "instance": instance.as_str()},
                    {"branch": "b", "key": token_b.as_str(), "instance": instance.as_str()},
                ],
                "revision": 2,
                "status": "pending",
            })
            .to_string(),
        )
        .await;
        let stored: Value = sqlx::query_scalar(
            "SELECT state FROM workflow_graph_joins \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND node_id='join-1' AND iteration=0",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            stored,
            serde_json::json!({
                "version": 1,
                "scope": {"tenantId": "company-1", "runId": "run-1", "nodeId": "join-1", "iteration": 0},
                "expected": ["a", "b", "c"],
                "receipts": [
                    {"branch": "a", "key": token_a.as_str(), "instance": instance.as_str()},
                    {"branch": "b", "key": token_b.as_str(), "instance": instance.as_str()},
                ],
                "revision": 2,
                "status": "pending",
            })
        );
        let loaded = load_join(&pool, &scope).await.unwrap();
        assert_eq!(loaded.state.expected(), ["a", "b", "c"]);
        assert_eq!(loaded.state.pending_branches(), ["c"]);
        assert_eq!(loaded.state.revision(), 2);
        assert_eq!(loaded.revision, 2);
        assert_eq!(loaded.version, 3);
        assert_eq!(loaded.status, "pending");
        let branches: Vec<&str> = loaded
            .state
            .receipts()
            .iter()
            .map(|receipt| receipt.branch())
            .collect();
        assert_eq!(branches, ["a", "b"]);
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        for (branch, key, expected) in [("b", "k2", 0), ("a", "k1", 999)] {
            let (replayed, outcome) =
                receive_attempt(&pool, &scope, OWNER, expected, branch, key, 220)
                    .await
                    .unwrap();
            assert_eq!(outcome, GraphJoinReceive::Replayed);
            assert_eq!(replayed, loaded);
        }
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 2, "c", "k3", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        let scope = seed_forked(&pool, "run-2").await;
        let applied = receive_attempt(&pool, &scope, OWNER, 0, "a", "k1", 210)
            .await
            .unwrap()
            .0;
        let instance = applied.state.receipts()[0].instance().to_owned();
        let token_a = applied.state.token("a");
        let token_b = applied.state.token("b");
        persist_state(
            &pool,
            "run-2",
            &serde_json::json!({
                "version": 1,
                "scope": {"tenantId": "company-1", "runId": "run-2", "nodeId": "join-1", "iteration": 0},
                "expected": ["c", "a", "b"],
                "receipts": [
                    {"branch": "b", "key": token_b.as_str(), "instance": instance.as_str()},
                    {"branch": "a", "key": token_a.as_str(), "instance": instance.as_str()},
                ],
                "revision": 2,
                "status": "joined",
            })
            .to_string(),
        )
        .await;
        let loaded = load_join(&pool, &scope).await.unwrap();
        assert_eq!(loaded.state.expected(), ["a", "b", "c"]);
        assert_eq!(loaded.status, "pending");
        assert_eq!(loaded.state.pending_branches(), ["c"]);
        let branches: Vec<&str> = loaded
            .state
            .receipts()
            .iter()
            .map(|receipt| receipt.branch())
            .collect();
        assert_eq!(branches, ["a", "b"]);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 2, "c", "k3", 230)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
    })
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn append_raced(
    raw: PgPool,
    scope: GraphJoinScope,
    owner_token: &'static str,
    branch_id: &'static str,
    expected_seq: i64,
    step_key: &'static str,
    node_id: &'static str,
    next_node: Option<&'static str>,
    output: Value,
    now: i64,
    barrier: Arc<tokio::sync::Barrier>,
) -> Result<(GraphBranchStep, GraphBranchStepAppend), Error> {
    barrier.wait().await;
    let mut connection = raw.acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store
        .append_branch_step(
            &mut tx,
            &scope,
            owner_token,
            branch_id,
            expected_seq,
            step_key,
            node_id,
            next_node,
            &output,
            now,
        )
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

fn append_outcome_name(
    outcome: &Result<(GraphBranchStep, GraphBranchStepAppend), Error>,
) -> String {
    match outcome {
        Ok((_, GraphBranchStepAppend::Appended)) => "appended".to_owned(),
        Ok((_, GraphBranchStepAppend::Replayed)) => "replayed".to_owned(),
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
async fn concurrent_identical_append_branch_step_stored_once_and_releases_once() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_parallel_fork(&pool, "run-1").await;
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            handles.push(tokio::spawn(append_raced(
                raw.clone(),
                scope.clone(),
                OWNER,
                "a",
                0,
                "s1",
                "a",
                Some("a2"),
                serde_json::json!({"ok": true}),
                300,
                Arc::clone(&barrier),
            )));
        }
        let mut results = Vec::new();
        for handle in handles {
            results.push(handle.await.unwrap());
        }
        let mut outcomes: Vec<String> = results.iter().map(append_outcome_name).collect();
        outcomes.sort();
        assert_eq!(outcomes, ["appended", "replayed"]);
        let winner = results
            .iter()
            .find_map(|result| result.as_ref().ok())
            .unwrap()
            .0
            .clone();
        for result in &results {
            assert_eq!(result.as_ref().unwrap().0, winner);
        }
        assert_eq!(winner.seq, 1);
        assert_eq!(
            load_steps(&pool, &scope, "a").await.unwrap(),
            vec![winner.clone()]
        );
        assert_eq!(
            branch_steps(&pool, "company-1", "run-1", "j", 0, "a").await,
            [(1, "s1".to_owned(), "a".to_owned(), Some("a2".to_owned()), 1)]
        );
        assert_eq!(load_join(&pool, &scope).await.unwrap().revision, 0);
        let out2 = serde_json::json!({"ok": 2});
        let (second, outcome) = append_attempt(
            &pool,
            &scope,
            OWNER,
            "a",
            1,
            "s2",
            "a2",
            Some("j"),
            &out2,
            310,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(second.seq, 2);
        let (seeded_b, outcome) = append_attempt(
            &pool,
            &scope,
            OWNER,
            "b",
            0,
            "sb1",
            "b",
            Some("j"),
            &out2,
            311,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(seeded_b.seq, 1);
        let mut releases = 0;
        let (first, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 320)
            .await
            .unwrap();
        if outcome == GraphJoinReceive::Joined {
            releases += 1;
        }
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(first.revision, 1);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 1, "b", "k-b", 321)
            .await
            .unwrap();
        if outcome == GraphJoinReceive::Joined {
            releases += 1;
        }
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(joined.joined_at, Some(321));
        let row_before =
            graph_join_row_in(&pool, "finance", "approve", "company-1", "run-1", "j", 0).await;
        for (expected, branch, key) in [(0u64, "a", "k-a"), (1, "b", "k-b")] {
            let (replayed, outcome) =
                receive_attempt(&pool, &scope, OWNER, expected, branch, key, 330)
                    .await
                    .unwrap();
            if outcome == GraphJoinReceive::Joined {
                releases += 1;
            }
            assert_eq!(outcome, GraphJoinReceive::Replayed);
            assert_eq!(replayed, joined);
        }
        assert_eq!(releases, 1);
        assert_eq!(
            graph_join_row_in(&pool, "finance", "approve", "company-1", "run-1", "j", 0).await,
            row_before
        );
        assert_eq!(
            load_steps(&pool, &scope, "a").await.unwrap(),
            vec![winner, second]
        );
        assert_eq!(
            load_steps(&pool, &scope, "b").await.unwrap(),
            vec![seeded_b]
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_conflicting_append_branch_step_denied_once() {
    fixture::with_database(4, |pool| async move {
        let scope = seed_parallel_fork(&pool, "run-1").await;
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let outputs = [serde_json::json!({"ok": 1}), serde_json::json!({"ok": 2})];
        let mut handles = Vec::new();
        for output in outputs {
            handles.push(tokio::spawn(append_raced(
                raw.clone(),
                scope.clone(),
                OWNER,
                "a",
                0,
                "s1",
                "a",
                Some("a2"),
                output,
                300,
                Arc::clone(&barrier),
            )));
        }
        let mut results = Vec::new();
        for handle in handles {
            results.push(handle.await.unwrap());
        }
        let mut outcomes: Vec<String> = results.iter().map(append_outcome_name).collect();
        outcomes.sort();
        assert_eq!(outcomes, ["appended", "error:GRAPH_JOIN_STEP_CONFLICT"]);
        let winner = results
            .iter()
            .find_map(|result| result.as_ref().ok())
            .unwrap()
            .0
            .clone();
        for result in &results {
            match result {
                Ok((step, outcome)) => {
                    assert_eq!(*outcome, GraphBranchStepAppend::Appended);
                    assert_eq!(step, &winner);
                }
                Err(Error::Business(error)) => {
                    assert_eq!(error.code, "GRAPH_JOIN_STEP_CONFLICT");
                    assert_eq!(error.kind, FailureKind::Conflict);
                }
                Err(Error::Persistence(error)) => {
                    panic!("expected business error, got {error:?}")
                }
            }
        }
        assert_eq!(
            load_steps(&pool, &scope, "a").await.unwrap(),
            vec![winner.clone()]
        );
        assert_eq!(
            branch_steps(&pool, "company-1", "run-1", "j", 0, "a").await,
            [(1, "s1".to_owned(), "a".to_owned(), Some("a2".to_owned()), 1)]
        );
        assert_eq!(load_join(&pool, &scope).await.unwrap().revision, 0);
        let loser_output = if winner.output == serde_json::json!({"ok": 1}) {
            serde_json::json!({"ok": 2})
        } else {
            serde_json::json!({"ok": 1})
        };
        assert_business(
            append_attempt(
                &pool,
                &scope,
                OWNER,
                "a",
                0,
                "s1",
                "a",
                Some("a2"),
                &loser_output,
                310,
            )
            .await
            .unwrap_err(),
            "GRAPH_JOIN_STEP_CONFLICT",
            FailureKind::Conflict,
        );
        let (replayed, outcome) = append_attempt(
            &pool,
            &scope,
            OWNER,
            "a",
            0,
            "s1",
            "a",
            Some("a2"),
            &winner.output,
            311,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Replayed);
        assert_eq!(replayed, winner);
        assert_eq!(
            load_steps(&pool, &scope, "a").await.unwrap(),
            vec![winner.clone()]
        );
        assert_eq!(load_join(&pool, &scope).await.unwrap().revision, 0);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn legacy_receipt_without_branch_steps_denied_without_release() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_parallel_fork(&pool, "run-1").await;
        let forked = load_join(&pool, &scope).await.unwrap();
        let receipted = forked
            .state
            .receive(
                forked.state.revision(),
                forked.state.scope(),
                "a",
                &forked.state.token("a"),
            )
            .unwrap();
        let instance = receipted.receipts()[0].instance().to_owned();
        let token_a = forked.state.token("a");
        let state = serde_json::json!({
            "version": 1,
            "scope": {"tenantId": "company-1", "runId": "run-1", "nodeId": "j", "iteration": 0},
            "expected": ["a", "b"],
            "receipts": [{"branch": "a", "key": token_a.as_str(), "instance": instance.as_str()}],
            "revision": 1,
            "status": "pending",
        })
        .to_string();
        let updated = sqlx::query(
            "UPDATE workflow_graph_joins \
             SET state=$1::jsonb,revision=revision+1,version=version+1,updated_at=updated_at+1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND node_id='j' AND iteration=0",
        )
        .bind(state)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let loaded = load_join(&pool, &scope).await.unwrap();
        assert_eq!(loaded.revision, 1);
        assert_eq!(loaded.version, 2);
        assert_eq!(loaded.status, "pending");
        assert_eq!(loaded.state.pending_branches(), ["b"]);
        assert!(load_steps(&pool, &scope, "a").await.unwrap().is_empty());
        assert!(load_steps(&pool, &scope, "b").await.unwrap().is_empty());
        let before = join_state_snapshot(&pool, "run-1").await;
        assert_business(
            receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 300)
                .await
                .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert_business(
            receive_attempt(&pool, &scope, OWNER, 1, "b", "k-b", 301)
                .await
                .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert_business(
            fork_attempt(&pool, &scope, OWNER, &["a", "b"], 302)
                .await
                .unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert_eq!(join_state_snapshot(&pool, "run-1").await, before);
        assert_eq!(
            graph_join_row_in(&pool, "finance", "approve", "company-1", "run-1", "j", 0).await,
            Some(GraphJoinRow {
                status: "pending".to_owned(),
                revision: 1,
                version: 2,
                joined_at: None,
                updated_at: 201,
                receipts: 1,
            })
        );
        assert_eq!(load_join(&pool, &scope).await.unwrap(), loaded);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

async fn cutover_attempt(pool: &DatabasePool, scope: &GraphJoinScope) -> Result<(), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphJoinStore::new();
    let result = store.require_cutover_ready(&mut tx, scope).await;
    match result {
        Ok(()) => {
            tx.commit().await.unwrap();
            Ok(())
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn cutover_attempt_no_tx(pool: &DatabasePool, scope: &GraphJoinScope) -> Result<(), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let store = PgGraphJoinStore::new();
    store.require_cutover_ready(&mut connection, scope).await
}

async fn seed_legacy_receipt(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    branch: &str,
    key: &str,
) {
    let state = serde_json::json!({
        "version": 1,
        "scope": {"tenantId": company_id, "runId": run_key, "nodeId": "j", "iteration": 0},
        "expected": ["a", "b"],
        "receipts": [{"branch": branch, "key": key}],
        "revision": 1,
        "status": "pending",
    })
    .to_string();
    let updated = sqlx::query(
        "UPDATE workflow_graph_joins \
         SET state=$1::jsonb,revision=revision+1,version=version+1,updated_at=updated_at+1 \
         WHERE company_id=$2 AND product='finance' AND workflow='approve' \
         AND run_key=$3 AND node_id='j' AND iteration=0",
    )
    .bind(state)
    .bind(company_id)
    .bind(run_key)
    .execute(pool.raw())
    .await
    .unwrap();
    assert_eq!(updated.rows_affected(), 1);
}

async fn persist_parallel_state(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    state: &str,
    revision: i64,
) {
    let current: i64 = sqlx::query_scalar(
        "SELECT revision FROM workflow_graph_joins \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' \
         AND run_key=$2 AND node_id='j' AND iteration=0",
    )
    .bind(company_id)
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    assert!(revision > current);
    for _ in current..revision {
        let updated = sqlx::query(
            "UPDATE workflow_graph_joins \
             SET state=$1::jsonb,revision=revision+1,version=version+1,status='pending',joined_at=NULL,updated_at=updated_at+1 \
             WHERE company_id=$2 AND product='finance' AND workflow='approve' \
             AND run_key=$3 AND node_id='j' AND iteration=0",
        )
        .bind(state)
        .bind(company_id)
        .bind(run_key)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
    }
}

async fn legacy_raw_snapshot(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
) -> (String, i64, i64, String, i64) {
    sqlx::query_as::<_, (String, i64, i64, String, i64)>(
        "SELECT state::text,revision,version,status, \
         (SELECT count(*) FROM workflow_graph_branch_steps \
          WHERE company_id=$1 AND product='finance' AND workflow='approve' \
          AND run_key=$2 AND join_id='j' AND iteration=0) \
         FROM workflow_graph_joins \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' \
         AND run_key=$2 AND node_id='j' AND iteration=0",
    )
    .bind(company_id)
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn cutover_snapshot(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
) -> (String, Vec<GraphBranchStep>, Vec<GraphBranchStep>) {
    let scope = join_scope(company_id, run_key, "j", 0);
    let state: String = sqlx::query_scalar(
        "SELECT state::text FROM workflow_graph_joins \
         WHERE company_id=$1 AND product='finance' AND workflow='approve' \
         AND run_key=$2 AND node_id='j' AND iteration=0",
    )
    .bind(company_id)
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let steps_a = load_steps(pool, &scope, "a").await.unwrap();
    let steps_b = load_steps(pool, &scope, "b").await.unwrap();
    (state, steps_a, steps_b)
}

#[tokio::test]
async fn cutover_ready_replayable_full_steps_no_mutation() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_parallel_fork(&pool, "run-1").await;
        seed_parallel_steps(&pool, &scope, 207).await;
        let before = cutover_snapshot(&pool, "company-1", "run-1").await;
        cutover_attempt(&pool, &scope).await.unwrap();
        assert_eq!(cutover_snapshot(&pool, "company-1", "run-1").await, before);
        let (partial, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(partial.revision, 1);
        let before = cutover_snapshot(&pool, "company-1", "run-1").await;
        cutover_attempt(&pool, &scope).await.unwrap();
        assert_eq!(cutover_snapshot(&pool, "company-1", "run-1").await, before);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 1, "b", "k-b", 220)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        let before = cutover_snapshot(&pool, "company-1", "run-1").await;
        let row_before =
            graph_join_row_in(&pool, "finance", "approve", "company-1", "run-1", "j", 0).await;
        cutover_attempt(&pool, &scope).await.unwrap();
        assert_eq!(cutover_snapshot(&pool, "company-1", "run-1").await, before);
        assert_eq!(
            graph_join_row_in(&pool, "finance", "approve", "company-1", "run-1", "j", 0).await,
            row_before
        );
        assert_eq!(
            row_before,
            Some(GraphJoinRow {
                status: "joined".to_owned(),
                revision: 2,
                version: 3,
                joined_at: Some(220),
                updated_at: 220,
                receipts: 2,
            })
        );
        assert_eq!(load_join(&pool, &scope).await.unwrap(), joined);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn cutover_ready_legacy_receipt_without_steps_blocked_no_mutation() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_parallel_fork(&pool, "run-1").await;
        seed_legacy_receipt(&pool, "company-1", "run-1", "a", "k1").await;
        let stored: Value = sqlx::query_scalar(
            "SELECT state FROM workflow_graph_joins \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND node_id='j' AND iteration=0",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            stored["receipts"],
            serde_json::json!([{"branch": "a", "key": "k1"}])
        );
        assert_business(
            load_attempt(&pool, &scope).await.unwrap_err(),
            "GRAPH_JOIN_SOURCE_INVALID",
            FailureKind::Unavailable,
        );
        let before = legacy_raw_snapshot(&pool, "company-1", "run-1").await;
        assert_eq!(before.1, 1);
        assert_eq!(before.4, 0);
        assert_business(
            cutover_attempt(&pool, &scope).await.unwrap_err(),
            "GRAPH_JOIN_LEGACY_RECEIPTS_BLOCKED",
            FailureKind::Conflict,
        );
        assert_eq!(
            legacy_raw_snapshot(&pool, "company-1", "run-1").await,
            before
        );
        assert_eq!(
            graph_join_row_in(&pool, "finance", "approve", "company-1", "run-1", "j", 0).await,
            Some(GraphJoinRow {
                status: "pending".to_owned(),
                revision: 1,
                version: 2,
                joined_at: None,
                updated_at: 201,
                receipts: 1,
            })
        );
        seed_parallel(&pool, "company-1", "run-2").await;
        let scope2 = join_scope("company-1", "run-2", "j", 0);
        let (_, outcome) = fork_attempt(&pool, &scope2, OWNER, &["b", "a"], 200)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        let out = serde_json::json!({"ok": true});
        let (step, outcome) = append_attempt(
            &pool,
            &scope2,
            OWNER,
            "a",
            0,
            "s1",
            "a",
            Some("a2"),
            &out,
            310,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step.next_node.as_deref(), Some("a2"));
        seed_legacy_receipt(&pool, "company-1", "run-2", "a", "k1").await;
        let before = legacy_raw_snapshot(&pool, "company-1", "run-2").await;
        assert_eq!(before.4, 1);
        assert_business(
            cutover_attempt(&pool, &scope2).await.unwrap_err(),
            "GRAPH_JOIN_STEP_INVALID",
            FailureKind::InvalidInput,
        );
        assert_eq!(
            legacy_raw_snapshot(&pool, "company-1", "run-2").await,
            before
        );
        assert_eq!(graph_join_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn cutover_ready_malformed_and_mixed_receipts_stay_rejected() {
    fixture::with_database(2, |pool| async move {
        for run_key in ["run-1", "run-2", "run-3"] {
            let scope = seed_parallel_fork(&pool, run_key).await;
            let forked = load_join(&pool, &scope).await.unwrap();
            let token_a = forked.state.token("a");
            let token_b = forked.state.token("b");
            let instance = forked
                .state
                .receive(0, forked.state.scope(), "a", &token_a)
                .unwrap()
                .receipts()[0]
                .instance()
                .to_owned();
            let (receipts, revision) = match run_key {
                "run-1" => (
                    serde_json::json!([
                        {"branch": "a", "key": token_a.as_str()},
                        {"branch": "b", "key": token_b.as_str(), "instance": instance.as_str()},
                    ]),
                    2,
                ),
                "run-2" => (serde_json::json!([{"branch": "a", "key": "k1"}]), 1),
                _ => (
                    serde_json::json!([{"branch": "ghost", "key": token_a.as_str()}]),
                    1,
                ),
            };
            let state = serde_json::json!({
                "version": 1,
                "scope": {"tenantId": "company-1", "runId": run_key, "nodeId": "j", "iteration": 0},
                "expected": ["a", "b"],
                "receipts": receipts,
                "revision": revision,
                "status": "pending",
            })
            .to_string();
            persist_parallel_state(&pool, "company-1", run_key, &state, revision).await;
            let before = legacy_raw_snapshot(&pool, "company-1", run_key).await;
            assert_eq!(before.4, 0, "{run_key}");
            let (code, kind) = if run_key == "run-2" {
                (
                    "GRAPH_JOIN_LEGACY_RECEIPTS_BLOCKED",
                    FailureKind::Conflict,
                )
            } else {
                ("GRAPH_JOIN_SOURCE_INVALID", FailureKind::Unavailable)
            };
            assert_business(
                cutover_attempt(&pool, &scope).await.unwrap_err(),
                code,
                kind,
            );
            assert_eq!(
                legacy_raw_snapshot(&pool, "company-1", run_key).await,
                before,
                "{run_key}"
            );
        }
        assert_eq!(graph_join_count(&pool, "company-1").await, 3);
    })
    .await;
}

#[tokio::test]
async fn cutover_ready_requires_transaction() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_parallel_fork(&pool, "run-1").await;
        seed_parallel_steps(&pool, &scope, 207).await;
        receive_attempt(&pool, &scope, OWNER, 0, "a", "k-a", 210)
            .await
            .unwrap();
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 1, "b", "k-b", 220)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        let before = cutover_snapshot(&pool, "company-1", "run-1").await;
        assert_business(
            cutover_attempt_no_tx(&pool, &scope).await.unwrap_err(),
            "GRAPH_JOIN_TRANSACTION_REQUIRED",
            FailureKind::Unavailable,
        );
        assert_eq!(cutover_snapshot(&pool, "company-1", "run-1").await, before);
        cutover_attempt(&pool, &scope).await.unwrap();
        assert_eq!(cutover_snapshot(&pool, "company-1", "run-1").await, before);
        assert_eq!(load_join(&pool, &scope).await.unwrap(), joined);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn cutover_ready_isolated_between_companies() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_parallel(&pool, "company-1", "run-1").await;
        seed_parallel(&pool, "company-2", "run-1").await;
        let scope_a = join_scope("company-1", "run-1", "j", 0);
        let scope_b = join_scope("company-2", "run-1", "j", 0);
        for (scope, now) in [(&scope_a, 200), (&scope_b, 200)] {
            let (_, outcome) = fork_attempt(&pool, scope, OWNER, &["b", "a"], now)
                .await
                .unwrap();
            assert_eq!(outcome, GraphJoinFork::Forked);
        }
        seed_parallel_steps(&pool, &scope_a, 207).await;
        receive_attempt(&pool, &scope_a, OWNER, 0, "a", "k-a", 210)
            .await
            .unwrap();
        let (joined, outcome) = receive_attempt(&pool, &scope_a, OWNER, 1, "b", "k-b", 220)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        seed_legacy_receipt(&pool, "company-2", "run-1", "a", "k1").await;
        assert_eq!(
            legacy_raw_snapshot(&pool, "company-2", "run-1").await.4,
            0
        );
        let before_a = cutover_snapshot(&pool, "company-1", "run-1").await;
        let before_b = legacy_raw_snapshot(&pool, "company-2", "run-1").await;
        cutover_attempt(&pool, &scope_a).await.unwrap();
        assert_business(
            cutover_attempt(&pool, &scope_b).await.unwrap_err(),
            "GRAPH_JOIN_LEGACY_RECEIPTS_BLOCKED",
            FailureKind::Conflict,
        );
        cutover_attempt(&pool, &scope_a).await.unwrap();
        assert_eq!(
            cutover_snapshot(&pool, "company-1", "run-1").await,
            before_a
        );
        assert_eq!(
            legacy_raw_snapshot(&pool, "company-2", "run-1").await,
            before_b
        );
        assert_eq!(load_join(&pool, &scope_a).await.unwrap(), joined);
        assert_eq!(graph_join_count(&pool, "company-1").await, 1);
        assert_eq!(graph_join_count(&pool, "company-2").await, 1);
    })
    .await;
}

#[tokio::test]
async fn completed_token_redelivered_as_other_branch_cannot_satisfy_or_rejoin() {
    fixture::with_database(2, |pool| async move {
        let scope = seed_forked(&pool, "run-1").await;
        let forked = load_join(&pool, &scope).await.unwrap();
        let token_a = forked.state.token("a");
        let token_b = forked.state.token("b");
        let token_c = forked.state.token("c");
        assert_ne!(token_a, token_b);
        assert_ne!(token_a, token_c);
        assert_ne!(token_b, token_c);
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        let error = business(
            receive_attempt(&pool, &scope, OWNER, 0, "b", &token_a, 205)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_JOIN_SCOPE_MISMATCH");
        assert_eq!(load_join(&pool, &scope).await.unwrap(), forked);
        assert_eq!(
            graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
            row_before
        );
        let (applied, outcome) = receive_attempt(&pool, &scope, OWNER, 0, "a", &token_a, 210)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(applied.revision, 1);
        assert_eq!(applied.state.pending_branches(), ["b", "c"]);
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        for expected in [1u64, 0] {
            let error = business(
                receive_attempt(&pool, &scope, OWNER, expected, "b", &token_a, 215)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_REVISION_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(load_join(&pool, &scope).await.unwrap(), applied);
            assert_eq!(
                graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
                row_before
            );
        }
        let mut releases = 0;
        let (_, outcome) = receive_attempt(&pool, &scope, OWNER, 1, "b", &token_b, 220)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        let (joined, outcome) = receive_attempt(&pool, &scope, OWNER, 2, "c", &token_c, 230)
            .await
            .unwrap();
        if outcome == GraphJoinReceive::Joined {
            releases += 1;
        }
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert_eq!(joined.revision, 3);
        assert_eq!(joined.joined_at, Some(230));
        assert_eq!(
            joined
                .state
                .receipts()
                .iter()
                .map(|receipt| (receipt.branch(), receipt.key()))
                .collect::<Vec<_>>(),
            [
                ("a", token_a.as_str()),
                ("b", token_b.as_str()),
                ("c", token_c.as_str())
            ]
        );
        let row_before = graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await;
        for (expected, branch, key) in [
            (3u64, "a", &token_c),
            (2, "b", &token_c),
            (3, "b", &token_a),
            (0, "c", &token_a),
        ] {
            let error = business(
                receive_attempt(&pool, &scope, OWNER, expected, branch, key, 240)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_JOIN_REVISION_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(load_join(&pool, &scope).await.unwrap(), joined);
            assert_eq!(
                graph_join_row(&pool, "company-1", "run-1", "join-1", 0).await,
                row_before
            );
        }
        assert_eq!(releases, 1);
        assert_eq!(
            row_before,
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

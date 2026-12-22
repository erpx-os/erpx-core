#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, UserId};
use erpx_workflow_server::public::graph::GraphDocument;

use erpx_workflow_server::public::graph_branch::{
    Branch, BranchPlan, ComparisonOperator, ConditionFieldPolicy, ConditionLimits, ConditionValue,
    GraphBranch, GraphBranchDecision, GraphBranchScope, GraphCondition, PgGraphBranchStore,
};
use erpx_workflow_server::public::graph_join::{
    GraphBranchStep, GraphBranchStepAppend, GraphJoin, GraphJoinFork, GraphJoinReceive,
    GraphJoinScope, PgGraphJoinStore,
};
use erpx_workflow_server::public::graph_migration::{
    GraphMigrationPersist, GraphMigrationScope, PgGraphMigrationStore, plan_migration,
};
use erpx_workflow_server::public::graph_revision::ActivateArgs;
use erpx_workflow_server::public::graph_revision::{
    GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::RunCompleteStepArgs;
use erpx_workflow_server::public::graph_run::{
    CheckpointStatus, GraphRun, GraphRunScope, PgGraphRunStore, branch_key,
};
use sqlx::Connection;
use std::path::Path;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

const OWNER: &str = "owner-1-token-0001";
const OTHER: &str = "owner-2-token-0002";
const NODE: &str = "c";
const KEY: &str = "branch-1";
const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"c\",\"kind\":\"condition\",\"config\":{\"conditionId\":\"route-1\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"c\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"c\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"c\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"c\",\"kind\":\"condition\",\"config\":{\"conditionId\":\"route-1\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"x\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"c\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"c\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"c\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"a\",\"to\":\"x\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"x\",\"to\":\"e\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(error) => panic!("expected business error, got {error:?}"),
    }
}

fn branch_scope(run_key: &str) -> GraphBranchScope {
    GraphBranchScope {
        company: CompanyId::new("company-1").unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn run_scope(scope: &GraphBranchScope) -> GraphRunScope {
    GraphRunScope {
        company: scope.company.clone(),
        product: scope.product.clone(),
        workflow: scope.workflow.clone(),
        run_key: scope.run_key.clone(),
    }
}

fn amt_ge(value: i64) -> GraphCondition {
    GraphCondition::Comparison {
        field: "amt".to_owned(),
        operator: ComparisonOperator::GreaterThanOrEqual,
        value: ConditionValue::Integer(value),
    }
}

fn secret_eq() -> GraphCondition {
    GraphCondition::Comparison {
        field: "secret".to_owned(),
        operator: ComparisonOperator::Equal,
        value: ConditionValue::Integer(1),
    }
}

fn record(amount: i64) -> Vec<(String, ConditionValue)> {
    vec![
        ("amt".to_owned(), ConditionValue::Integer(amount)),
        ("st".to_owned(), ConditionValue::Text("open".to_owned())),
    ]
}

fn policy() -> ConditionFieldPolicy {
    ConditionFieldPolicy::new(&["amt", "st", "note"]).with_denied(&["secret"])
}

fn standard_plan() -> BranchPlan {
    BranchPlan::new(vec![
        Branch::guarded("b-late", "e", 20, amt_ge(40)).unwrap(),
        Branch::fallback("b-fb", "b", 0).unwrap(),
        Branch::guarded("b-early", "a", 10, amt_ge(40)).unwrap(),
    ])
    .unwrap()
}

fn tie_plan() -> BranchPlan {
    BranchPlan::new(vec![
        Branch::guarded("b-b", "e", 10, amt_ge(40)).unwrap(),
        Branch::fallback("b-fb", "b", 0).unwrap(),
        Branch::guarded("b-a", "a", 10, amt_ge(40)).unwrap(),
    ])
    .unwrap()
}

fn denied_plan() -> BranchPlan {
    BranchPlan::new(vec![
        Branch::guarded("b-secret", "a", 10, secret_eq()).unwrap(),
        Branch::fallback("b-fb", "b", 0).unwrap(),
    ])
    .unwrap()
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

async fn prepare(pool: &DatabasePool, run_key: &str) -> (GraphBranchScope, u64) {
    let scope = branch_scope(run_key);
    let runs = run_scope(&scope);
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
        PgGraphRunStore::new()
            .start(&mut tx, &runs, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut tx, &runs, OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let stepped = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &runs,
                    owner_token: OWNER,
                    expected_revision: leased.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some(NODE),
                    now,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    (scope, stepped.checkpoint.revision())
}

#[allow(clippy::too_many_arguments)]
async fn decide_attempt(
    pool: &DatabasePool,
    scope: &GraphBranchScope,
    owner: &str,
    branch_key: &str,
    node_id: &str,
    plan: &BranchPlan,
    amount: i64,
    expected_revision: u64,
    now: i64,
) -> Result<(GraphBranch, GraphBranchDecision), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphBranchStore::new()
        .decide(
            &mut tx,
            scope,
            owner,
            branch_key,
            node_id,
            plan,
            &record(amount),
            &policy(),
            &ConditionLimits::default(),
            expected_revision,
            now,
        )
        .await;
    match result {
        Ok(decided) => {
            tx.commit().await.unwrap();
            Ok(decided)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn load_branch(
    pool: &DatabasePool,
    scope: &GraphBranchScope,
    branch_key: &str,
) -> Option<GraphBranch> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let loaded = PgGraphBranchStore::new()
        .load(&mut tx, scope, branch_key)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    loaded
}

async fn branch_count(pool: &DatabasePool, run_key: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM workflow_graph_branches WHERE run_key=$1")
        .bind(run_key)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn canonical_count(
    pool: &DatabasePool,
    run_key: &str,
    node_id: &str,
    base_revision: i64,
) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_branches WHERE run_key=$1 AND node_id=$2 AND base_revision=$3",
    )
    .bind(run_key)
    .bind(node_id)
    .bind(base_revision)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

fn error_code<T: std::fmt::Debug>(result: Result<T, Error>) -> &'static str {
    match result {
        Ok(value) => panic!("unexpected success: {value:?}"),
        Err(error) => business(error).code,
    }
}

async fn assert_running_rejected(
    pool: &DatabasePool,
    runs: &GraphRunScope,
    before: &GraphRun,
    old: &GraphDocument,
    new: &GraphDocument,
    revision: u64,
    key: &str,
) {
    let checkpoint = &before.checkpoint;
    assert_eq!(checkpoint.status(), CheckpointStatus::Running);
    assert!(checkpoint.current_node().is_some());
    match plan_migration(checkpoint, old, new, revision, key) {
        Ok(_) => panic!("unexpected migration plan for unresolved checkpoint"),
        Err(error) => assert_eq!(error.code, "GRAPH_MIGRATION_PENDING"),
    }
    let persisted = load_run(pool, runs).await;
    assert_eq!(persisted.version, before.version);
    assert_eq!(persisted.checkpoint.status(), CheckpointStatus::Running);
    assert_eq!(persisted.checkpoint.revision(), checkpoint.revision());
    assert_eq!(
        persisted.checkpoint.current_node(),
        checkpoint.current_node()
    );
    assert_eq!(
        persisted.checkpoint.pin().graph_revision(),
        checkpoint.pin().graph_revision()
    );
}

#[tokio::test]
async fn decide_persists_and_rehydrates_without_reevaluating() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        let (decided, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(decided.winning_branch, "b-early");
        assert_eq!(decided.winning_target, "a");
        assert_eq!(decided.winning_priority, 10);
        assert!(!decided.winning_fallback);
        assert_eq!(decided.base_revision, revision as i64);
        assert_eq!(decided.lease_fence, 1);
        assert_eq!(decided.graph_version, 1);
        assert_eq!(decided.plan, standard_plan());
        let rehydrated = load_branch(&pool, &scope, KEY).await.unwrap();
        assert_eq!(rehydrated, decided);
        let (replayed, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            now + 1_000,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Replayed);
        assert_eq!(replayed, decided);
        assert_eq!(branch_count(&pool, "run-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn fallback_decision_persists() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        let (decided, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(decided.winning_branch, "b-fb");
        assert_eq!(decided.winning_target, "b");
        assert!(decided.winning_fallback);
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
    })
    .await;
}

#[tokio::test]
async fn conflicting_key_is_denied_and_original_kept() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        let (decided, _) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await
        .unwrap();
        let conflicting = BranchPlan::new(vec![
            Branch::guarded("b-early", "a", 99, amt_ge(40)).unwrap(),
            Branch::fallback("b-fb", "b", 0).unwrap(),
        ])
        .unwrap();
        let result = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &conflicting,
            42,
            revision,
            now + 1_000,
        )
        .await;
        assert_eq!(error_code(result), "GRAPH_BRANCH_CONFLICT");
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
    })
    .await;
}

#[tokio::test]
async fn denied_and_tied_guards_persist_nothing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        let denied = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &denied_plan(),
            42,
            revision,
            now,
        )
        .await;
        assert_eq!(error_code(denied), "GRAPH_BRANCH_GUARD_DENIED");
        assert_eq!(branch_count(&pool, "run-1").await, 0);
        let tied = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &tie_plan(),
            42,
            revision,
            now + 1_000,
        )
        .await;
        assert_eq!(error_code(tied), "GRAPH_BRANCH_TIE");
        assert_eq!(branch_count(&pool, "run-1").await, 0);
        let (decided, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now + 2_000,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(decided.winning_branch, "b-early");
        assert_eq!(branch_count(&pool, "run-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn permissions_scope_lease_and_revision_are_always_checked() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        let wrong_owner = decide_attempt(
            &pool,
            &scope,
            OTHER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await;
        assert_eq!(error_code(wrong_owner), "GRAPH_BRANCH_LEASE_STALE");
        let stale_revision = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision + 1,
            now,
        )
        .await;
        assert_eq!(error_code(stale_revision), "GRAPH_BRANCH_REVISION_CONFLICT");
        let wrong_node = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            "a",
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await;
        assert_eq!(error_code(wrong_node), "GRAPH_BRANCH_INVALID");
        let foreign = GraphBranchScope {
            company: CompanyId::new("company-2").unwrap(),
            ..scope.clone()
        };
        let foreign_decide = decide_attempt(
            &pool,
            &foreign,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await;
        assert_eq!(error_code(foreign_decide), "GRAPH_BRANCH_RUN_NOT_FOUND");
        assert_eq!(branch_count(&pool, "run-1").await, 0);
        let (decided, _) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(load_branch(&pool, &foreign, KEY).await, None);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .release_lease(&mut tx, &run_scope(&scope), OWNER, now + 3_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let after_release = decide_attempt(
            &pool,
            &scope,
            OWNER,
            "branch-2",
            NODE,
            &standard_plan(),
            42,
            revision,
            now + 4_000,
        )
        .await;
        assert_eq!(error_code(after_release), "GRAPH_BRANCH_LEASE_STALE");
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
        assert_eq!(branch_count(&pool, "run-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn rollback_never_persists() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphBranchStore::new()
                .decide(
                    &mut tx,
                    &scope,
                    OWNER,
                    KEY,
                    NODE,
                    &standard_plan(),
                    &record(42),
                    &policy(),
                    &ConditionLimits::default(),
                    revision,
                    now,
                )
                .await
                .unwrap();
            tx.rollback().await.unwrap();
        }
        assert_eq!(load_branch(&pool, &scope, KEY).await, None);
        assert_eq!(branch_count(&pool, "run-1").await, 0);
        let (decided, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now + 1_000,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(decided.winning_branch, "b-early");
        assert_eq!(branch_count(&pool, "run-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_decide_same_key_exactly_once() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        let raw = pool.raw().clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for amount in [42_i64, 1_i64] {
            let raw = raw.clone();
            let scope = scope.clone();
            let barrier = Arc::clone(&barrier);
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                let mut connection = raw.acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                let result = PgGraphBranchStore::new()
                    .decide(
                        &mut tx,
                        &scope,
                        OWNER,
                        KEY,
                        NODE,
                        &standard_plan(),
                        &record(amount),
                        &policy(),
                        &ConditionLimits::default(),
                        revision,
                        now,
                    )
                    .await;
                match result {
                    Ok(decided) => {
                        tx.commit().await.unwrap();
                        Ok(decided)
                    }
                    Err(error) => {
                        tx.rollback().await.unwrap();
                        Err(error)
                    }
                }
            }));
        }
        let mut decided_count = 0;
        let mut winners: Vec<GraphBranch> = Vec::new();
        for handle in handles {
            let (branch, outcome) = handle.await.unwrap().unwrap();
            if outcome == GraphBranchDecision::Decided {
                decided_count += 1;
            }
            winners.push(branch);
        }
        assert_eq!(decided_count, 1);
        assert_eq!(winners[0], winners[1]);
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), winners[0]);
    })
    .await;
}

fn migrated_plan() -> BranchPlan {
    BranchPlan::new(vec![
        Branch::guarded("b-late", "e", 20, amt_ge(40)).unwrap(),
        Branch::fallback("b-fb", "x", 0).unwrap(),
        Branch::guarded("b-early", "a", 10, amt_ge(40)).unwrap(),
    ])
    .unwrap()
}

async fn prepare_migrated(pool: &DatabasePool, run_key: &str) -> (GraphBranchScope, u64) {
    let scope = branch_scope(run_key);
    let runs = run_scope(&scope);
    let company = CompanyId::new("company-1").unwrap();
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let revisions = PgGraphRevisionStore::new();
        for (version, doc) in [(1_i64, DOC), (2_i64, DOC_V2)] {
            let revision = GraphRevision {
                company: company.clone(),
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version,
                document: GraphDocument::parse(doc).unwrap(),
                created_by: UserId::new("user-1").unwrap(),
                created_at: 100,
            };
            assert_eq!(
                revisions.insert_revision(&mut tx, &revision).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
        }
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
        PgGraphRunStore::new()
            .start(&mut tx, &runs, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut tx, &runs, OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let stepped = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &runs,
                    owner_token: OWNER,
                    expected_revision: leased.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some(NODE),
                    now,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let old_doc = GraphDocument::parse(DOC).unwrap();
    let new_doc = GraphDocument::parse(DOC_V2).unwrap();
    let before = load_run(pool, &runs).await;
    assert_eq!(before.checkpoint.revision(), stepped.checkpoint.revision());
    assert_running_rejected(pool, &runs, &before, &old_doc, &new_doc, 2, "mig-1").await;
    let now = db_now(pool).await;
    let released = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .release_lease(&mut tx, &runs, OWNER, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    assert_eq!(released.checkpoint.status(), CheckpointStatus::Waiting);
    assert_eq!(
        released.checkpoint.revision(),
        stepped.checkpoint.revision() + 1
    );
    assert_eq!(released.checkpoint.current_node(), Some(NODE));
    let persisted = load_run(pool, &runs).await;
    assert_eq!(persisted.checkpoint.status(), CheckpointStatus::Waiting);
    assert_eq!(
        persisted.checkpoint.revision(),
        released.checkpoint.revision()
    );
    assert_eq!(persisted.checkpoint.current_node(), Some(NODE));
    let plan = plan_migration(&persisted.checkpoint, &old_doc, &new_doc, 2, "mig-1").unwrap();
    let migration_scope = GraphMigrationScope {
        company: company.clone(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    };
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let (_, persisted) = PgGraphMigrationStore::new()
            .migrate(
                &mut tx,
                &migration_scope,
                &plan,
                &UserId::new("user-1").unwrap(),
                now,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
    }
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .load(&mut tx, &runs)
            .await
            .unwrap()
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(run.version, 2);
        assert_eq!(run.checkpoint.pin().graph_revision(), 2);
        assert_eq!(run.checkpoint.current_node(), Some(NODE));
    }
    let now = db_now(pool).await;
    let acquired = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut tx, &runs, OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    (scope, acquired.checkpoint.revision())
}

#[tokio::test]
async fn migrated_run_decides_against_effective_revision() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare_migrated(&pool, "run-1").await;
        let stored_version: i64 =
            sqlx::query_scalar("SELECT version FROM workflow_graph_runs WHERE run_key=$1")
                .bind("run-1")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(stored_version, 1);
        let now = db_now(&pool).await;
        let (decided, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &migrated_plan(),
            1,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(decided.graph_version, 2);
        assert_eq!(decided.winning_branch, "b-fb");
        assert_eq!(decided.winning_target, "x");
        assert!(decided.winning_fallback);
        assert_eq!(decided.base_revision, revision as i64);
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
        assert_eq!(branch_count(&pool, "run-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn replay_after_progress_and_lease_transfer() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let runs = run_scope(&scope);
        let now = db_now(&pool).await;
        let (decided, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &runs,
                        owner_token: OWNER,
                        expected_revision: revision,
                        node_id: NODE,
                        step_key: "k-c",
                        output: "out-c",
                        next_node: Some("a"),
                        now: db_now(&pool).await,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let (replayed, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Replayed);
        assert_eq!(replayed, decided);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .release_lease(&mut tx, &runs, OWNER, db_now(&pool).await)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .acquire_lease(&mut tx, &runs, OTHER, now, now + 600_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let conflicting = BranchPlan::new(vec![
            Branch::guarded("b-early", "a", 99, amt_ge(40)).unwrap(),
            Branch::fallback("b-fb", "b", 0).unwrap(),
        ])
        .unwrap();
        let stale = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(stale), "GRAPH_BRANCH_LEASE_STALE");
        let stale_divergent = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &conflicting,
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(stale_divergent), "GRAPH_BRANCH_LEASE_STALE");
        let former_altered = decide_attempt(
            &pool,
            &scope,
            OWNER,
            "branch-2",
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(former_altered), "GRAPH_BRANCH_LEASE_STALE");
        let former_stale_revision = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision + 1,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(
            error_code(former_stale_revision),
            "GRAPH_BRANCH_LEASE_STALE"
        );
        let (replayed, outcome) = decide_attempt(
            &pool,
            &scope,
            OTHER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Replayed);
        assert_eq!(replayed, decided);
        let (altered_replayed, outcome) = decide_attempt(
            &pool,
            &scope,
            OTHER,
            "branch-2",
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Replayed);
        assert_eq!(altered_replayed, decided);
        assert_eq!(altered_replayed.branch_key.as_str(), KEY);
        let invalid_token = decide_attempt(
            &pool,
            &scope,
            "short",
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(invalid_token), "GRAPH_BRANCH_INVALID");
        let conflicted = decide_attempt(
            &pool,
            &scope,
            OTHER,
            KEY,
            NODE,
            &conflicting,
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(conflicted), "GRAPH_BRANCH_CONFLICT");
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        assert_eq!(
            canonical_count(&pool, "run-1", NODE, revision as i64).await,
            1
        );
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
        assert_eq!(load_branch(&pool, &scope, "branch-2").await, None);
    })
    .await;
}

#[tokio::test]
async fn replay_after_completion() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let runs = run_scope(&scope);
        let now = db_now(&pool).await;
        let (decided, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        let (replayed, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Replayed);
        assert_eq!(replayed, decided);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let finished = PgGraphRunStore::new()
                .finish(
                    &mut tx,
                    &runs,
                    OWNER,
                    revision,
                    "fin-1",
                    db_now(&pool).await,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(finished.status, "completed");
        }
        let conflicting = BranchPlan::new(vec![
            Branch::guarded("b-early", "a", 99, amt_ge(40)).unwrap(),
            Branch::fallback("b-fb", "b", 0).unwrap(),
        ])
        .unwrap();
        let owner_matching = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(owner_matching), "GRAPH_BRANCH_LEASE_STALE");
        let other_matching = decide_attempt(
            &pool,
            &scope,
            OTHER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(other_matching), "GRAPH_BRANCH_LEASE_STALE");
        let owner_conflicting = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &conflicting,
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(owner_conflicting), "GRAPH_BRANCH_LEASE_STALE");
        let other_conflicting = decide_attempt(
            &pool,
            &scope,
            OTHER,
            KEY,
            NODE,
            &conflicting,
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(other_conflicting), "GRAPH_BRANCH_LEASE_STALE");
        let owner_missing = decide_attempt(
            &pool,
            &scope,
            OWNER,
            "branch-2",
            NODE,
            &standard_plan(),
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(owner_missing), "GRAPH_BRANCH_LEASE_STALE");
        let other_missing = decide_attempt(
            &pool,
            &scope,
            OTHER,
            "branch-2",
            NODE,
            &standard_plan(),
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(other_missing), "GRAPH_BRANCH_LEASE_STALE");
        let owner_stale = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision + 1,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(owner_stale), "GRAPH_BRANCH_LEASE_STALE");
        let other_stale = decide_attempt(
            &pool,
            &scope,
            OTHER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision + 1,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(other_stale), "GRAPH_BRANCH_LEASE_STALE");
        let invalid_token = decide_attempt(
            &pool,
            &scope,
            "short",
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(invalid_token), "GRAPH_BRANCH_INVALID");
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        assert_eq!(
            canonical_count(&pool, "run-1", NODE, revision as i64).await,
            1
        );
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
        assert_eq!(load_branch(&pool, &scope, "branch-2").await, None);
    })
    .await;
}

#[tokio::test]
async fn alternate_key_same_run_and_revision_replays_canonical_decision() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let now = db_now(&pool).await;
        let (first, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(first.winning_branch, "b-early");
        assert_eq!(first.winning_target, "a");
        assert_eq!(first.base_revision, revision as i64);
        assert_eq!(first.graph_version, 1);
        let (replayed, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            "branch-2",
            NODE,
            &standard_plan(),
            1,
            revision,
            now + 1_000,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Replayed);
        assert_eq!(replayed, first);
        assert_eq!(replayed.branch_key.as_str(), KEY);
        assert_eq!(replayed.winning_branch, "b-early");
        assert_eq!(replayed.winning_target, "a");
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        assert_eq!(
            canonical_count(&pool, "run-1", NODE, revision as i64).await,
            1
        );
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), first);
        assert_eq!(load_branch(&pool, &scope, "branch-2").await, None);
        let conflicting = BranchPlan::new(vec![
            Branch::guarded("b-early", "a", 99, amt_ge(40)).unwrap(),
            Branch::fallback("b-fb", "b", 0).unwrap(),
        ])
        .unwrap();
        let divergent = decide_attempt(
            &pool,
            &scope,
            OWNER,
            "branch-2",
            NODE,
            &conflicting,
            42,
            revision,
            now + 2_000,
        )
        .await;
        assert_eq!(error_code(divergent), "GRAPH_BRANCH_CONFLICT");
        let unauthorized = decide_attempt(
            &pool,
            &scope,
            OTHER,
            "branch-2",
            NODE,
            &standard_plan(),
            42,
            revision,
            now + 3_000,
        )
        .await;
        assert_eq!(error_code(unauthorized), "GRAPH_BRANCH_LEASE_STALE");
        let stale = decide_attempt(
            &pool,
            &scope,
            OWNER,
            "branch-3",
            NODE,
            &standard_plan(),
            42,
            revision + 1,
            now + 4_000,
        )
        .await;
        assert_eq!(error_code(stale), "GRAPH_BRANCH_REVISION_CONFLICT");
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        assert_eq!(
            canonical_count(&pool, "run-1", NODE, revision as i64).await,
            1
        );
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), first);
        assert_eq!(load_branch(&pool, &scope, "branch-2").await, None);
        assert_eq!(load_branch(&pool, &scope, "branch-3").await, None);
    })
    .await;
}

#[tokio::test]
async fn terminal_altered_key_replay_is_denied_without_new_row() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let runs = run_scope(&scope);
        let now = db_now(&pool).await;
        let (decided, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let finished = PgGraphRunStore::new()
                .finish(
                    &mut tx,
                    &runs,
                    OWNER,
                    revision,
                    "fin-1",
                    db_now(&pool).await,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(finished.status, "completed");
        }
        let conflicting = BranchPlan::new(vec![
            Branch::guarded("b-early", "a", 99, amt_ge(40)).unwrap(),
            Branch::fallback("b-fb", "b", 0).unwrap(),
        ])
        .unwrap();
        let owner_matching = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(owner_matching), "GRAPH_BRANCH_LEASE_STALE");
        let other_matching = decide_attempt(
            &pool,
            &scope,
            OTHER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(other_matching), "GRAPH_BRANCH_LEASE_STALE");
        let owner_conflicting = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &conflicting,
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(owner_conflicting), "GRAPH_BRANCH_LEASE_STALE");
        let other_conflicting = decide_attempt(
            &pool,
            &scope,
            OTHER,
            KEY,
            NODE,
            &conflicting,
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(other_conflicting), "GRAPH_BRANCH_LEASE_STALE");
        let owner_missing = decide_attempt(
            &pool,
            &scope,
            OWNER,
            "branch-2",
            NODE,
            &standard_plan(),
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(owner_missing), "GRAPH_BRANCH_LEASE_STALE");
        let other_missing = decide_attempt(
            &pool,
            &scope,
            OTHER,
            "branch-2",
            NODE,
            &standard_plan(),
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(other_missing), "GRAPH_BRANCH_LEASE_STALE");
        let owner_stale = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision + 1,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(owner_stale), "GRAPH_BRANCH_LEASE_STALE");
        let other_stale = decide_attempt(
            &pool,
            &scope,
            OTHER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision + 1,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(other_stale), "GRAPH_BRANCH_LEASE_STALE");
        let invalid_token = decide_attempt(
            &pool,
            &scope,
            "short",
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(invalid_token), "GRAPH_BRANCH_INVALID");
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        assert_eq!(
            canonical_count(&pool, "run-1", NODE, revision as i64).await,
            1
        );
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
        assert_eq!(load_branch(&pool, &scope, "branch-2").await, None);
    })
    .await;
}

async fn prepare_migrated_after_decide(
    pool: &DatabasePool,
    run_key: &str,
) -> (GraphBranchScope, u64, u64, GraphBranch) {
    let company = CompanyId::new("company-1").unwrap();
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let revision = GraphRevision {
            company: company.clone(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 2,
            document: GraphDocument::parse(DOC_V2).unwrap(),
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
    let (scope, old_revision) = prepare(pool, run_key).await;
    let runs = run_scope(&scope);
    let now = db_now(pool).await;
    let (decided, outcome) = decide_attempt(
        pool,
        &scope,
        OWNER,
        KEY,
        NODE,
        &standard_plan(),
        42,
        old_revision,
        now,
    )
    .await
    .unwrap();
    assert_eq!(outcome, GraphBranchDecision::Decided);
    assert_eq!(decided.graph_version, 1);
    let old_doc = GraphDocument::parse(DOC).unwrap();
    let new_doc = GraphDocument::parse(DOC_V2).unwrap();
    let before = load_run(pool, &runs).await;
    assert_eq!(before.checkpoint.revision(), old_revision);
    assert_running_rejected(pool, &runs, &before, &old_doc, &new_doc, 2, "mig-1").await;
    let now = db_now(pool).await;
    let released = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .release_lease(&mut tx, &runs, OWNER, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    assert_eq!(released.checkpoint.status(), CheckpointStatus::Waiting);
    assert_eq!(released.checkpoint.revision(), old_revision + 1);
    assert_eq!(released.checkpoint.current_node(), Some(NODE));
    let persisted = load_run(pool, &runs).await;
    assert_eq!(persisted.checkpoint.status(), CheckpointStatus::Waiting);
    assert_eq!(
        persisted.checkpoint.revision(),
        released.checkpoint.revision()
    );
    assert_eq!(persisted.checkpoint.current_node(), Some(NODE));
    let plan = plan_migration(&persisted.checkpoint, &old_doc, &new_doc, 2, "mig-1").unwrap();
    let migration_scope = GraphMigrationScope {
        company: company.clone(),
        product: scope.product.clone(),
        workflow: scope.workflow.clone(),
        run_key: run_key.to_owned(),
    };
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let (_, persisted) = PgGraphMigrationStore::new()
            .migrate(
                &mut tx,
                &migration_scope,
                &plan,
                &UserId::new("user-1").unwrap(),
                now,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
    }
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .load(&mut tx, &runs)
            .await
            .unwrap()
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(run.version, 2);
        assert_eq!(run.checkpoint.pin().graph_revision(), 2);
        assert_eq!(run.checkpoint.current_node(), Some(NODE));
    }
    let now = db_now(pool).await;
    let acquired = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut tx, &runs, OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let new_revision = acquired.checkpoint.revision();
    assert_ne!(new_revision, old_revision);
    (scope, old_revision, new_revision, decided)
}

#[tokio::test]
async fn replay_after_graph_version_change_is_rejected_without_new_row() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, old_revision, new_revision, decided) =
            prepare_migrated_after_decide(&pool, "run-1").await;
        assert_eq!(decided.graph_version, 1);
        assert_eq!(decided.base_revision, old_revision as i64);
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        let same_key_old_revision = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            old_revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(
            error_code(same_key_old_revision),
            "GRAPH_BRANCH_REVISION_CONFLICT"
        );
        let same_key_new_revision = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            new_revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(
            error_code(same_key_new_revision),
            "GRAPH_BRANCH_REVISION_CONFLICT"
        );
        let altered_key_old_revision = decide_attempt(
            &pool,
            &scope,
            OWNER,
            "branch-2",
            NODE,
            &standard_plan(),
            42,
            old_revision,
            db_now(&pool).await,
        )
        .await;
        assert_eq!(
            error_code(altered_key_old_revision),
            "GRAPH_BRANCH_REVISION_CONFLICT"
        );
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        assert_eq!(
            canonical_count(&pool, "run-1", NODE, old_revision as i64).await,
            1
        );
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
        assert_eq!(load_branch(&pool, &scope, "branch-2").await, None);
        let (fresh, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            "branch-3",
            NODE,
            &migrated_plan(),
            1,
            new_revision,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(fresh.graph_version, 2);
        assert_eq!(fresh.winning_branch, "b-fb");
        assert_eq!(fresh.winning_target, "x");
        assert!(fresh.winning_fallback);
        assert_eq!(fresh.base_revision, new_revision as i64);
        assert_eq!(branch_count(&pool, "run-1").await, 2);
        assert_eq!(
            canonical_count(&pool, "run-1", NODE, old_revision as i64).await,
            1
        );
        assert_eq!(
            canonical_count(&pool, "run-1", NODE, new_revision as i64).await,
            1
        );
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
        assert_eq!(load_branch(&pool, &scope, "branch-3").await.unwrap(), fresh);
    })
    .await;
}

async fn prepare_company(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
) -> (GraphBranchScope, u64) {
    let company = CompanyId::new(company_id).unwrap();
    let scope = GraphBranchScope {
        company: company.clone(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    };
    let runs = run_scope(&scope);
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
        PgGraphRunStore::new()
            .start(&mut tx, &runs, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut tx, &runs, OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let stepped = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &runs,
                    owner_token: OWNER,
                    expected_revision: leased.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some(NODE),
                    now,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    (scope, stepped.checkpoint.revision())
}

#[tokio::test]
async fn same_branch_key_is_isolated_across_foreign_scope() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let (foreign, foreign_revision) = prepare_company(&pool, "company-2", "run-1").await;
        let now = db_now(&pool).await;
        let (decided, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(decided.winning_target, "a");
        let (foreign_decided, outcome) = decide_attempt(
            &pool,
            &foreign,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            foreign_revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(foreign_decided.winning_branch, "b-fb");
        assert_eq!(foreign_decided.winning_target, "b");
        assert_eq!(decided.company.as_str(), "company-1");
        assert_eq!(foreign_decided.company.as_str(), "company-2");
        assert_eq!(decided.branch_key, foreign_decided.branch_key);
        assert_eq!(branch_count(&pool, "run-1").await, 2);
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
        assert_eq!(
            load_branch(&pool, &foreign, KEY).await.unwrap(),
            foreign_decided
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn durable_restart_replays_committed_branch_with_different_input() {
    fixture::with_database_pair(2, |source, target, restorer| async move {
        migrate(&source).await;
        let (scope, revision) = prepare(&source, "run-1").await;
        let now = db_now(&source).await;
        let (decided, outcome) = decide_attempt(
            &source,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(decided.winning_branch, "b-early");
        assert_eq!(decided.winning_target, "a");
        restorer.restore().await;
        assert_eq!(load_branch(&target, &scope, KEY).await.unwrap(), decided);
        let now = db_now(&target).await;
        let (replayed, outcome) = decide_attempt(
            &target,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Replayed);
        assert_eq!(replayed, decided);
        assert_eq!(replayed.winning_branch, "b-early");
        assert_eq!(replayed.winning_target, "a");
        assert_eq!(branch_count(&target, "run-1").await, 1);
        assert_eq!(branch_count(&source, "run-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn resume_committed_branch_after_lease_transfer_with_changed_input_advances_committed_successor() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let runs = run_scope(&scope);
        let now = db_now(&pool).await;
        let (decided, outcome) = decide_attempt(
            &pool,
            &scope,
            OWNER,
            KEY,
            NODE,
            &standard_plan(),
            42,
            revision,
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Decided);
        assert_eq!(decided.winning_branch, "b-early");
        assert_eq!(decided.winning_target, "a");
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .release_lease(&mut tx, &runs, OWNER, db_now(&pool).await)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .acquire_lease(&mut tx, &runs, OTHER, now, now + 600_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let parked = load_run(&pool, &runs).await;
        assert_eq!(parked.checkpoint.current_node(), Some(NODE));
        let advance_revision = parked.checkpoint.revision();
        assert_ne!(advance_revision, revision);
        let (resumed, outcome) = decide_attempt(
            &pool,
            &scope,
            OTHER,
            KEY,
            NODE,
            &standard_plan(),
            1,
            revision,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchDecision::Replayed);
        assert_eq!(resumed, decided);
        assert_eq!(resumed.winning_branch, "b-early");
        assert_eq!(resumed.winning_target, "a");
        assert!(!resumed.winning_fallback);
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        assert_eq!(
            canonical_count(&pool, "run-1", NODE, revision as i64).await,
            1
        );
        let advanced = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &runs,
                        owner_token: OTHER,
                        expected_revision: advance_revision,
                        node_id: NODE,
                        step_key: "k-c",
                        output: "out-c",
                        next_node: Some(resumed.winning_target.as_str()),
                        now: db_now(&pool).await,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(advanced.checkpoint.current_node(), Some("a"));
        assert_ne!(advanced.checkpoint.revision(), advance_revision);
        assert_eq!(branch_count(&pool, "run-1").await, 1);
        assert_eq!(load_branch(&pool, &scope, KEY).await.unwrap(), decided);
    })
    .await;
}

#[tokio::test]
async fn complete_step_rejects_foreign_non_edge_target_from_condition() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (scope, revision) = prepare(&pool, "run-1").await;
        let runs = run_scope(&scope);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let result = PgGraphRunStore::new()
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &runs,
                        owner_token: OWNER,
                        expected_revision: revision,
                        node_id: NODE,
                        step_key: "k-foreign",
                        output: "out-foreign",
                        next_node: Some("e"),
                        now: db_now(&pool).await,
                    },
                )
                .await;
            tx.rollback().await.unwrap();
            assert_eq!(error_code(result), "GRAPH_RUN_INVALID");
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .load(&mut tx, &runs)
                .await
                .unwrap()
                .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(run.checkpoint.current_node(), Some(NODE));
            assert_eq!(run.checkpoint.revision(), revision);
        }
        assert_eq!(branch_count(&pool, "run-1").await, 0);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &runs,
                        owner_token: OWNER,
                        expected_revision: revision,
                        node_id: NODE,
                        step_key: "k-c",
                        output: "out-c",
                        next_node: Some("a"),
                        now: db_now(&pool).await,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(run.checkpoint.current_node(), Some("a"));
        }
    })
    .await;
}

const JOIN_DOC_V1: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"p\",\"kind\":\"split\",\"config\":{\"join\":\"j\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"j\",\"kind\":\"join\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"p\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"p\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"p\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"a\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"b\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"j\",\"to\":\"e\",\"kind\":\"next\"}]}";
const JOIN_DOC_V2: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"p\",\"kind\":\"split\",\"config\":{\"join\":\"j\"}},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"a2\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"j\",\"kind\":\"join\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"p\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"p\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"p\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"a\",\"to\":\"a2\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"a2\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e6\",\"from\":\"b\",\"to\":\"j\",\"kind\":\"next\"},{\"id\":\"e7\",\"from\":\"j\",\"to\":\"e\",\"kind\":\"next\"}]}";

fn join_run_scope(run_key: &str) -> GraphRunScope {
    GraphRunScope {
        company: CompanyId::new("company-1").unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn join_scope(run_key: &str, iteration: u32) -> GraphJoinScope {
    GraphJoinScope {
        company: CompanyId::new("company-1").unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
        node_id: "j".to_owned(),
        iteration,
    }
}

async fn fork_attempt(
    pool: &DatabasePool,
    scope: &GraphJoinScope,
    branches: &[&str],
    now: i64,
) -> Result<(GraphJoin, GraphJoinFork), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphJoinStore::new()
        .fork(&mut tx, scope, OWNER, branches, now)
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
    let result = PgGraphJoinStore::new()
        .receive(&mut tx, scope, OWNER, expected_revision, branch, key, now)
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

#[allow(clippy::too_many_arguments)]
async fn append_attempt(
    pool: &DatabasePool,
    scope: &GraphJoinScope,
    branch_id: &str,
    expected_seq: i64,
    step_key: &str,
    node_id: &str,
    next_node: Option<&str>,
    now: i64,
) -> Result<(GraphBranchStep, GraphBranchStepAppend), Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphJoinStore::new()
        .append_branch_step(
            &mut tx,
            scope,
            OWNER,
            branch_id,
            expected_seq,
            step_key,
            node_id,
            next_node,
            &serde_json::json!({"ok": step_key}),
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
    let loaded = PgGraphJoinStore::new().load(&mut tx, scope).await.unwrap();
    tx.rollback().await.unwrap();
    loaded
}

async fn load_join_attempt(
    pool: &DatabasePool,
    scope: &GraphJoinScope,
) -> Result<Option<GraphJoin>, Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let loaded = PgGraphJoinStore::new().load(&mut tx, scope).await;
    tx.rollback().await.unwrap();
    loaded
}

struct StepAttemptArgs<'a> {
    runs: &'a GraphRunScope,
    expected_revision: u64,
    node_id: &'a str,
    step_key: &'a str,
    output: &'a str,
    next_node: Option<&'a str>,
    now: i64,
}

async fn complete_step_attempt(
    pool: &DatabasePool,
    args: StepAttemptArgs<'_>,
) -> Result<GraphRun, Error> {
    let StepAttemptArgs {
        runs,
        expected_revision,
        node_id,
        step_key,
        output,
        next_node,
        now,
    } = args;
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let result = PgGraphRunStore::new()
        .complete_step(
            &mut tx,
            RunCompleteStepArgs {
                scope: runs,
                owner_token: OWNER,
                expected_revision,
                node_id,
                step_key,
                output,
                next_node,
                now,
            },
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

async fn load_run(pool: &DatabasePool, runs: &GraphRunScope) -> GraphRun {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let loaded = PgGraphRunStore::new()
        .load(&mut tx, runs)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    loaded
}

async fn run_step_count(pool: &DatabasePool, run_key: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM workflow_graph_run_steps WHERE run_key=$1")
        .bind(run_key)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn prepare_join_at_split(pool: &DatabasePool, run_key: &str) -> (GraphRunScope, u64) {
    let runs = join_run_scope(run_key);
    let company = CompanyId::new("company-1").unwrap();
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let revisions = PgGraphRevisionStore::new();
        for (version, doc) in [(1_i64, JOIN_DOC_V1), (2_i64, JOIN_DOC_V2)] {
            let revision = GraphRevision {
                company: company.clone(),
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version,
                document: GraphDocument::parse(doc).unwrap(),
                created_by: UserId::new("user-1").unwrap(),
                created_at: 100,
            };
            assert_eq!(
                revisions.insert_revision(&mut tx, &revision).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
        }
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
        PgGraphRunStore::new()
            .start(&mut tx, &runs, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut tx, &runs, OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let stepped = complete_step_attempt(
        pool,
        StepAttemptArgs {
            runs: &runs,
            expected_revision: leased.checkpoint.revision(),
            node_id: "s",
            step_key: "k-s",
            output: "out-s",
            next_node: Some("p"),
            now,
        },
    )
    .await
    .unwrap();
    assert_eq!(stepped.checkpoint.current_node(), Some("p"));
    (runs, stepped.checkpoint.revision())
}

async fn release_and_migrate_join(pool: &DatabasePool, runs: &GraphRunScope, run_key: &str) -> u64 {
    let old_doc = GraphDocument::parse(JOIN_DOC_V1).unwrap();
    let new_doc = GraphDocument::parse(JOIN_DOC_V2).unwrap();
    let before = load_run(pool, runs).await;
    assert_running_rejected(pool, runs, &before, &old_doc, &new_doc, 2, "mig-1").await;
    let before_revision = before.checkpoint.revision();
    let now = db_now(pool).await;
    let released = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .release_lease(&mut tx, runs, OWNER, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    assert_eq!(released.checkpoint.status(), CheckpointStatus::Waiting);
    assert_eq!(released.checkpoint.revision(), before_revision + 1);
    assert_eq!(released.checkpoint.current_node(), Some("p"));
    let persisted = load_run(pool, runs).await;
    assert_eq!(persisted.checkpoint.status(), CheckpointStatus::Waiting);
    assert_eq!(
        persisted.checkpoint.revision(),
        released.checkpoint.revision()
    );
    assert_eq!(persisted.checkpoint.current_node(), Some("p"));
    let plan = plan_migration(&persisted.checkpoint, &old_doc, &new_doc, 2, "mig-1").unwrap();
    let migration_scope = GraphMigrationScope {
        company: CompanyId::new("company-1").unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    };
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let (_, persisted) = PgGraphMigrationStore::new()
            .migrate(
                &mut tx,
                &migration_scope,
                &plan,
                &UserId::new("user-1").unwrap(),
                now,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
    }
    let loaded = load_run(pool, runs).await;
    assert_eq!(loaded.version, 2);
    assert_eq!(loaded.checkpoint.pin().graph_revision(), 2);
    assert_eq!(loaded.checkpoint.current_node(), Some("p"));
    let now = db_now(pool).await;
    let acquired = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut tx, runs, OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    acquired.checkpoint.revision()
}

#[tokio::test]
async fn complete_step_rejects_stale_join_history_after_version_change() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (runs, revision) = prepare_join_at_split(&pool, "run-1").await;
        let first = join_scope("run-1", 0);
        let now = db_now(&pool).await;
        let (forked, outcome) = fork_attempt(&pool, &first, &["b", "a"], now).await.unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(forked.revision, 0);
        assert_eq!(forked.state.expected(), ["a", "b"]);
        let token_a0 = forked.state.token("a");
        let token_b0 = forked.state.token("b");
        for (branch, step_key) in [("a", "k-a1"), ("b", "k-b1")] {
            let (step, outcome) = append_attempt(
                &pool,
                &first,
                branch,
                0,
                step_key,
                branch,
                Some("j"),
                db_now(&pool).await,
            )
            .await
            .unwrap();
            assert_eq!(outcome, GraphBranchStepAppend::Appended);
            assert_eq!(step.branch_id, branch);
            assert_eq!(step.next_node.as_deref(), Some("j"));
        }
        let (recorded, outcome) = receive_attempt(
            &pool,
            &first,
            0,
            "a",
            &token_a0,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(recorded.revision, 1);
        let (joined, outcome) = receive_attempt(
            &pool,
            &first,
            1,
            "b",
            &token_b0,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(joined.revision, 2);
        assert_eq!(joined.state.receipts().len(), 2);
        for (branch, token) in [("a", &token_a0), ("b", &token_b0)] {
            assert!(joined
                .state
                .receipts()
                .iter()
                .any(|receipt| receipt.branch() == branch && receipt.key() == token.as_str()));
        }
        assert_eq!(run_step_count(&pool, "run-1").await, 1);
        let new_revision = release_and_migrate_join(&pool, &runs, "run-1").await;
        assert_ne!(new_revision, revision);
        let stale = complete_step_attempt(
            &pool,
            StepAttemptArgs {
                runs: &runs,
                expected_revision: new_revision,
                node_id: "p",
                step_key: "k-p-stale",
                output: "split:j:0",
                next_node: Some("j"),
                now: db_now(&pool).await,
            },
        )
        .await;
        assert_eq!(error_code(stale), "GRAPH_JOIN_STEP_INVALID");
        let loaded = load_run(&pool, &runs).await;
        assert_eq!(loaded.checkpoint.current_node(), Some("p"));
        assert_eq!(loaded.checkpoint.revision(), new_revision);
        assert_eq!(run_step_count(&pool, "run-1").await, 1);
        let stale_join = load_join(&pool, &first).await.unwrap();
        assert_eq!(stale_join.status, "joined");
        assert_eq!(stale_join.revision, 2);
        assert!(stale_join.state.is_joined());
        assert_eq!(stale_join.state.receipts().len(), 2);
        let second = join_scope("run-1", 1);
        let (forked, outcome) = fork_attempt(&pool, &second, &["a", "b"], db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(forked.state.expected(), ["a", "b"]);
        let token_a1 = forked.state.token("a");
        let token_b1 = forked.state.token("b");
        let (step, outcome) = append_attempt(
            &pool,
            &second,
            "a",
            0,
            "k2-a1",
            "a",
            Some("a2"),
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step.seq, 1);
        let (step, outcome) = append_attempt(
            &pool,
            &second,
            "a",
            1,
            "k2-a2",
            "a2",
            Some("j"),
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step.seq, 2);
        let (step, outcome) = append_attempt(
            &pool,
            &second,
            "b",
            0,
            "k2-b1",
            "b",
            Some("j"),
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step.branch_id, "b");
        let (recorded, outcome) = receive_attempt(
            &pool,
            &second,
            0,
            "a",
            &token_a1,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(recorded.revision, 1);
        let (joined, outcome) = receive_attempt(
            &pool,
            &second,
            1,
            "b",
            &token_b1,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert!(joined.state.is_joined());
        assert_eq!(joined.revision, 2);
        let advanced = complete_step_attempt(
            &pool,
            StepAttemptArgs {
                runs: &runs,
                expected_revision: new_revision,
                node_id: "p",
                step_key: "k-p",
                output: "split:j:1",
                next_node: Some("j"),
                now: db_now(&pool).await,
            },
        )
        .await
        .unwrap();
        assert_eq!(advanced.checkpoint.current_node(), Some("j"));
        let joined_output = format!("joined:j:1:{}", joined.revision);
        let finished_step = complete_step_attempt(
            &pool,
            StepAttemptArgs {
                runs: &runs,
                expected_revision: advanced.checkpoint.revision(),
                node_id: "j",
                step_key: "k-j",
                output: &joined_output,
                next_node: Some("e"),
                now: db_now(&pool).await,
            },
        )
        .await
        .unwrap();
        assert_eq!(finished_step.checkpoint.current_node(), Some("e"));
        assert_eq!(run_step_count(&pool, "run-1").await, 3);
        let loaded = load_run(&pool, &runs).await;
        assert_eq!(loaded.checkpoint.current_node(), Some("e"));
        assert_eq!(
            loaded.checkpoint.revision(),
            finished_step.checkpoint.revision()
        );
    })
    .await;
}

#[tokio::test]
async fn forged_wrong_iteration_receipt_rejected_at_join_load() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (runs, revision) = prepare_join_at_split(&pool, "run-1").await;
        let first = join_scope("run-1", 0);
        let (forked, outcome) = fork_attempt(&pool, &first, &["b", "a"], db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(forked.revision, 0);
        let token_a0 = forked.state.token("a");
        let token_b0 = forked.state.token("b");
        for (branch, step_key) in [("a", "k-a1"), ("b", "k-b1")] {
            let (_, outcome) = append_attempt(
                &pool,
                &first,
                branch,
                0,
                step_key,
                branch,
                Some("j"),
                db_now(&pool).await,
            )
            .await
            .unwrap();
            assert_eq!(outcome, GraphBranchStepAppend::Appended);
        }
        let (recorded, outcome) = receive_attempt(
            &pool,
            &first,
            0,
            "a",
            &token_a0,
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(recorded.revision, 1);
        let instance = recorded.state.receipts()[0].instance().to_owned();
        let forged_key = branch_key(&runs, "j", 1, "b");
        assert_ne!(forged_key, branch_key(&runs, "j", 0, "b"));
        assert_ne!(forged_key, token_b0);
        let state_text: String = sqlx::query_scalar(
            "SELECT state::text FROM workflow_graph_joins \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND node_id='j' AND iteration=0",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let mut state: serde_json::Value = serde_json::from_str(&state_text).unwrap();
        state["status"] = serde_json::Value::String("joined".to_owned());
        state["revision"] = serde_json::json!(2);
        state["receipts"] = serde_json::json!([
            {"branch": "a", "key": token_a0.clone(), "instance": instance.clone()},
            {"branch": "b", "key": forged_key.clone(), "instance": instance}
        ]);
        let updated = sqlx::query(
            "UPDATE workflow_graph_joins \
             SET state=$1::jsonb,status='joined',revision=revision+1,version=version+1,\
             updated_at=updated_at+1,joined_at=updated_at+1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND node_id='j' AND iteration=0 AND revision=1 AND status='pending'",
        )
        .bind(state.to_string())
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let forged_load = load_join_attempt(&pool, &first).await;
        assert_eq!(error_code(forged_load), "GRAPH_JOIN_SOURCE_INVALID");
        let stored_text: String = sqlx::query_scalar(
            "SELECT state::text FROM workflow_graph_joins \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' \
             AND run_key='run-1' AND node_id='j' AND iteration=0",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(stored_text.contains(&forged_key));
        assert_eq!(run_step_count(&pool, "run-1").await, 1);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "a").await, 1);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "b").await, 1);
        let loaded = load_run(&pool, &runs).await;
        assert_eq!(loaded.checkpoint.current_node(), Some("p"));
        assert_eq!(loaded.checkpoint.revision(), revision);
        assert_eq!(loaded.checkpoint.pin().graph_revision(), 1);
    })
    .await;
}

async fn branch_step_count(
    pool: &DatabasePool,
    run_key: &str,
    iteration: i64,
    branch_id: &str,
) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_branch_steps WHERE run_key=$1 AND iteration=$2 AND branch_id=$3",
    )
    .bind(run_key)
    .bind(iteration)
    .bind(branch_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn join_count(pool: &DatabasePool, run_key: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM workflow_graph_joins WHERE run_key=$1")
        .bind(run_key)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn sibling_identical_step_keys_replay_and_cross_split_epoch_without_partial_mutation() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let (runs, revision) = prepare_join_at_split(&pool, "run-1").await;
        let first = join_scope("run-1", 0);
        let (forked, outcome) = fork_attempt(&pool, &first, &["b", "a"], db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(forked.revision, 0);
        assert_eq!(forked.state.expected(), ["a", "b"]);
        let key_a0 = forked.state.token("a");
        let key_b0 = forked.state.token("b");
        let (step_a, outcome) = append_attempt(
            &pool,
            &first,
            "a",
            0,
            "k-shared",
            "a",
            Some("j"),
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step_a.seq, 1);
        assert_eq!(step_a.branch_id, "a");
        assert_eq!(step_a.iteration, 0);
        let (step_b, outcome) = append_attempt(
            &pool,
            &first,
            "b",
            0,
            "k-shared",
            "b",
            Some("j"),
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step_b.seq, 1);
        assert_eq!(step_b.branch_id, "b");
        assert_eq!(step_b.step_key, step_a.step_key);
        let (replayed, outcome) = append_attempt(
            &pool,
            &first,
            "a",
            0,
            "k-shared",
            "a",
            Some("j"),
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Replayed);
        assert_eq!(replayed, step_a);
        let cursor = append_attempt(
            &pool,
            &first,
            "a",
            1,
            "k-shared",
            "a",
            Some("j"),
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(cursor), "GRAPH_JOIN_STEP_CURSOR_CONFLICT");
        assert_eq!(branch_step_count(&pool, "run-1", 0, "a").await, 1);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "b").await, 1);
        assert_eq!(run_step_count(&pool, "run-1").await, 1);
        let (recorded, outcome) =
            receive_attempt(&pool, &first, 0, "a", &key_a0, db_now(&pool).await)
                .await
                .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(recorded.revision, 1);
        let sibling = receive_attempt(&pool, &first, 1, "b", &key_a0, db_now(&pool).await).await;
        assert_eq!(error_code(sibling), "GRAPH_JOIN_REVISION_CONFLICT");
        let loaded = load_join(&pool, &first).await.unwrap();
        assert_eq!(loaded.revision, 1);
        assert_eq!(loaded.status, "pending");
        assert_eq!(loaded.state.receipts().len(), 1);
        assert_eq!(loaded.state.receipts()[0].branch(), "a");
        assert_eq!(loaded.state.receipts()[0].key(), key_a0.as_str());
        assert_eq!(branch_step_count(&pool, "run-1", 0, "a").await, 1);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "b").await, 1);
        let (joined, outcome) =
            receive_attempt(&pool, &first, 1, "b", &key_b0, db_now(&pool).await)
                .await
                .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert_eq!(joined.revision, 2);
        let (replayed_join, outcome) =
            receive_attempt(&pool, &first, 2, "a", &key_a0, db_now(&pool).await)
                .await
                .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(replayed_join.revision, 2);
        assert!(replayed_join.state.is_joined());
        let new_revision = release_and_migrate_join(&pool, &runs, "run-1").await;
        assert_ne!(new_revision, revision);
        let stale_append = append_attempt(
            &pool,
            &first,
            "a",
            1,
            "k-stale-a2",
            "a2",
            Some("j"),
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(stale_append), "GRAPH_JOIN_EPOCH_STALE");
        let stale_exact_replay = append_attempt(
            &pool,
            &first,
            "a",
            0,
            "k-shared",
            "a",
            Some("j"),
            db_now(&pool).await,
        )
        .await;
        assert_eq!(error_code(stale_exact_replay), "GRAPH_JOIN_BRANCH_RECEIVED");
        let stale_sibling =
            receive_attempt(&pool, &first, 2, "b", &key_a0, db_now(&pool).await).await;
        assert_eq!(error_code(stale_sibling), "GRAPH_JOIN_REVISION_CONFLICT");
        let (stale_replay, outcome) =
            receive_attempt(&pool, &first, 2, "a", &key_a0, db_now(&pool).await)
                .await
                .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Replayed);
        assert_eq!(stale_replay.revision, 2);
        assert!(stale_replay.state.is_joined());
        assert_eq!(stale_replay.state.receipts().len(), 2);
        let stale_split = complete_step_attempt(
            &pool,
            StepAttemptArgs {
                runs: &runs,
                expected_revision: new_revision,
                node_id: "p",
                step_key: "k-p-old",
                output: "split:j:0",
                next_node: Some("j"),
                now: db_now(&pool).await,
            },
        )
        .await;
        assert_eq!(error_code(stale_split), "GRAPH_JOIN_STEP_INVALID");
        let loaded = load_join(&pool, &first).await.unwrap();
        assert_eq!(loaded.revision, 2);
        assert_eq!(loaded.status, "joined");
        assert_eq!(loaded.state.receipts().len(), 2);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "a").await, 1);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "b").await, 1);
        assert_eq!(run_step_count(&pool, "run-1").await, 1);
        let loaded_run = load_run(&pool, &runs).await;
        assert_eq!(loaded_run.checkpoint.current_node(), Some("p"));
        assert_eq!(loaded_run.checkpoint.revision(), new_revision);
        assert_eq!(loaded_run.checkpoint.pin().graph_revision(), 2);
        let second = join_scope("run-1", 1);
        let (forked, outcome) = fork_attempt(&pool, &second, &["a", "b"], db_now(&pool).await)
            .await
            .unwrap();
        assert_eq!(outcome, GraphJoinFork::Forked);
        assert_eq!(forked.state.expected(), ["a", "b"]);
        let key_a1 = forked.state.token("a");
        let key_b1 = forked.state.token("b");
        let (step_a1, outcome) = append_attempt(
            &pool,
            &second,
            "a",
            0,
            "k-shared",
            "a",
            Some("a2"),
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step_a1.seq, 1);
        assert_eq!(step_a1.iteration, 1);
        let (step_b1, outcome) = append_attempt(
            &pool,
            &second,
            "b",
            0,
            "k-shared",
            "b",
            Some("j"),
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step_b1.seq, 1);
        assert_eq!(step_b1.step_key, step_a1.step_key);
        let (replayed, outcome) = append_attempt(
            &pool,
            &second,
            "a",
            0,
            "k-shared",
            "a",
            Some("a2"),
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Replayed);
        assert_eq!(replayed, step_a1);
        let (step_a2, outcome) = append_attempt(
            &pool,
            &second,
            "a",
            1,
            "k-a2",
            "a2",
            Some("j"),
            db_now(&pool).await,
        )
        .await
        .unwrap();
        assert_eq!(outcome, GraphBranchStepAppend::Appended);
        assert_eq!(step_a2.seq, 2);
        let (recorded, outcome) =
            receive_attempt(&pool, &second, 0, "a", &key_a1, db_now(&pool).await)
                .await
                .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(recorded.revision, 1);
        let sibling = receive_attempt(&pool, &second, 1, "b", &key_a1, db_now(&pool).await).await;
        assert_eq!(error_code(sibling), "GRAPH_JOIN_REVISION_CONFLICT");
        let loaded = load_join(&pool, &second).await.unwrap();
        assert_eq!(loaded.revision, 1);
        assert_eq!(loaded.state.receipts().len(), 1);
        assert_eq!(loaded.state.receipts()[0].key(), key_a1.as_str());
        assert_eq!(branch_step_count(&pool, "run-1", 1, "a").await, 2);
        assert_eq!(branch_step_count(&pool, "run-1", 1, "b").await, 1);
        assert_eq!(run_step_count(&pool, "run-1").await, 1);
        let (joined, outcome) =
            receive_attempt(&pool, &second, 1, "b", &key_b1, db_now(&pool).await)
                .await
                .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert_eq!(joined.revision, 2);
        let advanced = complete_step_attempt(
            &pool,
            StepAttemptArgs {
                runs: &runs,
                expected_revision: new_revision,
                node_id: "p",
                step_key: "k-p",
                output: "split:j:1",
                next_node: Some("j"),
                now: db_now(&pool).await,
            },
        )
        .await
        .unwrap();
        assert_eq!(advanced.checkpoint.current_node(), Some("j"));
        let joined_output = format!("joined:j:1:{}", joined.revision);
        let finished_step = complete_step_attempt(
            &pool,
            StepAttemptArgs {
                runs: &runs,
                expected_revision: advanced.checkpoint.revision(),
                node_id: "j",
                step_key: "k-j",
                output: &joined_output,
                next_node: Some("e"),
                now: db_now(&pool).await,
            },
        )
        .await
        .unwrap();
        assert_eq!(finished_step.checkpoint.current_node(), Some("e"));
        assert_eq!(run_step_count(&pool, "run-1").await, 3);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "a").await, 1);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "b").await, 1);
        assert_eq!(branch_step_count(&pool, "run-1", 1, "a").await, 2);
        assert_eq!(branch_step_count(&pool, "run-1", 1, "b").await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_duplicate_split_rollback_leaves_no_extra_branch_tokens() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let (runs, revision) = prepare_join_at_split(&pool, "run-1").await;
        let first = join_scope("run-1", 0);
        let now = db_now(&pool).await;
        let raw = pool.raw().clone();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let rolled_raw = raw.clone();
        let rolled_scope = first.clone();
        let rolled = tokio::spawn(async move {
            let mut connection = rolled_raw.acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let forked = PgGraphJoinStore::new()
                .fork(&mut tx, &rolled_scope, OWNER, &["b", "a"], now)
                .await
                .unwrap();
            started_tx.send(()).unwrap();
            release_rx.await.unwrap();
            tx.rollback().await.unwrap();
            forked
        });
        started_rx.await.unwrap();
        let committed_raw = raw.clone();
        let committed_scope = first.clone();
        let committed = tokio::spawn(async move {
            let mut connection = committed_raw.acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let forked = PgGraphJoinStore::new()
                .fork(&mut tx, &committed_scope, OWNER, &["b", "a"], now)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            forked
        });
        release_tx.send(()).unwrap();
        let (rolled_join, rolled_outcome) = rolled.await.unwrap();
        let (committed_join, committed_outcome) = committed.await.unwrap();
        assert_eq!(rolled_outcome, GraphJoinFork::Forked);
        assert_eq!(committed_outcome, GraphJoinFork::Forked);
        assert_eq!(rolled_join, committed_join);
        assert_eq!(committed_join.state.expected(), ["a", "b"]);
        assert_eq!(join_count(&pool, "run-1").await, 1);
        assert_eq!(load_join(&pool, &first).await.unwrap(), committed_join);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "a").await, 0);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "b").await, 0);
        for branch in ["a", "b"] {
            let (_, outcome) = append_attempt(
                &pool,
                &first,
                branch,
                0,
                &format!("k-{branch}1"),
                branch,
                Some("j"),
                db_now(&pool).await,
            )
            .await
            .unwrap();
            assert_eq!(outcome, GraphBranchStepAppend::Appended);
        }
        let key_a = committed_join.state.token("a");
        let (recorded, outcome) =
            receive_attempt(&pool, &first, 0, "a", &key_a, db_now(&pool).await)
                .await
                .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Recorded);
        assert_eq!(recorded.revision, 1);
        let key_b = committed_join.state.token("b");
        let (joined, outcome) =
            receive_attempt(&pool, &first, 1, "b", &key_b, db_now(&pool).await)
                .await
                .unwrap();
        assert_eq!(outcome, GraphJoinReceive::Joined);
        assert_eq!(joined.revision, 2);
        assert!(joined.state.is_joined());
        assert_eq!(run_step_count(&pool, "run-1").await, 1);
        let split_now = db_now(&pool).await;
        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let rolled_raw = raw.clone();
        let rolled_runs = runs.clone();
        let rolled = tokio::spawn(async move {
            let mut connection = rolled_raw.acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let advanced = PgGraphRunStore::new()
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &rolled_runs,
                        owner_token: OWNER,
                        expected_revision: revision,
                        node_id: "p",
                        step_key: "k-p",
                        output: "split:j:0",
                        next_node: Some("j"),
                        now: split_now,
                    },
                )
                .await
                .unwrap();
            started_tx.send(()).unwrap();
            release_rx.await.unwrap();
            tx.rollback().await.unwrap();
            advanced
        });
        started_rx.await.unwrap();
        let committed_raw = raw.clone();
        let committed_runs = runs.clone();
        let committed = tokio::spawn(async move {
            let mut connection = committed_raw.acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let advanced = PgGraphRunStore::new()
                .complete_step(
                    &mut tx,
                    RunCompleteStepArgs {
                        scope: &committed_runs,
                        owner_token: OWNER,
                        expected_revision: revision,
                        node_id: "p",
                        step_key: "k-p",
                        output: "split:j:0",
                        next_node: Some("j"),
                        now: split_now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            advanced
        });
        release_tx.send(()).unwrap();
        let rolled_run = rolled.await.unwrap();
        let committed_run = committed.await.unwrap();
        assert_eq!(rolled_run.checkpoint.current_node(), Some("j"));
        assert_eq!(rolled_run.checkpoint.revision(), committed_run.checkpoint.revision());
        assert_ne!(committed_run.checkpoint.revision(), revision);
        assert_eq!(join_count(&pool, "run-1").await, 1);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "a").await, 1);
        assert_eq!(branch_step_count(&pool, "run-1", 0, "b").await, 1);
        assert_eq!(run_step_count(&pool, "run-1").await, 2);
        let stored_join = load_join(&pool, &first).await.unwrap();
        assert_eq!(stored_join.status, "joined");
        assert_eq!(stored_join.revision, 2);
        assert_eq!(stored_join.state.receipts().len(), 2);
        let stored = load_run(&pool, &runs).await;
        assert_eq!(stored.checkpoint.current_node(), Some("j"));
        assert_eq!(stored.checkpoint.revision(), committed_run.checkpoint.revision());
        assert_eq!(stored.checkpoint.pin().graph_revision(), 1);
    })
    .await;
}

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
use erpx_workflow_server::public::graph_migration::{
    GraphMigrationPersist, GraphMigrationScope, PgGraphMigrationStore, plan_migration,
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
        PgGraphRunStore::new()
            .start(&mut *tx, &runs, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut *tx, &runs, OWNER, now, now + 600_000)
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
                &mut *tx,
                &runs,
                OWNER,
                leased.checkpoint.revision(),
                "s",
                "k-s",
                "out-s",
                Some(NODE),
                now,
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
            &mut *tx,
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
        .load(&mut *tx, scope, branch_key)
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
        assert_eq!(decided.lease_fence, 2);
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
                .release_lease(&mut *tx, &run_scope(&scope), OWNER, now + 3_000)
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
                    &mut *tx,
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
                        &mut *tx,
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
                revisions
                    .insert_revision(&mut *tx, &revision)
                    .await
                    .unwrap(),
                GraphRevisionInsert::Inserted
            );
        }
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
        PgGraphRunStore::new()
            .start(&mut *tx, &runs, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut *tx, &runs, OWNER, now, now + 600_000)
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
                &mut *tx,
                &runs,
                OWNER,
                leased.checkpoint.revision(),
                "s",
                "k-s",
                "out-s",
                Some(NODE),
                now,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let released = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .release_lease(&mut *tx, &runs, OWNER, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    assert_eq!(
        stepped.checkpoint.revision(),
        released.checkpoint.revision()
    );
    let plan = plan_migration(
        &released.checkpoint,
        &GraphDocument::parse(DOC).unwrap(),
        &GraphDocument::parse(DOC_V2).unwrap(),
        2,
        "mig-1",
    )
    .unwrap();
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
                &mut *tx,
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
            .load(&mut *tx, &runs)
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
            .acquire_lease(&mut *tx, &runs, OWNER, now, now + 600_000)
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
                    &mut *tx,
                    &runs,
                    OWNER,
                    revision,
                    NODE,
                    "k-c",
                    "out-c",
                    Some("a"),
                    db_now(&pool).await,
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
                .release_lease(&mut *tx, &runs, OWNER, db_now(&pool).await)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let now = db_now(&pool).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            PgGraphRunStore::new()
                .acquire_lease(&mut *tx, &runs, OTHER, now, now + 600_000)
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
        assert_eq!(error_code(former_stale_revision), "GRAPH_BRANCH_LEASE_STALE");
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
                    &mut *tx,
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
                    &mut *tx,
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
                .insert_revision(&mut *tx, &revision)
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
    let now = db_now(pool).await;
    let released = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .release_lease(&mut *tx, &runs, OWNER, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    assert_eq!(released.checkpoint.revision(), old_revision);
    let plan = plan_migration(
        &released.checkpoint,
        &GraphDocument::parse(DOC).unwrap(),
        &GraphDocument::parse(DOC_V2).unwrap(),
        2,
        "mig-1",
    )
    .unwrap();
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
                &mut *tx,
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
            .load(&mut *tx, &runs)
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
            .acquire_lease(&mut *tx, &runs, OWNER, now, now + 600_000)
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
        assert_eq!(
            load_branch(&pool, &scope, "branch-3").await.unwrap(),
            fresh
        );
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
        PgGraphRunStore::new()
            .start(&mut *tx, &runs, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut *tx, &runs, OWNER, now, now + 600_000)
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
                &mut *tx,
                &runs,
                OWNER,
                leased.checkpoint.revision(),
                "s",
                "k-s",
                "out-s",
                Some(NODE),
                now,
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
        let (foreign, foreign_revision) =
            prepare_company(&pool, "company-2", "run-1").await;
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

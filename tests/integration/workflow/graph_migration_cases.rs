use super::{
    DatabasePool, FailureKind, assert_graph_error, business, db_now, fixture, graph_run_row,
    graph_run_step_count, insert_graph_revision, migrate,
};
use erpx_platform_shared_server::public::{CompanyId, UserId};
use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::graph_migration::{
    GraphMigration, GraphMigrationPersist, GraphMigrationScope, MigrationPlan,
    PgGraphMigrationStore, plan_migration,
};
use erpx_workflow_server::public::graph_revision::{
    GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::{
    CheckpointScope, CheckpointState, GraphRunScope, GraphRunStart, PgGraphRunStore,
};
use serde_json::Value;
use sqlx::Connection;

const DOC_V1: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_TASK: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"x\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"x\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"x\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_APPR: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_RELAXED: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V3: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"x\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"x\",\"kind\":\"next\"},{\"id\":\"e5\",\"from\":\"x\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2_XTASK: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"x\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"x\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"x\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_BAD_KIND: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"approval\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const OWNER: &str = "owner-1-token-0001";

fn user() -> UserId {
    UserId::new("user-1").unwrap()
}

fn migration_scope(company_id: &str, run_key: &str) -> GraphMigrationScope {
    GraphMigrationScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn run_scope(company_id: &str, run_key: &str) -> GraphRunScope {
    GraphRunScope {
        company: CompanyId::new(company_id).unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn document(doc: &str) -> GraphDocument {
    GraphDocument::parse(doc).unwrap()
}

fn with_amount(doc: &str, node: &str, amount: &str) -> String {
    let from = format!("\"id\":\"{node}\",\"kind\":\"task\"");
    let to = format!("\"id\":\"{node}\",\"kind\":\"task\",\"config\":{{\"amount\":{amount}}}");
    let out = doc.replacen(&from, &to, 1);
    assert_ne!(out, doc);
    out
}

async fn insert_raw_pending_run(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    checkpoint: &CheckpointState,
    now: i64,
) {
    sqlx::query(
        "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,start_node,version,status,cursor_node,cursor_seq,output,lease_token,lease_fence,lease_until,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10::jsonb,$11,$12,$13,$14,$15)",
    )
    .bind(company_id)
    .bind("finance")
    .bind("approve")
    .bind(run_key)
    .bind("s")
    .bind(1_i64)
    .bind("pending")
    .bind(None::<&str>)
    .bind(0_i64)
    .bind(checkpoint.encode().unwrap())
    .bind(None::<&str>)
    .bind(0_i64)
    .bind(None::<i64>)
    .bind(now)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_graph(pool: &DatabasePool, company_id: &str, versions: &[(i64, &str)]) {
    let company = CompanyId::new(company_id).unwrap();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let revisions = PgGraphRevisionStore::new();
    for &(version, doc) in versions {
        let revision = GraphRevision {
            company: company.clone(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version,
            document: document(doc),
            created_by: user(),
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

async fn start_run(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    now: i64,
) -> CheckpointState {
    let scope = run_scope(company_id, run_key);
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphRunStore::new();
    let (run, start) = store.start(&mut *tx, &scope, "s", now).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(start, GraphRunStart::Started);
    run.checkpoint
}

async fn complete_first_steps(
    pool: &DatabasePool,
    company_id: &str,
    run_key: &str,
    base: i64,
) -> CheckpointState {
    let scope = run_scope(company_id, run_key);
    let claimed = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .acquire_lease(&mut *tx, &scope, OWNER, base + 2_000, base + 602_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let stepped_s = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .complete_step(
                &mut *tx,
                &scope,
                OWNER,
                claimed.checkpoint.revision(),
                "s",
                "k-s",
                "out-s",
                Some("a"),
                base + 3_000,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let _stepped_a = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .complete_step(
                &mut *tx,
                &scope,
                OWNER,
                stepped_s.checkpoint.revision(),
                "a",
                "k-a",
                "out-a",
                Some("b"),
                base + 4_000,
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let released = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .release_lease(&mut *tx, &scope, OWNER, base + 5_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    assert_eq!(released.status, "paused");
    assert_eq!(released.cursor_seq, 5);
    assert_eq!(released.checkpoint.revision(), 5);
    assert_eq!(released.checkpoint.current_node(), Some("b"));
    released.checkpoint
}

async fn migrate_committed(
    pool: &DatabasePool,
    scope: &GraphMigrationScope,
    plan: &MigrationPlan,
    now: i64,
) -> (GraphMigration, GraphMigrationPersist) {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let result = store
        .migrate(&mut *tx, scope, plan, &user(), now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    result
}

async fn migrate_error(
    pool: &DatabasePool,
    scope: &GraphMigrationScope,
    plan: &MigrationPlan,
    now: i64,
) -> (String, FailureKind) {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let error = business(
        store
            .migrate(&mut *tx, scope, plan, &user(), now)
            .await
            .unwrap_err(),
    );
    tx.rollback().await.unwrap();
    (error.code.to_owned(), error.kind)
}

async fn load_migration(
    pool: &DatabasePool,
    scope: &GraphMigrationScope,
    key: &str,
) -> Option<GraphMigration> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let loaded = store.load(&mut *tx, scope, key).await.unwrap();
    tx.rollback().await.unwrap();
    loaded
}

async fn successor(
    pool: &DatabasePool,
    scope: &GraphMigrationScope,
    from_version: i64,
) -> Option<GraphMigration> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let loaded = store
        .successor_for(&mut *tx, scope, from_version)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    loaded
}

async fn effective(pool: &DatabasePool, scope: &GraphMigrationScope) -> i64 {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let version = store.effective_version(&mut *tx, scope).await.unwrap();
    tx.rollback().await.unwrap();
    version
}

async fn migration_count(pool: &DatabasePool, company_id: &str, run_key: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_migrations WHERE company_id=$1 AND run_key=$2",
    )
    .bind(company_id)
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

fn output_pin(output: &str) -> serde_json::Value {
    let value: Value = serde_json::from_str(output).unwrap();
    value["pin"]["graphRevision"].clone()
}

#[tokio::test]
async fn graph_migration_pending_default_migrates_compatible_target() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_TASK)]).await;
        let checkpoint = start_run(&pool, "company-1", "run-1", base + 1_000).await;
        assert_eq!(checkpoint.revision(), 0);
        assert_eq!(checkpoint.current_node(), Some("s"));
        assert!(checkpoint.steps().is_empty());
        let scope = migration_scope("company-1", "run-1");
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_TASK),
            2,
            "mig-pending",
        )
        .unwrap();
        assert_eq!(plan.base_revision(), 0);
        assert!(plan.added_approvals().is_empty());
        let now = base + 10_000;
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record.company, CompanyId::new("company-1").unwrap());
        assert_eq!(record.product, "finance");
        assert_eq!(record.workflow, "approve");
        assert_eq!(record.run_key, "run-1");
        assert_eq!(record.migration_key, "mig-pending");
        assert_eq!(record.from_version, 1);
        assert_eq!(record.to_version, 2);
        assert_eq!(record.from_schema_version, 1);
        assert_eq!(record.to_schema_version, 1);
        assert_eq!(record.base_revision, 0);
        assert_eq!(&record.plan, &plan);
        assert_eq!(record.created_by, user());
        assert_eq!(record.created_at, now);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), 1);
        assert_eq!(record.migrated.current_node(), Some("s"));
        assert!(record.migrated.steps().is_empty());
        assert_eq!(
            load_migration(&pool, &scope, "mig-pending").await,
            Some(record.clone())
        );
        assert_eq!(successor(&pool, &scope, 1).await, Some(record));
        assert_eq!(successor(&pool, &scope, 2).await, None);
        assert_eq!(effective(&pool, &scope).await, 2);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row.0, 1);
        assert_eq!(row.1, "pending");
        assert_eq!(row.2.as_deref(), Some("s"));
        assert_eq!(row.3, 1);
        assert_eq!(row.5, None);
        assert_eq!(row.6, 0);
        assert_eq!(row.7, None);
        assert_eq!(row.8, base + 1_000);
        assert_eq!(row.9, now);
        assert_eq!(output_pin(&row.4), serde_json::json!(2));
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 0);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_future_approval_is_preserved() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        assert_eq!(checkpoint.revision(), 5);
        assert_eq!(checkpoint.current_node(), Some("b"));
        assert_eq!(checkpoint.steps().len(), 2);
        let scope = migration_scope("company-1", "run-1");
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-appr",
        )
        .unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        let now = base + 20_000;
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record.base_revision, 5);
        assert_eq!(record.plan.added_approvals(), ["appr"]);
        assert_eq!(record.migrated.pin().graph_revision(), 2);
        assert_eq!(record.migrated.revision(), 6);
        assert_eq!(record.migrated.current_node(), Some("b"));
        assert_eq!(record.migrated.step_output("s"), Some("out-s"));
        assert_eq!(record.migrated.step_output("a"), Some("out-a"));
        assert_eq!(record.migrated.steps(), checkpoint.steps());
        assert_eq!(
            load_migration(&pool, &scope, "mig-appr").await,
            Some(record)
        );
        assert_eq!(effective(&pool, &scope).await, 2);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row.1, "paused");
        assert_eq!(row.2.as_deref(), Some("b"));
        assert_eq!(row.3, 6);
        assert_eq!(row.5, None);
        assert_eq!(row.7, None);
        assert_eq!(row.9, now);
        assert_eq!(output_pin(&row.4), serde_json::json!(2));
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_successor_chain_and_stale_fencing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR), (3, DOC_V3)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        let scope = migration_scope("company-1", "run-1");
        let run = run_scope("company-1", "run-1");
        let approved_plan = plan_migration(&checkpoint, &document(DOC_V1), &document(DOC_V2_APPR), 2, "mig-1")
            .unwrap();
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let claimed = store
                .acquire_lease(&mut *tx, &run, OWNER, base + 6_000, base + 606_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            claimed
        };
        assert_eq!(claimed.checkpoint.revision(), 6);
        assert_eq!(
            migrate_error(&pool, &scope, &approved_plan, base + 7_000).await,
            ("GRAPH_MIGRATION_LEASE_HELD".to_owned(), FailureKind::Conflict)
        );
        assert_eq!(load_migration(&pool, &scope, "mig-1").await, None);
        let released = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let released = store
                .release_lease(&mut *tx, &run, OWNER, base + 8_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            released
        };
        assert_eq!(released.checkpoint.revision(), 6);
        let plan1 = plan_migration(&released.checkpoint, &document(DOC_V1), &document(DOC_V2_APPR), 2, "mig-1")
            .unwrap();
        let (record1, persisted) = migrate_committed(&pool, &scope, &plan1, base + 20_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record1.migrated.revision(), 7);
        assert_eq!(record1.migrated.pin().graph_revision(), 2);
        let plan2 = plan_migration(&record1.migrated, &document(DOC_V2_APPR), &document(DOC_V3), 3, "mig-2")
            .unwrap();
        assert_eq!(plan2.base_revision(), 7);
        assert!(plan2.added_approvals().is_empty());
        let (record2, persisted) = migrate_committed(&pool, &scope, &plan2, base + 21_000).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record2.from_version, 2);
        assert_eq!(record2.to_version, 3);
        assert_eq!(record2.base_revision, 7);
        assert_eq!(record2.migrated.pin().graph_revision(), 3);
        assert_eq!(record2.migrated.revision(), 8);
        assert_eq!(successor(&pool, &scope, 1).await, Some(record1));
        assert_eq!(successor(&pool, &scope, 2).await, Some(record2));
        assert_eq!(successor(&pool, &scope, 3).await, None);
        assert_eq!(effective(&pool, &scope).await, 3);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 2);
        let stale_checkpoint = start_run(&pool, "company-1", "run-stale", base + 1_000).await;
        let stale_scope = migration_scope("company-1", "run-stale");
        let honest = plan_migration(&stale_checkpoint, &document(DOC_V1), &document(DOC_V2_APPR), 2, "mig-stale")
            .unwrap();
        let mut tampered: Value = serde_json::from_str(&honest.encode().unwrap()).unwrap();
        tampered["fromRevision"] = serde_json::json!(2);
        tampered["toRevision"] = serde_json::json!(3);
        let tampered = MigrationPlan::parse(&tampered.to_string()).unwrap();
        assert_eq!(
            migrate_error(&pool, &stale_scope, &tampered, base + 20_000).await,
            ("GRAPH_MIGRATION_STALE_VERSION".to_owned(), FailureKind::Conflict)
        );
        assert_eq!(load_migration(&pool, &stale_scope, "mig-stale").await, None);
        assert_eq!(effective(&pool, &stale_scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-stale").await, 0);
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_token='claim-token-1',lease_until=$1,updated_at=$2 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(base + 900_000)
        .bind(base + 22_000)
        .execute(pool.raw())
        .await
        .unwrap();
        let claimed_row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(claimed_row.5.as_deref(), Some("claim-token-1"));
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_token=NULL,lease_until=NULL,updated_at=$1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(base + 23_000)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE workflow_graph_runs SET output=$1::jsonb,cursor_seq=9,updated_at=$2 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(released.checkpoint.encode().unwrap())
        .bind(base + 24_000)
        .execute(pool.raw())
        .await
        .unwrap();
        let stale_row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(stale_row.5, None);
        assert_eq!(output_pin(&stale_row.4), serde_json::json!(1));
        let stale_claim = sqlx::query(
            "UPDATE workflow_graph_runs SET lease_token='stale-token-1',lease_until=$1,updated_at=$2 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(base + 900_000)
        .bind(base + 25_000)
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&stale_claim, "23514", "WORKFLOW_GRAPH_RUN_STALE_VERSION_CLAIM");
        let fenced_row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await.unwrap();
        assert_eq!(fenced_row.5, None);
        assert_eq!(fenced_row.7, None);
        assert_eq!(fenced_row.9, base + 24_000);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_replay_returns_existing_record() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        let scope = migration_scope("company-1", "run-1");
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-1",
        )
        .unwrap();
        let now = base + 20_000;
        let (record, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let (replayed, persisted) = migrate_committed(&pool, &scope, &plan, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Replayed);
        assert_eq!(replayed, record);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(
            migrate_error(&pool, &scope, &plan, base + 21_000).await,
            (
                "GRAPH_MIGRATION_CONCURRENT".to_owned(),
                FailureKind::Conflict
            )
        );
        let rival = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-other",
        )
        .unwrap();
        assert_eq!(
            migrate_error(&pool, &scope, &rival, now).await,
            (
                "GRAPH_MIGRATION_CONCURRENT".to_owned(),
                FailureKind::Conflict
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-other").await, None);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_isolation_between_companies() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        seed_graph(&pool, "company-2", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        let checkpoint1 = start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint2 = start_run(&pool, "company-2", "run-1", base + 1_000).await;
        let scope1 = migration_scope("company-1", "run-1");
        let scope2 = migration_scope("company-2", "run-1");
        let plan1 = plan_migration(
            &checkpoint1,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-1",
        )
        .unwrap();
        let plan2 = plan_migration(
            &checkpoint2,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            2,
            "mig-1",
        )
        .unwrap();
        let now = base + 20_000;
        let (record1, persisted) = migrate_committed(&pool, &scope1, &plan1, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(load_migration(&pool, &scope2, "mig-1").await, None);
        assert_eq!(effective(&pool, &scope2).await, 1);
        assert_eq!(migration_count(&pool, "company-2", "run-1").await, 0);
        let row2 = graph_run_row(&pool, "company-2", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row2.1, "pending");
        assert_eq!(row2.3, 0);
        assert_eq!(output_pin(&row2.4), serde_json::json!(1));
        assert_eq!(
            migrate_error(&pool, &scope2, &plan1, now).await,
            (
                "GRAPH_MIGRATION_SCOPE_MISMATCH".to_owned(),
                FailureKind::InvalidInput
            )
        );
        let (record2, persisted) = migrate_committed(&pool, &scope2, &plan2, now).await;
        assert_eq!(persisted, GraphMigrationPersist::Persisted);
        assert_eq!(record2.company, CompanyId::new("company-2").unwrap());
        assert_ne!(record1, record2);
        assert_eq!(load_migration(&pool, &scope1, "mig-1").await, Some(record1));
        assert_eq!(load_migration(&pool, &scope2, "mig-1").await, Some(record2));
        assert_eq!(effective(&pool, &scope1).await, 2);
        assert_eq!(effective(&pool, &scope2).await, 2);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 1);
        assert_eq!(migration_count(&pool, "company-2", "run-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_incompatible_refused_without_writes() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V1), (2, DOC_V2_APPR)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        let scope = migration_scope("company-1", "run-1");
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let bad = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_BAD_KIND),
            2,
            "mig-bad",
        )
        .unwrap_err();
        assert_eq!(bad.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(bad.kind, FailureKind::InvalidInput);
        let bypass = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_XTASK),
            2,
            "mig-bypass",
        )
        .unwrap();
        assert!(bypass.added_approvals().is_empty());
        assert_eq!(
            migrate_error(&pool, &scope, &bypass, base + 20_000).await,
            (
                "GRAPH_MIGRATION_APPROVAL_BYPASS".to_owned(),
                FailureKind::InvalidInput
            )
        );
        let unpublished = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(DOC_V2_APPR),
            9,
            "mig-9",
        )
        .unwrap();
        assert_eq!(
            migrate_error(&pool, &scope, &unpublished, base + 20_000).await,
            (
                "GRAPH_MIGRATION_TARGET_UNPUBLISHED".to_owned(),
                FailureKind::Conflict
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-bad").await, None);
        assert_eq!(load_migration(&pool, &scope, "mig-bypass").await, None);
        assert_eq!(load_migration(&pool, &scope, "mig-9").await, None);
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_approval_relaxation_refused_without_writes() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_graph(&pool, "company-1", &[(1, DOC_V2_APPR), (2, DOC_V2_RELAXED)]).await;
        start_run(&pool, "company-1", "run-1", base + 1_000).await;
        let checkpoint = complete_first_steps(&pool, "company-1", "run-1", base).await;
        let scope = migration_scope("company-1", "run-1");
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let refused = plan_migration(
            &checkpoint,
            &document(DOC_V2_APPR),
            &document(DOC_V2_RELAXED),
            2,
            "mig-relax",
        )
        .unwrap_err();
        assert_eq!(refused.code, "GRAPH_MIGRATION_INCOMPATIBLE");
        assert_eq!(refused.kind, FailureKind::InvalidInput);
        let forged = plan_migration(
            &checkpoint,
            &document(DOC_V2_APPR),
            &document(DOC_V2_APPR),
            2,
            "mig-relax",
        )
        .unwrap();
        assert!(forged.added_approvals().is_empty());
        assert_eq!(
            migrate_error(&pool, &scope, &forged, base + 20_000).await,
            (
                "GRAPH_MIGRATION_INCOMPATIBLE".to_owned(),
                FailureKind::InvalidInput
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-relax").await, None);
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_migration_legacy_high_precision_documents_rejected_without_writes() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        let clean = "0.1234567890123456";
        let legacy = "0.1234567890123456789";
        seed_graph(&pool, "company-1", &[(1, DOC_V1)]).await;
        let checkpoint = start_run(&pool, "company-1", "run-1", base + 1_000).await;
        insert_graph_revision(
            &pool,
            "company-1",
            "finance",
            "approve",
            2,
            1,
            &with_amount(DOC_V2_TASK, "x", legacy),
            "tester",
            100,
        )
        .await
        .unwrap();
        let raw_target: String = sqlx::query_scalar(
            "SELECT graph_doc::text FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND version=2",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(raw_target.contains(legacy), "{raw_target}");
        let scope = migration_scope("company-1", "run-1");
        let row_before = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        let plan = plan_migration(
            &checkpoint,
            &document(DOC_V1),
            &document(&with_amount(DOC_V2_TASK, "x", clean)),
            2,
            "mig-precision-target",
        )
        .unwrap();
        assert_eq!(
            migrate_error(&pool, &scope, &plan, base + 20_000).await,
            (
                "GRAPH_MIGRATION_SOURCE_INVALID".to_owned(),
                FailureKind::Unavailable
            )
        );
        assert_eq!(load_migration(&pool, &scope, "mig-precision-target").await, None);
        assert_eq!(effective(&pool, &scope).await, 1);
        assert_eq!(migration_count(&pool, "company-1", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            row_before
        );
        insert_graph_revision(
            &pool,
            "company-2",
            "finance",
            "approve",
            1,
            1,
            &with_amount(DOC_V1, "a", legacy),
            "tester",
            100,
        )
        .await
        .unwrap();
        let raw_source: String = sqlx::query_scalar(
            "SELECT graph_doc::text FROM workflow_graph_revisions \
             WHERE company_id='company-2' AND product='finance' AND workflow='approve' AND version=1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(raw_source.contains(legacy), "{raw_source}");
        let source_checkpoint = CheckpointState::for_document(
            CheckpointScope::new("company-2", "run-1").unwrap(),
            "approve",
            1,
            &document(&with_amount(DOC_V1, "a", clean)),
            "s",
        )
        .unwrap();
        insert_raw_pending_run(&pool, "company-2", "run-1", &source_checkpoint, base + 1_000)
            .await;
        let source_scope = migration_scope("company-2", "run-1");
        let source_row_before =
            graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await;
        let source_plan = plan_migration(
            &source_checkpoint,
            &document(&with_amount(DOC_V1, "a", clean)),
            &document(DOC_V2_TASK),
            2,
            "mig-precision-source",
        )
        .unwrap();
        assert_eq!(
            migrate_error(&pool, &source_scope, &source_plan, base + 20_000).await,
            (
                "GRAPH_MIGRATION_SOURCE_INVALID".to_owned(),
                FailureKind::Unavailable
            )
        );
        assert_eq!(load_migration(&pool, &source_scope, "mig-precision-source").await, None);
        assert_eq!(effective(&pool, &source_scope).await, 1);
        assert_eq!(migration_count(&pool, "company-2", "run-1").await, 0);
        assert_eq!(
            graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await,
            source_row_before
        );
    })
    .await;
}

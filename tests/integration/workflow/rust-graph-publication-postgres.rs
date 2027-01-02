#[path = "../../support/rust-postgres.rs"]
mod fixture;

use super::{
    GraphPublicationActor, GraphPublicationGateway, GraphPublicationScope, PublishedGraph,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{CompanyId, UserId};
use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::graph_migration::{
    GraphMigration, GraphMigrationScope, PgGraphMigrationStore,
};
use erpx_workflow_server::public::graph_revision::{
    ActivateArgs, GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::{
    CheckpointState, GraphRunScope, GraphRunStart, PgGraphRunStore, RunCompleteStepArgs,
};
use sqlx::Connection;
use std::path::Path;

const DOC_V1: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"e\",\"kind\":\"next\"}]}";
const DOC_V2: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"task\"},{\"id\":\"b\",\"kind\":\"task\"},{\"id\":\"appr\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"b\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"b\",\"to\":\"appr\",\"kind\":\"next\"},{\"id\":\"e4\",\"from\":\"appr\",\"to\":\"e\",\"kind\":\"next\"}]}";
const OWNER: &str = "owner-1-token-0001";

fn company() -> CompanyId {
    CompanyId::new("company-1").unwrap()
}

fn user() -> UserId {
    UserId::new("user-1").unwrap()
}

fn actor() -> GraphPublicationActor {
    GraphPublicationActor {
        user_id: user(),
        company: company(),
    }
}

fn publication_scope() -> GraphPublicationScope {
    GraphPublicationScope {
        company: company(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
    }
}

fn migration_scope(run_key: &str) -> GraphMigrationScope {
    GraphMigrationScope {
        company: company(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn run_scope(run_key: &str) -> GraphRunScope {
    GraphRunScope {
        company: company(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn document(doc: &str) -> GraphDocument {
    GraphDocument::parse(doc).unwrap()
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

async fn seed_actor(pool: &DatabasePool, base: i64) {
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES('*','graph_publisher','Synthetic graph publisher',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','graph_publisher',1,'[\"organization.manage\"]','[]','[\"holding\"]','fixture',0);\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) \
         VALUES('person-user-1','user-1','company-1','Graph Publisher','TH','active',1,'fixture',0,0);\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) \
         VALUES('company-1','user-1','local:user-1','person-user-1','active','local',1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) \
         VALUES('assignment-user-1','user-1','graph_publisher','[]','company-1',$1,$2,1,'holding')",
    )
    .bind(base - 60_000)
    .bind(base + 3_600_000)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_selection(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO default_workflow_selections(company_id,product,workflow,version,origin,created_at,updated_at) \
         VALUES('company-1','finance','approve',1,'published',1,1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_v1(pool: &DatabasePool) {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphRevisionStore::new();
    let revision = GraphRevision {
        company: company(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        version: 1,
        document: document(DOC_V1),
        created_by: user(),
        created_at: 100,
    };
    assert_eq!(
        store.insert_revision(&mut tx, &revision).await.unwrap(),
        GraphRevisionInsert::Inserted
    );
    let company_id = company();
    store
        .activate(
            &mut tx,
            ActivateArgs {
                company: &company_id,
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

async fn start_run(pool: &DatabasePool, run_key: &str, now: i64) -> CheckpointState {
    let scope = run_scope(run_key);
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphRunStore::new();
    let (run, start) = store.start(&mut tx, &scope, "s", now).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(start, GraphRunStart::Started);
    run.checkpoint
}

async fn advance(
    pool: &DatabasePool,
    run_key: &str,
    base: i64,
    through_b: bool,
) -> CheckpointState {
    let scope = run_scope(run_key);
    let claimed = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .acquire_lease(&mut tx, &scope, OWNER, base + 2_000, base + 602_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let mut steps: Vec<(&str, &str, &str, &str)> =
        vec![("s", "k-s", "out-s", "a"), ("a", "k-a", "out-a", "b")];
    if through_b {
        steps.push(("b", "k-b", "out-b", "e"));
    }
    let mut checkpoint = claimed.checkpoint;
    for (index, (node_id, step_key, output, next_node)) in steps.into_iter().enumerate() {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let store = PgGraphRunStore::new();
        let run = store
            .complete_step(
                &mut tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: OWNER,
                    expected_revision: checkpoint.revision(),
                    node_id,
                    step_key,
                    output,
                    next_node: Some(next_node),
                    now: base + 3_000 + i64::try_from(index).unwrap() * 1_000,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        checkpoint = run.checkpoint;
    }
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphRunStore::new();
    let released = store
        .release_lease(&mut tx, &scope, OWNER, base + 10_000)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    released.checkpoint
}

type RunRow = (i64, String, Option<String>, i64, String);

async fn run_row(pool: &DatabasePool, run_key: &str) -> RunRow {
    sqlx::query_as(
        "SELECT version,status,cursor_node,cursor_seq,output::text FROM workflow_graph_runs \
         WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key=$1",
    )
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn step_count(pool: &DatabasePool, run_key: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_run_steps WHERE company_id='company-1' AND run_key=$1",
    )
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn migration_count(pool: &DatabasePool, run_key: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_migrations WHERE company_id='company-1' AND run_key=$1",
    )
    .bind(run_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn successor(pool: &DatabasePool, scope: &GraphMigrationScope) -> Option<GraphMigration> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let loaded = store.successor_for(&mut tx, scope, 1).await.unwrap();
    tx.rollback().await.unwrap();
    loaded
}

async fn effective(pool: &DatabasePool, scope: &GraphMigrationScope) -> i64 {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let store = PgGraphMigrationStore::new();
    let version = store.effective_version(&mut tx, scope).await.unwrap();
    tx.rollback().await.unwrap();
    version
}

async fn publish(pool: &DatabasePool, now: i64) -> PublishedGraph {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let published = GraphPublicationGateway::publish_in(
        &mut *tx,
        &actor(),
        &publication_scope(),
        1,
        &document(DOC_V2),
        None,
        now,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    published
}

#[tokio::test]
async fn publish_v2_migrates_compatible_run_and_leaves_incompatible_pinned() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        return;
    }
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        seed_actor(&pool, base).await;
        seed_selection(&pool).await;
        seed_v1(&pool).await;
        start_run(&pool, "run-compatible", base + 1_000).await;
        let compatible = advance(&pool, "run-compatible", base, false).await;
        assert_eq!(compatible.pin().graph_revision(), 1);
        assert_eq!(compatible.current_node(), Some("b"));
        assert_eq!(compatible.steps().len(), 2);
        let compatible_before = run_row(&pool, "run-compatible").await;
        assert_eq!(compatible_before.2.as_deref(), Some("b"));
        assert_eq!(step_count(&pool, "run-compatible").await, 2);
        start_run(&pool, "run-incompatible", base + 1_000).await;
        let incompatible = advance(&pool, "run-incompatible", base, true).await;
        assert_eq!(incompatible.pin().graph_revision(), 1);
        assert_eq!(incompatible.current_node(), Some("e"));
        assert_eq!(incompatible.steps().len(), 3);
        let incompatible_before = run_row(&pool, "run-incompatible").await;
        assert_eq!(incompatible_before.2.as_deref(), Some("e"));
        let published = publish(&pool, base + 20_000).await;
        assert_eq!(published.version, 2);
        assert_eq!(published.pointer_version, 2);
        let active: (i64, i64) = sqlx::query_as(
            "SELECT version,pointer_version FROM workflow_graph_active \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(active, (2, 2));
        let compatible_scope = migration_scope("run-compatible");
        let compatible_after = run_row(&pool, "run-compatible").await;
        assert_eq!(compatible_after.2, compatible_before.2);
        assert_ne!(compatible_after.4, compatible_before.4);
        let migrated = CheckpointState::parse(&compatible_after.4).unwrap();
        assert_eq!(migrated.pin().graph_revision(), 2);
        assert_eq!(migrated.current_node(), compatible.current_node());
        assert_eq!(migrated.steps(), compatible.steps());
        assert_eq!(migrated.revision(), compatible.revision() + 1);
        assert_eq!(step_count(&pool, "run-compatible").await, 2);
        assert_eq!(migration_count(&pool, "run-compatible").await, 1);
        let record = successor(&pool, &compatible_scope).await.unwrap();
        assert_eq!(record.migration_key, "mig-1-2");
        assert_eq!(record.from_version, 1);
        assert_eq!(record.to_version, 2);
        assert_eq!(record.migrated, migrated);
        assert_eq!(effective(&pool, &compatible_scope).await, 2);
        let incompatible_scope = migration_scope("run-incompatible");
        assert_eq!(
            run_row(&pool, "run-incompatible").await,
            incompatible_before
        );
        let pinned = CheckpointState::parse(&incompatible_before.4).unwrap();
        assert_eq!(pinned.pin().graph_revision(), 1);
        assert_eq!(pinned.steps(), incompatible.steps());
        assert_eq!(migration_count(&pool, "run-incompatible").await, 0);
        assert_eq!(successor(&pool, &incompatible_scope).await, None);
        assert_eq!(effective(&pool, &incompatible_scope).await, 1);
    })
    .await;
}

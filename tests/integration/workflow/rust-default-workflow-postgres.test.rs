#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use erpx_workflow_server::public::default_workflow::{
    Catalogue, Origin, Outcome, PgDefaultWorkflowSelectionStore, Selection, SelectionStore,
    WorkflowDefault, initialize, require_active_selection,
};
use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::graph_revision::{
    GraphActivePointer, GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use sqlx::{Connection, PgConnection};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

struct RacingStore {
    inner: PgDefaultWorkflowSelectionStore,
    rival: Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
    rival_sql: &'static str,
}

impl SelectionStore<PgConnection> for RacingStore {
    fn current<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        product: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<Selection>, Error>> + Send + 'a>> {
        Box::pin(async move {
            SelectionStore::current(&mut self.inner, connection, company, product).await
        })
    }

    fn install<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        selection: &'a Selection,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>> {
        Box::pin(async move {
            if let Some(mut rival) = self.rival.take() {
                let mut rival_tx = rival.begin().await.expect("rival transaction");
                sqlx::raw_sql(self.rival_sql)
                    .execute(&mut *rival_tx)
                    .await
                    .expect("rival selection");
                rival_tx.commit().await.expect("rival commit");
            }
            SelectionStore::install(&mut self.inner, connection, company, selection).await
        })
    }
}

fn company() -> CompanyId {
    CompanyId::new("company-1").unwrap()
}

fn catalogue() -> Catalogue {
    Catalogue::new([WorkflowDefault::new("finance", "approve", 3).unwrap()]).unwrap()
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

async fn initialize_committed(pool: &DatabasePool, company: &CompanyId) -> Outcome {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let mut store = PgDefaultWorkflowSelectionStore::new();
    let outcome = initialize(&mut *tx, &mut store, company, "finance", &catalogue())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    outcome
}

async fn initialize_racing_rival(pool: &DatabasePool, rival_sql: &'static str) -> Outcome {
    let rival = pool.raw().acquire().await.unwrap();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let mut store = RacingStore {
        inner: PgDefaultWorkflowSelectionStore::new(),
        rival: Some(rival),
        rival_sql,
    };
    let outcome = initialize(&mut *tx, &mut store, &company(), "finance", &catalogue())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    outcome
}

async fn stored_row(pool: &DatabasePool) -> (String, i64, String) {
    row_for(pool, "company-1").await
}

async fn row_for(pool: &DatabasePool, company_id: &str) -> (String, i64, String) {
    sqlx::query_as(
        "SELECT workflow,version,origin FROM default_workflow_selections \
         WHERE company_id=$1 AND product='finance'",
    )
    .bind(company_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn selection_count(pool: &DatabasePool) -> i64 {
    count_for(pool, "company-1").await
}

async fn count_for(pool: &DatabasePool, company_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM default_workflow_selections \
         WHERE company_id=$1 AND product='finance'",
    )
    .bind(company_id)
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

async fn require_committed(
    pool: &DatabasePool,
    company: &CompanyId,
    catalogue: &Catalogue,
) -> Result<Selection, Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let mut store = PgDefaultWorkflowSelectionStore::new();
    let result =
        require_active_selection(&mut *tx, &mut store, company, "finance", catalogue).await;
    tx.commit().await.unwrap();
    result
}

async fn insert_selection(
    pool: &DatabasePool,
    company_id: &str,
    workflow: &str,
    version: i64,
    origin: &str,
) {
    sqlx::query(
        "INSERT INTO default_workflow_selections(company_id,product,workflow,version,origin,created_at,updated_at) \
         VALUES($1,'finance',$2,$3,$4,1,1)",
    )
    .bind(company_id)
    .bind(workflow)
    .bind(version)
    .bind(origin)
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn installs_once_then_reports_already_default() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let first = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(first, Outcome::Installed(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{first:?}"
        );
        let second = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(second, Outcome::AlreadyDefault(ref taken) if taken.workflow == "approve" && taken.version == 3),
            "{second:?}"
        );
        assert_eq!(stored_row(&pool).await, ("approve".to_owned(), 3, "default".to_owned()));
        assert_eq!(selection_count(&pool).await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_published_choice_is_preserved_not_reported_installed() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let outcome = initialize_racing_rival(
            &pool,
            "INSERT INTO default_workflow_selections(company_id,product,workflow,version,origin,created_at,updated_at) \
             VALUES('company-1','finance','custom',2,'published',1,1)",
        )
        .await;
        assert!(
            matches!(outcome, Outcome::Preserved(ref taken) if taken.workflow == "custom" && taken.version == 2 && taken.origin == Origin::Published),
            "{outcome:?}"
        );
        assert_eq!(stored_row(&pool).await, ("custom".to_owned(), 2, "published".to_owned()));
        assert_eq!(selection_count(&pool).await, 1);
        let after = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(after, Outcome::Preserved(ref taken) if taken.workflow == "custom"),
            "{after:?}"
        );
        assert_eq!(stored_row(&pool).await, ("custom".to_owned(), 2, "published".to_owned()));
    })
    .await;
}

#[tokio::test]
async fn concurrent_default_choice_is_already_default_not_reported_installed() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let outcome = initialize_racing_rival(
            &pool,
            "INSERT INTO default_workflow_selections(company_id,product,workflow,version,origin,created_at,updated_at) \
             VALUES('company-1','finance','approve',3,'default',1,1)",
        )
        .await;
        assert!(
            matches!(outcome, Outcome::AlreadyDefault(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{outcome:?}"
        );
        assert_eq!(stored_row(&pool).await, ("approve".to_owned(), 3, "default".to_owned()));
        assert_eq!(selection_count(&pool).await, 1);
    })
    .await;
}

#[tokio::test]
async fn require_missing_selection_denies_without_writing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let error = business(
            require_committed(&pool, &company(), &catalogue())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(selection_count(&pool).await, 0);
    })
    .await;
}

#[tokio::test]
async fn require_correct_default_selection_without_writing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        initialize_committed(&pool, &company()).await;
        let selection = require_committed(&pool, &company(), &catalogue())
            .await
            .unwrap();
        assert_eq!(selection.product, "finance");
        assert_eq!(selection.workflow, "approve");
        assert_eq!(selection.version, 3);
        assert_eq!(selection.origin, Origin::Default);
        assert_eq!(stored_row(&pool).await, ("approve".to_owned(), 3, "default".to_owned()));
        assert_eq!(selection_count(&pool).await, 1);
    })
    .await;
}

#[tokio::test]
async fn require_correct_published_selection_without_writing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-1", "custom", 2, "published").await;
        let selection = require_committed(&pool, &company(), &catalogue())
            .await
            .unwrap();
        assert_eq!(selection.product, "finance");
        assert_eq!(selection.workflow, "custom");
        assert_eq!(selection.version, 2);
        assert_eq!(selection.origin, Origin::Published);
        let selection = require_committed(&pool, &company(), &Catalogue::default())
            .await
            .unwrap();
        assert_eq!(selection.workflow, "custom");
        assert_eq!(selection.version, 2);
        assert_eq!(selection.origin, Origin::Published);
        assert_eq!(stored_row(&pool).await, ("custom".to_owned(), 2, "published".to_owned()));
        assert_eq!(selection_count(&pool).await, 1);
    })
    .await;
}

#[tokio::test]
async fn require_wrong_company_selection_denies_without_writing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-2", "approve", 3, "default").await;
        let error = business(
            require_committed(&pool, &company(), &catalogue())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(selection_count(&pool).await, 0);
        assert_eq!(
            row_for(&pool, "company-2").await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(count_for(&pool, "company-2").await, 1);
    })
    .await;
}

#[tokio::test]
async fn require_stale_default_selection_denies_without_writing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-1", "approve", 2, "default").await;
        let error = business(
            require_committed(&pool, &company(), &catalogue())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(stored_row(&pool).await, ("approve".to_owned(), 2, "default".to_owned()));
        sqlx::query(
            "UPDATE default_workflow_selections SET workflow='legacy',version=3 \
             WHERE company_id='company-1' AND product='finance'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let error = business(
            require_committed(&pool, &company(), &catalogue())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(stored_row(&pool).await, ("legacy".to_owned(), 3, "default".to_owned()));
        assert_eq!(selection_count(&pool).await, 1);
    })
    .await;
}

const VALID_GRAPH_DOC: &str =
    "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"start\"}],\"edges\":[]}";

fn assert_graph_error(error: &sqlx::Error, code: &str, needle: &str) {
    assert_eq!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some(code),
        "{error}"
    );
    assert!(format!("{error}").contains(needle), "{error}");
}

async fn insert_graph_revision(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
    version: i64,
    schema_version: i64,
    graph_doc: &str,
    created_by: &str,
    created_at: i64,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(
        "INSERT INTO workflow_graph_revisions(company_id,product,workflow,version,schema_version,graph_doc,created_by,created_at) \
         VALUES($1,$2,$3,$4,$5,$6::jsonb,$7,$8)",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(version)
    .bind(schema_version)
    .bind(graph_doc)
    .bind(created_by)
    .bind(created_at)
    .execute(pool.raw())
    .await
}

async fn insert_valid_graph_revision(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
    version: i64,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    insert_graph_revision(
        pool,
        company_id,
        product,
        workflow,
        version,
        1,
        VALID_GRAPH_DOC,
        "tester",
        100,
    )
    .await
}

async fn insert_graph_active(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
    version: i64,
    pointer_version: i64,
    created_at: i64,
    updated_at: i64,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(
        "INSERT INTO workflow_graph_active(company_id,product,workflow,version,pointer_version,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(version)
    .bind(pointer_version)
    .bind(created_at)
    .bind(updated_at)
    .execute(pool.raw())
    .await
}

async fn graph_revision_row(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
    version: i64,
) -> (i64, String, i32, String, String, i64) {
    sqlx::query_as(
        "SELECT schema_version,graph_doc ->> 'schemaVersion',\
         jsonb_array_length(graph_doc -> 'nodes'),graph_doc::text,created_by,created_at \
         FROM workflow_graph_revisions \
         WHERE company_id=$1 AND product=$2 AND workflow=$3 AND version=$4",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(version)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

type GraphActiveRow = (i64, i64, i64, i64);

async fn graph_active_row(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
) -> Option<GraphActiveRow> {
    sqlx::query_as(
        "SELECT version,pointer_version,created_at,updated_at FROM workflow_graph_active \
         WHERE company_id=$1 AND product=$2 AND workflow=$3",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn graph_revision_count(pool: &DatabasePool, company_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_revisions WHERE company_id=$1",
    )
    .bind(company_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn graph_active_count(pool: &DatabasePool, company_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM workflow_graph_active WHERE company_id=$1")
        .bind(company_id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn graph_revision_immutable_jsonb_revisions_reject_update_and_delete() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let database: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert!(database.starts_with("erpx_dev_rust_"), "{database}");
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 1)
            .await
            .unwrap();
        let stored = graph_revision_row(&pool, "company-1", "finance", "approve", 1).await;
        assert_eq!(stored.0, 1);
        assert_eq!(stored.1, "1");
        assert_eq!(stored.2, 1);
        assert!(stored.3.contains("start"), "{}", stored.3);
        assert_eq!(stored.4, "tester");
        assert_eq!(stored.5, 100);
        let update_doc = sqlx::query(
            "UPDATE workflow_graph_revisions \
             SET graph_doc='{\"schemaVersion\":1,\"nodes\":[{\"id\":\"moved\"}],\"edges\":[]}'::jsonb \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND version=1",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&update_doc, "23514", "WORKFLOW_GRAPH_REVISION_IMMUTABLE");
        let update_actor = sqlx::query(
            "UPDATE workflow_graph_revisions SET created_by='other' \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND version=1",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&update_actor, "23514", "WORKFLOW_GRAPH_REVISION_IMMUTABLE");
        let delete = sqlx::query(
            "DELETE FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND version=1",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&delete, "23514", "WORKFLOW_GRAPH_REVISION_IMMUTABLE");
        assert_eq!(
            graph_revision_row(&pool, "company-1", "finance", "approve", 1).await,
            stored
        );
        assert_eq!(graph_revision_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_revision_scope_bound_fk_rejects_cross_scope_pointer() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 1)
            .await
            .unwrap();
        insert_graph_active(&pool, "company-1", "finance", "approve", 1, 1, 100, 100)
            .await
            .unwrap();
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((1, 1, 100, 100))
        );
        for (company_id, product, workflow) in [
            ("company-1", "finance", "payroll"),
            ("company-2", "finance", "approve"),
            ("company-1", "hr", "approve"),
        ] {
            let error =
                insert_graph_active(&pool, company_id, product, workflow, 1, 1, 100, 100)
                    .await
                    .unwrap_err();
            assert_graph_error(&error, "23503", "foreign key");
            assert_eq!(
                graph_active_row(&pool, company_id, product, workflow).await,
                None
            );
        }
        let missing =
            insert_graph_active(&pool, "company-1", "finance", "ghost", 99, 1, 100, 100)
                .await
                .unwrap_err();
        assert_graph_error(&missing, "23503", "foreign key");
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "ghost").await,
            None
        );
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((1, 1, 100, 100))
        );
        assert_eq!(graph_revision_count(&pool, "company-1").await, 1);
        assert_eq!(graph_active_count(&pool, "company-1").await, 1);
        assert_eq!(graph_active_count(&pool, "company-2").await, 0);
    })
    .await;
}

#[tokio::test]
async fn graph_revision_stale_cas_rejects_non_monotonic_pointer() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 1)
            .await
            .unwrap();
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 2)
            .await
            .unwrap();
        insert_graph_active(&pool, "company-1", "finance", "approve", 2, 1, 100, 100)
            .await
            .unwrap();
        let stale_pointer = sqlx::query(
            "UPDATE workflow_graph_active SET version=1,pointer_version=1,updated_at=101 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve'",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&stale_pointer, "23514", "WORKFLOW_GRAPH_ACTIVE_CAS_INVALID");
        let regressed_clock = sqlx::query(
            "UPDATE workflow_graph_active SET version=1,pointer_version=2,updated_at=99 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve'",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&regressed_clock, "23514", "WORKFLOW_GRAPH_ACTIVE_CAS_INVALID");
        let rewritten_origin = sqlx::query(
            "UPDATE workflow_graph_active SET version=1,pointer_version=2,created_at=99,updated_at=101 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve'",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&rewritten_origin, "23514", "WORKFLOW_GRAPH_ACTIVE_CAS_INVALID");
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((2, 1, 100, 100))
        );
        assert_eq!(graph_revision_count(&pool, "company-1").await, 2);
        assert_eq!(graph_active_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_revision_legal_rollback_advances_pointer_monotonically() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 1)
            .await
            .unwrap();
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 2)
            .await
            .unwrap();
        insert_graph_active(&pool, "company-1", "finance", "approve", 2, 1, 100, 100)
            .await
            .unwrap();
        let first = graph_revision_row(&pool, "company-1", "finance", "approve", 1).await;
        let second = graph_revision_row(&pool, "company-1", "finance", "approve", 2).await;
        sqlx::query(
            "UPDATE workflow_graph_active SET version=1,pointer_version=2,updated_at=200 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((1, 2, 100, 200))
        );
        sqlx::query(
            "UPDATE workflow_graph_active SET version=2,pointer_version=3,updated_at=300 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((2, 3, 100, 300))
        );
        let delete_pointer = sqlx::query(
            "DELETE FROM workflow_graph_active \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve'",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(
            &delete_pointer,
            "23514",
            "WORKFLOW_GRAPH_ACTIVE_DELETE_FORBIDDEN",
        );
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((2, 3, 100, 300))
        );
        assert_eq!(
            graph_revision_row(&pool, "company-1", "finance", "approve", 1).await,
            first
        );
        assert_eq!(
            graph_revision_row(&pool, "company-1", "finance", "approve", 2).await,
            second
        );
        assert_eq!(graph_revision_count(&pool, "company-1").await, 2);
        assert_eq!(graph_active_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_revision_malformed_graph_doc_denied_without_writing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let oversized = format!(
            "{{\"schemaVersion\":1,\"nodes\":[{{\"id\":\"start\",\"pad\":\"{}\"}}],\"edges\":[]}}",
            "x".repeat(600_000)
        );
        let cases: [(i64, i64, String); 8] = [
            (
                1,
                1,
                "{\"schemaVersion\":2,\"nodes\":[{\"id\":\"start\"}],\"edges\":[]}".to_owned(),
            ),
            (
                1,
                2,
                "{\"schemaVersion\":2,\"nodes\":[{\"id\":\"start\"}],\"edges\":[]}".to_owned(),
            ),
            (
                1,
                1,
                "{\"schemaVersion\":1,\"nodes\":[],\"edges\":[]}".to_owned(),
            ),
            (
                1,
                1,
                "{\"schemaVersion\":1,\"nodes\":{},\"edges\":[]}".to_owned(),
            ),
            (
                1,
                1,
                "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"start\"}],\"edges\":{}}".to_owned(),
            ),
            (1, 1, "[{\"id\":\"start\"}]".to_owned()),
            (0, 1, VALID_GRAPH_DOC.to_owned()),
            (1, 1, oversized),
        ];
        for (version, schema_version, graph_doc) in &cases {
            let error = insert_graph_revision(
                &pool,
                "company-1",
                "finance",
                "approve",
                *version,
                *schema_version,
                graph_doc,
                "tester",
                100,
            )
            .await
            .unwrap_err();
            assert_graph_error(&error, "23514", "violates check constraint");
            assert_eq!(graph_revision_count(&pool, "company-1").await, 0);
        }
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 1)
            .await
            .unwrap();
        let stored = graph_revision_row(&pool, "company-1", "finance", "approve", 1).await;
        assert_eq!(stored.0, 1);
        assert_eq!(stored.1, "1");
        assert_eq!(stored.2, 1);
        assert!(stored.3.contains("start"), "{}", stored.3);
        assert_eq!(graph_revision_count(&pool, "company-1").await, 1);
        assert_eq!(graph_active_count(&pool, "company-1").await, 0);
    })
    .await;
}

#[tokio::test]
async fn graph_revision_store_round_trip() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        const DOC_A: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"t\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"t\",\"to\":\"e\",\"kind\":\"next\"}]}";
        const DOC_B: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"t\",\"kind\":\"task\",\"label\":\"Review\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"t\",\"to\":\"e\",\"kind\":\"next\"}]}";
        let make = |company: &CompanyId, version: i64, doc: &str, by: &str, at: i64| GraphRevision {
            company: company.clone(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version,
            document: GraphDocument::parse(doc).unwrap(),
            created_by: UserId::new(by).unwrap(),
            created_at: at,
        };
        let pointer = |version: i64, pointer_version: i64, created_at: i64, updated_at: i64| GraphActivePointer {
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version,
            pointer_version,
            created_at,
            updated_at,
        };
        let store = PgGraphRevisionStore::new();
        let tenant = company();
        let other = CompanyId::new("company-2").unwrap();
        let rev1 = make(&tenant, 1, DOC_A, "user-1", 100);
        let rev2 = make(&tenant, 2, DOC_B, "user-1", 200);
        let conflicting = make(&tenant, 1, DOC_B, "user-1", 100);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.insert_revision(&mut *tx, &rev1).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            assert_eq!(
                store.revision(&mut *tx, &tenant, "finance", "approve", 1).await.unwrap(),
                Some(rev1.clone())
            );
            tx.commit().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.insert_revision(&mut *tx, &rev1).await.unwrap(),
                GraphRevisionInsert::Replayed
            );
            tx.commit().await.unwrap();
        }
        assert_eq!(graph_revision_count(&pool, "company-1").await, 1);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let error = business(store.insert_revision(&mut *tx, &conflicting).await.unwrap_err());
            assert_eq!(error.code, "GRAPH_REVISION_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.revision(&mut *tx, &tenant, "finance", "approve", 1).await.unwrap(),
                Some(rev1.clone())
            );
            assert_eq!(
                store.revision(&mut *tx, &other, "finance", "approve", 1).await.unwrap(),
                None
            );
            assert_eq!(
                store.active(&mut *tx, &other, "finance", "approve").await.unwrap(),
                None
            );
            assert_eq!(
                store.revision(&mut *tx, &tenant, "finance", "approve", 2).await.unwrap(),
                None
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_revision_count(&pool, "company-1").await, 1);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.insert_revision(&mut *tx, &rev2).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            assert_eq!(
                store.revision(&mut *tx, &tenant, "finance", "approve", 2).await.unwrap(),
                Some(rev2.clone())
            );
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.revision(&mut *tx, &tenant, "finance", "approve", 2).await.unwrap(),
                None
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_revision_count(&pool, "company-1").await, 1);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.insert_revision(&mut *tx, &rev2).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            tx.commit().await.unwrap();
        }
        assert_eq!(graph_revision_count(&pool, "company-1").await, 2);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.activate(&mut *tx, &tenant, "finance", "approve", 1, 0, 100).await.unwrap(),
                pointer(1, 1, 100, 100)
            );
            tx.commit().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.activate(&mut *tx, &tenant, "finance", "approve", 2, 1, 200).await.unwrap(),
                pointer(2, 2, 100, 200)
            );
            tx.commit().await.unwrap();
        }
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((2, 2, 100, 200))
        );
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let error = business(
                store.activate(&mut *tx, &tenant, "finance", "approve", 1, 1, 300).await.unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_ACTIVE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.active(&mut *tx, &tenant, "finance", "approve").await.unwrap(),
                Some(pointer(2, 2, 100, 200))
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((2, 2, 100, 200))
        );
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.activate(&mut *tx, &tenant, "finance", "approve", 1, 2, 300).await.unwrap(),
                pointer(1, 3, 100, 300)
            );
            tx.commit().await.unwrap();
        }
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((1, 3, 100, 300))
        );
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.activate(&mut *tx, &tenant, "finance", "approve", 2, 3, 400).await.unwrap(),
                pointer(2, 4, 100, 400)
            );
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.active(&mut *tx, &tenant, "finance", "approve").await.unwrap(),
                Some(pointer(1, 3, 100, 300))
            );
            assert_eq!(
                store.revision(&mut *tx, &tenant, "finance", "approve", 2).await.unwrap(),
                Some(rev2.clone())
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((1, 3, 100, 300))
        );
        let rev_other = make(&other, 1, DOC_B, "user-2", 100);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.insert_revision(&mut *tx, &rev_other).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            tx.commit().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.revision(&mut *tx, &other, "finance", "approve", 1).await.unwrap(),
                Some(rev_other.clone())
            );
            assert_eq!(
                store.revision(&mut *tx, &tenant, "finance", "approve", 1).await.unwrap(),
                Some(rev1.clone())
            );
            let error = business(
                store.activate(&mut *tx, &other, "finance", "approve", 2, 0, 100).await.unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_REVISION_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.active(&mut *tx, &other, "finance", "approve").await.unwrap(),
                None
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_revision_count(&pool, "company-1").await, 2);
        assert_eq!(graph_revision_count(&pool, "company-2").await, 1);
        assert_eq!(graph_active_count(&pool, "company-1").await, 1);
        assert_eq!(graph_active_count(&pool, "company-2").await, 0);
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((1, 3, 100, 300))
        );
        assert_eq!(graph_active_row(&pool, "company-2", "finance", "approve").await, None);
    })
    .await;
}

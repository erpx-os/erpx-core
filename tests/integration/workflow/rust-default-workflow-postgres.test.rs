#[path = "../../support/rust-postgres.rs"]
mod fixture;
#[path = "graph_migration_cases.rs"]
mod graph_migration_cases;
#[path = "graph_timer_cases.rs"]
mod graph_timer_cases;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use erpx_workflow_server::public::default_workflow::{
    Catalogue, Origin, Outcome, PgDefaultWorkflowSelectionStore, Selection, SelectionStore,
    WorkflowDefault, initialize, require_active_selection,
};

use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::graph_revision::ActivateArgs;
use erpx_workflow_server::public::graph_revision::{
    GraphActivePointer, GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::RunCompleteStepArgs;
use erpx_workflow_server::public::graph_run::{
    CheckpointStatus, GraphRunScope, GraphRunStart, PgGraphRunStore,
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

impl RacingStore {
    async fn run_rival(&mut self) {
        if let Some(mut rival) = self.rival.take() {
            let mut rival_tx = rival.begin().await.expect("rival transaction");
            sqlx::raw_sql(self.rival_sql)
                .execute(&mut *rival_tx)
                .await
                .expect("rival selection");
            rival_tx.commit().await.expect("rival commit");
        }
    }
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
            self.run_rival().await;
            SelectionStore::install(&mut self.inner, connection, company, selection).await
        })
    }

    fn replace<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        expected: &'a Selection,
        selection: &'a Selection,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>> {
        Box::pin(async move {
            self.run_rival().await;
            SelectionStore::replace(&mut self.inner, connection, company, expected, selection)
                .await
        })
    }
}

fn company() -> CompanyId {
    CompanyId::new("company-1").unwrap()
}

fn company2() -> CompanyId {
    CompanyId::new("company-2").unwrap()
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

async fn initialize_with_catalogue(
    pool: &DatabasePool,
    company: &CompanyId,
    catalogue: &Catalogue,
) -> Result<Outcome, Error> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let mut store = PgDefaultWorkflowSelectionStore::new();
    let outcome = initialize(&mut *tx, &mut store, company, "finance", catalogue).await;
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

async fn tx_row(
    connection: &mut PgConnection,
    company_id: &str,
) -> Option<(String, i64, String)> {
    sqlx::query_as(
        "SELECT workflow,version,origin FROM default_workflow_selections \
         WHERE company_id=$1 AND product='finance'",
    )
    .bind(company_id)
    .fetch_optional(connection)
    .await
    .unwrap()
}

struct RequireOutcome {
    result: Result<Selection, Error>,
    gated_runs: usize,
    seen: Option<(String, i64, String)>,
}

async fn require_gated(pool: &DatabasePool, tenant: &CompanyId) -> RequireOutcome {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let mut store = PgDefaultWorkflowSelectionStore::new();
    let mut gated_runs = 0;
    let result = match require_active_selection(
        &mut *tx,
        &mut store,
        tenant,
        "finance",
        &catalogue(),
    )
    .await
    {
        Ok(selection) => {
            gated_runs += 1;
            Ok(selection)
        }
        Err(error) => Err(error),
    };
    let seen = tx_row(&mut *tx, tenant.as_str()).await;
    tx.rollback().await.unwrap();
    RequireOutcome {
        result,
        gated_runs,
        seen,
    }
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
async fn initialize_replaces_retired_default_version_via_cas() {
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
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 2, "default".to_owned())
        );
        let first = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(first, Outcome::Installed(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{first:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        let selection = require_committed(&pool, &company(), &catalogue())
            .await
            .unwrap();
        assert_eq!(selection.workflow, "approve");
        assert_eq!(selection.version, 3);
        assert_eq!(selection.origin, Origin::Default);
        for _ in 0..2 {
            let repeated = initialize_committed(&pool, &company()).await;
            assert!(
                matches!(repeated, Outcome::AlreadyDefault(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
                "{repeated:?}"
            );
            assert_eq!(
                stored_row(&pool).await,
                ("approve".to_owned(), 3, "default".to_owned())
            );
            assert_eq!(selection_count(&pool).await, 1);
        }
    })
    .await;
}

#[tokio::test]
async fn install_rollback_restores_retired_default_then_retry_installs_once() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-1", "approve", 2, "default").await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let mut store = PgDefaultWorkflowSelectionStore::new();
            let outcome = initialize(&mut *tx, &mut store, &company(), "finance", &catalogue())
                .await
                .unwrap();
            assert!(
                matches!(outcome, Outcome::Installed(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
                "{outcome:?}"
            );
            assert_eq!(
                tx_row(&mut *tx, "company-1").await,
                Some(("approve".to_owned(), 3, "default".to_owned()))
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 2, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        let error = business(
            require_committed(&pool, &company(), &catalogue())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 2, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        let retry = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(retry, Outcome::Installed(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{retry:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        let repeated = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(repeated, Outcome::AlreadyDefault(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{repeated:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        let selection = require_committed(&pool, &company(), &catalogue())
            .await
            .unwrap();
        assert_eq!(selection.workflow, "approve");
        assert_eq!(selection.version, 3);
        assert_eq!(selection.origin, Origin::Default);
    })
    .await;
}

#[tokio::test]
async fn initialize_replaces_retired_default_workflow_via_cas() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-1", "legacy", 3, "default").await;
        let first = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(first, Outcome::Installed(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{first:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        let second = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(second, Outcome::AlreadyDefault(ref taken) if taken.workflow == "approve" && taken.version == 3),
            "{second:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
    })
    .await;
}

#[tokio::test]
async fn concurrent_published_winner_is_preserved_during_retired_default_replacement() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-1", "approve", 2, "default").await;
        let outcome = initialize_racing_rival(
            &pool,
            "UPDATE default_workflow_selections SET workflow='custom',version=2,origin='published' \
             WHERE company_id='company-1' AND product='finance'",
        )
        .await;
        assert!(
            matches!(outcome, Outcome::Preserved(ref taken) if taken.workflow == "custom" && taken.version == 2 && taken.origin == Origin::Published),
            "{outcome:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        let after = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(after, Outcome::Preserved(ref taken) if taken.workflow == "custom" && taken.version == 2 && taken.origin == Origin::Published),
            "{after:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_current_default_winner_is_already_default_during_replacement() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-1", "approve", 2, "default").await;
        let outcome = initialize_racing_rival(
            &pool,
            "UPDATE default_workflow_selections SET workflow='approve',version=3,origin='default' \
             WHERE company_id='company-1' AND product='finance'",
        )
        .await;
        assert!(
            matches!(outcome, Outcome::AlreadyDefault(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{outcome:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
    })
    .await;
}

#[tokio::test]
async fn concurrent_other_tenant_touch_does_not_block_retired_default_replacement() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-1", "approve", 2, "default").await;
        insert_selection(&pool, "company-2", "approve", 2, "default").await;
        let outcome = initialize_racing_rival(
            &pool,
            "UPDATE default_workflow_selections SET workflow='custom',version=2,origin='published' \
             WHERE company_id='company-2' AND product='finance'",
        )
        .await;
        assert!(
            matches!(outcome, Outcome::Installed(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{outcome:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        assert_eq!(
            row_for(&pool, "company-2").await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(count_for(&pool, "company-2").await, 1);
        let after = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(after, Outcome::AlreadyDefault(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{after:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(
            row_for(&pool, "company-2").await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        assert_eq!(count_for(&pool, "company-2").await, 1);
    })
    .await;
}

#[tokio::test]
async fn initialize_replacement_is_tenant_scoped() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-1", "approve", 2, "default").await;
        insert_selection(&pool, "company-2", "legacy", 3, "default").await;
        let first = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(first, Outcome::Installed(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{first:?}"
        );
        assert_eq!(
            row_for(&pool, "company-1").await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(
            row_for(&pool, "company-2").await,
            ("legacy".to_owned(), 3, "default".to_owned())
        );
        let second = initialize_committed(&pool, &company2()).await;
        assert!(
            matches!(second, Outcome::Installed(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{second:?}"
        );
        assert_eq!(
            row_for(&pool, "company-1").await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(
            row_for(&pool, "company-2").await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        assert_eq!(count_for(&pool, "company-2").await, 1);
        let repeated = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(repeated, Outcome::AlreadyDefault(ref taken) if taken.workflow == "approve" && taken.version == 3),
            "{repeated:?}"
        );
        assert_eq!(
            row_for(&pool, "company-1").await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(
            row_for(&pool, "company-2").await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
    })
    .await;
}

#[tokio::test]
async fn initialize_installs_fresh_when_other_tenant_published() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-2", "custom", 2, "published").await;
        let first = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(first, Outcome::Installed(ref taken) if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default),
            "{first:?}"
        );
        assert_eq!(
            row_for(&pool, "company-1").await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(
            row_for(&pool, "company-2").await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        assert_eq!(count_for(&pool, "company-2").await, 1);
        let other = initialize_committed(&pool, &company2()).await;
        assert!(
            matches!(other, Outcome::Preserved(ref taken) if taken.workflow == "custom" && taken.version == 2 && taken.origin == Origin::Published),
            "{other:?}"
        );
        assert_eq!(
            row_for(&pool, "company-1").await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(
            row_for(&pool, "company-2").await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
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
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 3, "default".to_owned())
        );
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
        let error = business(
            require_committed(&pool, &company(), &Catalogue::default())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_ABSENT");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            stored_row(&pool).await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        assert_eq!(
            stored_row(&pool).await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
    })
    .await;
}

#[tokio::test]
async fn reinstall_rejects_published_without_published_default_without_override() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_selection(&pool, "company-1", "custom", 2, "published").await;
        let error = business(
            initialize_with_catalogue(&pool, &company(), &Catalogue::default())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_ABSENT");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            stored_row(&pool).await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        let ambiguous = Catalogue::new([
            WorkflowDefault::new("finance", "a", 1).unwrap(),
            WorkflowDefault::new("finance", "b", 1).unwrap(),
        ])
        .unwrap();
        let error = business(
            initialize_with_catalogue(&pool, &company(), &ambiguous)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_AMBIGUOUS");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            stored_row(&pool).await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        let outcome = initialize_committed(&pool, &company()).await;
        assert!(
            matches!(outcome, Outcome::Preserved(ref taken) if taken.workflow == "custom" && taken.version == 2 && taken.origin == Origin::Published),
            "{outcome:?}"
        );
        assert_eq!(
            stored_row(&pool).await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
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
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 2, "default".to_owned())
        );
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
        assert_eq!(
            stored_row(&pool).await,
            ("legacy".to_owned(), 3, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
    })
    .await;
}

#[tokio::test]
async fn pg_require_active_selection_gates_without_implicit_write() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let absent = require_gated(&pool, &company()).await;
        let error = business(absent.result.unwrap_err());
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(absent.gated_runs, 0);
        assert_eq!(absent.seen, None);
        assert_eq!(selection_count(&pool).await, 0);
        insert_selection(&pool, "company-2", "custom", 2, "published").await;
        let other_only = require_gated(&pool, &company()).await;
        let error = business(other_only.result.unwrap_err());
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(other_only.gated_runs, 0);
        assert_eq!(other_only.seen, None);
        assert_eq!(selection_count(&pool).await, 0);
        assert_eq!(
            row_for(&pool, "company-2").await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(count_for(&pool, "company-2").await, 1);
        insert_selection(&pool, "company-1", "approve", 2, "default").await;
        let stale = require_gated(&pool, &company()).await;
        let error = business(stale.result.unwrap_err());
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(stale.gated_runs, 0);
        assert_eq!(
            stale.seen,
            Some(("approve".to_owned(), 2, "default".to_owned()))
        );
        assert_eq!(
            stored_row(&pool).await,
            ("approve".to_owned(), 2, "default".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        sqlx::query(
            "UPDATE default_workflow_selections SET workflow='custom',version=2,origin='published' \
             WHERE company_id='company-1' AND product='finance'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let published = require_gated(&pool, &company()).await;
        let selection = published.result.unwrap();
        assert_eq!(selection.product, "finance");
        assert_eq!(selection.workflow, "custom");
        assert_eq!(selection.version, 2);
        assert_eq!(selection.origin, Origin::Published);
        assert_eq!(published.gated_runs, 1);
        assert_eq!(
            published.seen,
            Some(("custom".to_owned(), 2, "published".to_owned()))
        );
        assert_eq!(
            stored_row(&pool).await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(selection_count(&pool).await, 1);
        assert_eq!(
            row_for(&pool, "company-2").await,
            ("custom".to_owned(), 2, "published".to_owned())
        );
        assert_eq!(count_for(&pool, "company-2").await, 1);
    })
    .await;
}

const VALID_GRAPH_DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"start\"}],\"edges\":[]}";

fn assert_graph_error(error: &sqlx::Error, code: &str, needle: &str) {
    assert_eq!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some(code),
        "{error}"
    );
    assert!(format!("{error}").contains(needle), "{error}");
}

struct RevisionInsertArgs<'a> {
    company_id: &'a str,
    product: &'a str,
    workflow: &'a str,
    version: i64,
    schema_version: i64,
    graph_doc: &'a str,
    created_by: &'a str,
    created_at: i64,
}

async fn insert_graph_revision(
    pool: &DatabasePool,
    args: RevisionInsertArgs<'_>,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let RevisionInsertArgs {
        company_id,
        product,
        workflow,
        version,
        schema_version,
        graph_doc,
        created_by,
        created_at,
    } = args;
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
        RevisionInsertArgs {
            company_id,
            product,
            workflow,
            version,
            schema_version: 1,
            graph_doc: VALID_GRAPH_DOC,
            created_by: "tester",
            created_at: 100,
        },
    )
    .await
}

struct ActiveInsertArgs<'a> {
    company_id: &'a str,
    product: &'a str,
    workflow: &'a str,
    version: i64,
    pointer_version: i64,
    created_at: i64,
    updated_at: i64,
}

async fn insert_graph_active(
    pool: &DatabasePool,
    args: ActiveInsertArgs<'_>,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let ActiveInsertArgs {
        company_id,
        product,
        workflow,
        version,
        pointer_version,
        created_at,
        updated_at,
    } = args;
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
    sqlx::query_scalar("SELECT count(*) FROM workflow_graph_revisions WHERE company_id=$1")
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
        insert_graph_active(
            &pool,
            ActiveInsertArgs {
                company_id: "company-1",
                product: "finance",
                workflow: "approve",
                version: 1,
                pointer_version: 1,
                created_at: 100,
                updated_at: 100,
            },
        )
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
            let error = insert_graph_active(
                &pool,
                ActiveInsertArgs {
                    company_id,
                    product,
                    workflow,
                    version: 1,
                    pointer_version: 1,
                    created_at: 100,
                    updated_at: 100,
                },
            )
            .await
            .unwrap_err();
            assert_graph_error(&error, "23503", "foreign key");
            assert_eq!(
                graph_active_row(&pool, company_id, product, workflow).await,
                None
            );
        }
        let missing = insert_graph_active(
            &pool,
            ActiveInsertArgs {
                company_id: "company-1",
                product: "finance",
                workflow: "ghost",
                version: 99,
                pointer_version: 1,
                created_at: 100,
                updated_at: 100,
            },
        )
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
        insert_graph_active(&pool, ActiveInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", version: 2, pointer_version: 1, created_at: 100, updated_at: 100 })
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
        insert_graph_active(
            &pool,
            ActiveInsertArgs {
                company_id: "company-1",
                product: "finance",
                workflow: "approve",
                version: 2,
                pointer_version: 1,
                created_at: 100,
                updated_at: 100,
            },
        )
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
                RevisionInsertArgs {
                    company_id: "company-1",
                    product: "finance",
                    workflow: "approve",
                    version: *version,
                    schema_version: *schema_version,
                    graph_doc,
                    created_by: "tester",
                    created_at: 100,
                },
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
                store.insert_revision(&mut tx, &rev1).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            assert_eq!(
                store.revision(&mut tx, &tenant, "finance", "approve", 1).await.unwrap(),
                Some(rev1.clone())
            );
            tx.commit().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.insert_revision(&mut tx, &rev1).await.unwrap(),
                GraphRevisionInsert::Replayed
            );
            tx.commit().await.unwrap();
        }
        assert_eq!(graph_revision_count(&pool, "company-1").await, 1);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let error = business(store.insert_revision(&mut tx, &conflicting).await.unwrap_err());
            assert_eq!(error.code, "GRAPH_REVISION_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.revision(&mut tx, &tenant, "finance", "approve", 1).await.unwrap(),
                Some(rev1.clone())
            );
            assert_eq!(
                store.revision(&mut tx, &other, "finance", "approve", 1).await.unwrap(),
                None
            );
            assert_eq!(
                store.active(&mut tx, &other, "finance", "approve").await.unwrap(),
                None
            );
            assert_eq!(
                store.revision(&mut tx, &tenant, "finance", "approve", 2).await.unwrap(),
                None
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_revision_count(&pool, "company-1").await, 1);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.insert_revision(&mut tx, &rev2).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            assert_eq!(
                store.revision(&mut tx, &tenant, "finance", "approve", 2).await.unwrap(),
                Some(rev2.clone())
            );
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.revision(&mut tx, &tenant, "finance", "approve", 2).await.unwrap(),
                None
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_revision_count(&pool, "company-1").await, 1);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.insert_revision(&mut tx, &rev2).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            tx.commit().await.unwrap();
        }
        assert_eq!(graph_revision_count(&pool, "company-1").await, 2);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.activate(&mut tx, ActivateArgs { company: &tenant, product: "finance", workflow: "approve", target_version: 1, expected_pointer: 0, now: 100 }).await.unwrap(),
                pointer(1, 1, 100, 100)
            );
            tx.commit().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.activate(&mut tx, ActivateArgs { company: &tenant, product: "finance", workflow: "approve", target_version: 2, expected_pointer: 1, now: 200 }).await.unwrap(),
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
                store.activate(&mut tx, ActivateArgs { company: &tenant, product: "finance", workflow: "approve", target_version: 1, expected_pointer: 1, now: 300 }).await.unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_ACTIVE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.active(&mut tx, &tenant, "finance", "approve").await.unwrap(),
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
                store.activate(&mut tx, ActivateArgs { company: &tenant, product: "finance", workflow: "approve", target_version: 1, expected_pointer: 2, now: 300 }).await.unwrap(),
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
                store.activate(&mut tx, ActivateArgs { company: &tenant, product: "finance", workflow: "approve", target_version: 2, expected_pointer: 3, now: 400 }).await.unwrap(),
                pointer(2, 4, 100, 400)
            );
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.active(&mut tx, &tenant, "finance", "approve").await.unwrap(),
                Some(pointer(1, 3, 100, 300))
            );
            assert_eq!(
                store.revision(&mut tx, &tenant, "finance", "approve", 2).await.unwrap(),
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
                store.insert_revision(&mut tx, &rev_other).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            tx.commit().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.revision(&mut tx, &other, "finance", "approve", 1).await.unwrap(),
                Some(rev_other.clone())
            );
            assert_eq!(
                store.revision(&mut tx, &tenant, "finance", "approve", 1).await.unwrap(),
                Some(rev1.clone())
            );
            let error = business(
                store.activate(&mut tx, ActivateArgs { company: &other, product: "finance", workflow: "approve", target_version: 2, expected_pointer: 0, now: 100 }).await.unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_REVISION_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store.active(&mut tx, &other, "finance", "approve").await.unwrap(),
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

#[tokio::test]
async fn graph_revision_legacy_high_precision_activation_rejected_without_write() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let store = PgGraphRevisionStore::new();
        let tenant = company();
        let document_with_amount = |amount: &str| {
            "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"t\",\"kind\":\"task\",\"config\":{\"amount\":AMOUNT}},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"t\",\"to\":\"e\",\"kind\":\"next\"}]}"
                .replace("AMOUNT", amount)
        };
        for (version, amount) in [(1, "0.1234567890123456789"), (2, "1e-400")] {
            insert_graph_revision(&pool, RevisionInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", version, schema_version: 1, graph_doc: &document_with_amount(amount), created_by: "tester", created_at: 100 })
            .await
            .unwrap();
            if version == 1 {
                let raw: String = sqlx::query_scalar(
                    "SELECT graph_doc::text FROM workflow_graph_revisions \
                     WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND version=1",
                )
                .fetch_one(pool.raw())
                .await
                .unwrap();
                assert!(raw.contains("0.1234567890123456789"), "{raw}");
            }
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                let error = business(
                    store
                        .revision(&mut tx, &tenant, "finance", "approve", version)
                        .await
                        .unwrap_err(),
                );
                assert_eq!(error.code, "GRAPH_REVISION_SOURCE_INVALID", "{amount}");
                assert_eq!(error.kind, FailureKind::Unavailable, "{amount}");
                tx.rollback().await.unwrap();
            }
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                let error = business(
                    store
                        .activate(&mut tx, ActivateArgs { company: &tenant, product: "finance", workflow: "approve", target_version: version, expected_pointer: 0, now: 200 })
                        .await
                        .unwrap_err(),
                );
                assert_eq!(error.code, "GRAPH_REVISION_SOURCE_INVALID", "{amount}");
                assert_eq!(error.kind, FailureKind::Unavailable, "{amount}");
                tx.rollback().await.unwrap();
            }
            assert_eq!(graph_active_count(&pool, "company-1").await, 0);
            assert_eq!(
                graph_active_row(&pool, "company-1", "finance", "approve").await,
                None
            );
        }
        insert_graph_revision(&pool, RevisionInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", version: 3, schema_version: 1, graph_doc: &document_with_amount("0.1234567890123456"), created_by: "tester", created_at: 100 })
        .await
        .unwrap();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store
                    .activate(&mut tx, ActivateArgs { company: &tenant, product: "finance", workflow: "approve", target_version: 3, expected_pointer: 0, now: 200 })
                    .await
                    .unwrap(),
                GraphActivePointer {
                    product: "finance".to_owned(),
                    workflow: "approve".to_owned(),
                    version: 3,
                    pointer_version: 1,
                    created_at: 200,
                    updated_at: 200,
                }
            );
            tx.commit().await.unwrap();
        }
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            Some((3, 1, 200, 200))
        );
        assert_eq!(graph_revision_count(&pool, "company-1").await, 3);
        assert_eq!(graph_active_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_revision_legacy_lossy_decimal_round_trip_rejected_without_pointer_write() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let store = PgGraphRevisionStore::new();
        let tenant = company();
        let document_with_amount = |amount: &str| {
            "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"t\",\"kind\":\"task\",\"config\":{\"amount\":AMOUNT}},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"t\",\"to\":\"e\",\"kind\":\"next\"}]}"
                .replace("AMOUNT", amount)
        };
        insert_graph_revision(&pool, RevisionInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", version: 1, schema_version: 1, graph_doc: &document_with_amount("0.10000000000000001"), created_by: "tester", created_at: 100 })
        .await
        .unwrap();
        let raw: String = sqlx::query_scalar(
            "SELECT graph_doc::text FROM workflow_graph_revisions \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND version=1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(raw.contains("0.10000000000000001"), "{raw}");
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let error = business(
                store
                    .revision(&mut tx, &tenant, "finance", "approve", 1)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_REVISION_SOURCE_INVALID");
            assert_eq!(error.kind, FailureKind::Unavailable);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let error = business(
                store
                    .activate(&mut tx, ActivateArgs { company: &tenant, product: "finance", workflow: "approve", target_version: 1, expected_pointer: 0, now: 200 })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_REVISION_SOURCE_INVALID");
            assert_eq!(error.kind, FailureKind::Unavailable);
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_active_count(&pool, "company-1").await, 0);
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            None
        );
        for (version, source, normalized) in [
            (2, "1e2", "100"),
            (3, "1.5e1", "15"),
            (4, "0.5e2", "50"),
            (5, "0e5", "0"),
        ] {
            insert_graph_revision(&pool, RevisionInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", version, schema_version: 1, graph_doc: &document_with_amount(source), created_by: "tester", created_at: 100 })
            .await
            .unwrap();
            let expected = GraphRevision {
                company: tenant.clone(),
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version,
                document: GraphDocument::parse(&document_with_amount(normalized)).unwrap(),
                created_by: UserId::new("tester").unwrap(),
                created_at: 100,
            };
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store
                    .revision(&mut tx, &tenant, "finance", "approve", version)
                    .await
                    .unwrap(),
                Some(expected)
            );
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_active_count(&pool, "company-1").await, 0);
        assert_eq!(
            graph_active_row(&pool, "company-1", "finance", "approve").await,
            None
        );
        assert_eq!(graph_revision_count(&pool, "company-1").await, 5);
    })
    .await;
}

type GraphRunRow = (
    i64,
    String,
    Option<String>,
    i64,
    String,
    Option<String>,
    i64,
    Option<i64>,
    i64,
    i64,
);

type GraphRunStepRow = (i64, String, String, String, String, i64, i64);
type GraphRunCase<'a> = (
    &'a str,
    Option<&'a str>,
    i64,
    Option<&'a str>,
    Option<i64>,
    i64,
    i64,
);

struct GraphRunInsertArgs<'a> {
    company_id: &'a str,
    product: &'a str,
    workflow: &'a str,
    run_key: &'a str,
    version: i64,
    status: &'a str,
    cursor_node: Option<&'a str>,
    cursor_seq: i64,
    output: &'a str,
    lease_token: Option<&'a str>,
    lease_fence: i64,
    lease_until: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

async fn insert_graph_run(
    pool: &DatabasePool,
    args: GraphRunInsertArgs<'_>,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let GraphRunInsertArgs {
        company_id,
        product,
        workflow,
        run_key,
        version,
        status,
        cursor_node,
        cursor_seq,
        output,
        lease_token,
        lease_fence,
        lease_until,
        created_at,
        updated_at,
    } = args;
    sqlx::query(
        "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,version,status,cursor_node,cursor_seq,output,lease_token,lease_fence,lease_until,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9::jsonb,$10,$11,$12,$13,$14)",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(run_key)
    .bind(version)
    .bind(status)
    .bind(cursor_node)
    .bind(cursor_seq)
    .bind(output)
    .bind(lease_token)
    .bind(lease_fence)
    .bind(lease_until)
    .bind(created_at)
    .bind(updated_at)
    .execute(pool.raw())
    .await
}

async fn insert_pending_run(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
    run_key: &str,
    version: i64,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(
        "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,version,lease_fence,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$5,1,100,100)",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(run_key)
    .bind(version)
    .execute(pool.raw())
    .await
}

struct GraphRunStepInsertArgs<'a> {
    company_id: &'a str,
    product: &'a str,
    workflow: &'a str,
    run_key: &'a str,
    seq: i64,
    step_key: &'a str,
    node_id: &'a str,
    status: &'a str,
    output: &'a str,
    lease_fence: i64,
    created_at: i64,
}

async fn insert_graph_run_step(
    pool: &DatabasePool,
    args: GraphRunStepInsertArgs<'_>,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let GraphRunStepInsertArgs {
        company_id,
        product,
        workflow,
        run_key,
        seq,
        step_key,
        node_id,
        status,
        output,
        lease_fence,
        created_at,
    } = args;
    sqlx::query(
        "INSERT INTO workflow_graph_run_steps(company_id,product,workflow,run_key,seq,step_key,node_id,status,output,lease_fence,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9::jsonb,$10,$11)",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(run_key)
    .bind(seq)
    .bind(step_key)
    .bind(node_id)
    .bind(status)
    .bind(output)
    .bind(lease_fence)
    .bind(created_at)
    .execute(pool.raw())
    .await
}

async fn graph_run_row(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
    run_key: &str,
) -> Option<GraphRunRow> {
    sqlx::query_as(
        "SELECT version,status,cursor_node,cursor_seq,output::text,lease_token,lease_fence,lease_until,created_at,updated_at \
         FROM workflow_graph_runs \
         WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(run_key)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn graph_run_step_row(
    pool: &DatabasePool,
    company_id: &str,
    product: &str,
    workflow: &str,
    run_key: &str,
    seq: i64,
) -> Option<GraphRunStepRow> {
    sqlx::query_as(
        "SELECT seq,step_key,node_id,status,output::text,lease_fence,created_at \
         FROM workflow_graph_run_steps \
         WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND seq=$5",
    )
    .bind(company_id)
    .bind(product)
    .bind(workflow)
    .bind(run_key)
    .bind(seq)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn graph_run_count(pool: &DatabasePool, company_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM workflow_graph_runs WHERE company_id=$1")
        .bind(company_id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn db_now(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn graph_run_step_count(pool: &DatabasePool, company_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM workflow_graph_run_steps WHERE company_id=$1")
        .bind(company_id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn graph_run_pinned_revision_fk_rejects_wrong_scope() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let claim_index: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_indexes WHERE indexname='workflow_graph_runs_claim'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(claim_index, 1);
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 1)
            .await
            .unwrap();
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 2)
            .await
            .unwrap();
        insert_pending_run(&pool, "company-1", "finance", "approve", "run-1", 1)
            .await
            .unwrap();
        insert_pending_run(&pool, "company-1", "finance", "approve", "run-2", 2)
            .await
            .unwrap();
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            Some((
                1,
                "pending".to_owned(),
                None,
                0,
                "{}".to_owned(),
                None,
                1,
                None,
                100,
                100
            ))
        );
        for (company_id, product, workflow, run_key, version) in [
            ("company-2", "finance", "approve", "run-1", 1),
            ("company-1", "hr", "approve", "run-1", 1),
            ("company-1", "finance", "payroll", "run-1", 1),
            ("company-1", "finance", "approve", "run-ghost", 99),
            ("company-2", "finance", "approve", "run-2", 2),
        ] {
            let error = insert_pending_run(&pool, company_id, product, workflow, run_key, version)
                .await
                .unwrap_err();
            assert_graph_error(&error, "23503", "foreign key");
            assert_eq!(
                graph_run_row(&pool, company_id, product, workflow, run_key).await,
                None
            );
        }
        insert_valid_graph_revision(&pool, "company-2", "finance", "approve", 1)
            .await
            .unwrap();
        insert_pending_run(&pool, "company-2", "finance", "approve", "run-1", 1)
            .await
            .unwrap();
        assert_eq!(
            graph_run_row(&pool, "company-2", "finance", "approve", "run-1").await,
            Some((
                1,
                "pending".to_owned(),
                None,
                0,
                "{}".to_owned(),
                None,
                1,
                None,
                100,
                100
            ))
        );
        assert_eq!(graph_run_count(&pool, "company-1").await, 2);
        assert_eq!(graph_run_count(&pool, "company-2").await, 1);
        assert_eq!(graph_revision_count(&pool, "company-1").await, 2);
        assert_eq!(graph_revision_count(&pool, "company-2").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_run_insert_checks_denied_without_writing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 1)
            .await
            .unwrap();
        let cases: [GraphRunCase<'_>; 5] = [
            ("bogus", None, 0, None, None, 100, 100),
            ("pending", Some("start"), 0, None, None, 100, 100),
            ("pending", None, 0, Some("tok"), None, 100, 100),
            ("pending", None, 0, None, Some(500), 100, 100),
            ("pending", None, 0, None, None, 100, 99),
        ];
        for (status, cursor_node, cursor_seq, lease_token, lease_until, created, updated) in cases {
            let error = insert_graph_run(
                &pool,
                GraphRunInsertArgs {
                    company_id: "company-1",
                    product: "finance",
                    workflow: "approve",
                    run_key: "run-1",
                    version: 1,
                    status,
                    cursor_node,
                    cursor_seq,
                    output: "{}",
                    lease_token,
                    lease_fence: 0,
                    lease_until,
                    created_at: created,
                    updated_at: updated,
                },
            )
            .await
            .unwrap_err();
            assert_graph_error(&error, "23514", "violates check constraint");
            assert_eq!(
                graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
                None
            );
            assert_eq!(graph_run_count(&pool, "company-1").await, 0);
        }
        let empty_key = insert_pending_run(&pool, "company-1", "finance", "approve", "", 1)
            .await
            .unwrap_err();
        assert_graph_error(&empty_key, "23514", "violates check constraint");
        assert_eq!(graph_run_count(&pool, "company-1").await, 0);
        insert_pending_run(&pool, "company-1", "finance", "approve", "run-1", 1)
            .await
            .unwrap();
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            Some((
                1,
                "pending".to_owned(),
                None,
                0,
                "{}".to_owned(),
                None,
                1,
                None,
                100,
                100
            ))
        );
        assert_eq!(graph_run_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_run_monotonic_fencing_guard() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 1)
            .await
            .unwrap();
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 2)
            .await
            .unwrap();
        insert_pending_run(&pool, "company-1", "finance", "approve", "run-1", 2)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE workflow_graph_runs SET status='running',cursor_node='start',cursor_seq=1,lease_token='tok-1',lease_fence=1,lease_until=500,updated_at=200 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            Some((
                2,
                "running".to_owned(),
                Some("start".to_owned()),
                1,
                "{}".to_owned(),
                Some("tok-1".to_owned()),
                1,
                Some(500),
                100,
                200
            ))
        );
        sqlx::query(
            "UPDATE workflow_graph_runs SET cursor_node='task',cursor_seq=2,lease_token='tok-2',lease_fence=2,lease_until=900,updated_at=300 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE workflow_graph_runs SET updated_at=301 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let current = graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await;
        assert_eq!(
            current,
            Some((
                2,
                "running".to_owned(),
                Some("task".to_owned()),
                2,
                "{}".to_owned(),
                Some("tok-2".to_owned()),
                2,
                Some(900),
                100,
                301
            ))
        );
        for cas_sql in [
            "UPDATE workflow_graph_runs SET lease_fence=1,updated_at=400 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
            "UPDATE workflow_graph_runs SET cursor_seq=1,cursor_node='start',updated_at=400 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
            "UPDATE workflow_graph_runs SET cursor_node='other',updated_at=400 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
            "UPDATE workflow_graph_runs SET updated_at=300 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        ] {
            let error = sqlx::query(cas_sql).execute(pool.raw()).await.unwrap_err();
            assert_graph_error(&error, "23514", "WORKFLOW_GRAPH_RUN_CAS_INVALID");
            assert_eq!(
                graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
                current
            );
        }
        for immutable_sql in [
            "UPDATE workflow_graph_runs SET version=1,updated_at=400 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
            "UPDATE workflow_graph_runs SET created_at=99,updated_at=400 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
            "UPDATE workflow_graph_runs SET run_key='run-2',updated_at=400 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
            "UPDATE workflow_graph_runs SET company_id='company-2',updated_at=400 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
            "UPDATE workflow_graph_runs SET product='hr',updated_at=400 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
            "UPDATE workflow_graph_runs SET workflow='payroll',updated_at=400 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        ] {
            let error = sqlx::query(immutable_sql)
                .execute(pool.raw())
                .await
                .unwrap_err();
            assert_graph_error(&error, "23514", "WORKFLOW_GRAPH_RUN_IMMUTABLE");
            assert_eq!(
                graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
                current
            );
        }
        let delete = sqlx::query(
            "DELETE FROM workflow_graph_runs WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&delete, "23514", "WORKFLOW_GRAPH_RUN_DELETE_FORBIDDEN");
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-1").await,
            current
        );
        assert_eq!(graph_run_count(&pool, "company-1").await, 1);
        assert_eq!(graph_revision_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_run_step_stale_fence_duplicate_and_immutability() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 1)
            .await
            .unwrap();
        insert_pending_run(&pool, "company-1", "finance", "approve", "run-1", 1)
            .await
            .unwrap();
        insert_graph_run_step(&pool, GraphRunStepInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", run_key: "run-1", seq: 1, step_key: "s1", node_id: "start", status: "completed", output: "{}", lease_fence: 1, created_at: 100 })
        .await
        .unwrap();
        insert_graph_run_step(&pool, GraphRunStepInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", run_key: "run-1", seq: 2, step_key: "s2", node_id: "task", status: "completed", output: "{}", lease_fence: 1, created_at: 101 })
        .await
        .unwrap();
        assert_eq!(
            graph_run_step_row(&pool, "company-1", "finance", "approve", "run-1", 1).await,
            Some((
                1,
                "s1".to_owned(),
                "start".to_owned(),
                "completed".to_owned(),
                "{}".to_owned(),
                1,
                100
            ))
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_token='tok-1',lease_fence=1,lease_until=500,updated_at=200 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let stale = insert_graph_run_step(&pool, GraphRunStepInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", run_key: "run-1", seq: 3, step_key: "s3", node_id: "task", status: "completed", output: "{}", lease_fence: 2, created_at: 200 })
        .await
        .unwrap_err();
        assert_graph_error(&stale, "23514", "WORKFLOW_GRAPH_RUN_STEP_STALE_FENCE");
        assert_eq!(
            graph_run_step_row(&pool, "company-1", "finance", "approve", "run-1", 3).await,
            None
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
        insert_graph_run_step(&pool, GraphRunStepInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", run_key: "run-1", seq: 3, step_key: "s3", node_id: "finish", status: "completed", output: "{}", lease_fence: 1, created_at: 201 })
        .await
        .unwrap();
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 3);
        for (seq, step_key) in [(1, "s9"), (9, "s1")] {
            let duplicate = insert_graph_run_step(&pool, GraphRunStepInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", run_key: "run-1", seq, step_key, node_id: "task", status: "completed", output: "{}", lease_fence: 1, created_at: 202 })
            .await
            .unwrap_err();
            assert_graph_error(&duplicate, "23505", "duplicate key");
            assert_eq!(graph_run_step_count(&pool, "company-1").await, 3);
        }
        assert_eq!(
            graph_run_step_row(&pool, "company-1", "finance", "approve", "run-1", 9).await,
            None
        );
        for (company_id, product, workflow, run_key) in [
            ("company-2", "finance", "approve", "run-1"),
            ("company-1", "hr", "approve", "run-1"),
            ("company-1", "finance", "payroll", "run-1"),
            ("company-1", "finance", "approve", "run-ghost"),
        ] {
            let error = insert_graph_run_step(&pool, GraphRunStepInsertArgs { company_id, product, workflow, run_key, seq: 7, step_key: "s7", node_id: "task", status: "completed", output: "{}", lease_fence: 1, created_at: 203 })
            .await
            .unwrap_err();
            assert_graph_error(&error, "23503", "foreign key");
            assert_eq!(
                graph_run_step_row(&pool, company_id, product, workflow, run_key, 7).await,
                None
            );
        }
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 3);
        assert_eq!(graph_run_step_count(&pool, "company-2").await, 0);
        let first = graph_run_step_row(&pool, "company-1", "finance", "approve", "run-1", 1).await;
        let update_step = sqlx::query(
            "UPDATE workflow_graph_run_steps SET output='{\"x\":1}'::jsonb \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1' AND seq=1",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&update_step, "23514", "WORKFLOW_GRAPH_RUN_STEP_IMMUTABLE");
        let delete_step = sqlx::query(
            "DELETE FROM workflow_graph_run_steps \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1' AND seq=1",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&delete_step, "23514", "WORKFLOW_GRAPH_RUN_STEP_IMMUTABLE");
        assert_eq!(
            graph_run_step_row(&pool, "company-1", "finance", "approve", "run-1", 1).await,
            first
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 3);
        assert_eq!(graph_run_count(&pool, "company-1").await, 1);
    })
    .await;
}

#[tokio::test]
async fn graph_run_rollback_and_restart_visibility() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        insert_valid_graph_revision(&pool, "company-1", "finance", "approve", 1)
            .await
            .unwrap();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            sqlx::query(
                "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,version,lease_fence,created_at,updated_at) \
                 VALUES('company-1','finance','approve','run-tx',1,1,100,100)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO workflow_graph_run_steps(company_id,product,workflow,run_key,seq,step_key,node_id,status,output,lease_fence,created_at) \
                 VALUES('company-1','finance','approve','run-tx',1,'s1','start','completed','{}'::jsonb,1,100)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                graph_run_row(&pool, "company-1", "finance", "approve", "run-tx").await,
                None
            );
            assert_eq!(graph_run_step_count(&pool, "company-1").await, 0);
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-tx").await,
            None
        );
        assert_eq!(graph_run_count(&pool, "company-1").await, 0);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 0);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            sqlx::query(
                "INSERT INTO workflow_graph_runs(company_id,product,workflow,run_key,version,lease_fence,created_at,updated_at) \
                 VALUES('company-1','finance','approve','run-live',1,1,100,100)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO workflow_graph_run_steps(company_id,product,workflow,run_key,seq,step_key,node_id,status,output,lease_fence,created_at) \
                 VALUES('company-1','finance','approve','run-live',1,'s1','start','completed','{}'::jsonb,1,100)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                graph_run_row(&pool, "company-1", "finance", "approve", "run-live").await,
                None
            );
            tx.commit().await.unwrap();
        }
        let committed = graph_run_row(&pool, "company-1", "finance", "approve", "run-live").await;
        assert_eq!(
            committed,
            Some((
                1,
                "pending".to_owned(),
                None,
                0,
                "{}".to_owned(),
                None,
                1,
                None,
                100,
                100
            ))
        );
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 1);
        {
            let mut fresh = pool.raw().acquire().await.unwrap();
            let fence: i64 = sqlx::query_scalar(
                "SELECT lease_fence FROM workflow_graph_runs \
                 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-live'",
            )
            .fetch_one(&mut *fresh)
            .await
            .unwrap();
            assert_eq!(fence, 1);
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            sqlx::query(
                "UPDATE workflow_graph_runs SET lease_token='tok-x',lease_fence=7,lease_until=900,updated_at=700 \
                 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-live'",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-live").await,
            committed
        );
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_token='tok-1',lease_fence=1,lease_until=500,updated_at=200 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-live'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        {
            let mut fresh = pool.raw().acquire().await.unwrap();
            let fence: i64 = sqlx::query_scalar(
                "SELECT lease_fence FROM workflow_graph_runs \
                 WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-live'",
            )
            .fetch_one(&mut *fresh)
            .await
            .unwrap();
            assert_eq!(fence, 1);
        }
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-live").await,
            Some((
                1,
                "pending".to_owned(),
                None,
                0,
                "{}".to_owned(),
                Some("tok-1".to_owned()),
                1,
                Some(500),
                100,
                200
            ))
        );
    })
    .await;
}

#[tokio::test]
async fn graph_run_pg_store() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"t\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"t\",\"to\":\"e\",\"kind\":\"next\"}]}";
        let scope = GraphRunScope {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-1".to_owned(),
        };
        let revision = GraphRevision {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 1,
            document: GraphDocument::parse(DOC).unwrap(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 100,
        };
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let revisions = PgGraphRevisionStore::new();
            assert_eq!(
                revisions.insert_revision(&mut tx, &revision).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            let pointer = revisions
                .activate(&mut tx, ActivateArgs { company: &company(), product: "finance", workflow: "approve", target_version: 1, expected_pointer: 0, now: 100 })
                .await
                .unwrap();
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 1);
            assert_eq!(pointer.created_at, 100);
            assert_eq!(pointer.updated_at, 100);
            tx.commit().await.unwrap();
        }
        let (started, start) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let result = store.start(&mut tx, &scope, "s", base + 1_000).await.unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(start, GraphRunStart::Started);
        assert_eq!(started.company, company());
        assert_eq!(started.product, "finance");
        assert_eq!(started.workflow, "approve");
        assert_eq!(started.run_key, "run-1");
        assert_eq!(started.version, 1);
        assert_eq!(started.status, "pending");
        assert_eq!(started.cursor_node, None);
        assert_eq!(started.cursor_seq, 0);
        assert_eq!(started.lease_token, None);
        assert_eq!(started.lease_fence, 0);
        assert_eq!(started.lease_until, None);
        assert_eq!(started.created_at, base + 1_000);
        assert_eq!(started.updated_at, base + 1_000);
        assert_eq!(started.checkpoint.status(), CheckpointStatus::Waiting);
        assert_eq!(started.checkpoint.revision(), 0);
        assert_eq!(started.checkpoint.lease_generation(), 0);
        assert_eq!(started.checkpoint.current_node(), Some("s"));
        assert_eq!(started.checkpoint.pin().graph_id(), "approve");
        assert_eq!(started.checkpoint.pin().graph_revision(), 1);
        assert!(started.checkpoint.steps().is_empty());
        assert_eq!(graph_run_count(&pool, "company-1").await, 1);
        let (replayed_start, start) = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let result = store.start(&mut tx, &scope, "s", base + 2_000).await.unwrap();
            tx.commit().await.unwrap();
            result
        };
        assert_eq!(start, GraphRunStart::Replayed);
        assert_eq!(replayed_start, started);
        assert_eq!(graph_run_count(&pool, "company-1").await, 1);
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .acquire_lease(&mut tx, &scope, "owner-1-token-0001", base + 3_000, base + 603_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(claimed.status, "running");
        assert_eq!(claimed.cursor_node.as_deref(), Some("s"));
        assert_eq!(claimed.cursor_seq, 1);
        assert_eq!(claimed.lease_token.as_deref(), Some("owner-1-token-0001"));
        assert_eq!(claimed.lease_fence, 1);
        assert_eq!(claimed.lease_until, Some(base + 603_000));
        assert_eq!(claimed.created_at, base + 1_000);
        assert_eq!(claimed.updated_at, base + 3_000);
        assert_eq!(claimed.checkpoint.status(), CheckpointStatus::Running);
        assert_eq!(claimed.checkpoint.revision(), 1);
        assert_eq!(claimed.checkpoint.lease_generation(), 1);
        assert_eq!(claimed.checkpoint.current_node(), Some("s"));
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .acquire_lease(&mut tx, &scope, "owner-2-token-0002", base + 4_000, base + 604_000)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_LEASE_HELD");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row.0, 1);
        assert_eq!(row.1, "running");
        assert_eq!(row.2.as_deref(), Some("s"));
        assert_eq!(row.3, 1);
        assert!(row.5.as_deref().is_some_and(|token| token.len() == 64 && token != "owner-1-token-0001"));
        assert_eq!(row.6, 1);
        assert_eq!(row.7, Some(base + 603_000));
        assert_eq!(row.9, base + 3_000);
        let stepped = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: "owner-1-token-0001", expected_revision: claimed.checkpoint.revision(), node_id: "s", step_key: "step-1", output: "done-s", next_node: Some("t"), now: base + 5_000 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(stepped.status, "running");
        assert_eq!(stepped.cursor_node.as_deref(), Some("t"));
        assert_eq!(stepped.cursor_seq, 3);
        assert_eq!(stepped.lease_token.as_deref(), Some("owner-1-token-0001"));
        assert_eq!(stepped.lease_fence, 2);
        assert_eq!(stepped.lease_until, Some(base + 603_000));
        assert_eq!(stepped.created_at, base + 1_000);
        assert_eq!(stepped.updated_at, base + 5_000);
        assert_eq!(stepped.checkpoint.revision(), 3);
        assert_eq!(stepped.checkpoint.lease_generation(), 2);
        assert_eq!(stepped.checkpoint.current_node(), Some("t"));
        assert_eq!(stepped.checkpoint.steps().len(), 1);
        assert_eq!(stepped.checkpoint.steps()[0].node_id(), "s");
        assert_eq!(stepped.checkpoint.steps()[0].key(), "step-1");
        assert_eq!(stepped.checkpoint.steps()[0].output(), "done-s");
        assert_eq!(
            graph_run_step_row(&pool, "company-1", "finance", "approve", "run-1", 1).await,
            Some((
                1,
                "step-1".to_owned(),
                "s".to_owned(),
                "completed".to_owned(),
                "\"done-s\"".to_owned(),
                2,
                base + 5_000
            ))
        );
        assert_eq!(graph_run_count(&pool, "company-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 1);
        let loaded = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store.load(&mut tx, &scope).await.unwrap().unwrap();
            let other = GraphRunScope {
                company: CompanyId::new("company-2").unwrap(),
                ..scope.clone()
            };
            assert_eq!(store.load(&mut tx, &other).await.unwrap(), None);
            tx.rollback().await.unwrap();
            run
        };
        assert_eq!(loaded.status, "running");
        assert_eq!(loaded.cursor_node.as_deref(), Some("t"));
        assert_eq!(loaded.cursor_seq, 3);
        assert_eq!(loaded.lease_token, None);
        assert_eq!(loaded.lease_fence, 2);
        assert_eq!(loaded.lease_until, Some(base + 603_000));
        assert_eq!(loaded.created_at, base + 1_000);
        assert_eq!(loaded.updated_at, base + 5_000);
        assert_eq!(loaded.checkpoint.status(), CheckpointStatus::Waiting);
        assert_eq!(loaded.checkpoint.revision(), 3);
        assert_eq!(loaded.checkpoint.lease_generation(), 2);
        assert_eq!(loaded.checkpoint.current_node(), Some("t"));
        assert_eq!(loaded.checkpoint.steps().len(), 1);
        assert_eq!(loaded.checkpoint.steps()[0].node_id(), "s");
        assert_eq!(loaded.checkpoint.steps()[0].key(), "step-1");
        assert_eq!(loaded.checkpoint.steps()[0].output(), "done-s");
        let replayed_step = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: "owner-1-token-0001", expected_revision: loaded.checkpoint.revision(), node_id: "s", step_key: "step-1", output: "done-s", next_node: Some("t"), now: base + 6_000 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(replayed_step, loaded);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 1);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row.3, 3);
        assert_eq!(row.6, 2);
        assert_eq!(row.9, base + 5_000);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: "owner-2-token-0002", expected_revision: loaded.checkpoint.revision(), node_id: "t", step_key: "step-2", output: "done-t", next_node: Some("e"), now: base + 7_000 })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_until=$1,updated_at=$2 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-1'",
        )
        .bind(base - 60_000)
        .bind(base + 8_000)
        .execute(pool.raw())
        .await
        .unwrap();
        for attempt_now in [base + 9_000, base - 61_000] {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: "owner-1-token-0001", expected_revision: loaded.checkpoint.revision(), node_id: "t", step_key: "step-2", output: "done-t", next_node: Some("e"), now: attempt_now })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_LEASE_STALE", "{attempt_now}");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 1);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row.3, 3);
        assert!(row.5.as_deref().is_some_and(|token| token.len() == 64 && token != "owner-1-token-0001"));
        assert_eq!(row.6, 2);
        assert_eq!(row.7, Some(base - 60_000));
        assert_eq!(row.9, base + 8_000);
        let reclaimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .acquire_lease(&mut tx, &scope, "owner-2-token-0002", base + 10_000, base + 610_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(reclaimed.status, "running");
        assert_eq!(reclaimed.cursor_node.as_deref(), Some("t"));
        assert_eq!(reclaimed.cursor_seq, 4);
        assert_eq!(reclaimed.lease_token.as_deref(), Some("owner-2-token-0002"));
        assert_eq!(reclaimed.lease_fence, 3);
        assert_eq!(reclaimed.lease_until, Some(base + 610_000));
        assert_eq!(reclaimed.created_at, base + 1_000);
        assert_eq!(reclaimed.updated_at, base + 10_000);
        assert_eq!(reclaimed.checkpoint.status(), CheckpointStatus::Running);
        assert_eq!(reclaimed.checkpoint.revision(), 4);
        assert_eq!(reclaimed.checkpoint.lease_generation(), 3);
        assert_eq!(reclaimed.checkpoint.current_node(), Some("t"));
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: "owner-1-token-0001", expected_revision: reclaimed.checkpoint.revision(), node_id: "t", step_key: "step-2", output: "done-t", next_node: Some("e"), now: base + 11_000 })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 1);
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-1")
            .await
            .unwrap();
        assert_eq!(row.3, 4);
        assert!(row.5.as_deref().is_some_and(|token| token.len() == 64 && token != "owner-2-token-0002"));
        assert_eq!(row.6, 3);
        assert_eq!(row.7, Some(base + 610_000));
        assert_eq!(row.9, base + 10_000);
        let stepped = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: "owner-2-token-0002", expected_revision: reclaimed.checkpoint.revision(), node_id: "t", step_key: "step-2", output: "done-t", next_node: Some("e"), now: base + 12_000 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(stepped.status, "running");
        assert_eq!(stepped.cursor_node.as_deref(), Some("e"));
        assert_eq!(stepped.cursor_seq, 6);
        assert_eq!(stepped.lease_token.as_deref(), Some("owner-2-token-0002"));
        assert_eq!(stepped.lease_fence, 4);
        assert_eq!(stepped.lease_until, Some(base + 610_000));
        assert_eq!(stepped.created_at, base + 1_000);
        assert_eq!(stepped.updated_at, base + 12_000);
        assert_eq!(stepped.checkpoint.revision(), 6);
        assert_eq!(stepped.checkpoint.lease_generation(), 4);
        assert_eq!(stepped.checkpoint.current_node(), Some("e"));
        assert_eq!(stepped.checkpoint.steps().len(), 2);
        assert_eq!(stepped.checkpoint.steps()[0].node_id(), "s");
        assert_eq!(stepped.checkpoint.steps()[0].key(), "step-1");
        assert_eq!(stepped.checkpoint.steps()[0].output(), "done-s");
        assert_eq!(stepped.checkpoint.steps()[1].node_id(), "t");
        assert_eq!(stepped.checkpoint.steps()[1].key(), "step-2");
        assert_eq!(stepped.checkpoint.steps()[1].output(), "done-t");
        assert_eq!(
            graph_run_step_row(&pool, "company-1", "finance", "approve", "run-1", 2).await,
            Some((
                2,
                "step-2".to_owned(),
                "t".to_owned(),
                "completed".to_owned(),
                "\"done-t\"".to_owned(),
                4,
                base + 12_000
            ))
        );
        let loaded = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store.load(&mut tx, &scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            run
        };
        assert_eq!(loaded.status, "running");
        assert_eq!(loaded.cursor_node.as_deref(), Some("e"));
        assert_eq!(loaded.cursor_seq, 6);
        assert_eq!(loaded.lease_token, None);
        assert_eq!(loaded.lease_fence, 4);
        assert_eq!(loaded.lease_until, Some(base + 610_000));
        assert_eq!(loaded.created_at, base + 1_000);
        assert_eq!(loaded.updated_at, base + 12_000);
        assert_eq!(loaded.checkpoint.status(), CheckpointStatus::Waiting);
        assert_eq!(loaded.checkpoint.revision(), 6);
        assert_eq!(loaded.checkpoint.lease_generation(), 4);
        assert_eq!(loaded.checkpoint.current_node(), Some("e"));
        assert_eq!(loaded.checkpoint.steps().len(), 2);
        assert_eq!(loaded.checkpoint.steps()[0].output(), "done-s");
        assert_eq!(loaded.checkpoint.steps()[1].output(), "done-t");
        assert_eq!(graph_revision_count(&pool, "company-1").await, 1);
        assert_eq!(graph_run_count(&pool, "company-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 2);
    })
    .await;
}

#[tokio::test]
async fn graph_run_nonalphabetical_replay_and_membership_guards() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"u\",\"kind\":\"task\"},{\"id\":\"t\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"u\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"u\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e3\",\"from\":\"t\",\"to\":\"e\",\"kind\":\"next\"}]}";
        const OWNER: &str = "owner-1-token-0001";
        const OTHER: &str = "owner-2-token-0002";
        let scope = GraphRunScope {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-nonalpha".to_owned(),
        };
        let revision = GraphRevision {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 1,
            document: GraphDocument::parse(DOC).unwrap(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 100,
        };
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let revisions = PgGraphRevisionStore::new();
            assert_eq!(
                revisions.insert_revision(&mut tx, &revision).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            revisions
                .activate(&mut tx, ActivateArgs { company: &company(), product: "finance", workflow: "approve", target_version: 1, expected_pointer: 0, now: 100 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let (run, start) = store.start(&mut tx, &scope, "s", base + 1_000).await.unwrap();
            tx.commit().await.unwrap();
            assert_eq!(start, GraphRunStart::Started);
            assert_eq!(run.start_node, "s");
        }
        for (token, until) in [
            ("short", base + 602_000),
            (OWNER, base + 2_000 + 3_600_001),
        ] {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .acquire_lease(&mut tx, &scope, token, base + 2_000, until)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_INVALID");
            tx.rollback().await.unwrap();
        }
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
        for (node, next) in [("u", Some("t")), ("s", Some("ghost"))] {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: claimed.checkpoint.revision(), node_id: node, step_key: "ghost-key", output: "out", next_node: next, now: base + 3_000 })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_INVALID", "{node} -> {next:?}");
            tx.rollback().await.unwrap();
        }
        let stepped_s = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: claimed.checkpoint.revision(), node_id: "s", step_key: "k-s", output: "out-s", next_node: Some("u"), now: base + 3_000 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(stepped_s.checkpoint.current_node(), Some("u"));
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(store.start(&mut tx, &scope, "u", base + 4_000).await.unwrap_err());
            assert_eq!(error.code, "GRAPH_RUN_START_CONFLICT");
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let (run, start) = store.start(&mut tx, &scope, "s", base + 4_000).await.unwrap();
            tx.commit().await.unwrap();
            assert_eq!(start, GraphRunStart::Replayed);
            assert_eq!(run.start_node, "s");
        }
        let stepped_u = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: stepped_s.checkpoint.revision(), node_id: "u", step_key: "k-u", output: "out-u", next_node: Some("t"), now: base + 5_000 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(stepped_u.checkpoint.current_node(), Some("t"));
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: claimed.checkpoint.revision(), node_id: "s", step_key: "k-s", output: "out-s", next_node: Some("u"), now: base + 6_000 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(run.checkpoint.revision(), stepped_u.checkpoint.revision());
            assert_eq!(run.checkpoint.steps().len(), 2);
            assert_eq!(run.lease_token, None);
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: stepped_u.checkpoint.revision(), node_id: "s", step_key: "k-s", output: "out-s", next_node: Some("t"), now: base + 7_000 })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_STEP_CONFLICT");
            tx.rollback().await.unwrap();
        }
        let stepped_t = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: stepped_u.checkpoint.revision(), node_id: "t", step_key: "k-t", output: "out-t", next_node: Some("e"), now: base + 8_000 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(stepped_t.checkpoint.current_node(), Some("e"));
        assert_eq!(stepped_t.checkpoint.steps()[0].node_id(), "s");
        assert_eq!(stepped_t.checkpoint.steps()[1].node_id(), "t");
        assert_eq!(stepped_t.checkpoint.steps()[2].node_id(), "u");
        let loaded = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store.load(&mut tx, &scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            run
        };
        assert_eq!(loaded.start_node, "s");
        assert_eq!(loaded.lease_token, None);
        assert_eq!(loaded.checkpoint.step_output("s"), Some("out-s"));
        assert_eq!(loaded.checkpoint.step_output("u"), Some("out-u"));
        assert_eq!(loaded.checkpoint.step_output("t"), Some("out-t"));
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-nonalpha")
            .await
            .unwrap();
        assert!(row.5.as_deref().is_some_and(|token| token.len() == 64 && token != OWNER));
        let finished = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .finish(
                    &mut tx,
                    &scope,
                    OWNER,
                    loaded.checkpoint.revision(),
                    "fin-1",
                    base + 9_000,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert!(finished.checkpoint.is_finished());
        assert_eq!(finished.status, "completed");
        let fin_loaded = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store.load(&mut tx, &scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            run
        };
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .finish(
                    &mut tx,
                    &scope,
                    OWNER,
                    fin_loaded.checkpoint.revision(),
                    "fin-1",
                    base + 10_000,
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert!(run.checkpoint.is_finished());
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .finish(
                        &mut tx,
                        &scope,
                        OWNER,
                        fin_loaded.checkpoint.revision() - 1,
                        "fin-1",
                        base + 11_000,
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_REVISION_CONFLICT");
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: fin_loaded.checkpoint.revision(), node_id: "t", step_key: "k-t", output: "out-t", next_node: Some("e"), now: base + 12_000 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert!(run.checkpoint.is_finished());
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: fin_loaded.checkpoint.revision() - 1, node_id: "t", step_key: "k-t", output: "out-t", next_node: Some("e"), now: base + 13_000 })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_REVISION_CONFLICT");
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .acquire_lease(&mut tx, &scope, OTHER, base + 14_000, base + 614_000)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_TERMINATED");
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 3);
    })
    .await;
}

#[tokio::test]
async fn graph_run_terminal_status_and_db_guards() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"t\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"t\",\"to\":\"e\",\"kind\":\"next\"}]}";
        const OWNER: &str = "owner-1-token-0001";
        let scope = GraphRunScope {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-term".to_owned(),
        };
        let revision = GraphRevision {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 1,
            document: GraphDocument::parse(DOC).unwrap(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 100,
        };
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let revisions = PgGraphRevisionStore::new();
            assert_eq!(
                revisions.insert_revision(&mut tx, &revision).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            revisions
                .activate(&mut tx, ActivateArgs { company: &company(), product: "finance", workflow: "approve", target_version: 1, expected_pointer: 0, now: 100 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            store.start(&mut tx, &scope, "s", base + 1_000).await.unwrap();
            let claimed = store
                .acquire_lease(&mut tx, &scope, OWNER, base + 2_000, base + 602_000)
                .await
                .unwrap();
            store
                .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: claimed.checkpoint.revision(), node_id: "s", step_key: "k-s", output: "out-s", next_node: Some("t"), now: base + 3_000 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-term")
            .await
            .unwrap();
        let duplicate_node = insert_graph_run_step(&pool, GraphRunStepInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", run_key: "run-term", seq: 99, step_key: "dup-node", node_id: "s", status: "completed", output: "{}", lease_fence: row.6, created_at: base + 4_000 })
        .await
        .unwrap_err();
        assert_graph_error(&duplicate_node, "23505", "duplicate key");
        insert_graph_run(&pool, GraphRunInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", run_key: "run-zero", version: 1, status: "pending", cursor_node: None, cursor_seq: 0, output: "{}", lease_token: None, lease_fence: 0, lease_until: None, created_at: 100, updated_at: 100 })
        .await
        .unwrap();
        let zero_fence = insert_graph_run_step(&pool, GraphRunStepInsertArgs { company_id: "company-1", product: "finance", workflow: "approve", run_key: "run-zero", seq: 1, step_key: "z1", node_id: "s", status: "completed", output: "{}", lease_fence: 0, created_at: 100 })
        .await
        .unwrap_err();
        assert_graph_error(&zero_fence, "23514", "violates check constraint");
        let output_rewrite = sqlx::query(
            "UPDATE workflow_graph_runs SET output='{\"x\":1}'::jsonb,updated_at=$1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-term'",
        )
        .bind(row.9 + 4_000)
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&output_rewrite, "23514", "WORKFLOW_GRAPH_RUN_CAS_INVALID");
        let start_rewrite = sqlx::query(
            "UPDATE workflow_graph_runs SET start_node='t',updated_at=$1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-term'",
        )
        .bind(row.9 + 5_000)
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&start_rewrite, "23514", "WORKFLOW_GRAPH_RUN_IMMUTABLE");
        sqlx::query(
            "UPDATE workflow_graph_runs SET status='failed',updated_at=$1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-term'",
        )
        .bind(row.9 + 6_000)
        .execute(pool.raw())
        .await
        .unwrap();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let loaded = store.load(&mut tx, &scope).await.unwrap().unwrap();
            assert_eq!(loaded.status, "failed");
            assert_eq!(loaded.lease_token, None);
            let error = business(
                store
                    .acquire_lease(&mut tx, &scope, OWNER, base + 700_000, base + 1_300_000)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_TERMINATED");
            let error = business(
                store
                    .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: loaded.checkpoint.revision(), node_id: "t", step_key: "k-t", output: "out-t", next_node: Some("e"), now: base + 701_000 })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_TERMINATED");
            tx.rollback().await.unwrap();
        }
        let revival = sqlx::query(
            "UPDATE workflow_graph_runs SET status='running',updated_at=$1 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-term'",
        )
        .bind(row.9 + 7_000)
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert_graph_error(&revival, "23514", "WORKFLOW_GRAPH_RUN_TERMINAL");
    })
    .await;
}

#[tokio::test]
async fn graph_run_db_clock_rejects_backdated_lease_revival() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"t\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"t\",\"to\":\"e\",\"kind\":\"next\"}]}";
        const OWNER: &str = "owner-1-token-0001";
        const OTHER: &str = "owner-2-token-0002";
        let scope = GraphRunScope {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-db-clock".to_owned(),
        };
        let revision = GraphRevision {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 1,
            document: GraphDocument::parse(DOC).unwrap(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 100,
        };
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let revisions = PgGraphRevisionStore::new();
            assert_eq!(
                revisions.insert_revision(&mut tx, &revision).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            revisions
                .activate(&mut tx, ActivateArgs { company: &company(), product: "finance", workflow: "approve", target_version: 1, expected_pointer: 0, now: 100 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            store.start(&mut tx, &scope, "s", base + 1_000).await.unwrap();
            tx.commit().await.unwrap();
        }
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
        assert_eq!(claimed.lease_fence, 1);
        assert_eq!(claimed.lease_until, Some(base + 602_000));
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .acquire_lease(&mut tx, &scope, OTHER, base - 3_600_000, base)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .acquire_lease(&mut tx, &scope, OTHER, base + 603_000, base + 1_203_000)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_LEASE_HELD");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        let row = graph_run_row(&pool, "company-1", "finance", "approve", "run-db-clock")
            .await
            .unwrap();
        assert_eq!(row.6, 1);
        assert_eq!(row.7, Some(base + 602_000));
        assert_eq!(row.9, base + 2_000);
        sqlx::query(
            "UPDATE workflow_graph_runs SET lease_until=$1,updated_at=$2 \
             WHERE company_id='company-1' AND product='finance' AND workflow='approve' AND run_key='run-db-clock'",
        )
        .bind(base - 60_000)
        .bind(base + 3_000)
        .execute(pool.raw())
        .await
        .unwrap();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: claimed.checkpoint.revision(), node_id: "s", step_key: "k-s", output: "out-s", next_node: Some("t"), now: base - 61_000 })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .finish(
                        &mut tx,
                        &scope,
                        OWNER,
                        claimed.checkpoint.revision(),
                        "fin-1",
                        base - 61_000,
                    )
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .release_lease(&mut tx, &scope, OWNER, base - 61_000)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 0);
        let reclaimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .acquire_lease(&mut tx, &scope, OTHER, base + 4_000, base + 604_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(reclaimed.lease_token.as_deref(), Some(OTHER));
        assert_eq!(reclaimed.lease_fence, 2);
        assert_eq!(reclaimed.lease_until, Some(base + 604_000));
        assert_eq!(reclaimed.updated_at, base + 4_000);
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: reclaimed.checkpoint.revision(), node_id: "s", step_key: "k-s", output: "out-s", next_node: Some("t"), now: base + 5_000 })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_LEASE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();
        }
        let stepped = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let run = store
                .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OTHER, expected_revision: reclaimed.checkpoint.revision(), node_id: "s", step_key: "k-s", output: "out-s", next_node: Some("t"), now: base + 6_000 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(stepped.lease_fence, 3);
        assert_eq!(stepped.lease_until, Some(base + 604_000));
        assert_eq!(stepped.updated_at, base + 6_000);
        assert_eq!(stepped.checkpoint.current_node(), Some("t"));
        assert_eq!(
            graph_run_step_row(&pool, "company-1", "finance", "approve", "run-db-clock", 1).await,
            Some((
                1,
                "k-s".to_owned(),
                "s".to_owned(),
                "completed".to_owned(),
                "\"out-s\"".to_owned(),
                3,
                base + 6_000
            ))
        );
    })
    .await;
}

#[tokio::test]
async fn graph_run_non_edge_completion_leaves_run_unchanged() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        let base = db_now(&pool).await;
        const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"t\",\"kind\":\"task\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"t\",\"to\":\"e\",\"kind\":\"next\"}]}";
        const OWNER: &str = "owner-1-token-0001";
        let scope = GraphRunScope {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-nonedge".to_owned(),
        };
        let revision = GraphRevision {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 1,
            document: GraphDocument::parse(DOC).unwrap(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 100,
        };
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let revisions = PgGraphRevisionStore::new();
            assert_eq!(
                revisions.insert_revision(&mut tx, &revision).await.unwrap(),
                GraphRevisionInsert::Inserted
            );
            revisions
                .activate(&mut tx, ActivateArgs { company: &company(), product: "finance", workflow: "approve", target_version: 1, expected_pointer: 0, now: 100 })
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let claimed = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            store.start(&mut tx, &scope, "s", base + 1_000).await.unwrap();
            let claimed = store
                .acquire_lease(&mut tx, &scope, OWNER, base + 2_000, base + 602_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            claimed
        };
        let row_before =
            graph_run_row(&pool, "company-1", "finance", "approve", "run-nonedge").await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let error = business(
                store
                    .complete_step(&mut tx, RunCompleteStepArgs { scope: &scope, owner_token: OWNER, expected_revision: claimed.checkpoint.revision(), node_id: "s", step_key: "k-nonedge", output: "out-s", next_node: Some("e"), now: base + 3_000 })
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_RUN_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
            tx.rollback().await.unwrap();
        }
        assert_eq!(
            graph_run_row(&pool, "company-1", "finance", "approve", "run-nonedge").await,
            row_before
        );
        assert_eq!(graph_run_count(&pool, "company-1").await, 1);
        assert_eq!(graph_run_step_count(&pool, "company-1").await, 0);
        let loaded = {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let store = PgGraphRunStore::new();
            let loaded = store.load(&mut tx, &scope).await.unwrap().unwrap();
            tx.rollback().await.unwrap();
            loaded
        };
        assert_eq!(loaded.checkpoint.current_node(), Some("s"));
        assert_eq!(loaded.checkpoint.revision(), claimed.checkpoint.revision());
        assert!(loaded.checkpoint.steps().is_empty());
    })
    .await;
}

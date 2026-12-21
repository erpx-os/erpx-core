#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use erpx_workflow_server::public::default_workflow::{
    Catalogue, Origin, Outcome, PgDefaultWorkflowSelectionStore, Selection, SelectionStore,
    WorkflowDefault, initialize,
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
    sqlx::query_as(
        "SELECT workflow,version,origin FROM default_workflow_selections \
         WHERE company_id='company-1' AND product='finance'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn selection_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM default_workflow_selections \
         WHERE company_id='company-1' AND product='finance'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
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

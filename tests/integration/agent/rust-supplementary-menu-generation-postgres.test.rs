use erpx_agent_server::public::supplementary_menu::{
    MenuDraftProvenance, MenuDraftRecord, MenuGenerationFunding, MenuHumanDecision,
    MenuPublishInput, PgSupplementaryMenu, SupplementaryMenuPorts, parse_menu_definition,
    publish_initial_menu_definition,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgUnitOfWork, PoolLimits, TransactionOptions,
    connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    collections::BTreeSet,
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const MENU: &str = "menu-shift-record";
const COMPANY: &str = "company";

fn approved_fields() -> BTreeSet<String> {
    ["shift.note".to_owned()].into_iter().collect()
}

fn draft_value(title: &str, version: i64) -> Value {
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": title,
        "version": version,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": [
            {"name": "note", "label": "Note", "kind": "text", "required": true,
             "extensionField": "shift.note"}
        ]
    })
}

fn record(title: &str, version: i64, funding: MenuGenerationFunding) -> MenuDraftRecord {
    let definition =
        parse_menu_definition(&draft_value(title, version), &approved_fields()).unwrap();
    MenuDraftRecord {
        definition,
        provenance: MenuDraftProvenance {
            snapshot_id: "conn:conn-1:r3:s2".to_owned(),
            funding,
            provider: "api.example.com".to_owned(),
            model: "byok-model".to_owned(),
            feature: "menu-generation".to_owned(),
            connection_id: Some("conn-1".to_owned()),
            revision: 3,
            settings_version: 2,
            source_version: 1,
        },
    }
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn bootstrap(pool: &DatabasePool) {
    let value = MenuPublishInput {
        draft: {
            let mut draft = draft_value("Shift record", 1);
            draft["state"] = json!("draft");
            draft
        },
        approved_extension_fields: approved_fields(),
        decision: MenuHumanDecision::PublishApproved,
        actor_id: Some("editor-1".to_owned()),
        has_publish_permission: true,
        version_in_use: 0,
    };
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    publish_initial_menu_definition(&mut ports, &value).await?;
                    Ok(())
                })
            },
        )
        .await
        .unwrap();
}

async fn save_draft(pool: &DatabasePool, value: MenuDraftRecord) {
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    ports.save_draft(&value).await?;
                    Ok(())
                })
            },
        )
        .await
        .unwrap();
}

async fn load_draft(pool: &DatabasePool, company_id: &str) -> Option<MenuDraftRecord> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<MenuDraftRecord>, BusinessError, _>(
            TransactionOptions::default(),
            {
                let company_id = company_id.to_owned();
                move |connection| {
                    let company_id = company_id.clone();
                    Box::pin(async move {
                        let mut ports = PgSupplementaryMenu::new(connection);
                        ports.load_draft(MENU, &company_id).await
                    })
                }
            },
        )
        .await
        .unwrap()
}

async fn published_version(pool: &DatabasePool) -> Option<i64> {
    sqlx::query_scalar::<_, i64>(
        "SELECT version FROM supplementary_menu_published WHERE company_id=$1 AND menu_id=$2",
    )
    .bind(COMPANY)
    .bind(MENU)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

async fn assessment_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM supplementary_menu_assessments WHERE company_id=$1 AND menu_id=$2",
    )
    .bind(COMPANY)
    .bind(MENU)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    sqlx::test_block_on(async move {
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
            .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(
            matches!(admin_options.get_port(), 5432 | 49152),
            "only the shared or ERPX macOS development PostgreSQL port is authorized"
        );
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DATABASE.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_menugen_{token}");
        let lease = format!("erpx-rust-menu-generation-test:{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        test(pool.clone()).await;
        pool.close().await;
        let ownership = sqlx::query(
            "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
        )
        .bind(&name)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
        assert_eq!(ownership.get::<String, _>("lease"), lease);
        for attempt in 0..30 {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => break,
                Err(error)
                    if error.as_database_error().and_then(|e| e.code()).as_deref()
                        == Some("55006")
                        && attempt < 29 =>
                {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(error) => panic!(
                    "owned test database cleanup failed (SQLSTATE {:?})",
                    error.as_database_error().and_then(|e| e.code())
                ),
            }
        }
    });
}

#[test]
fn supplementary_menu_generation_draft_round_trip_with_provenance() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            assert!(load_draft(&pool, COMPANY).await.is_none());

            bootstrap(&pool).await;
            assert_eq!(published_version(&pool).await, Some(1));
            assert_eq!(assessment_count(&pool).await, 1);

            let first = record("Shift record draft", 2, MenuGenerationFunding::Byok);
            save_draft(&pool, first.clone()).await;
            let loaded = load_draft(&pool, COMPANY).await.unwrap();
            assert_eq!(loaded, first);
            assert_eq!(loaded.provenance.funding, MenuGenerationFunding::Byok);
            assert_eq!(loaded.provenance.feature, "menu-generation");
            assert_eq!(loaded.provenance.snapshot_id, "conn:conn-1:r3:s2");
            assert_eq!(loaded.provenance.provider, "api.example.com");
            assert_eq!(loaded.provenance.model, "byok-model");
            assert_eq!(loaded.provenance.source_version, 1);

            let row = sqlx::query(
                "SELECT draft_version,snapshot_id,funding,provider,model,feature \
                 FROM supplementary_menu_generation_drafts WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT 1",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(row.get::<i64, _>("draft_version"), 2);
            assert_eq!(row.get::<String, _>("snapshot_id"), "conn:conn-1:r3:s2");
            assert_eq!(row.get::<String, _>("funding"), "byok");
            assert_eq!(row.get::<String, _>("provider"), "api.example.com");
            assert_eq!(row.get::<String, _>("model"), "byok-model");
            assert_eq!(row.get::<String, _>("feature"), "menu-generation");

            let second = record("Shift record revised", 3, MenuGenerationFunding::Erpx);
            save_draft(&pool, second.clone()).await;
            let loaded = load_draft(&pool, COMPANY).await.unwrap();
            assert_eq!(loaded, second);
            assert_eq!(loaded.definition.version, 3);
            assert_eq!(loaded.provenance.funding, MenuGenerationFunding::Erpx);
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM supplementary_menu_generation_drafts WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(count, 2);
            assert!(load_draft(&pool, "company-two").await.is_none());
            assert_eq!(published_version(&pool).await, Some(1));
            assert_eq!(assessment_count(&pool).await, 1);
            let pending: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(pending, 0);
        })
    });
}

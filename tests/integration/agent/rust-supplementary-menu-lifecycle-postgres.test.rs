use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_agent_server::public::supplementary_menu::{
    MenuDefinitionState, MenuHumanDecision, MenuPublishOutcome, PgSupplementaryMenu,
    SupplementaryMenuError, SupplementaryMenuPorts,
};
use erpx_agent_server::public::supplementary_menu_http::{
    MenuPublishContext, MenuPublishHttpInput, SupplementaryMenuHttpBackend, publish_initial_http,
};
use erpx_platform_composition::agent_supplementary_menu::{
    SupplementaryMenuBackend, supplementary_menu_router,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

const MENU: &str = "menu-shift-record";
const COMPANY: &str = "company";
const SLUG: &str = "acme";
const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";

fn approved_fields() -> BTreeSet<String> {
    ["shift.note".to_owned()].into_iter().collect()
}

fn draft() -> Value {
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": "Shift record",
        "version": 1,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": [{
            "name": "note", "label": "Note", "kind": "text", "required": true,
            "extensionField": "shift.note"
        }]
    })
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

async fn seed_published(pool: &DatabasePool) {
    let context = MenuPublishContext {
        actor_id: Some("editor-1".to_owned()),
        company_id: COMPANY.to_owned(),
        has_publish_permission: true,
        money_write: false,
        visible_menu_ids: [MENU.to_owned()].into_iter().collect(),
        approved_extension_fields: approved_fields(),
    };
    let input = MenuPublishHttpInput {
        draft: draft(),
        decision: MenuHumanDecision::PublishApproved,
        version_in_use: 0,
    };
    let gate: Result<_, SupplementaryMenuError> = PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let context = context.clone();
                let input = input.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    publish_initial_http(&mut ports, &context, &input).await
                })
            },
        )
        .await;
    assert_eq!(gate.unwrap().outcome, MenuPublishOutcome::Allowed);
}

async fn reread_state(pool: &DatabasePool) -> Option<MenuDefinitionState> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<MenuDefinitionState>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    Ok(ports
                        .published(MENU, COMPANY)
                        .await?
                        .map(|definition| definition.state))
                })
            },
        )
        .await
        .unwrap()
}

async fn published_row_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM supplementary_menu_published WHERE company_id=$1 AND menu_id=$2",
    )
    .bind(COMPANY)
    .bind(MENU)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn lifecycle(
    router: &axum::Router,
    action: &str,
    key: &str,
    permitted: bool,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/holdings/{SLUG}/agent/supplementary-menus/{MENU}/{action}"
        ))
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("idempotency-key", key)
        .header("x-erpx-context-company", COMPANY)
        .header("x-erpx-context-user", "editor-1");
    if permitted {
        request = request.header("x-erpx-context-permissions", "agent.menu.publish");
    }
    let request = request.body(Body::empty()).unwrap();
    let response = tower::ServiceExt::oneshot(router.clone(), request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 32 * 1024).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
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
        assert!(matches!(admin_options.get_port(), 5432 | 49152));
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
        let name = format!("erpx_dev_rust_suppmenulife_{token}");
        let lease = format!("erpx-rust-supplementary-menu-lifecycle-test:{token}");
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
fn supplementary_menu_disable_and_uninstall_through_composition_router() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed_published(&pool).await;
            assert_eq!(reread_state(&pool).await, Some(MenuDefinitionState::Published));
            assert_eq!(published_row_count(&pool).await, 1);

            let backend = SupplementaryMenuBackend::new(
                [(SLUG.to_owned(), pool.clone())],
                BTreeMap::from([(
                    (SLUG.to_owned(), COMPANY.to_owned()),
                    approved_fields(),
                )]),
            );
            let backend: Arc<dyn SupplementaryMenuHttpBackend> = Arc::new(backend);
            let router = supplementary_menu_router(
                backend,
                vec![(HOST.to_owned(), SLUG.to_owned(), ORIGIN.to_owned())],
            )
            .unwrap();

            let (status, body) = lifecycle(&router, "disable", "lifecycle-disable-denied", false).await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(body["error"]["code"], "MENU_LIFECYCLE_NOT_PERMITTED");
            assert_eq!(reread_state(&pool).await, Some(MenuDefinitionState::Published));

            let (status, body) = lifecycle(&router, "disable", "lifecycle-disable-001", true).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body["data"]["definition"]["state"], "disabled");
            assert_eq!(reread_state(&pool).await, Some(MenuDefinitionState::Disabled));
            assert_eq!(published_row_count(&pool).await, 1);

            let (status, body) = lifecycle(&router, "disable", "lifecycle-disable-002", true).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body["data"]["definition"]["state"], "disabled");
            assert_eq!(reread_state(&pool).await, Some(MenuDefinitionState::Disabled));

            let (status, body) =
                lifecycle(&router, "uninstall", "lifecycle-uninstall-denied", false).await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(body["error"]["code"], "MENU_LIFECYCLE_NOT_PERMITTED");
            assert_eq!(published_row_count(&pool).await, 1);

            let (status, body) = lifecycle(&router, "uninstall", "lifecycle-uninstall-001", true).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body["data"]["removed"], true);
            assert_eq!(reread_state(&pool).await, None);
            assert_eq!(published_row_count(&pool).await, 0);

            let (status, body) = lifecycle(&router, "uninstall", "lifecycle-uninstall-002", true).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body["data"]["removed"], false);
            assert_eq!(published_row_count(&pool).await, 0);
        })
    });
}

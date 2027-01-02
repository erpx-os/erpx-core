use erpx_inventory_server::public::inventory_plan_execute::execute_plan;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PoolLimits, connect_pool, load_migrations,
    migrate_database,
};
use serde_json::json;
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::str::FromStr;
use std::time::Duration;

#[path = "plan_execute_postgres/core.rs"]
mod core;
#[path = "plan_execute_postgres/empty_modules.rs"]
mod empty_modules;
#[path = "plan_execute_postgres/fixture.rs"]
mod fixture;
#[path = "plan_execute_postgres/guard.rs"]
mod guard;
#[path = "plan_execute_postgres/transit.rs"]
mod transit;

fn url_password_nonempty(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest
        .split(|c| c == '/' || c == '?' || c == '#')
        .next()
        .unwrap_or_default();
    let Some((userinfo, _)) = authority.rsplit_once('@') else {
        return false;
    };
    userinfo
        .split_once(':')
        .is_some_and(|(_, password)| !password.is_empty())
}

fn approved_admin_options(url: &str) -> Option<(PgConnectOptions, bool)> {
    if !(url.starts_with("postgres://") || url.starts_with("postgresql://")) {
        return None;
    }
    if url.contains('?') || url.contains('#') {
        return None;
    }
    let options = PgConnectOptions::from_str(url).ok()?;
    let forwarded = match options.get_port() {
        5432 => false,
        49152 => true,
        _ => return None,
    };
    if options.get_host() != "127.0.0.1"
        || options.get_socket().is_some()
        || options.get_options().is_some()
        || !url_password_nonempty(url)
        || options.get_username() != "erpx_test_admin"
        || options.get_database() != Some("postgres")
    {
        return None;
    }
    Some((
        options.ssl_mode(sqlx::postgres::PgSslMode::Disable),
        forwarded,
    ))
}

fn identity_port_approved(port: &str) -> bool {
    port == "5432"
}

#[test]
fn approved_admin_options_accepts_exact_loopback_endpoints() {
    for port in [5432, 49152] {
        let url = format!("postgres://erpx_test_admin:fixture@127.0.0.1:{port}/postgres");
        let (_, forwarded) = approved_admin_options(&url).unwrap();
        assert_eq!(forwarded, port == 49152);
    }
    assert!(
        approved_admin_options("postgresql://erpx_test_admin:fixture@127.0.0.1:49152/postgres")
            .is_some()
    );
    assert!(
        approved_admin_options("postgres://erpx_test_admin:fixture@127.0.0.1/postgres").is_some()
    );
}

#[test]
fn approved_admin_options_rejects_malformed_and_permuted_urls() {
    for url in [
        "",
        "postgres://",
        "mysql://erpx_test_admin:fixture@127.0.0.1:5432/postgres",
        "host=127.0.0.1 port=5432 user=erpx_test_admin dbname=postgres password=fixture",
        "postgres://erpx_test_admin:fixture@127.0.0.1:49153/postgres",
        "postgres://erpx_test_admin:fixture@localhost:49152/postgres",
        "postgres://erpx_test_admin:fixture@[::1]:49152/postgres",
        "postgres://erpx_test_admin:fixture@127.0.0.2:49152/postgres",
        "postgres://erpx_test_admin:fixture@192.0.2.1:5432/postgres",
        "postgres://erpx_test_admin:fixture@127.0.0.1:5432/erpx_dev_control",
        "postgres://other:fixture@127.0.0.1:5432/postgres",
        "postgres://erpx_test_admin@127.0.0.1:5432/postgres",
        "postgres://erpx_test_admin:@127.0.0.1:5432/postgres",
        "postgres://erpx_test_admin:fixture@127.0.0.1:5432/postgres?host=127.0.0.1",
        "postgres://erpx_test_admin:fixture@127.0.0.1:49152/postgres?port=5433",
        "postgres://erpx_test_admin:fixture@127.0.0.1:49152/postgres?sslmode=require",
        "postgres://erpx_test_admin:fixture@127.0.0.1:49152/postgres?options=-c%20a%3Db",
        "postgres://erpx_test_admin:fixture@127.0.0.1:49152/postgres#fragment",
    ] {
        assert!(approved_admin_options(url).is_none(), "{url}");
    }
}

#[test]
fn identity_port_approved_rejects_wrong_server_port() {
    assert!(identity_port_approved("5432"));
    assert!(!identity_port_approved("49152"));
    assert!(!identity_port_approved("5433"));
    assert!(!identity_port_approved(""));
}

#[tokio::test]
async fn plan_executor_reads_guards_locks_and_writes_on_postgres() {
    let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
        eprintln!("skipping plan_execute_postgres: ERPX_TEST_ADMIN_URL absent");
        return;
    };
    if admin_url.trim().is_empty() {
        eprintln!("skipping plan_execute_postgres: ERPX_TEST_ADMIN_URL empty");
        return;
    }
    let (admin_options, forwarded) =
        approved_admin_options(&admin_url).expect("admin endpoint not approved");
    let mut admin =
        PgConnection::connect_with(&admin_options).await.expect("admin unavailable");
    if forwarded {
        let identity = sqlx::query(
            "SELECT current_user::text AS identity_user, current_database() AS identity_db, current_setting('port') AS identity_port",
        )
        .fetch_one(&mut admin)
        .await
        .expect("admin identity unavailable");
        assert_eq!(identity.get::<String, _>("identity_user"), "erpx_test_admin");
        assert_eq!(identity.get::<String, _>("identity_db"), "postgres");
        assert!(identity_port_approved(
            &identity.get::<String, _>("identity_port")
        ));
    }
    let token = uuid::Uuid::new_v4().simple().to_string();
    let name = format!("erpx_dev_rust_{token}");
    let lease = format!("erpx-rust-test:{token}");
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE \"{name}\" TEMPLATE template0"
    )))
    .execute(&mut admin)
    .await
    .unwrap();
    let cleanup_name = name.clone();
    let cleanup_options = admin_options.clone();
    let result = tokio::spawn(async move {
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
                max_connections: 4,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        run(&pool, &name).await;
        (admin, name, lease)
    })
    .await;
    let (mut admin, name, lease) = match result {
        Ok(values) => values,
        Err(error) => {
            let mut cleanup_admin = PgConnection::connect_with(&cleanup_options)
                .await
                .unwrap();
            let drop_result = sqlx::raw_sql(AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS \"{cleanup_name}\""
            )))
            .execute(&mut cleanup_admin)
            .await;
            drop(drop_result);
            std::panic::resume_unwind(error.into_panic());
        }
    };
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
                if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("55006")
                    && attempt < 29 =>
            {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            Err(error) => panic!("cleanup failed: {error}"),
        }
    }
}

async fn run(pool: &DatabasePool, _name: &str) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite).await.unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations).await.unwrap();
    fixture::seed_core(pool).await;
    let headers = HeaderMap::new();
    core::core(pool, &headers).await;
    transit::seed_guard(pool).await;
    transit::detail_and_source(pool, &headers).await;
    transit::seed_detail(pool).await;
    transit::nonempty_detail(pool).await;
    guard::guard(pool, &headers).await;
    let mut connection = pool.raw().acquire().await.unwrap();
    let direct = execute_plan(
        &mut *connection,
        "inventory_rd_count_status",
        &[json!("count-1"), json!("company-1")],
    )
    .await
    .expect("direct connection execution");
    assert_eq!(direct["rows"][0]["status"], "draft");
    empty_modules::empty_modules(pool, &headers).await;
}

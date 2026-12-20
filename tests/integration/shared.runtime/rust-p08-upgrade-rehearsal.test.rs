use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, MigrationTrack, PoolLimits, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_runtime_server::public::{validate_n_minus_1_migrations, validate_restore_migrations};
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

fn url(name: &str) -> String {
    let value = std::env::var(name).expect("required rehearsal database URL env");
    let db = value.rsplit('/').next().unwrap_or_default();
    assert!(
        db.starts_with("p08up175_"),
        "lane175 harness refuses non-lane database {db}"
    );
    value
}

fn full_root() -> PathBuf {
    std::env::var_os("P08_FULL_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres")
        })
}

async fn pool(value: &str) -> erpx_platform_runtime_server::public::postgres::DatabasePool {
    let config = DatabaseConfig::from_url(value).expect("invalid rehearsal database URL");
    connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(10),
        },
    )
    .await
    .expect("rehearsal database unavailable")
}

#[tokio::test]
async fn p08_nm1_migrate() {
    let control_url = url("P08_CONTROL_URL");
    let holding_url = url("P08_HOLDING_URL");
    let full = full_root();
    for (value, track) in [
        (&control_url, MigrationTrack::Control),
        (&holding_url, MigrationTrack::HoldingWrite),
    ] {
        let pool = pool(value).await;
        let current = load_migrations(&full, track).await.expect("full load");
        assert!(current.len() >= 2, "track inventory too small to rehearse");
        let previous: Vec<_> = current[..current.len() - 1].to_vec();
        assert!(
            previous
                .iter()
                .zip(current.iter())
                .all(|(p, c)| p.name() == c.name() && p.checksum() == c.checksum())
        );
        let run = migrate_database(&pool, track, &previous)
            .await
            .expect("N-1 migrate");
        println!(
            "P08_NM1 track={} previous={} current={} applied={} skipped={}",
            track.as_str(),
            previous.len(),
            current.len(),
            run.applied,
            run.skipped
        );
        let preflight = validate_n_minus_1_migrations(&pool, track, &current, &previous)
            .await
            .expect("N-1 validation");
        println!(
            "P08_NM1_VALIDATED track={} applied={} pending={} receipts={}",
            track.as_str(),
            preflight.applied,
            preflight.pending.len(),
            preflight.receipts
        );
        pool.close().await;
    }
}

#[tokio::test]
async fn p08_upgrade() {
    let control_url = url("P08_CONTROL_URL");
    let holding_url = url("P08_HOLDING_URL");
    let full = full_root();
    for (value, track) in [
        (&control_url, MigrationTrack::Control),
        (&holding_url, MigrationTrack::HoldingWrite),
    ] {
        let pool = pool(value).await;
        let current = load_migrations(&full, track).await.expect("full load");
        let run = migrate_database(&pool, track, &current)
            .await
            .expect("N upgrade migrate");
        println!(
            "P08_UPGRADE track={} files={} applied={} skipped={}",
            track.as_str(),
            current.len(),
            run.applied,
            run.skipped
        );
        let preflight = validate_restore_migrations(&pool, track, &current)
            .await
            .expect("post-upgrade restore validation");
        println!(
            "P08_UPGRADE_VALIDATED track={} applied={} pending={} receipts={}",
            track.as_str(),
            preflight.applied,
            preflight.pending.len(),
            preflight.receipts
        );
        pool.close().await;
    }
}

#[tokio::test]
async fn p08_validate_restore() {
    let control_url = url("P08_CONTROL_URL");
    let holding_url = url("P08_HOLDING_URL");
    let full = full_root();
    for (value, track) in [
        (&control_url, MigrationTrack::Control),
        (&holding_url, MigrationTrack::HoldingWrite),
    ] {
        let pool = pool(value).await;
        let current = load_migrations(&full, track).await.expect("full load");
        let preflight = validate_restore_migrations(&pool, track, &current)
            .await
            .expect("restore validation against N inventory");
        println!(
            "P08_RESTORE_VALIDATED track={} applied={} pending={} receipts={}",
            track.as_str(),
            preflight.applied,
            preflight.pending.len(),
            preflight.receipts
        );
        pool.close().await;
    }
}

#[tokio::test]
async fn p08_restore_preupgrade_rejected_by_n_validator() {
    let control_url = url("P08_CONTROL_URL");
    let holding_url = url("P08_HOLDING_URL");
    let full = full_root();
    for (value, track) in [
        (&control_url, MigrationTrack::Control),
        (&holding_url, MigrationTrack::HoldingWrite),
    ] {
        let pool = pool(value).await;
        let current = load_migrations(&full, track).await.expect("full load");
        let outcome = validate_restore_migrations(&pool, track, &current).await;
        println!(
            "P08_PREUPGRADE_REJECTED track={} outcome={:?}",
            track.as_str(),
            outcome.as_ref().map(|p| (p.applied, p.receipts))
        );
        assert!(
            outcome.is_err(),
            "N-1 restored state must not validate against N inventory"
        );
        pool.close().await;
    }
}

async fn pool_opts(options: PgConnectOptions) -> erpx_platform_runtime_server::public::postgres::DatabasePool {
    let config = DatabaseConfig::from_options(options).expect("invalid lane database options");
    connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(10),
        },
    )
    .await
    .expect("lane database unavailable")
}

async fn create_db(admin: &mut PgConnection, name: &str) {
    assert!(name.starts_with("p08upg_"), "refusing non-lane database {name}");
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE \"{name}\" TEMPLATE template0"
    )))
    .execute(&mut *admin)
    .await
    .expect("lane database create failed");
}

async fn drop_db(admin: &mut PgConnection, name: &str) {
    assert!(name.starts_with("p08upg_"), "refusing non-lane database {name}");
    for attempt in 0..30 {
        match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut *admin)
            .await
        {
            Ok(_) => return,
            Err(error)
                if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("55006")
                    && attempt < 29 =>
            {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(error) => panic!("lane database cleanup failed: {error}"),
        }
    }
}

#[tokio::test]
async fn p08_executable_upgrade_restore() {
    let Ok(admin_url) = std::env::var("P08_ADMIN_URL") else {
        eprintln!("skipping executable P08 upgrade: P08_ADMIN_URL absent");
        return;
    };
    let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid P08_ADMIN_URL");
    assert_eq!(
        admin_options.get_database(),
        Some("postgres"),
        "lane admin must target the postgres database"
    );
    let token = uuid::Uuid::new_v4().simple().to_string();
    let short = &token[..8];
    let full = full_root();
    let mut admin = PgConnection::connect_with(&admin_options)
        .await
        .expect("lane admin unavailable");
    for (track, suffix) in [
        (MigrationTrack::Control, "control"),
        (MigrationTrack::HoldingWrite, "holdingwrite"),
    ] {
        let primary_name = format!("p08upg_{short}_{suffix}");
        let restored_name = format!("p08upg_{short}_{suffix}r");
        create_db(&mut admin, &primary_name).await;
        create_db(&mut admin, &restored_name).await;
        let current = load_migrations(&full, track).await.expect("full load");
        assert!(current.len() >= 2, "track inventory too small to rehearse");
        let previous: Vec<_> = current[..current.len() - 1].to_vec();
        assert!(
            previous
                .iter()
                .zip(current.iter())
                .all(|(p, c)| p.name() == c.name() && p.checksum() == c.checksum())
        );
        let primary = pool_opts(admin_options.clone().database(&primary_name)).await;
        let first = migrate_database(&primary, track, &previous)
            .await
            .expect("N-1 migrate");
        assert_eq!((first.applied, first.skipped), (previous.len(), 0));
        let preflight = validate_n_minus_1_migrations(&primary, track, &current, &previous)
            .await
            .expect("N-1 validation");
        assert_eq!(preflight.applied, previous.len());
        assert!(preflight.pending.is_empty());
        assert_eq!(preflight.receipts, previous.len());
        println!(
            "P08_EXEC_NM1 track={} previous={} current={} applied={} skipped={}",
            track.as_str(),
            previous.len(),
            current.len(),
            first.applied,
            first.skipped
        );
        let rejected = validate_restore_migrations(&primary, track, &current)
            .await
            .expect_err("pre-upgrade state must not validate as restored N");
        assert_eq!(rejected.code, "MIGRATION_RESTORE_INCOMPLETE");
        println!(
            "P08_EXEC_REJECTED track={} code={}",
            track.as_str(),
            rejected.code
        );
        let second = migrate_database(&primary, track, &current)
            .await
            .expect("N upgrade migrate");
        assert_eq!((second.applied, second.skipped), (1, previous.len()));
        let restored = validate_restore_migrations(&primary, track, &current)
            .await
            .expect("post-upgrade restore validation");
        assert_eq!(restored.applied, current.len());
        assert!(restored.pending.is_empty());
        assert_eq!(restored.receipts, current.len());
        let third = migrate_database(&primary, track, &current)
            .await
            .expect("idempotent re-migrate");
        assert_eq!((third.applied, third.skipped), (0, current.len()));
        println!(
            "P08_EXEC_UPGRADE track={} delta_applied={} delta_skipped={} validated_applied={} receipts={}",
            track.as_str(),
            second.applied,
            second.skipped,
            restored.applied,
            restored.receipts
        );
        primary.close().await;
        let restored_pool = pool_opts(admin_options.clone().database(&restored_name)).await;
        let boot = migrate_database(&restored_pool, track, &current)
            .await
            .expect("restored boot migrate");
        assert_eq!((boot.applied, boot.skipped), (current.len(), 0));
        let boot_valid = validate_restore_migrations(&restored_pool, track, &current)
            .await
            .expect("restored boot validation");
        assert_eq!(boot_valid.applied, current.len());
        assert!(boot_valid.pending.is_empty());
        assert_eq!(boot_valid.receipts, current.len());
        let future = validate_restore_migrations(&restored_pool, track, &previous)
            .await
            .expect_err("N state must not validate against N-1 inventory");
        assert_eq!(future.code, "MIGRATION_UNKNOWN_FUTURE");
        println!(
            "P08_EXEC_RESTORED track={} applied={} skipped={} validated={} receipts={} future_code={}",
            track.as_str(),
            boot.applied,
            boot.skipped,
            boot_valid.applied,
            boot_valid.receipts,
            future.code
        );
        restored_pool.close().await;
        drop_db(&mut admin, &primary_name).await;
        drop_db(&mut admin, &restored_name).await;
        println!(
            "P08_EXEC_CLEANED track={} primary={} restored={}",
            track.as_str(),
            primary_name,
            restored_name
        );
    }
    println!("P08_EXEC_DONE tracks=2");
}

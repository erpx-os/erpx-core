use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, MigrationTrack, PoolLimits, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_runtime_server::public::{validate_n_minus_1_migrations, validate_restore_migrations};
use std::path::PathBuf;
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

fn subset_root() -> PathBuf {
    PathBuf::from(std::env::var("P08_SUBSET_ROOT").expect("P08_SUBSET_ROOT required"))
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
    let subset = subset_root();
    let full = full_root();
    for (value, track) in [
        (&control_url, MigrationTrack::Control),
        (&holding_url, MigrationTrack::HoldingWrite),
    ] {
        let pool = pool(value).await;
        let previous = load_migrations(&subset, track).await.expect("subset load");
        let current = load_migrations(&full, track).await.expect("full load");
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

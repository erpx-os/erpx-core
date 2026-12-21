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

fn lane_db_allowed(name: &str) -> bool {
    name.starts_with("p08upg_") || name.starts_with("erpx_test_r441_")
}

async fn create_db(admin: &mut PgConnection, name: &str) {
    assert!(lane_db_allowed(name), "refusing non-lane database {name}");
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE \"{name}\" TEMPLATE template0"
    )))
    .execute(&mut *admin)
    .await
    .expect("lane database create failed");
}

async fn drop_db(admin: &mut PgConnection, name: &str) {
    assert!(lane_db_allowed(name), "refusing non-lane database {name}");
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

fn pg_tool(name: &str) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("P08_PG_BIN_DIR") {
        let candidate = PathBuf::from(dir).join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&value[index + 1..index + 3], 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn url_password(url: &str) -> Option<String> {
    let after_scheme = url.split("://").nth(1)?;
    let authority = after_scheme.split('/').next()?;
    let userinfo = authority.split('@').next()?;
    let (_, encoded) = userinfo.split_once(':')?;
    Some(percent_decode(encoded))
}

fn pg_connection_args(options: &PgConnectOptions, database: &str) -> Vec<String> {
    let host = options
        .get_socket()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| options.get_host().to_owned());
    vec![
        format!("--host={host}"),
        format!("--port={}", options.get_port()),
        format!("--username={}", options.get_username()),
        format!("--dbname={database}"),
    ]
}

fn run_pg_tool(tool: &PathBuf, args: &[String], password: Option<&str>) -> std::process::Output {
    let mut command = std::process::Command::new(tool);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    if let Some(password) = password {
        command.env("PGPASSWORD", password);
    }
    command.output().expect("pg tool spawn failed")
}

async fn rehearsal_snapshot(
    pool: &erpx_platform_runtime_server::public::postgres::DatabasePool,
) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT count(*)||'|'||coalesce(sum(amount),0)::text||'|'||count(*) FILTER (WHERE status='posted')||'|'||md5(coalesce(string_agg(id::text||':'||cmd_id||':'||status||':'||amount::text, ',' ORDER BY id),'empty')) FROM rehearsal_records",
    )
    .fetch_one(pool.raw())
    .await
    .expect("rehearsal snapshot query")
}

#[tokio::test]
async fn p08_executable_restore_data_reconcile() {
    let Ok(admin_url) = std::env::var("P08_ADMIN_URL") else {
        eprintln!("skipping executable P08 restore data: P08_ADMIN_URL absent");
        return;
    };
    let Some(pg_dump) = pg_tool("pg_dump") else {
        eprintln!("skipping executable P08 restore data: pg_dump not found");
        return;
    };
    let Some(pg_restore) = pg_tool("pg_restore") else {
        eprintln!("skipping executable P08 restore data: pg_restore not found");
        return;
    };
    let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid P08_ADMIN_URL");
    assert_eq!(
        admin_options.get_database(),
        Some("postgres"),
        "lane admin must target the postgres database"
    );
    let password = url_password(&admin_url);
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
        let primary_name = format!("erpx_test_r441_{short}_{suffix}");
        let restored_name = format!("erpx_test_r441_{short}_{suffix}r");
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
        if track == MigrationTrack::Control {
            let first = migrate_database(&primary, track, &previous)
                .await
                .expect("N-1 migrate");
            assert_eq!((first.applied, first.skipped), (previous.len(), 0));
            let second = migrate_database(&primary, track, &current)
                .await
                .expect("N upgrade migrate");
            assert_eq!((second.applied, second.skipped), (1, previous.len()));
            let upgraded = validate_restore_migrations(&primary, track, &current)
                .await
                .expect("post-upgrade restore validation");
            assert_eq!(upgraded.applied, current.len());
            assert!(upgraded.pending.is_empty());
            assert_eq!(upgraded.receipts, current.len());
            let third = migrate_database(&primary, track, &current)
                .await
                .expect("idempotent re-migrate");
            assert_eq!((third.applied, third.skipped), (0, current.len()));
            println!(
                "P08_DATA_UPGRADED track={} previous={} current={} nm1_applied={} delta_applied={} validated_applied={} receipts={}",
                track.as_str(),
                previous.len(),
                current.len(),
                first.applied,
                second.applied,
                upgraded.applied,
                upgraded.receipts
            );
        } else {
            let halt_index = current
                .iter()
                .position(|file| file.name().starts_with("1124_"))
                .expect("1124 migration present in HoldingWrite inventory");
            let backfill_index = current
                .iter()
                .position(|file| file.name().starts_with("1126_"))
                .expect("1126 migration present in HoldingWrite inventory");
            assert!(halt_index < backfill_index && backfill_index < current.len());
            let pre_halt: Vec<_> = current[..halt_index].to_vec();
            assert!(
                pre_halt
                    .last()
                    .is_some_and(|file| file.name().starts_with("1123_")),
                "pre-1124 inventory must end at 1123"
            );
            let first = migrate_database(&primary, track, &pre_halt)
                .await
                .expect("pre-1124 migrate");
            assert_eq!((first.applied, first.skipped), (pre_halt.len(), 0));
            sqlx::raw_sql(
                "INSERT INTO installation_pairs(id,holding_id,company_id,initiator_company_id,peer_company_id,initiator_installation_id,peer_installation_id,peer_fingerprint,agreement_ref,grant_revision,state,initiator_person_id,initiator_user_id,proposed_at,effective_at,created_at,updated_at) VALUES ('p08r441-pair','p08r441-holding','p08r441-company','p08r441-company','p08r441-company','p08r441-inst-a','p08r441-inst-b',repeat('a',64),'p08r441-agreement',repeat('b',64),'proposed','p08r441-person-a','p08r441-user-a',1700000000000,1700000000000,1700000000000,1700000000000); INSERT INTO installation_pair_field_sharing(pair_id,app_id,module_id,record_type,field_id,sharing,purpose,approver_person_id,effective_at,grant_revision,version,created_at,updated_at,field_class,fresh_until) VALUES ('p08r441-pair','p08r441-app','','p08r441-record','p08r441-field-valid','shareable','p08r441-purpose','p08r441-approver',1700000000000,repeat('c',64),1,1700000000000,1700000000000,'normal',1700086400000); INSERT INTO installation_pair_field_sharing(pair_id,app_id,module_id,record_type,field_id,sharing,purpose,approver_person_id,effective_at,grant_revision,version,created_at,updated_at,field_class,fresh_until) VALUES ('p08r441-pair','p08r441-app','','p08r441-record','p08r441-field-stale','shareable','p08r441-purpose','p08r441-approver',1700000000000,repeat('c',64),1,1700000000000,1700000000000,'normal',NULL);",
            )
            .execute(primary.raw())
            .await
            .expect("HoldingWrite stale fixture seed");
            let halted = migrate_database(&primary, track, &current)
                .await
                .expect_err("stale field-sharing rows must halt at 1124");
            assert_eq!(halted.code, "POSTGRES_OPERATION_FAILED");
            assert_eq!(halted.sql_state(), Some("P0001"));
            let gated_receipts: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM erpx_migrations WHERE name LIKE '1124_%' OR name LIKE '1125_%' OR name LIKE '1126_%'",
            )
            .fetch_one(primary.raw())
            .await
            .expect("halt receipt probe");
            assert_eq!(gated_receipts, 0);
            let fresh_nullable: String = sqlx::query_scalar(
                "SELECT is_nullable::text FROM information_schema.columns WHERE table_name='installation_pair_field_sharing' AND column_name='fresh_until'",
            )
            .fetch_one(primary.raw())
            .await
            .expect("fresh_until nullability probe");
            assert_eq!(fresh_nullable, "YES");
            let stale_rows: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM installation_pair_field_sharing WHERE pair_id='p08r441-pair' AND fresh_until IS NULL",
            )
            .fetch_one(primary.raw())
            .await
            .expect("stale row probe");
            assert_eq!(stale_rows, 1);
            println!(
                "P08_DATA_HW_HALTED track={} code={} sql_state={} gated_receipts={} fresh_nullable={} stale_rows={}",
                track.as_str(),
                halted.code,
                halted.sql_state().unwrap_or("none"),
                gated_receipts,
                fresh_nullable,
                stale_rows
            );
            let cleaned = sqlx::query(
                "DELETE FROM installation_pair_field_sharing WHERE pair_id='p08r441-pair' AND field_id='p08r441-field-stale'",
            )
            .execute(primary.raw())
            .await
            .expect("stale fixture cleanup");
            assert_eq!(cleaned.rows_affected(), 1);
            let second = migrate_database(&primary, track, &current)
                .await
                .expect("HoldingWrite upgrade through 1126");
            assert_eq!(
                (second.applied, second.skipped),
                (current.len() - pre_halt.len(), pre_halt.len())
            );
            let through_receipts: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM erpx_migrations WHERE name LIKE '1124_%' OR name LIKE '1125_%' OR name LIKE '1126_%'",
            )
            .fetch_one(primary.raw())
            .await
            .expect("through-1126 receipt probe");
            assert_eq!(through_receipts, 3);
            let after_nullable: String = sqlx::query_scalar(
                "SELECT is_nullable::text FROM information_schema.columns WHERE table_name='installation_pair_field_sharing' AND column_name='fresh_until'",
            )
            .fetch_one(primary.raw())
            .await
            .expect("post-upgrade nullability probe");
            assert_eq!(after_nullable, "NO");
            let valid_fresh: i64 = sqlx::query_scalar(
                "SELECT fresh_until FROM installation_pair_field_sharing WHERE pair_id='p08r441-pair' AND field_id='p08r441-field-valid'",
            )
            .fetch_one(primary.raw())
            .await
            .expect("valid survivor probe");
            assert_eq!(valid_fresh, 1700086400000);
            let upgraded = validate_restore_migrations(&primary, track, &current)
                .await
                .expect("post-upgrade restore validation");
            assert_eq!(upgraded.applied, current.len());
            assert!(upgraded.pending.is_empty());
            assert_eq!(upgraded.receipts, current.len());
            let third = migrate_database(&primary, track, &current)
                .await
                .expect("idempotent re-migrate");
            assert_eq!((third.applied, third.skipped), (0, current.len()));
            println!(
                "P08_DATA_UPGRADED track={} previous={} current={} nm1_applied={} delta_applied={} validated_applied={} receipts={}",
                track.as_str(),
                pre_halt.len(),
                current.len(),
                first.applied,
                second.applied,
                upgraded.applied,
                upgraded.receipts
            );
            println!(
                "P08_DATA_HW_THROUGH_1126 track={} gated_receipts={} fresh_nullable={} valid_fresh_until={}",
                track.as_str(),
                through_receipts,
                after_nullable,
                valid_fresh
            );
        }
        sqlx::raw_sql(
            "CREATE TABLE rehearsal_records(id int PRIMARY KEY, cmd_id text NOT NULL UNIQUE, status text NOT NULL, amount numeric NOT NULL); INSERT INTO rehearsal_records VALUES (1,'cmd-p08r441-001','posted',100.00),(2,'cmd-p08r441-002','posted',250.50),(3,'cmd-p08r441-003','draft',75.25); INSERT INTO rehearsal_records VALUES (4,'cmd-p08r441-revoked','revoked-marker',999.99); DELETE FROM rehearsal_records WHERE cmd_id='cmd-p08r441-revoked';",
        )
        .execute(primary.raw())
        .await
        .expect("rehearsal fixture seed");
        let src_snapshot = rehearsal_snapshot(&primary).await;
        println!("P08_DATA_SNAPSHOT_SRC snapshot={src_snapshot}");
        let dump_file = tempfile::NamedTempFile::with_prefix(format!("p08r441_{short}_"))
            .expect("restore dump temp file");
        let mut dump_args = pg_connection_args(&admin_options, &primary_name);
        dump_args.push("--format=custom".to_owned());
        dump_args.push(format!("--file={}", dump_file.path().display()));
        let dump_output = run_pg_tool(&pg_dump, &dump_args, password.as_deref());
        assert!(
            dump_output.status.success(),
            "pg_dump failed status={} stderr={}",
            dump_output.status,
            String::from_utf8_lossy(&dump_output.stderr)
        );
        let dump_bytes = dump_file
            .path()
            .metadata()
            .expect("restore dump metadata")
            .len();
        assert!(dump_bytes > 0, "restore dump must not be empty");
        println!("P08_DATA_DUMP bytes={dump_bytes}");
        let mut restore_args = pg_connection_args(&admin_options, &restored_name);
        restore_args.push("--no-owner".to_owned());
        restore_args.push("--no-privileges".to_owned());
        restore_args.push("--exit-on-error".to_owned());
        restore_args.push(dump_file.path().display().to_string());
        let restore_output = run_pg_tool(&pg_restore, &restore_args, password.as_deref());
        assert!(
            restore_output.status.success(),
            "pg_restore failed status={} stderr={}",
            restore_output.status,
            String::from_utf8_lossy(&restore_output.stderr)
        );
        println!("P08_DATA_RESTORED_INTO database={restored_name}");
        let restored_pool = pool_opts(admin_options.clone().database(&restored_name)).await;
        let boot_valid = validate_restore_migrations(&restored_pool, track, &current)
            .await
            .expect("restored boot validation");
        assert_eq!(boot_valid.applied, current.len());
        assert!(boot_valid.pending.is_empty());
        assert_eq!(boot_valid.receipts, current.len());
        println!(
            "P08_DATA_RESTORED_BOOT track={} validated={} receipts={}",
            track.as_str(),
            boot_valid.applied,
            boot_valid.receipts
        );
        let dst_snapshot = rehearsal_snapshot(&restored_pool).await;
        println!("P08_DATA_SNAPSHOT_DST snapshot={dst_snapshot}");
        assert_eq!(src_snapshot, dst_snapshot);
        let revoked: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM rehearsal_records WHERE cmd_id LIKE '%revoked%'",
        )
        .fetch_one(restored_pool.raw())
        .await
        .expect("revoked probe query");
        assert_eq!(revoked, 0);
        println!("P08_DATA_RECONCILE verdict=MATCH revoked_rows={revoked}");
        if track == MigrationTrack::HoldingWrite {
            let restored_fresh: i64 = sqlx::query_scalar(
                "SELECT fresh_until FROM installation_pair_field_sharing WHERE pair_id='p08r441-pair' AND field_id='p08r441-field-valid'",
            )
            .fetch_one(restored_pool.raw())
            .await
            .expect("restored survivor probe");
            assert_eq!(restored_fresh, 1700086400000);
            println!("P08_DATA_HW_SURVIVOR_RESTORED fresh_until={restored_fresh}");
        }
        sqlx::query("UPDATE rehearsal_records SET amount = amount + 1 WHERE id = 1")
            .execute(restored_pool.raw())
            .await
            .expect("tamper rehearsal row");
        let tampered_snapshot = rehearsal_snapshot(&restored_pool).await;
        assert_ne!(src_snapshot, tampered_snapshot);
        println!("P08_DATA_TAMPER_DETECTED src={src_snapshot} tampered={tampered_snapshot}");
        primary.close().await;
        restored_pool.close().await;
        drop_db(&mut admin, &primary_name).await;
        drop_db(&mut admin, &restored_name).await;
        dump_file.close().expect("restore dump cleanup");
        println!("P08_DATA_CLEANED primary={primary_name} restored={restored_name}");
        println!(
            "P08_DATA_DONE track={} previous={} current={}",
            track.as_str(),
            previous.len(),
            current.len()
        );
    }
}

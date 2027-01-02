#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::str::FromStr;

const DST_ROLE: &str = "erpx_test_restore_dst";
const SRC_ROLE: &str = "erpx_test_restore_src";

#[derive(Clone, Debug, PartialEq)]
struct TombRow {
    pair_id: String,
    scope: String,
    app_id: String,
    module_id: String,
    record_type: String,
    field_id: String,
    grant_revision: String,
    field_version: i64,
    revoked_at: i64,
    approver_person_id: String,
    reason: String,
    retention: String,
    evidence_under_hold: bool,
}
type PairRow = (
    String,
    i64,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

fn pct_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            assert!(i + 2 < bytes.len(), "invalid percent-encoding in admin URL");
            let hi = (bytes[i + 1] as char)
                .to_digit(16)
                .expect("invalid percent-encoding in admin URL");
            let lo = (bytes[i + 2] as char)
                .to_digit(16)
                .expect("invalid percent-encoding in admin URL");
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).expect("admin URL password must be utf8")
}

fn admin_password(admin_url: &str) -> String {
    admin_url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('@').next())
        .and_then(|userinfo| userinfo.split_once(':'))
        .map(|(_, password)| pct_decode(password))
        .expect("admin URL must carry a password")
}

fn pct_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn endpoint(host: &str, port: u16, role: &str, password: &str, database: &str) -> String {
    format!(
        "postgresql://{role}:{}@{host}:{port}/{database}",
        pct_encode(password)
    )
}

fn server_bin() -> PathBuf {
    if let Ok(value) = std::env::var("ERPX_TEST_RESTORE_SERVER_BIN") {
        let path = PathBuf::from(value);
        assert!(
            path.is_absolute(),
            "ERPX_TEST_RESTORE_SERVER_BIN must be absolute"
        );
        assert!(
            path.is_file(),
            "ERPX_TEST_RESTORE_SERVER_BIN does not exist"
        );
        return path;
    }
    if let Some(candidate) = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.parent()
                .and_then(|deps| deps.parent())
                .map(|debug| debug.join("erpx-server"))
        })
        .filter(|candidate| candidate.is_file())
    {
        return candidate;
    }
    let candidate = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/debug/erpx-server");
    if candidate.is_file() {
        return candidate;
    }
    panic!(
        "erpx-server binary not found; build it first with: cargo build --locked -p erpx-platform-composition --bin erpx-server"
    )
}

fn closed_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let port = listener.local_addr().expect("ephemeral port").port();
    drop(listener);
    assert_ne!(port, 0);
    port
}

fn config_dir() -> PathBuf {
    let base = std::fs::canonicalize(std::env::temp_dir()).expect("canonical temp dir");
    let dir = base.join(format!(
        "erpx-restore-cli-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir(&dir).expect("create config dir");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    dir
}

fn write_config(
    dir: &Path,
    name: &str,
    restored_url: &str,
    authoritative_url: &str,
    restored_database: &str,
    authoritative_database: &str,
) -> PathBuf {
    let path = dir.join(name);
    let json = serde_json::json!({
        "mode": "restore-operator",
        "pairId": "pair-1",
        "holdingId": "holding-1",
        "companyId": "company-1",
        "connectedInstallationId": "install-a",
        "backupAt": 400,
        "restoredDatabaseUrl": restored_url,
        "authoritativeDatabaseUrl": authoritative_url,
        "restoredDatabase": restored_database,
        "authoritativeDatabase": authoritative_database,
        "restoredRole": DST_ROLE,
        "authoritativeRole": SRC_ROLE,
    })
    .to_string();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).expect("open config file");
    file.write_all(json.as_bytes()).expect("write config file");
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    path
}

fn run_cli(bin: &Path, mode: Option<&str>, config: &Path) -> std::process::Output {
    let mut command = Command::new(bin);
    command.arg("restore-revocations");
    if let Some(mode) = mode {
        command.arg(mode);
    }
    command.arg("--config").arg(config);
    command
        .output()
        .expect("run erpx-server restore-revocations")
}

fn stderr_text(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

fn stdout_json(output: &std::process::Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout must be one JSON receipt ({error}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

async fn migrate(pool: &DatabasePool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn current_database(pool: &DatabasePool) -> String {
    sqlx::query_scalar::<_, String>("SELECT current_database()")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn grant_connect(pool: &DatabasePool, database: &str, role: &str) {
    sqlx::raw_sql(AssertSqlSafe(format!(
        "GRANT CONNECT ON DATABASE \"{database}\" TO {role}; GRANT USAGE ON SCHEMA public TO {role}"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_pair(pool: &DatabasePool, state: &str, version: i64, terminal_at: Option<i64>) {
    sqlx::query(
        "INSERT INTO installation_pairs(id,holding_id,company_id,initiator_company_id,peer_company_id,initiator_installation_id,peer_installation_id,peer_fingerprint,agreement_ref,grant_revision,state,version,initiator_person_id,initiator_user_id,peer_approver_person_id,peer_approver_user_id,proposed_at,effective_at,expires_at,decided_at,terminal_at,created_at,updated_at) VALUES('pair-1','holding-1','company-1','company-1','company-1','install-a','install-b',$1,'agreement-1',$2,$3,$4,'person-initiator','user-initiator','person-peer','user-peer',100,200,9000000000000,210,$5,100,$6)",
    )
    .bind("b".repeat(64))
    .bind("a".repeat(64))
    .bind(state)
    .bind(version)
    .bind(terminal_at)
    .bind(terminal_at.unwrap_or(100))
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_tombstone(
    pool: &DatabasePool,
    scope: &str,
    app_id: &str,
    module_id: &str,
    record_type: &str,
    field_id: &str,
    field_version: i64,
    revoked_at: i64,
    reason: &str,
    evidence_under_hold: bool,
) {
    sqlx::query(
        "INSERT INTO installation_pair_field_revocations(pair_id,scope,app_id,module_id,record_type,field_id,grant_revision,field_version,revoked_at,approver_person_id,reason,retention,evidence_under_hold,created_at,updated_at) VALUES('pair-1',$1,$2,$3,$4,$5,$6,$7,$8,'person-peer',$9,'retain',$10,$8,$8)",
    )
    .bind(scope)
    .bind(app_id)
    .bind(module_id)
    .bind(record_type)
    .bind(field_id)
    .bind("a".repeat(64))
    .bind(field_version)
    .bind(revoked_at)
    .bind(reason)
    .bind(evidence_under_hold)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_field_tombstone(pool: &DatabasePool, field_id: &str, revoked_at: i64) {
    seed_tombstone(
        pool,
        "field",
        "pos",
        "pos",
        "room_charge",
        field_id,
        1,
        revoked_at,
        "field-revoked-test",
        true,
    )
    .await;
}

async fn tombstones(pool: &DatabasePool) -> Vec<TombRow> {
    let rows = sqlx::query(
        "SELECT pair_id,scope,app_id,module_id,record_type,field_id,grant_revision,field_version,revoked_at,approver_person_id,reason,retention,evidence_under_hold FROM installation_pair_field_revocations WHERE pair_id='pair-1' ORDER BY revoked_at,scope,app_id,module_id,record_type,field_id,field_version",
    )
    .fetch_all(pool.raw())
    .await
    .unwrap();
    rows.iter()
        .map(|row| TombRow {
            pair_id: row.try_get(0).unwrap(),
            scope: row.try_get(1).unwrap(),
            app_id: row.try_get(2).unwrap(),
            module_id: row.try_get(3).unwrap(),
            record_type: row.try_get(4).unwrap(),
            field_id: row.try_get(5).unwrap(),
            grant_revision: row.try_get(6).unwrap(),
            field_version: row.try_get(7).unwrap(),
            revoked_at: row.try_get(8).unwrap(),
            approver_person_id: row.try_get(9).unwrap(),
            reason: row.try_get(10).unwrap(),
            retention: row.try_get(11).unwrap(),
            evidence_under_hold: row.try_get(12).unwrap(),
        })
        .collect()
}

async fn pair_row(pool: &DatabasePool) -> PairRow {
    let row = sqlx::query(
        "SELECT state,version,peer_approver_person_id,peer_approver_user_id,effective_at,expires_at,decided_at,terminal_at FROM installation_pairs WHERE id='pair-1'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    (
        row.try_get(0).unwrap(),
        row.try_get(1).unwrap(),
        row.try_get(2).unwrap(),
        row.try_get(3).unwrap(),
        row.try_get(4).unwrap(),
        row.try_get(5).unwrap(),
        row.try_get(6).unwrap(),
        row.try_get(7).unwrap(),
    )
}

async fn dest_snapshot(pool: &DatabasePool) -> String {
    format!("{:?}|{:?}", pair_row(pool).await, tombstones(pool).await)
}

async fn present_table_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM (SELECT to_regclass('public.installation_pairs') AS t UNION ALL SELECT to_regclass('public.installation_pair_field_sharing') UNION ALL SELECT to_regclass('public.installation_pair_field_revocations') UNION ALL SELECT to_regclass('public.installation_pair_detach_successor_proofs')) probes WHERE t IS NOT NULL",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn provision_restore_roles(superuser_url: &str, password: &str) {
    let options =
        PgConnectOptions::from_str(superuser_url).expect("invalid ERPX_TEST_SUPERUSER_URL");
    let mut connection = PgConnection::connect_with(&options)
        .await
        .expect("ERPX_TEST_SUPERUSER_URL unavailable");
    let escaped = password.replace('\'', "''");
    for role in [DST_ROLE, SRC_ROLE] {
        let created = sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE ROLE {role} LOGIN PASSWORD '{escaped}'"
        )))
        .execute(&mut connection)
        .await;
        match created {
            Ok(_) => {}
            Err(error)
                if error
                    .as_database_error()
                    .and_then(|database| database.code())
                    .is_some_and(|code| code == "42710") => {}
            Err(error) => panic!("provision restore role {role}: {error}"),
        }
        sqlx::raw_sql(AssertSqlSafe(format!(
            "ALTER ROLE {role} WITH LOGIN PASSWORD '{escaped}'"
        )))
        .execute(&mut connection)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn restore_revocations_cli_two_database_drill() {
    fixture::with_database_pair(2, |authoritative, restored, _restorer| async move {
        let bin = server_bin();
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL").expect("ERPX_TEST_ADMIN_URL required");
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid admin URL");
        let host = admin_options.get_host().to_owned();
        let port = admin_options.get_port();
        let password = admin_password(&admin_url);
        let authoritative_db = current_database(&authoritative).await;
        let restored_db = current_database(&restored).await;
        assert_ne!(authoritative_db, restored_db);
        let expected_roles = vec![DST_ROLE.to_owned(), SRC_ROLE.to_owned()];
        let load_roles = |pool: DatabasePool| async move {
            sqlx::query_scalar::<_, String>(
                "SELECT rolname FROM pg_roles WHERE rolname=$1 OR rolname=$2 ORDER BY rolname",
            )
            .bind(DST_ROLE)
            .bind(SRC_ROLE)
            .fetch_all(pool.raw())
            .await
            .unwrap()
        };
        let mut roles = load_roles(authoritative.clone()).await;
        if roles != expected_roles
            && let Ok(superuser_url) = std::env::var("ERPX_TEST_SUPERUSER_URL")
        {
            provision_restore_roles(&superuser_url, &password).await;
            roles = load_roles(authoritative.clone()).await;
        }
        assert_eq!(
            roles,
            expected_roles,
            "provision {DST_ROLE} and {SRC_ROLE} as LOGIN roles via the cluster superuser with the canonical ERPX_TEST_ADMIN_URL password before running this drill"
        );
        grant_connect(&authoritative, &authoritative_db, SRC_ROLE).await;
        grant_connect(&restored, &restored_db, DST_ROLE).await;
        let dir = config_dir();
        let restored_url = endpoint(&host, port, DST_ROLE, &password, &restored_db);
        let authoritative_url = endpoint(&host, port, SRC_ROLE, &password, &authoritative_db);

        let schema_config = write_config(&dir, "schema.json", &restored_url, &authoritative_url, &restored_db, &authoritative_db);
        let schema_out = run_cli(&bin, Some("--apply"), &schema_config);
        assert!(!schema_out.status.success(), "schema leg must fail: {}", stderr_text(&schema_out));
        assert_eq!(stderr_text(&schema_out), "RESTORE_REVOCATIONS_SCHEMA_UNAVAILABLE");
        assert_eq!(String::from_utf8_lossy(&schema_out.stdout).trim(), "");
        assert_eq!(present_table_count(&restored).await, 0);
        assert_eq!(present_table_count(&authoritative).await, 0);

        migrate(&authoritative).await;
        migrate(&restored).await;
        seed_pair(&authoritative, "revoked", 2, Some(500)).await;
        seed_tombstone(&authoritative, "field", "pos", "pos", "room_charge", "room_charge.note", 1, 300, "pre-backup-revoked", false).await;
        seed_field_tombstone(&authoritative, "room_charge.amount", 450).await;
        seed_tombstone(&authoritative, "pair", "", "", "", "", 0, 500, "pair-revoked-test", false).await;
        seed_pair(&restored, "active", 1, None).await;
        seed_field_tombstone(&restored, "room_charge.amount", 450).await;
        sqlx::raw_sql(AssertSqlSafe(format!(
            "GRANT SELECT,INSERT,UPDATE ON installation_pairs,installation_pair_field_sharing,installation_pair_field_revocations,installation_pair_detach_successor_proofs TO {DST_ROLE}"
        )))
        .execute(restored.raw())
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "GRANT SELECT,UPDATE ON work_cache_revision_baselines TO {DST_ROLE}"
        )))
        .execute(restored.raw())
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "GRANT SELECT,UPDATE ON installation_pairs TO {SRC_ROLE}; GRANT SELECT ON installation_pair_field_revocations TO {SRC_ROLE}"
        )))
        .execute(authoritative.raw())
        .await
        .unwrap();

        let source_rows = tombstones(&authoritative).await;
        assert_eq!(source_rows.len(), 3);
        let expected_rows: Vec<TombRow> = source_rows.iter().filter(|row| row.revoked_at > 400).cloned().collect();
        assert_eq!(expected_rows.len(), 2);
        let config = write_config(&dir, "config.json", &restored_url, &authoritative_url, &restored_db, &authoritative_db);
        let before = dest_snapshot(&restored).await;

        let verify_out = run_cli(&bin, None, &config);
        assert!(!verify_out.status.success(), "default verify must refuse pending restore");
        assert_eq!(stderr_text(&verify_out), "RESTORE_BARRIER_PENDING");
        assert_eq!(String::from_utf8_lossy(&verify_out.stdout).trim(), "");
        assert_eq!(dest_snapshot(&restored).await, before);

        let apply_out = run_cli(&bin, Some("--apply"), &config);
        assert!(apply_out.status.success(), "apply must succeed: {}", stderr_text(&apply_out));
        let receipt = stdout_json(&apply_out);
        assert_eq!(receipt["mode"], "apply");
        assert_eq!(receipt["committed"], true);
        assert_eq!(receipt["pairId"], "pair-1");
        assert_eq!(receipt["backupAt"], 400);
        assert_eq!(receipt["pendingCount"], 2);
        assert_eq!(receipt["appliedCount"], 1);
        assert_eq!(receipt["alreadyPresentCount"], 1);
        assert_eq!(receipt["pairReconciled"], true);
        assert!(receipt["sourceHighWaterAt"].as_i64().is_some_and(|value| value >= 500), "high water must cover the pair tombstone: {receipt}");
        assert_eq!(
            pair_row(&restored).await,
            (
                "revoked".to_owned(),
                2,
                Some("person-peer".to_owned()),
                Some("user-peer".to_owned()),
                Some(200),
                Some(9000000000000),
                Some(210),
                Some(500),
            )
        );
        assert_eq!(tombstones(&restored).await, expected_rows);
        let applied_snapshot = dest_snapshot(&restored).await;
        assert_ne!(applied_snapshot, before);

        let verify_after = run_cli(&bin, Some("--verify"), &config);
        assert!(verify_after.status.success(), "verify after apply must succeed: {}", stderr_text(&verify_after));
        let verify_receipt = stdout_json(&verify_after);
        assert_eq!(verify_receipt["mode"], "verify");
        assert_eq!(verify_receipt["committed"], false);
        assert_eq!(verify_receipt["pendingCount"], 2);
        assert_eq!(verify_receipt["appliedCount"], 0);
        assert_eq!(verify_receipt["alreadyPresentCount"], 2);
        assert_eq!(verify_receipt["pairReconciled"], false);
        assert_eq!(dest_snapshot(&restored).await, applied_snapshot);

        let again_out = run_cli(&bin, Some("--apply"), &config);
        assert!(again_out.status.success(), "idempotent apply must succeed: {}", stderr_text(&again_out));
        let again_receipt = stdout_json(&again_out);
        assert_eq!(again_receipt["mode"], "apply");
        assert_eq!(again_receipt["committed"], true);
        assert_eq!(again_receipt["pendingCount"], 2);
        assert_eq!(again_receipt["appliedCount"], 0);
        assert_eq!(again_receipt["alreadyPresentCount"], 2);
        assert_eq!(again_receipt["pairReconciled"], false);
        assert_eq!(tombstones(&restored).await, expected_rows);
        assert_eq!(dest_snapshot(&restored).await, applied_snapshot);

        let bad_authoritative = endpoint(&host, closed_port(), SRC_ROLE, &password, &authoritative_db);
        let unreachable_src = write_config(&dir, "unreachable-src.json", &restored_url, &bad_authoritative, &restored_db, &authoritative_db);
        let unreachable_out = run_cli(&bin, Some("--apply"), &unreachable_src);
        assert!(!unreachable_out.status.success(), "unreachable authoritative leg must fail");
        assert_eq!(stderr_text(&unreachable_out), "RESTORE_REVOCATIONS_DATABASE_UNAVAILABLE");
        assert_eq!(dest_snapshot(&restored).await, applied_snapshot);

        let bad_restored = endpoint(&host, closed_port(), DST_ROLE, &password, &restored_db);
        let unreachable_dst = write_config(&dir, "unreachable-dst.json", &bad_restored, &authoritative_url, &restored_db, &authoritative_db);
        let unreachable_dst_out = run_cli(&bin, Some("--apply"), &unreachable_dst);
        assert!(!unreachable_dst_out.status.success(), "unreachable restored leg must fail");
        assert_eq!(stderr_text(&unreachable_dst_out), "RESTORE_REVOCATIONS_DATABASE_UNAVAILABLE");
        assert_eq!(dest_snapshot(&restored).await, applied_snapshot);

        std::fs::remove_dir_all(&dir).expect("remove config dir");
    })
    .await;
}

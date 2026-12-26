use erpx_identity_access_server::public::field_sharing::{
    FieldSharingAuthoritativeSource, FieldSharingError, InstallationId, PgFieldSharing,
    RestoreBarrierReceipt, RestoreBarrierRequest, reapply_pending_revocations_after_restore,
    require_restored_state_current,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, PgTransactionError, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId};
use serde::Deserialize;
use sqlx::{Connection, PgConnection, Row};
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Verify,
    Apply,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    mode: String,
    pair_id: String,
    holding_id: String,
    company_id: String,
    connected_installation_id: String,
    backup_at: i64,
    restored_database_url: String,
    authoritative_database_url: String,
    restored_database: String,
    authoritative_database: String,
    restored_role: String,
    authoritative_role: String,
}

struct Configuration {
    request: RestoreBarrierRequest,
    connected: InstallationId,
    restored_url: String,
    authoritative_url: String,
    restored_database: String,
    authoritative_database: String,
    restored_role: String,
    authoritative_role: String,
}

const USAGE: &str = "RESTORE_REVOCATIONS_USAGE_REQUIRED";
const INVALID: &str = "RESTORE_REVOCATIONS_CONFIGURATION_INVALID";
const UNAVAILABLE: &str = "RESTORE_REVOCATIONS_DATABASE_UNAVAILABLE";
const IDENTITY: &str = "RESTORE_REVOCATIONS_DATABASE_IDENTITY_MISMATCH";
const SCHEMA: &str = "RESTORE_REVOCATIONS_SCHEMA_UNAVAILABLE";
const PERSISTENCE: &str = "RESTORE_REVOCATIONS_PERSISTENCE_FAILED";

fn parse_args(arguments: &[String]) -> Result<(Mode, PathBuf), &'static str> {
    if arguments
        .first()
        .is_none_or(|value| value != "restore-revocations")
    {
        return Err(USAGE);
    }
    let mut mode: Option<Mode> = None;
    let mut path: Option<PathBuf> = None;
    let mut index = 1;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "--verify" if mode.is_none() => mode = Some(Mode::Verify),
            "--apply" if mode.is_none() => mode = Some(Mode::Apply),
            "--config" if path.is_none() => {
                let value = arguments.get(index + 1).ok_or(USAGE)?;
                if value.is_empty() || value.starts_with("--") {
                    return Err(USAGE);
                }
                path = Some(PathBuf::from(value));
                index += 1;
            }
            _ => return Err(USAGE),
        }
        index += 1;
    }
    Ok((mode.unwrap_or(Mode::Verify), path.ok_or(USAGE)?))
}

fn valid_database(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn valid_role(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn loopback_host(host: &str) -> bool {
    let host = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

fn valid_url(url: &str, database: &str, role: &str) -> bool {
    let Ok(endpoint) = url::Url::parse(url) else {
        return false;
    };
    let Some(host) = endpoint.host_str().filter(|value| !value.is_empty()) else {
        return false;
    };
    if !matches!(endpoint.scheme(), "postgres" | "postgresql")
        || endpoint.username() != role
        || endpoint.password().is_none_or(str::is_empty)
        || !endpoint.port().is_some_and(|port| port != 0)
        || endpoint.fragment().is_some()
        || endpoint.path() != format!("/{database}")
    {
        return false;
    }
    let mut sslmode: Option<String> = None;
    for (key, value) in endpoint.query_pairs() {
        if key != "sslmode" || sslmode.is_some() {
            return false;
        }
        sslmode = Some(value.into_owned());
    }
    if loopback_host(host) {
        matches!(
            sslmode.as_deref(),
            None | Some("disable" | "allow" | "prefer" | "require" | "verify-ca" | "verify-full")
        )
    } else {
        sslmode.as_deref() == Some("verify-full")
    }
}

fn has_symlink_component(path: &Path) -> bool {
    use std::path::Component;
    let mut current = PathBuf::new();
    for component in path.components() {
        match component {
            Component::RootDir => current.push("/"),
            Component::CurDir => {}
            Component::Normal(part) => {
                current.push(part);
                match current.symlink_metadata() {
                    Ok(metadata) if !metadata.file_type().is_symlink() => {}
                    _ => return true,
                }
            }
            Component::ParentDir | Component::Prefix(_) => return true,
        }
    }
    false
}

impl Configuration {
    fn parse(json: &str) -> Result<Self, &'static str> {
        if json.len() > 32 * 1024 {
            return Err(INVALID);
        }
        let document: Document = serde_json::from_str(json).map_err(|_| INVALID)?;
        if document.mode != "restore-operator"
            || document.backup_at <= 0
            || document.restored_database_url == document.authoritative_database_url
            || !valid_database(&document.restored_database)
            || !valid_database(&document.authoritative_database)
            || document.restored_database == document.authoritative_database
            || !valid_role(&document.restored_role)
            || !valid_role(&document.authoritative_role)
            || document.restored_role == document.authoritative_role
            || !valid_url(
                &document.restored_database_url,
                &document.restored_database,
                &document.restored_role,
            )
            || !valid_url(
                &document.authoritative_database_url,
                &document.authoritative_database,
                &document.authoritative_role,
            )
        {
            return Err(INVALID);
        }
        Ok(Self {
            request: RestoreBarrierRequest {
                pair_id: RecordId::new(document.pair_id).map_err(|_| INVALID)?,
                holding_id: HoldingId::new(document.holding_id).map_err(|_| INVALID)?,
                company_id: CompanyId::new(document.company_id).map_err(|_| INVALID)?,
                backup_at: document.backup_at,
            },
            connected: InstallationId::new(document.connected_installation_id)
                .map_err(|_| INVALID)?,
            restored_url: document.restored_database_url,
            authoritative_url: document.authoritative_database_url,
            restored_database: document.restored_database,
            authoritative_database: document.authoritative_database,
            restored_role: document.restored_role,
            authoritative_role: document.authoritative_role,
        })
    }

    fn load(path: &Path) -> Result<Self, &'static str> {
        if !path.is_absolute() {
            return Err("RESTORE_REVOCATIONS_ABSOLUTE_CONFIGURATION_REQUIRED");
        }
        if has_symlink_component(path) {
            return Err(INVALID);
        }
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits());
        }
        let file = options.open(path).map_err(|_| INVALID)?;
        let metadata = file.metadata().map_err(|_| INVALID)?;
        if !metadata.is_file() || metadata.len() > 32 * 1024 {
            return Err(INVALID);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err(INVALID);
            }
            let linked = std::fs::symlink_metadata(path).map_err(|_| INVALID)?;
            if linked.dev() != metadata.dev() || linked.ino() != metadata.ino() {
                return Err(INVALID);
            }
        }
        let mut json = String::new();
        file.take(32 * 1024 + 1)
            .read_to_string(&mut json)
            .map_err(|_| INVALID)?;
        Self::parse(&json)
    }
}

fn now_ms() -> Result<i64, &'static str> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "RESTORE_REVOCATIONS_CLOCK_INVALID")?
        .as_millis();
    i64::try_from(millis).map_err(|_| "RESTORE_REVOCATIONS_CLOCK_INVALID")
}

async fn identity(
    connection: &mut PgConnection,
    expected_database: &str,
    expected_role: &str,
) -> Result<(String, String, i64), String> {
    let row = sqlx::query(
        "SELECT current_database() AS database_name,\
         current_user::text AS role_name,\
         (SELECT oid::text FROM pg_database WHERE datname=current_database()) AS database_oid,\
         floor(extract(epoch from pg_postmaster_start_time())*1000)::bigint AS postmaster_ms,\
         pg_is_in_recovery() AS in_recovery",
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| UNAVAILABLE.to_owned())?;
    let name: String = row
        .try_get("database_name")
        .map_err(|_| IDENTITY.to_owned())?;
    let oid: String = row
        .try_get("database_oid")
        .map_err(|_| IDENTITY.to_owned())?;
    let postmaster: i64 = row
        .try_get("postmaster_ms")
        .map_err(|_| IDENTITY.to_owned())?;
    let recovery: bool = row
        .try_get("in_recovery")
        .map_err(|_| IDENTITY.to_owned())?;
    let role: String = row.try_get("role_name").map_err(|_| IDENTITY.to_owned())?;
    if name != expected_database || role != expected_role {
        return Err(IDENTITY.to_owned());
    }
    if recovery {
        return Err("RESTORE_REVOCATIONS_DATABASE_NOT_PRIMARY".to_owned());
    }
    Ok((name, oid, postmaster))
}

async fn schema(connection: &mut PgConnection, tables: &[&str]) -> Result<(), String> {
    let names: Vec<String> = tables
        .iter()
        .map(|table| format!("public.{table}"))
        .collect();
    let present: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM unnest($1::text[]) AS probe(name) WHERE to_regclass(probe.name) IS NULL)",
    )
    .bind(&names)
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| SCHEMA.to_owned())?;
    if present {
        Ok(())
    } else {
        Err(SCHEMA.to_owned())
    }
}

fn restore_error(error: FieldSharingError) -> String {
    match error {
        PgTransactionError::Business(error) => error.code.to_owned(),
        PgTransactionError::Persistence(_) => PERSISTENCE.to_owned(),
    }
}

fn receipt(mode: Mode, committed: bool, receipt: &RestoreBarrierReceipt) -> serde_json::Value {
    serde_json::json!({
        "mode": if mode == Mode::Apply { "apply" } else { "verify" },
        "committed": committed,
        "pairId": receipt.pair_id.as_str(),
        "backupAt": receipt.backup_at,
        "sourceHighWaterAt": receipt.source_high_water_at,
        "pendingCount": receipt.pending_count,
        "appliedCount": receipt.applied_count,
        "alreadyPresentCount": receipt.already_present_count,
        "pairReconciled": receipt.pair_reconciled,
    })
}

async fn execute(
    config: &Configuration,
    mode: Mode,
    restored_pool: &erpx_platform_runtime_server::public::postgres::DatabasePool,
    authoritative_pool: &erpx_platform_runtime_server::public::postgres::DatabasePool,
) -> Result<serde_json::Value, String> {
    let mut restored_connection = restored_pool
        .raw()
        .acquire()
        .await
        .map_err(|_| UNAVAILABLE.to_owned())?;
    let mut source_connection = authoritative_pool
        .raw()
        .acquire()
        .await
        .map_err(|_| UNAVAILABLE.to_owned())?;
    let restored_identity = identity(
        &mut *restored_connection,
        &config.restored_database,
        &config.restored_role,
    )
    .await?;
    let source_identity = identity(
        &mut *source_connection,
        &config.authoritative_database,
        &config.authoritative_role,
    )
    .await?;
    if restored_identity == source_identity {
        return Err(IDENTITY.to_owned());
    }
    schema(
        &mut *restored_connection,
        &[
            "installation_pairs",
            "installation_pair_field_sharing",
            "installation_pair_field_revocations",
            "installation_pair_detach_successor_proofs",
        ],
    )
    .await?;
    schema(
        &mut *source_connection,
        &["installation_pairs", "installation_pair_field_revocations"],
    )
    .await?;
    let now = now_ms().map_err(str::to_owned)?;
    let begin = match mode {
        Mode::Verify => "BEGIN ISOLATION LEVEL SERIALIZABLE READ ONLY",
        Mode::Apply => "BEGIN ISOLATION LEVEL SERIALIZABLE",
    };
    let mut transaction = (&mut *restored_connection)
        .begin_with(begin)
        .await
        .map_err(|_| PERSISTENCE.to_owned())?;
    let source = FieldSharingAuthoritativeSource::new(
        &mut *source_connection,
        config.request.pair_id.clone(),
        config.request.holding_id.clone(),
        config.request.company_id.clone(),
        config.connected.clone(),
    );
    let mut repository = PgFieldSharing::with_authoritative_source(&mut transaction, source);
    let result = match mode {
        Mode::Verify => require_restored_state_current(&mut repository, &config.request, now).await,
        Mode::Apply => {
            reapply_pending_revocations_after_restore(&mut repository, &config.request, now).await
        }
    };
    drop(repository);
    match mode {
        Mode::Verify => {
            transaction
                .rollback()
                .await
                .map_err(|_| PERSISTENCE.to_owned())?;
            let value = result.map_err(restore_error)?;
            Ok(receipt(Mode::Verify, false, &value))
        }
        Mode::Apply => match result {
            Ok(value) => {
                transaction
                    .commit()
                    .await
                    .map_err(|_| PERSISTENCE.to_owned())?;
                Ok(receipt(Mode::Apply, true, &value))
            }
            Err(error) => {
                transaction
                    .rollback()
                    .await
                    .map_err(|_| PERSISTENCE.to_owned())?;
                Err(restore_error(error))
            }
        },
    }
}

pub async fn run(arguments: &[String]) -> Result<(), String> {
    let (mode, path) = parse_args(arguments).map_err(|_| crate::cli_usage())?;
    let config = Configuration::load(&path).map_err(str::to_owned)?;
    let limits = PoolLimits {
        max_connections: 1,
        acquire_timeout: Duration::from_secs(5),
    };
    let restored_config =
        DatabaseConfig::from_url(&config.restored_url).map_err(|_| INVALID.to_owned())?;
    let restored_pool = connect_pool(&restored_config, limits)
        .await
        .map_err(|_| UNAVAILABLE.to_owned())?;
    let authoritative_config =
        DatabaseConfig::from_url(&config.authoritative_url).map_err(|_| INVALID.to_owned())?;
    let authoritative_pool = match connect_pool(&authoritative_config, limits).await {
        Ok(pool) => pool,
        Err(_) => {
            restored_pool.close().await;
            return Err(UNAVAILABLE.to_owned());
        }
    };
    let outcome = execute(&config, mode, &restored_pool, &authoritative_pool).await;
    authoritative_pool.close().await;
    restored_pool.close().await;
    let outcome = outcome?;
    println!("{outcome}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().copied().map(str::to_owned).collect()
    }

    fn document(mode: &str, backup_at: i64) -> String {
        format!(
            "{{\"mode\":\"{mode}\",\"pairId\":\"pair-1\",\"holdingId\":\"holding-1\",\"companyId\":\"company-1\",\"connectedInstallationId\":\"install-1\",\"backupAt\":{backup_at},\"restoredDatabaseUrl\":\"postgresql://restored_app:secret@127.0.0.1:5432/restored_db\",\"authoritativeDatabaseUrl\":\"postgresql://source_read:secret@127.0.0.1:5432/authoritative_db\",\"restoredDatabase\":\"restored_db\",\"authoritativeDatabase\":\"authoritative_db\",\"restoredRole\":\"restored_app\",\"authoritativeRole\":\"source_read\"}}"
        )
    }

    #[test]
    fn rejects_remote_endpoints_without_verified_tls() {
        let remote = document("restore-operator", 1000).replace(
            "source_read:secret@127.0.0.1:5432/authoritative_db",
            "source_read:secret@db.example.com:5432/authoritative_db",
        );
        assert_eq!(
            Configuration::parse(&remote).map(|_| ()).err(),
            Some(INVALID)
        );
        let unverified = remote.replace(
            "@db.example.com:5432/authoritative_db",
            "@db.example.com:5432/authoritative_db?sslmode=require",
        );
        assert_eq!(
            Configuration::parse(&unverified).map(|_| ()).err(),
            Some(INVALID)
        );
        let verified = remote.replace(
            "@db.example.com:5432/authoritative_db",
            "@db.example.com:5432/authoritative_db?sslmode=verify-full",
        );
        assert!(Configuration::parse(&verified).is_ok());
        let extra = verified.replace("?sslmode=verify-full", "?sslmode=verify-full&x=1");
        assert_eq!(
            Configuration::parse(&extra).map(|_| ()).err(),
            Some(INVALID)
        );
    }

    #[test]
    fn rejects_role_mismatch_and_missing_port() {
        let wrong_role = document("restore-operator", 1000).replace(
            r#""restoredRole":"restored_app""#,
            r#""restoredRole":"other_app""#,
        );
        assert_eq!(
            Configuration::parse(&wrong_role).map(|_| ()).err(),
            Some(INVALID)
        );
        let same_role = document("restore-operator", 1000).replace(
            r#""authoritativeRole":"source_read""#,
            r#""authoritativeRole":"restored_app""#,
        );
        assert_eq!(
            Configuration::parse(&same_role).map(|_| ()).err(),
            Some(INVALID)
        );
        let no_port = document("restore-operator", 1000).replace(
            "restored_app:secret@127.0.0.1:5432/restored_db",
            "restored_app:secret@127.0.0.1/restored_db",
        );
        assert_eq!(
            Configuration::parse(&no_port).map(|_| ()).err(),
            Some(INVALID)
        );
        let loopback_prefer = document("restore-operator", 1000).replace(
            "127.0.0.1:5432/restored_db",
            "127.0.0.1:5432/restored_db?sslmode=prefer",
        );
        assert!(Configuration::parse(&loopback_prefer).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_configuration_paths() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let base = std::env::temp_dir().join(format!(
            "erpx-restore-revocations-{}-{stamp}",
            std::process::id()
        ));
        let real_dir = base.join("real");
        std::fs::create_dir_all(&real_dir).expect("create");
        let real = real_dir.join("private.json");
        std::fs::write(&real, document("restore-operator", 1000)).expect("write");
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        if has_symlink_component(&real) {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        let link = base.join("link.json");
        symlink(&real, &link).expect("link file");
        assert!(Configuration::load(&link).is_err());
        let dir_link = base.join("linkdir");
        symlink(&real_dir, &dir_link).expect("link dir");
        assert!(Configuration::load(&dir_link.join("private.json")).is_err());
        assert!(Configuration::load(&real).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn defaults_to_verify() {
        let parsed = parse_args(&args(&[
            "restore-revocations",
            "--config",
            "/absolute/private.json",
        ]))
        .expect("default verify");
        assert_eq!(parsed.0, Mode::Verify);
        assert_eq!(parsed.1, PathBuf::from("/absolute/private.json"));
    }

    #[test]
    fn accepts_explicit_apply_and_verify() {
        for (flag, expected) in [("--apply", Mode::Apply), ("--verify", Mode::Verify)] {
            let parsed = parse_args(&args(&[
                "restore-revocations",
                flag,
                "--config",
                "/absolute/private.json",
            ]))
            .expect("explicit mode");
            assert_eq!(parsed.0, expected);
        }
    }

    #[test]
    fn rejects_ambiguous_or_malformed_arguments() {
        let cases: Vec<Vec<String>> = vec![
            args(&["restore-revocations"]),
            args(&["restore-revocations", "--apply"]),
            args(&[
                "restore-revocations",
                "--verify",
                "--apply",
                "--config",
                "/absolute/private.json",
            ]),
            args(&[
                "restore-revocations",
                "--apply",
                "--apply",
                "--config",
                "/absolute/private.json",
            ]),
            args(&["restore-revocations", "--config"]),
            args(&[
                "restore-revocations",
                "--config",
                "--apply",
                "/absolute/private.json",
            ]),
            args(&[
                "restore-revocations",
                "--config",
                "/absolute/private.json",
                "--config",
                "/absolute/other.json",
            ]),
            args(&[
                "restore-revocations",
                "--config",
                "/absolute/private.json",
                "extra",
            ]),
            args(&["other", "--config", "/absolute/private.json"]),
        ];
        for case in cases {
            assert_eq!(parse_args(&case), Err(USAGE));
        }
    }

    #[test]
    fn accepts_exact_configuration() {
        let config = Configuration::parse(&document("restore-operator", 1000)).expect("valid");
        assert_eq!(config.request.backup_at, 1000);
        assert_eq!(config.restored_database, "restored_db");
    }

    #[test]
    fn rejects_configuration_scope_and_identity_errors() {
        assert_eq!(
            Configuration::parse(&document("other", 1000))
                .map(|_| ())
                .err(),
            Some(INVALID)
        );
        assert_eq!(
            Configuration::parse(&document("restore-operator", 0))
                .map(|_| ())
                .err(),
            Some(INVALID)
        );
        let same_url = document("restore-operator", 1000).replace(
            "postgresql://source_read:secret@127.0.0.1:5432/authoritative_db",
            "postgresql://restored_app:secret@127.0.0.1:5432/restored_db",
        );
        assert_eq!(
            Configuration::parse(&same_url).map(|_| ()).err(),
            Some(INVALID)
        );
        let wrong_database = document("restore-operator", 1000).replace(
            "\"restoredDatabase\":\"restored_db\"",
            "\"restoredDatabase\":\"other_db\"",
        );
        assert_eq!(
            Configuration::parse(&wrong_database).map(|_| ()).err(),
            Some(INVALID)
        );
        let unknown = format!(
            "{}}}",
            document("restore-operator", 1000).trim_end_matches('}')
        );
        let unknown = unknown.replace("\"mode\":", "\"extra\":1,\"mode\":");
        assert_eq!(
            Configuration::parse(&unknown).map(|_| ()).err(),
            Some(INVALID)
        );
    }
}

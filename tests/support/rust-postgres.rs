//! Native integration fixtures own only newly-created, leased erpx_dev_rust_* databases.
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PoolLimits, connect_pool,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{future::Future, str::FromStr, time::Duration};

fn check_slot(slot: &str) {
    assert!(
        !slot.is_empty()
            && slot.len() <= 32
            && slot.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
            && slot
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && !slot.ends_with('_'),
        "invalid scoped lease slot"
    );
}

fn lease_for(token: &str, slot: Option<&str>) -> String {
    match slot {
        Some(slot) => {
            check_slot(slot);
            format!("erpx-rust-test:{token}:{slot}")
        }
        None => format!("erpx-rust-test:{token}"),
    }
}

struct CleanErr {
    id: String,
    code: Option<String>,
    stage: &'static str,
}

impl CleanErr {
    fn new(name: &str, code: Option<String>, stage: &'static str) -> Self {
        Self {
            id: db_id(name),
            code,
            stage,
        }
    }

    fn diagnostic(&self) -> String {
        format!(
            "test database cleanup failed id={} sqlstate={} stage={}",
            self.id,
            self.code.as_deref().unwrap_or("none"),
            self.stage
        )
    }
}

fn db_id(name: &str) -> String {
    name.strip_prefix("erpx_dev_rust_")
        .filter(|id| {
            !id.is_empty()
                && id.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
        .map(str::to_owned)
        .unwrap_or_else(|| "invalid".to_owned())
}

fn code_of(error: &sqlx::Error) -> Option<String> {
    error
        .as_database_error()
        .and_then(|e| e.code())
        .as_deref()
        .map(str::to_owned)
}

async fn clean_owned(admin: &mut PgConnection, name: &str, lease: &str) -> Result<(), CleanErr> {
    let ownership = match sqlx::query("SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1").bind(name.to_owned()).fetch_one(&mut *admin).await {
        Ok(row) => row,
        Err(error) => return Err(CleanErr::new(name, code_of(&error), "ownership")),
    };
    let owner = ownership.get::<Option<String>, _>("owner");
    let found = ownership.get::<Option<String>, _>("lease");
    if !name.starts_with("erpx_dev_rust_")
        || owner.as_deref() != Some("erpx_test_admin")
        || found.as_deref() != Some(lease)
    {
        return Err(CleanErr::new(name, None, "validation"));
    }
    let mut attempt = 0;
    loop {
        match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut *admin)
            .await
        {
            Ok(_) => return Ok(()),
            Err(error)
                if error.as_database_error().and_then(|e| e.code()).as_deref()
                    == Some("55006")
                    && attempt < 29 =>
            {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(error) => return Err(CleanErr::new(name, code_of(&error), "drop")),
        }
    }
}

fn finish_test(result: Result<(), tokio::task::JoinError>, failures: Vec<CleanErr>) {
    if failures.is_empty() {
        match result {
            Ok(()) => {}
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(_) => panic!("native database test was cancelled"),
        }
        return;
    }
    let diagnostic = failures
        .iter()
        .map(|failure| failure.diagnostic())
        .collect::<Vec<_>>()
        .join("; ");
    match result {
        Ok(()) => panic!("{diagnostic}"),
        Err(error) => {
            eprintln!("{diagnostic}");
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            panic!("native database test was cancelled");
        }
    }
}

pub async fn with_database<F, Fut>(max_connections: u32, test: F)
where
    F: FnOnce(DatabasePool) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    with_database_slot(max_connections, None, test).await
}

pub async fn with_database_scoped<F, Fut>(max_connections: u32, slot: &str, test: F)
where
    F: FnOnce(DatabasePool) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    with_database_slot(max_connections, Some(slot), test).await
}

async fn with_database_slot<F, Fut>(max_connections: u32, slot: Option<&str>, test: F)
where
    F: FnOnce(DatabasePool) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    if let Some(slot) = slot {
        check_slot(slot);
    }
    let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
        .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
    let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
    assert!(
        admin_options.get_host() == "127.0.0.1",
        "test admin must be local"
    );
    assert!(
        matches!(admin_options.get_port(), 5432 | 49152),
        "only the shared or ERPX macOS development PostgreSQL port is authorized"
    );
    assert_eq!(admin_options.get_database(), Some("postgres"));
    assert_eq!(admin_options.get_username(), "erpx_test_admin");
    let mut admin = PgConnection::connect_with(&admin_options)
        .await
        .expect("test administrator unavailable");
    let role=sqlx::query("SELECT current_user::text AS role,rolsuper,rolcreatedb,rolcreaterole FROM pg_roles WHERE rolname=current_user").fetch_one(&mut admin).await.unwrap();
    assert_eq!(role.get::<String, _>("role"), "erpx_test_admin");
    assert!(!role.get::<bool, _>("rolsuper"));
    assert!(role.get::<bool, _>("rolcreatedb"));
    assert!(!role.get::<bool, _>("rolcreaterole"));
    let token = uuid::Uuid::new_v4().simple().to_string();
    let name = format!("erpx_dev_rust_{token}");
    let lease = lease_for(&token, slot);
    // Both interpolations consist exclusively of a fixed prefix and generated lowercase hex.
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE \"{name}\" TEMPLATE template0"
    )))
    .execute(&mut admin)
    .await
    .unwrap();
    let setup=async {
        sqlx::raw_sql(AssertSqlSafe(format!("REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"))).execute(&mut admin).await.unwrap();
        let config=DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        connect_pool(&config,PoolLimits{max_connections,acquire_timeout:Duration::from_secs(5)}).await.unwrap()
    }.await;
    let test_pool = setup.clone();
    let result = tokio::spawn(async move { test(test_pool).await }).await;
    setup.close().await;
    let mut failures = Vec::new();
    if let Err(error) = clean_owned(&mut admin, &name, &lease).await {
        failures.push(error);
    }
    finish_test(result, failures);
}

pub struct Restorer {
    host: String,
    port: u16,
    user: String,
    password: Option<String>,
    source: String,
    target: String,
    file: PathBuf,
}

impl Restorer {
    pub async fn restore(&self) {
        let host = self.host.clone();
        let port = self.port.to_string();
        let user = self.user.clone();
        let password = self.password.clone();
        let source = self.source.clone();
        let target = self.target.clone();
        let file = self.file.clone();
        tokio::task::spawn_blocking(move || {
            let dump = pg_tool("pg_dump");
            let restore = pg_tool("pg_restore");
            let file_arg = file.to_str().expect("dump file path must be utf8");
            let dumped = run_tool(
                &dump,
                &[
                    "-Fc", "-h", &host, "-p", &port, "-U", &user, "-d", &source, "-f", file_arg,
                ],
                &password,
            );
            let restored = if dumped.0 {
                run_tool(
                    &restore,
                    &[
                        "--exit-on-error",
                        "-h",
                        &host,
                        "-p",
                        &port,
                        "-U",
                        &user,
                        "-d",
                        &target,
                        file_arg,
                    ],
                    &password,
                )
            } else {
                (false, String::new())
            };
            let _ = std::fs::remove_file(&file);
            assert!(dumped.0, "pg_dump failed: {}", dumped.1);
            assert!(restored.0, "pg_restore failed: {}", restored.1);
        })
        .await
        .unwrap();
    }
}

fn pg_tool(name: &str) -> PathBuf {
    let directory = std::env::var("ERPX_TEST_PG_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let mut candidates = Vec::new();
    if let Some(directory) = &directory {
        assert!(
            Path::new(directory).is_absolute(),
            "ERPX_TEST_PG_BIN must be absolute"
        );
        candidates.push(Path::new(directory).join(name));
    } else {
        candidates.push(PathBuf::from(name));
    }
    for candidate in candidates {
        if let Ok(output) = Command::new(&candidate).arg("--version").output() {
            if output.status.success() {
                if let Ok(text) = String::from_utf8(output.stdout) {
                    if is_pg18(&text, name) {
                        return candidate;
                    }
                }
            }
        }
    }
    panic!("PostgreSQL 18 {name} required via ERPX_TEST_PG_BIN or PATH")
}

fn is_pg18(text: &str, name: &str) -> bool {
    let Some(rest) = text
        .trim()
        .strip_prefix(&format!("{name} (PostgreSQL) 18."))
    else {
        return false;
    };
    rest.chars().next().is_some_and(|c| c.is_ascii_digit())
}

fn run_tool(tool: &Path, args: &[&str], password: &Option<String>) -> (bool, String) {
    let mut command = Command::new(tool);
    command.args(args);
    if let Some(password) = password {
        command.env("PGPASSWORD", password);
    }
    command.env("PGCONNECT_TIMEOUT", "10");
    match command.output() {
        Ok(output) => (
            output.status.success(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ),
        Err(error) => (false, error.to_string()),
    }
}

struct Owned {
    name: String,
    lease: String,
    pool: DatabasePool,
}

async fn create_owned(
    admin: &mut PgConnection,
    admin_options: &PgConnectOptions,
    max_connections: u32,
    slot: Option<&str>,
) -> Owned {
    let token = uuid::Uuid::new_v4().simple().to_string();
    let name = format!("erpx_dev_rust_{token}");
    let lease = lease_for(&token, slot);
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE \"{name}\" TEMPLATE template0"
    )))
    .execute(&mut *admin)
    .await
    .unwrap();
    sqlx::raw_sql(AssertSqlSafe(format!("REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"))).execute(&mut *admin).await.unwrap();
    let pool = connect_pool(
        &DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap(),
        PoolLimits {
            max_connections,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .unwrap();
    Owned { name, lease, pool }
}

async fn drop_owned(admin: &mut PgConnection, owned: &Owned) -> Result<(), CleanErr> {
    clean_owned(admin, &owned.name, &owned.lease).await
}

fn pct_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            assert!(
                i + 2 < bytes.len(),
                "invalid percent-encoding in test admin URL password"
            );
            let hi = (bytes[i + 1] as char)
                .to_digit(16)
                .expect("invalid percent-encoding in test admin URL password");
            let lo = (bytes[i + 2] as char)
                .to_digit(16)
                .expect("invalid percent-encoding in test admin URL password");
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).expect("test admin URL password must be utf8")
}

pub async fn with_database_pair<F, Fut>(max_connections: u32, test: F)
where
    F: FnOnce(DatabasePool, DatabasePool, Restorer) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
        .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
    let admin_password = admin_url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('@').next())
        .and_then(|userinfo| userinfo.split_once(':'))
        .map(|(_, password)| pct_decode(password));
    let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
    assert!(
        admin_options.get_host() == "127.0.0.1",
        "test admin must be local"
    );
    assert!(
        matches!(admin_options.get_port(), 5432 | 49152),
        "only the shared or ERPX macOS development PostgreSQL port is authorized"
    );
    assert_eq!(admin_options.get_database(), Some("postgres"));
    assert_eq!(admin_options.get_username(), "erpx_test_admin");
    let mut admin = PgConnection::connect_with(&admin_options)
        .await
        .expect("test administrator unavailable");
    let role=sqlx::query("SELECT current_user::text AS role,rolsuper,rolcreatedb,rolcreaterole FROM pg_roles WHERE rolname=current_user").fetch_one(&mut admin).await.unwrap();
    assert_eq!(role.get::<String, _>("role"), "erpx_test_admin");
    assert!(!role.get::<bool, _>("rolsuper"));
    assert!(role.get::<bool, _>("rolcreatedb"));
    assert!(!role.get::<bool, _>("rolcreaterole"));
    let source = create_owned(&mut admin, &admin_options, max_connections, None).await;
    let target = create_owned(&mut admin, &admin_options, max_connections, None).await;
    let restorer = Restorer {
        host: admin_options.get_host().to_owned(),
        port: admin_options.get_port(),
        user: admin_options.get_username().to_owned(),
        password: admin_password,
        source: source.name.clone(),
        target: target.name.clone(),
        file: std::env::temp_dir().join(format!(
            "erpx-rust-test-{}.dump",
            uuid::Uuid::new_v4().simple()
        )),
    };
    let test_pool = source.pool.clone();
    let restore_pool = target.pool.clone();
    let result = tokio::spawn(async move { test(test_pool, restore_pool, restorer).await }).await;
    source.pool.close().await;
    target.pool.close().await;
    let mut failures = Vec::new();
    if let Err(error) = drop_owned(&mut admin, &source).await {
        failures.push(error);
    }
    if let Err(error) = drop_owned(&mut admin, &target).await {
        failures.push(error);
    }
    finish_test(result, failures);
}

#[cfg(test)]
mod tests {
    use super::{CleanErr, db_id};

    #[test]
    fn db_id_keeps_only_opaque_token() {
        assert_eq!(db_id("erpx_dev_rust_abc123"), "abc123");
        assert_eq!(db_id("postgres"), "invalid");
        assert_eq!(db_id("erpx_dev_rust_ABC"), "invalid");
        assert_eq!(db_id("erpx_dev_rust_"), "invalid");
    }

    #[test]
    fn diagnostic_reports_only_id_code_and_stage() {
        let err = CleanErr::new("erpx_dev_rust_abc123", Some("55006".to_owned()), "drop");
        assert_eq!(
            err.diagnostic(),
            "test database cleanup failed id=abc123 sqlstate=55006 stage=drop"
        );
        let err = CleanErr::new("erpx_dev_rust_abc123", None, "validation");
        assert_eq!(
            err.diagnostic(),
            "test database cleanup failed id=abc123 sqlstate=none stage=validation"
        );
    }
}

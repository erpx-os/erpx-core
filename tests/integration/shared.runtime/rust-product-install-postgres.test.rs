use erpx_catalog::{
    Dependency, FileStore, Manifest, Migration, ProductId, Registry, RegistryStore, RingSeal,
    SealPort as _, Surface, Version, WorkflowRef, package_digest, sign,
};
use erpx_platform_composition::module_assembly::canonical_product_modules;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationFile, MigrationTrack, PoolLimits, connect_pool,
    load_migrations,
    migrate_database,
};
use serde_json::{Value, json};
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::collections::BTreeSet;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const HOLDING: &str = "h001";
const COMPANY: &str = "company-1";
const MIGRATION: &str = "erpx_probe_migration";
const INNER_ENV: &str = "ERPX_PRODUCT_PROBE_INNER";
const INNER_TEST: &str = "product_install_via_probe";

fn required_env(name: &str) -> String {
    let value = std::env::var(name).unwrap_or_else(|_| panic!("{name} required for product probe"));
    assert!(!value.trim().is_empty(), "{name} must not be empty");
    value
}

fn probe_port() -> u16 {
    let raw = required_env("ERPX_PRODUCT_PROBE_PORT");
    let port: u16 = raw.parse().unwrap_or_else(|_| panic!("ERPX_PRODUCT_PROBE_PORT invalid"));
    assert_ne!(port, 0, "ERPX_PRODUCT_PROBE_PORT must not be zero");
    assert!(
        !matches!(port, 3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080)
            && !(3200..=3299).contains(&port),
        "ERPX_PRODUCT_PROBE_PORT {port} is reserved or shared"
    );
    port
}

fn probe_products() -> Vec<String> {
    let raw = required_env("ERPX_PRODUCT_PROBE_PRODUCTS");
    let mut seen = BTreeSet::new();
    let mut products = Vec::new();
    for part in raw.split(',') {
        assert!(!part.is_empty(), "ERPX_PRODUCT_PROBE_PRODUCTS has an empty segment");
        assert!(
            canonical_product_modules(part).is_some(),
            "ERPX_PRODUCT_PROBE_PRODUCTS segment {part} is not a canonical product"
        );
        assert!(seen.insert(part.to_owned()), "duplicate product {part}");
        products.push(part.to_owned());
    }
    assert!(!products.is_empty(), "ERPX_PRODUCT_PROBE_PRODUCTS must select a product");
    products
}

fn server_bin() -> PathBuf {
    let raw = required_env("ERPX_SERVER_BIN");
    let path = PathBuf::from(raw);
    assert!(path.is_absolute(), "ERPX_SERVER_BIN must be absolute");
    let root = std::fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .expect("workspace root must canonicalize");
    let debug = root.join("target").join("debug");
    let candidate = std::fs::canonicalize(&path).expect("ERPX_SERVER_BIN must exist");
    assert!(
        candidate.parent() == Some(debug.as_path()),
        "ERPX_SERVER_BIN must be directly under target/debug in this repo"
    );
    assert!(
        candidate
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name_ok(name, "erpx-server"))
            .unwrap_or(false),
        "ERPX_SERVER_BIN name must be erpx-server[-hash]"
    );
    assert!(exec_ok(&candidate), "ERPX_SERVER_BIN must be executable");
    candidate
}

fn verify_socket(port: u16) -> PathBuf {
    let raw = PathBuf::from(required_env("ERPX_PRODUCT_PROBE_SOCKET"));
    assert!(raw.is_absolute(), "probe socket directory must be absolute");
    let link = std::fs::symlink_metadata(&raw).expect("probe socket directory must exist");
    assert!(
        link.is_dir() && !link.file_type().is_symlink(),
        "probe socket directory must not be a symlink"
    );
    let socket = std::fs::canonicalize(&raw).expect("probe socket directory must canonicalize");
    let tmp = std::fs::canonicalize("/tmp").expect("/tmp must canonicalize");
    let temp = std::fs::canonicalize(std::env::temp_dir())
        .expect("temporary directory must canonicalize");
    assert_ne!(socket, tmp, "probe socket must not be the shared /tmp directory");
    assert_ne!(
        socket, temp,
        "probe socket must not be the shared temporary directory"
    );
    assert!(
        socket.parent() == Some(tmp.as_path()) || socket.parent() == Some(temp.as_path()),
        "probe socket directory must be a private folder directly under /tmp or the temporary directory"
    );
    let directory = std::fs::metadata(&socket).unwrap();
    assert!(
        directory.is_dir() && directory.mode() & 0o077 == 0,
        "probe socket directory must be owner-only private"
    );
    let socket_path = socket.join(format!(".s.PGSQL.{port}"));
    let socket_link = std::fs::symlink_metadata(&socket_path)
        .expect("probe socket file must exist");
    assert!(
        !socket_link.file_type().is_symlink(),
        "probe socket file must not be a symlink"
    );
    let socket_file = std::fs::metadata(&socket_path).unwrap();
    assert!(
        socket_file.file_type().is_socket(),
        "probe socket file must be a socket"
    );
    assert_eq!(
        directory.uid(),
        socket_file.uid(),
        "probe socket directory must be owned by the socket owner"
    );
    let own = socket.join(format!(".probe-own-{}", std::process::id()));
    std::fs::write(&own, b"").expect("probe socket directory must be writable by its owner");
    let own_uid = std::fs::metadata(&own).unwrap().uid();
    let _ = std::fs::remove_file(&own);
    assert_eq!(
        directory.uid(), own_uid,
        "probe socket directory must be owned by the current user"
    );
    socket
}

fn token() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!(
        "{}{nanos}{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn encode_socket(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn probe_url(socket: &Path, port: u16, user: &str, database: &str) -> String {
    format!(
        "postgres://{user}@{}/{database}?port={port}",
        encode_socket(socket.to_str().expect("probe socket directory must be utf8"))
    )
}

fn options(socket: &Path, port: u16, user: &str, database: &str) -> PgConnectOptions {
    PgConnectOptions::new()
        .socket(socket)
        .port(port)
        .username(user)
        .database(database)
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

type ClusterSnapshot = (String, i32, String, String, String, bool, i64);

async fn cluster_snapshot(connection: &mut PgConnection) -> Result<ClusterSnapshot, sqlx::Error> {
    let row = sqlx::query(
        "SELECT version() AS version,current_setting('server_version_num')::int AS num,\
         current_setting('listen_addresses') AS listen,current_setting('unix_socket_directories') AS dirs,\
         current_setting('port') AS port,pg_is_in_recovery() AS recovery,floor(extract(epoch from pg_postmaster_start_time()))::bigint AS started",
    )
    .fetch_one(connection)
    .await?;
    Ok((
        row.try_get("version")?,
        row.try_get("num")?,
        row.try_get("listen")?,
        row.try_get("dirs")?,
        row.try_get("port")?,
        row.try_get("recovery")?,
        row.try_get("started")?,
    ))
}

async fn verify_cluster(
    admin: &mut PgConnection,
    socket: &Path,
    port: u16,
) -> ClusterSnapshot {
    let snapshot = cluster_snapshot(&mut *admin)
        .await
        .expect("probe cluster identity unavailable");
    let (version, num, listen, dirs, shown_port, recovery, _) = &snapshot;
    assert!(
        version.starts_with("PostgreSQL 18."),
        "probe cluster must be PostgreSQL 18: {version}"
    );
    assert!(
        (180000..190000).contains(num),
        "probe cluster server_version_num out of range: {num}"
    );
    assert_eq!(listen, "", "probe cluster must listen on no TCP address");
    assert!(!recovery, "probe cluster must not be in recovery");
    assert_eq!(
        shown_port.parse::<u16>().expect("probe cluster port setting"),
        port,
        "probe cluster port must match ERPX_PRODUCT_PROBE_PORT"
    );
    let mut entries = dirs.split(',').map(str::trim).filter(|e| !e.is_empty());
    let only = entries.next().expect("probe cluster socket directory setting");
    assert!(entries.next().is_none(), "probe cluster must use one socket directory");
    let reported = std::fs::canonicalize(only)
        .expect("probe cluster socket directory setting must canonicalize");
    assert_eq!(
        reported, socket,
        "probe cluster unix_socket_directories must match ERPX_PRODUCT_PROBE_SOCKET"
    );
    snapshot
}

async fn verify_roles(admin: &mut PgConnection, products: &[String]) {
    let migration = sqlx::query(
        "SELECT rolcanlogin,rolsuper,rolcreatedb FROM pg_roles WHERE rolname=$1",
    )
    .bind(MIGRATION)
    .fetch_one(&mut *admin)
    .await
    .expect("probe migration role must exist");
    assert!(
        migration.get::<bool, _>("rolcanlogin"),
        "probe migration role must be able to log in"
    );
    assert!(
        migration.get::<bool, _>("rolsuper") || migration.get::<bool, _>("rolcreatedb"),
        "probe migration role must be privileged enough to create databases"
    );
    let app_roles: Vec<String> = products
        .iter()
        .map(|product| format!("erpx_probe_{product}_app"))
        .collect();
    let rows = sqlx::query(
        "SELECT rolname,rolcanlogin,rolsuper,rolcreatedb,rolcreaterole,rolbypassrls FROM pg_roles WHERE rolname=ANY($1)",
    )
    .bind(app_roles.clone())
    .fetch_all(&mut *admin)
    .await
    .expect("probe app roles must be queryable");
    assert_eq!(
        rows.len(),
        app_roles.len(),
        "probe must provision one app role per selected product"
    );
    for row in &rows {
        let name: String = row.get("rolname");
        assert!(
            row.get::<bool, _>("rolcanlogin"),
            "probe app role {name} must be able to log in"
        );
        for flag in ["rolsuper", "rolcreatedb", "rolcreaterole", "rolbypassrls"] {
            assert!(
                !row.get::<bool, _>(flag),
                "probe app role {name} must not hold {flag}"
            );
        }
    }
    let base_roles: Vec<String> =
        vec!["erpx_probe_app".to_owned(), "erpx_probe_jobs".to_owned()];
    let base_rows = sqlx::query(
        "SELECT rolname,rolcanlogin,rolsuper,rolcreatedb,rolcreaterole,rolbypassrls FROM pg_roles WHERE rolname=ANY($1)",
    )
    .bind(base_roles.clone())
    .fetch_all(&mut *admin)
    .await
    .expect("probe baseline roles must be queryable");
    assert_eq!(
        base_rows.len(),
        base_roles.len(),
        "probe must provision the baseline app and jobs roles"
    );
    for row in &base_rows {
        let name: String = row.get("rolname");
        assert!(
            !row.get::<bool, _>("rolcanlogin"),
            "probe baseline role {name} must not be able to log in"
        );
        for flag in ["rolsuper", "rolcreatedb", "rolcreaterole", "rolbypassrls"] {
            assert!(
                !row.get::<bool, _>(flag),
                "probe baseline role {name} must not hold {flag}"
            );
        }
    }
}

struct Fixture {
    dir: PathBuf,
    manifest: PathBuf,
    package: PathBuf,
    trust: PathBuf,
    databases: PathBuf,
    databases_migration: PathBuf,
    registry: PathBuf,
    command_id: String,
    digest: String,
}

fn databases_document(socket: &Path, port: u16, user: &str, database: &str, product: &str) -> Value {
    let key = format!(
        "{}_{}_{}_DB",
        HOLDING.to_uppercase(),
        COMPANY.to_uppercase().replace('-', "_"),
        product.to_uppercase().replace('-', "_")
    );
    let mut databases = json!({
        "CONTROL_DB": probe_url(socket, port, MIGRATION, "erpx_probe_control"),
        "CONTROL_READ_DB": probe_url(socket, port, MIGRATION, "erpx_probe_control_read"),
        "H001_WRITE": probe_url(socket, port, MIGRATION, "erpx_probe_holding"),
        "H001_READ": probe_url(socket, port, MIGRATION, "erpx_probe_holding_read"),
    });
    databases[key.as_str()] = json!(probe_url(socket, port, user, database));
    json!({
        "version": 1,
        "databases": databases,
        "slots": [{ "id": HOLDING, "write": "H001_WRITE", "read": "H001_READ", "files": "H001_FILES" }],
    })
}

fn write_fixture(
    dir: &Path,
    product: &str,
    roots: &[&str],
    socket: &Path,
    port: u16,
    database: &str,
    token: &str,
) -> Fixture {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).expect("probe fixture directory must be created");
    let key = RingSeal.generate().expect("probe signing key must generate");
    let package = format!("probe-package:{product}\n").into_bytes();
    let digest = package_digest(&package);
    let mut manifest = Manifest {
        schema: 1,
        product_id: ProductId::new(product.to_owned()).unwrap(),
        owner: format!("{product}-team"),
        publisher: "ERPX".to_owned(),
        version: Version::new(1, 0, 0),
        digest: digest.clone(),
        signature: None,
        provides_api_major: 3,
        requires_api_major_min: 2,
        surfaces: vec![Surface::Standalone],
        permissions: Vec::new(),
        routes: vec![format!("/{product}")],
        entrypoint: format!("/{product}"),
        depends_on: roots
            .iter()
            .map(|module| Dependency {
                module: (*module).to_owned(),
                min_version: Version::new(1, 0, 0),
            })
            .collect(),
        companies: vec![COMPANY.to_owned()],
        migration: Migration {
            id: "m1".to_owned(),
            reversible: true,
        },
        default_workflow: Some(WorkflowRef::new("approve", 3).unwrap()),
    };
    manifest.signature = Some(sign(key.pkcs8(), &manifest).expect("probe manifest must sign"));
    let manifest_path = dir.join("manifest.json");
    std::fs::write(&manifest_path, manifest.to_json().unwrap()).unwrap();
    let package_path = dir.join("package.bin");
    std::fs::write(&package_path, &package).unwrap();
    let trust_path = dir.join("trust.json");
    let trust = json!({
        "issued_at_unix": now_secs(),
        "max_age_secs": 3600,
        "entries": [{
            "publisher": "ERPX",
            "owner": format!("{product}-team"),
            "product_id": product,
            "public_key_hex": hex::encode(key.public_key()),
        }],
    });
    std::fs::write(&trust_path, trust.to_string()).unwrap();
    let app_role = format!("erpx_probe_{product}_app");
    let databases_path = dir.join("databases.json");
    std::fs::write(
        &databases_path,
        databases_document(socket, port, &app_role, database, product).to_string(),
    )
    .unwrap();
    let databases_migration_path = dir.join("databases-migration.json");
    std::fs::write(
        &databases_migration_path,
        databases_document(socket, port, MIGRATION, database, product).to_string(),
    )
    .unwrap();
    Fixture {
        dir: dir.to_path_buf(),
        manifest: manifest_path,
        package: package_path,
        trust: trust_path,
        databases: databases_path,
        databases_migration: databases_migration_path,
        registry: dir.join("registry.json"),
        command_id: format!("probe-{product}-{token}"),
        digest,
    }
}

fn seed_registry(fixture: &Fixture, roots: &[&str]) {
    let mut registry = Registry::new(3);
    for module in roots {
        registry
            .add_module(*module, Version::new(1, 0, 0))
            .expect("canonical root must seed host registry");
    }
    FileStore::new(&fixture.registry)
        .save(&registry)
        .expect("host registry must seed");
}

fn install_args(fixture: &Fixture, product: &str, databases: &Path) -> Vec<String> {
    let text = |path: &Path| path.to_str().expect("probe fixture path must be utf8").to_owned();
    vec![
        "product-install".to_owned(),
        "--product".to_owned(),
        product.to_owned(),
        "--manifest".to_owned(),
        text(&fixture.manifest),
        "--package".to_owned(),
        text(&fixture.package),
        "--trust".to_owned(),
        text(&fixture.trust),
        "--database-manifest".to_owned(),
        text(databases),
        "--holding".to_owned(),
        HOLDING.to_owned(),
        "--company".to_owned(),
        COMPANY.to_owned(),
        "--registry".to_owned(),
        text(&fixture.registry),
        "--command-id".to_owned(),
        fixture.command_id.clone(),
    ]
}

async fn run_install(bin: PathBuf, args: Vec<String>) -> std::process::Output {
    tokio::task::spawn_blocking(move || {
        Command::new(bin)
            .args(&args)
            .env_clear()
            .output()
            .expect("product-install spawn failed")
    })
    .await
    .expect("product-install task failed")
}

fn receipt(output: &std::process::Output) -> Value {
    assert!(
        output.status.success(),
        "product-install must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .expect("product-install must print a receipt");
    serde_json::from_str(line).expect("product-install receipt must be json")
}

fn assert_receipt(output: &std::process::Output, fixture: &Fixture, product: &str, outcome: &str) {
    let value = receipt(output);
    assert_eq!(value["product"], product, "receipt product");
    assert_eq!(value["version"], "1.0.0", "receipt version");
    assert_eq!(value["holding"], HOLDING, "receipt holding");
    assert_eq!(value["company"], COMPANY, "receipt company");
    assert_eq!(value["outcome"], outcome, "receipt outcome");
    assert_eq!(value["workflow"], "approve", "receipt workflow");
    assert_eq!(value["workflow_version"], 3, "receipt workflow version");
    assert_eq!(value["command_id"], fixture.command_id, "receipt command id");
    assert_eq!(
        value["registry_digest"], fixture.digest,
        "receipt registry digest"
    );
}

fn assert_no_pending(fixture: &Fixture) {
    let pending = fixture
        .dir
        .join(format!("registry.json.{}.pending.json", fixture.command_id));
    assert!(!pending.exists(), "no pending file may remain after install");
    let stray: Vec<String> = std::fs::read_dir(&fixture.dir)
        .expect("probe fixture directory must be readable")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".pending.json"))
        .collect();
    assert!(stray.is_empty(), "no pending file may remain: {stray:?}");
}

async fn assert_selection(pool: &DatabasePool, product: &str) {
    let rows: Vec<(String, String, String, i64, String)> = sqlx::query_as(
        "SELECT company_id,product,workflow,version,origin FROM default_workflow_selections WHERE company_id=$1 AND product=$2",
    )
    .bind(COMPANY)
    .bind(product)
    .fetch_all(pool.raw())
    .await
    .expect("default workflow selection must be readable as app role");
    assert_eq!(rows.len(), 1, "exactly one default workflow selection");
    assert_eq!(
        rows[0],
        (
            COMPANY.to_owned(),
            product.to_owned(),
            "approve".to_owned(),
            3,
            "default".to_owned()
        ),
        "default workflow selection must match the signed fixture"
    );
}

fn assert_scope(fixture: &Fixture, product: &str) {
    let path = fixture.dir.join("registry.json.scope.json");
    let raw = std::fs::read_to_string(&path).expect("registry scope must be written");
    let scope: Value = serde_json::from_str(&raw).expect("registry scope must be json");
    let entries = scope["entries"].as_array().expect("registry scope entries");
    assert_eq!(entries.len(), 1, "registry scope holds one entry");
    let entry = &entries[0];
    assert_eq!(entry["holding"], HOLDING, "scope holding");
    assert_eq!(entry["company"], COMPANY, "scope company");
    assert_eq!(entry["product"], product, "scope product");
    assert_eq!(entry["version"], "1.0.0", "scope version");
    assert_eq!(entry["digest"], fixture.digest, "scope digest");
    assert_eq!(entry["command_id"], fixture.command_id, "scope command id");
}

#[allow(clippy::too_many_arguments)]
async fn probe_product(
    admin: &mut PgConnection,
    retained: &Arc<Mutex<Vec<DatabasePool>>>,
    bin: &Path,
    socket: &Path,
    port: u16,
    product: &str,
    name: &str,
    lease: &str,
    token: &str,
    files: &[MigrationFile],
    cluster: &ClusterSnapshot,
    first: bool,
) {
    let roots = canonical_product_modules(product).expect("canonical product roots");
    let dir = std::env::temp_dir().join(format!("erpx-product-probe-{product}-{token}"));
    let fixture = write_fixture(&dir, product, roots, socket, port, name, token);
    let denied_empty = run_install(
        bin.to_path_buf(),
        install_args(&fixture, product, &fixture.databases),
    )
    .await;
    assert!(
        !denied_empty.status.success(),
        "empty host registry must deny missing dependency"
    );
    let stderr = String::from_utf8_lossy(&denied_empty.stderr);
    assert!(
        stderr.contains("PRODUCT_INSTALL_REGISTRY_DENIED"),
        "empty host registry must report registry denied: {stderr}"
    );
    assert!(
        !fixture.registry.exists(),
        "empty registry denial must not create a registry"
    );
    assert!(
        !fixture.dir.join("registry.json.scope.json").exists(),
        "empty registry denial must not write scope"
    );
    assert_no_pending(&fixture);
    seed_registry(&fixture, roots);
    let app_role = format!("erpx_probe_{product}_app");
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE \"{name}\" OWNER {MIGRATION} TEMPLATE template0"
    )))
    .execute(&mut *admin)
    .await
    .unwrap();
    sqlx::raw_sql(AssertSqlSafe(format!(
        "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; GRANT CONNECT,TEMPORARY ON DATABASE \"{name}\" TO {app_role}; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
    )))
    .execute(&mut *admin)
    .await
    .unwrap();
    let migration_pool = connect_pool(
        &DatabaseConfig::from_options(options(socket, port, MIGRATION, name)).unwrap(),
        PoolLimits {
            max_connections: 2,
            acquire_timeout: Duration::from_secs(10),
        },
    )
    .await
    .unwrap();
    retained
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .push(migration_pool.clone());
    sqlx::raw_sql(AssertSqlSafe(format!(
        "ALTER DEFAULT PRIVILEGES FOR ROLE {MIGRATION} IN SCHEMA public GRANT SELECT,INSERT,UPDATE,DELETE ON TABLES TO {app_role}; ALTER DEFAULT PRIVILEGES FOR ROLE {MIGRATION} IN SCHEMA public GRANT USAGE,SELECT ON SEQUENCES TO {app_role}; GRANT USAGE ON SCHEMA public TO {app_role}"
    )))
    .execute(migration_pool.raw())
    .await
    .unwrap();
    migrate_database(&migration_pool, MigrationTrack::HoldingWrite, files)
        .await
        .unwrap();
    let privileges = sqlx::query(
        "SELECT has_table_privilege($1,'public.default_workflow_selections','SELECT') AS can_select,has_table_privilege($1,'public.default_workflow_selections','INSERT') AS can_insert,has_table_privilege($1,'public.default_workflow_selections','UPDATE') AS can_update,has_table_privilege($1,'public.default_workflow_selections','TRUNCATE') AS can_truncate",
    )
    .bind(&app_role)
    .fetch_one(migration_pool.raw())
    .await
    .unwrap();
    for alias in ["can_select", "can_insert", "can_update"] {
        assert!(
            privileges.get::<bool, _>(alias),
            "probe defaults must grant {alias} to {app_role}"
        );
    }
    assert!(
        !privileges.get::<bool, _>("can_truncate"),
        "probe defaults must not grant TRUNCATE to {app_role}"
    );
    let output = run_install(
        bin.to_path_buf(),
        install_args(&fixture, product, &fixture.databases),
    )
    .await;
    assert_receipt(&output, &fixture, product, "installed");
    assert_scope(&fixture, product);
    assert_no_pending(&fixture);
    let app_pool = connect_pool(
        &DatabaseConfig::from_options(options(socket, port, &app_role, name)).unwrap(),
        PoolLimits {
            max_connections: 2,
            acquire_timeout: Duration::from_secs(10),
        },
    )
    .await
    .unwrap();
    retained
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .push(app_pool.clone());
    assert_selection(&app_pool, product).await;
    if first {
        let mut connection = app_pool.raw().acquire().await.unwrap();
        let identity = sqlx::query(
            "SELECT current_setting('server_version_num')::int AS num,pg_is_in_recovery() AS recovery,floor(extract(epoch from pg_postmaster_start_time()))::bigint AS started,current_user::text AS cur_user,session_user::text AS sess_user",
        )
        .fetch_one(&mut *connection)
        .await
        .expect("probe app role cluster identity unavailable");
        assert_eq!(
            identity.get::<i32, _>("num"),
            cluster.1,
            "probe app role server_version_num must match the migration role"
        );
        assert_eq!(
            identity.get::<bool, _>("recovery"),
            cluster.5,
            "probe app role recovery state must match the migration role"
        );
        assert_eq!(
            identity.get::<i64, _>("started"),
            cluster.6,
            "probe app role postmaster start must match the migration role"
        );
        assert_eq!(
            identity.get::<String, _>("cur_user"),
            app_role,
            "probe app role current_user must be the app role"
        );
        assert_eq!(
            identity.get::<String, _>("sess_user"),
            app_role,
            "probe app role session_user must be the app role"
        );
        let admin_control: Option<String> =
            sqlx::query_scalar("SELECT system_identifier::text FROM pg_control_system()")
                .fetch_one(&mut *admin)
                .await
                .ok();
        let app_control: Option<String> =
            sqlx::query_scalar("SELECT system_identifier::text FROM pg_control_system()")
                .fetch_one(&mut *connection)
                .await
                .ok();
        match (&admin_control, &app_control) {
            (Some(expected), Some(actual)) => assert_eq!(
                actual, expected,
                "probe cluster system_identifier must agree across roles"
            ),
            (None, None) => {}
            _ => panic!("probe cluster system_identifier visibility must agree across roles"),
        }
    }
    let replay = run_install(
        bin.to_path_buf(),
        install_args(&fixture, product, &fixture.databases),
    )
    .await;
    assert_receipt(&replay, &fixture, product, "already_default");
    assert_selection(&app_pool, product).await;
    assert_scope(&fixture, product);
    assert_no_pending(&fixture);
    let denied = run_install(
        bin.to_path_buf(),
        install_args(&fixture, product, &fixture.databases_migration),
    )
    .await;
    assert!(
        !denied.status.success(),
        "product-install as the migration role must fail"
    );
    let stderr = String::from_utf8_lossy(&denied.stderr);
    assert!(
        stderr.contains("PRODUCT_INSTALL_DATABASE_IDENTITY_MISMATCH"),
        "migration role install must report identity mismatch: {stderr}"
    );
    assert_selection(&app_pool, product).await;
    assert_no_pending(&fixture);
    println!("PRODUCT_PROBE product={product} db={name} outcome=installed replay=already_default negative=denied");
}

async fn drop_db(admin: &mut PgConnection, name: &str, lease: &str) {
    let ownership = sqlx::query(
        "SELECT pg_get_userbyid(datdba)::text AS owner,shobj_description(oid,'pg_database') AS lease FROM pg_database WHERE datname=$1",
    )
    .bind(name)
    .fetch_one(&mut *admin)
    .await
    .unwrap();
    assert_eq!(
        ownership.get::<String, _>("owner"),
        MIGRATION,
        "probe database owner must be verified before drop"
    );
    assert_eq!(
        ownership.get::<Option<String>, _>("lease").as_deref(),
        Some(lease),
        "probe database lease must be verified before drop"
    );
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
            Err(error) => panic!(
                "owned probe database cleanup failed (SQLSTATE {:?})",
                error.as_database_error().and_then(|e| e.code())
            ),
        }
    }
}

fn panic_text(panic: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = panic.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = panic.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic payload".to_owned()
    }
}

async fn run_guarded<F>(checks: F) -> Result<F::Output, Box<dyn std::any::Any + Send + 'static>>
where
    F: std::future::Future,
{
    let mut checks = std::pin::pin!(checks);
    std::future::poll_fn(|context| {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            checks.as_mut().poll(context)
        })) {
            Ok(poll) => poll.map(Ok),
            Err(panic) => std::task::Poll::Ready(Err(panic)),
        }
    })
    .await
}

fn inner_probe() {
    assert!(
        std::env::var(INNER_ENV).as_deref() == Ok(INNER_TEST),
        "{INNER_ENV} must equal {INNER_TEST}; the inner probe runs only via product_install_probe.py"
    );
    sqlx::test_block_on(async {
        let port = probe_port();
        let socket = verify_socket(port);
        let products = probe_products();
        let bin = server_bin();
        let files = load_migrations(root(), MigrationTrack::HoldingWrite)
            .await
            .expect("holding migration inventory must load");
        assert!(!files.is_empty(), "holding migration inventory must not be empty");
        let mut admin = PgConnection::connect_with(&options(&socket, port, MIGRATION, "postgres"))
            .await
            .expect("probe migration role unavailable");
        let cluster = verify_cluster(&mut admin, &socket, port).await;
        verify_roles(&mut admin, &products).await;
        for (index, product) in products.iter().enumerate() {
            let token = token();
            let name = format!("erpx_probe_{product}_{token}");
            assert!(name.len() <= 63, "probe database name must fit identifier limits");
            let lease = format!("erpx-product-probe:{token}");
            let retained = Arc::new(Mutex::new(Vec::new()));
            let outcome = run_guarded(probe_product(
                &mut admin,
                &retained,
                &bin,
                &socket,
                port,
                product,
                &name,
                &lease,
                &token,
                &files,
                &cluster,
                index == 0,
            ))
            .await;
            let pools: Vec<DatabasePool> = retained
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .drain(..)
                .collect();
            for pool in pools {
                pool.close().await;
            }
            let cleanup = run_guarded(drop_db(&mut admin, &name, &lease)).await;
            let dir = std::env::temp_dir().join(format!("erpx-product-probe-{product}-{token}"));
            let _ = std::fs::remove_dir_all(&dir);
            match (outcome, cleanup) {
                (Err(panic), Err(cleanup_panic)) => {
                    eprintln!(
                        "owned probe database cleanup failed after test panic: {}",
                        panic_text(&cleanup_panic)
                    );
                    std::panic::resume_unwind(panic);
                }
                (Err(panic), Ok(())) => std::panic::resume_unwind(panic),
                (Ok(()), Err(panic)) => std::panic::resume_unwind(panic),
                (Ok(()), Ok(())) => {}
            }
        }
        println!(
            "PRODUCT_PROBE_DONE products={} count={}",
            products.join(","),
            products.len()
        );
    });
}

fn name_ok(name: &str, stem: &str) -> bool {
    if name == stem {
        return true;
    }
    let Some(hex) = name
        .strip_prefix(stem)
        .and_then(|rest| rest.strip_prefix('-'))
    else {
        return false;
    };
    !hex.is_empty()
        && hex
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn exec_ok(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn outer_pg() -> PathBuf {
    const DIRS: [&str; 4] = [
        "/opt/homebrew/opt/postgresql@18/bin",
        "/usr/local/opt/postgresql@18/bin",
        "/usr/lib/postgresql/18/bin",
        "/usr/pgsql-18/bin",
    ];
    for dir in DIRS {
        let path = Path::new(dir);
        let plain = std::fs::symlink_metadata(path)
            .map(|meta| meta.is_dir() && !meta.file_type().is_symlink())
            .unwrap_or(false);
        if plain
            && ["postgres", "initdb", "pg_ctl", "psql", "pg_config"]
                .iter()
                .all(|tool| exec_ok(&path.join(tool)))
        {
            return path.to_path_buf();
        }
    }
    panic!("no fixed PostgreSQL 18 bin directory found (tried {DIRS:?})");
}

fn pgid(pid: u32) -> Option<i64> {
    let text = pid.to_string();
    let out = Command::new("/bin/ps")
        .args(["-o", "pgid=", "-p", text.as_str()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

fn sig_group(pid: u32, sig: i32) -> bool {
    if !matches!(sig, 9 | 15) || pid <= 1 || pid == std::process::id() {
        return false;
    }
    let Some(group) = pgid(pid) else {
        return false;
    };
    if group != i64::from(pid) {
        return false;
    }
    let Some(own) = pgid(std::process::id()) else {
        return false;
    };
    if own == group || !exec_ok(Path::new("/bin/kill")) {
        return false;
    }
    Command::new("/bin/kill")
        .arg(sig.to_string())
        .arg(format!("-{group}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn wait_for(child: &mut Child, secs: u64) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(status) = child.try_wait().expect("probe child status must be queryable") {
            return Some(status);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn outer_probe() {
    use std::io::Read as _;
    const INNER_TIMEOUT_SECS: u64 = 1200;
    const GRACE_SECS: u64 = 300;
    for name in [
        INNER_ENV,
        "ERPX_PRODUCT_PROBE_SOCKET",
        "ERPX_PRODUCT_PROBE_PORT",
        "ERPX_PRODUCT_PROBE_PRODUCTS",
        "ERPX_SERVER_BIN",
    ] {
        assert!(
            std::env::var_os(name).is_none(),
            "{name} must be unset; the outer probe requires a clean environment"
        );
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = std::fs::canonicalize(manifest.join("../.."))
        .expect("workspace root must canonicalize");
    let script = root.join("scripts/testing/foundation/product_install_probe.py");
    assert!(
        std::fs::symlink_metadata(&script)
            .map(|meta| meta.is_file() && !meta.file_type().is_symlink())
            .unwrap_or(false),
        "probe script must be a regular file at its fixed repository path"
    );
    let deps = root.join("target").join("debug").join("deps");
    let test_bin = std::fs::canonicalize(
        std::env::current_exe().expect("test binary path must be available"),
    )
    .expect("test binary must canonicalize");
    assert!(
        test_bin.parent() == Some(deps.as_path()),
        "test binary must be under target/debug/deps"
    );
    assert!(
        test_bin
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name_ok(name, "product_install_postgres"))
            .unwrap_or(false),
        "test binary name must be product_install_postgres[-hash]"
    );
    assert!(exec_ok(&test_bin), "test binary must be executable");
    let debug = root.join("target").join("debug");
    let server = std::fs::canonicalize(PathBuf::from(env!("CARGO_BIN_EXE_erpx-server")))
        .expect("server binary must canonicalize");
    assert!(
        server.parent() == Some(debug.as_path()),
        "server binary must be under target/debug"
    );
    assert!(
        server
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name_ok(name, "erpx-server"))
            .unwrap_or(false),
        "server binary name must be erpx-server[-hash]"
    );
    assert!(exec_ok(&server), "server binary must be executable");
    let pg = outer_pg();
    assert!(
        std::env::var_os("PATH").is_some_and(|value| !value.is_empty()),
        "PATH is required to locate python3"
    );
    let text = |path: &Path| path.to_str().expect("probe binary path must be utf8").to_owned();
    let mut cmd = Command::new("python3");
    cmd.arg(&script)
        .arg("--postgres-bin")
        .arg(text(&pg))
        .arg("--test-binary")
        .arg(text(&test_bin))
        .arg("--server-bin")
        .arg(text(&server))
        .arg("--timeout")
        .arg(INNER_TIMEOUT_SECS.to_string())
        .current_dir(&root)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in ["PATH", "HOME", "TMPDIR"] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    {
        use std::os::unix::process::CommandExt as _;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().expect("probe python3 must spawn");
    let (out_tx, out_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let out_pipe = child.stdout.take().expect("probe stdout must be piped");
    std::thread::spawn(move || {
        let mut pipe = out_pipe;
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        let _ = out_tx.send(buf);
    });
    let (err_tx, err_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let err_pipe = child.stderr.take().expect("probe stderr must be piped");
    std::thread::spawn(move || {
        let mut pipe = err_pipe;
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        let _ = err_tx.send(buf);
    });
    const TERM: i32 = 15;
    const KILL: i32 = 9;
    let total = INNER_TIMEOUT_SECS + GRACE_SECS;
    let mut timed_out = false;
    let mut status = wait_for(&mut child, total);
    if status.is_none() {
        timed_out = true;
        let pid = child.id();
        let _ = sig_group(pid, TERM);
        status = wait_for(&mut child, 120);
        if status.is_none() {
            let _ = sig_group(pid, KILL);
            status = wait_for(&mut child, 10);
        }
    }
    let stdout = out_rx.recv_timeout(Duration::from_secs(10)).unwrap_or_default();
    let stderr = err_rx.recv_timeout(Duration::from_secs(10)).unwrap_or_default();
    let stdout = String::from_utf8_lossy(&stdout);
    let stderr = String::from_utf8_lossy(&stderr);
    assert!(
        !timed_out,
        "outer probe timed out after {total}s plus bounded signal grace\n{stdout}\n{stderr}"
    );
    let status = status.expect("probe child status after exit");
    assert!(
        status.success(),
        "outer probe failed ({status})\n{stdout}\n{stderr}"
    );
    assert_eq!(
        stdout
            .lines()
            .filter(|line| *line == "product install probe: PASS")
            .count(),
        1,
        "outer probe must print exactly one PASS line\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.lines().any(|line| line
            == "product install probe: running only product_install_via_probe for 18 product(s)"),
        "outer probe must run all 18 canonical products\n{stdout}\n{stderr}"
    );
}

#[test]
fn product_install_via_probe() {
    const ENV: [&str; 5] = [
        INNER_ENV,
        "ERPX_PRODUCT_PROBE_SOCKET",
        "ERPX_PRODUCT_PROBE_PORT",
        "ERPX_PRODUCT_PROBE_PRODUCTS",
        "ERPX_SERVER_BIN",
    ];
    if ENV.iter().all(|&name| std::env::var_os(name).is_none()) {
        outer_probe();
        return;
    }
    assert!(
        ENV.iter()
            .all(|&name| std::env::var_os(name).is_some_and(|value| !value.is_empty())),
        "probe environment must be complete when a probe variable is present"
    );
    assert!(
        std::env::var(INNER_ENV).as_deref() == Ok(INNER_TEST),
        "{INNER_ENV} must equal {INNER_TEST}; malformed probe environment fails closed"
    );
    inner_probe();
}

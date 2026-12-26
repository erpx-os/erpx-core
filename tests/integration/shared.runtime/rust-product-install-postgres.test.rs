use erpx_catalog::{
    Dependency, Ed25519Trust, Error as CatalogError, FileStore, Manifest, Migration, ProductId,
    Registry, RegistryStore, RingSeal, SealKey, SealPort as _, Surface, TrustError, TrustPort,
    TrustSnapshot, TrustedEntry, Version, WorkflowRef, package_digest, sign,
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
        "SELECT rolcanlogin,rolsuper,rolcreatedb,rolcreaterole,rolbypassrls FROM pg_roles WHERE rolname=$1",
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
    assert!(
        !migration.get::<bool, _>("rolcreaterole"),
        "probe migration role must not hold rolcreaterole"
    );
    assert!(
        !migration.get::<bool, _>("rolbypassrls"),
        "probe migration role must not hold rolbypassrls"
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
    let mut found: Vec<String> = rows
        .iter()
        .map(|row| row.get::<String, _>("rolname"))
        .collect();
    found.sort();
    let mut want = app_roles;
    want.sort();
    assert_eq!(found, want, "probe app roles must match the selected products");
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
    let mut found: Vec<String> = base_rows
        .iter()
        .map(|row| row.get::<String, _>("rolname"))
        .collect();
    found.sort();
    let mut want = base_roles;
    want.sort();
    assert_eq!(
        found, want,
        "probe baseline roles must be erpx_probe_app and erpx_probe_jobs"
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
    signing_key: SealKey,
    version: Version,
    workflow_version: i64,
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

#[allow(clippy::too_many_arguments)]
fn write_fixture(
    dir: &Path,
    product: &str,
    roots: &[&str],
    socket: &Path,
    port: u16,
    database: &str,
    version: Version,
    workflow_version: i64,
    command_id: String,
    signing_key: Option<SealKey>,
    registry_path: &Path,
) -> Fixture {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).expect("probe fixture directory must be created");
    let key = signing_key
        .unwrap_or_else(|| RingSeal.generate().expect("probe signing key must generate"));
    let package = if version == Version::new(1, 0, 0) {
        format!("probe-package:{product}\n").into_bytes()
    } else {
        format!("probe-package:{product}:{version}\n").into_bytes()
    };
    let digest = package_digest(&package);
    let mut manifest = Manifest {
        schema: 1,
        product_id: ProductId::new(product.to_owned()).unwrap(),
        owner: format!("{product}-team"),
        publisher: "ERPX".to_owned(),
        version,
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
        default_workflow: Some(WorkflowRef::new("approve", workflow_version).unwrap()),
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
        registry: registry_path.to_path_buf(),
        command_id,
        digest,
        signing_key: key,
        version,
        workflow_version,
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

fn rollback_args(
    product: &str,
    trust: &Path,
    databases: &Path,
    registry: &Path,
    command_id: &str,
) -> Vec<String> {
    let text = |path: &Path| path.to_str().expect("probe fixture path must be utf8").to_owned();
    vec![
        "product-rollback".to_owned(),
        "--product".to_owned(),
        product.to_owned(),
        "--trust".to_owned(),
        text(trust),
        "--database-manifest".to_owned(),
        text(databases),
        "--holding".to_owned(),
        HOLDING.to_owned(),
        "--company".to_owned(),
        COMPANY.to_owned(),
        "--registry".to_owned(),
        text(registry),
        "--command-id".to_owned(),
        command_id.to_owned(),
    ]
}

fn with_holding(mut args: Vec<String>, holding: &str) -> Vec<String> {
    let index = args
        .iter()
        .position(|arg| arg == "--holding")
        .expect("probe rollback args must carry a holding");
    args[index + 1] = holding.to_owned();
    args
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

async fn run_rollback(bin: PathBuf, args: Vec<String>) -> std::process::Output {
    tokio::task::spawn_blocking(move || {
        Command::new(bin)
            .args(&args)
            .env_clear()
            .output()
            .expect("product-rollback spawn failed")
    })
    .await
    .expect("product-rollback task failed")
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

fn scope_path(registry: &Path) -> PathBuf {
    let mut path = registry.as_os_str().to_owned();
    path.push(".scope.json");
    PathBuf::from(path)
}

fn rollback_pending_path(registry: &Path, command_id: &str) -> PathBuf {
    let mut path = registry.as_os_str().to_owned();
    path.push(format!(".{command_id}.rollback.pending.json"));
    PathBuf::from(path)
}

fn file_bytes(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

fn registry_snapshot(fixture: &Fixture) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    (
        file_bytes(&fixture.registry),
        file_bytes(&scope_path(&fixture.registry)),
    )
}

fn qident(name: &str) -> String {
    assert!(
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
        "probe identifier must be normalized lowercase: {name}"
    );
    format!("\"{name}\"")
}

fn qlit(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn assert_receipt(output: &std::process::Output, fixture: &Fixture, product: &str, outcome: &str) {
    let value = receipt(output);
    let version = fixture.version.to_string();
    assert_eq!(value["product"], product, "receipt product");
    assert_eq!(value["version"], version.as_str(), "receipt version");
    assert_eq!(value["holding"], HOLDING, "receipt holding");
    assert_eq!(value["company"], COMPANY, "receipt company");
    assert_eq!(value["outcome"], outcome, "receipt outcome");
    assert_eq!(value["workflow"], "approve", "receipt workflow");
    assert_eq!(
        value["workflow_version"], fixture.workflow_version,
        "receipt workflow version"
    );
    assert_eq!(value["command_id"], fixture.command_id, "receipt command id");
    assert_eq!(
        value["registry_digest"], fixture.digest,
        "receipt registry digest"
    );
}

#[allow(clippy::too_many_arguments)]
fn assert_rollback_receipt(
    output: &std::process::Output,
    target: &Fixture,
    product: &str,
    outcome: &str,
    workflow: &str,
    workflow_version: i64,
    command_id: &str,
) {
    let value = receipt(output);
    let version = target.version.to_string();
    assert_eq!(value["product"], product, "rollback receipt product");
    assert_eq!(value["version"], version.as_str(), "rollback receipt version");
    assert_eq!(value["holding"], HOLDING, "rollback receipt holding");
    assert_eq!(value["company"], COMPANY, "rollback receipt company");
    assert_eq!(value["operation"], "rollback", "rollback receipt operation");
    assert_eq!(value["outcome"], outcome, "rollback receipt outcome");
    assert_eq!(value["workflow"], workflow, "rollback receipt workflow");
    assert_eq!(
        value["workflow_version"], workflow_version,
        "rollback receipt workflow version"
    );
    assert_eq!(value["command_id"], command_id, "rollback receipt command id");
    assert_eq!(
        value["registry_digest"], target.digest,
        "rollback receipt registry digest"
    );
}

fn assert_no_pending(fixture: &Fixture) {
    let mut pending_os = fixture.registry.as_os_str().to_owned();
    pending_os.push(format!(".{}.pending.json", fixture.command_id));
    let pending = PathBuf::from(pending_os);
    assert!(!pending.exists(), "no pending file may remain after install");
    let base = fixture
        .registry
        .parent()
        .expect("probe registry must have a parent directory");
    let stray: Vec<String> = std::fs::read_dir(base)
        .expect("probe fixture directory must be readable")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".pending.json"))
        .collect();
    assert!(stray.is_empty(), "no pending file may remain: {stray:?}");
}

async fn selection_rows(
    pool: &DatabasePool,
    product: &str,
) -> Vec<(String, String, String, i64, String)> {
    sqlx::query_as(
        "SELECT company_id,product,workflow,version,origin FROM default_workflow_selections WHERE company_id=$1 AND product=$2",
    )
    .bind(COMPANY)
    .bind(product)
    .fetch_all(pool.raw())
    .await
    .expect("default workflow selection must be readable as app role")
}

async fn assert_selection(pool: &DatabasePool, product: &str) {
    let rows = selection_rows(pool, product).await;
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

async fn set_selection(
    pool: &DatabasePool,
    product: &str,
    workflow: &str,
    version: i64,
    origin: &str,
) {
    let updated = sqlx::query(
        "UPDATE default_workflow_selections SET workflow=$3,version=$4,origin=$5 WHERE company_id=$1 AND product=$2",
    )
    .bind(COMPANY)
    .bind(product)
    .bind(workflow)
    .bind(version)
    .bind(origin)
    .execute(pool.raw())
    .await
    .expect("probe selection must be updated");
    assert_eq!(
        updated.rows_affected(),
        1,
        "probe selection update must touch one row"
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Tok {
    L,
    R,
    Word,
    Str,
    Ident,
    Num,
    Other,
}

fn bool_flat(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut toks: Vec<(Tok, String)> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '(' {
            toks.push((Tok::L, "(".to_owned()));
            i += 1;
        } else if c == ')' {
            toks.push((Tok::R, ")".to_owned()));
            i += 1;
        } else if c == '\'' || c == '"' {
            let quoted = c == '"';
            let start = i;
            i += 1;
            while i < chars.len() {
                if chars[i] == c {
                    if i + 1 < chars.len() && chars[i + 1] == c {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            toks.push((
                if quoted { Tok::Ident } else { Tok::Str },
                chars[start..i].iter().collect(),
            ));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$')
            {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            if (text == "E" || text == "e") && i < chars.len() && chars[i] == '\'' {
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\\' {
                        i += 2;
                    } else if chars[i] == '\'' {
                        if i + 1 < chars.len() && chars[i + 1] == '\'' {
                            i += 2;
                        } else {
                            i += 1;
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                toks.push((Tok::Str, chars[start..i].iter().collect::<String>()));
            } else {
                toks.push((Tok::Word, text));
            }
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '.' || chars[i] == '_')
            {
                i += 1;
            }
            toks.push((Tok::Num, chars[start..i].iter().collect()));
        } else if "+-*/<>=~!@#%^&|:?".contains(c) {
            let start = i;
            while i < chars.len() && "+-*/<>=~!@#%^&|:?".contains(chars[i]) {
                i += 1;
            }
            toks.push((Tok::Other, chars[start..i].iter().collect()));
        } else if c == '$' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                i += 1;
            }
            toks.push((Tok::Other, chars[start..i].iter().collect()));
        } else {
            toks.push((Tok::Other, c.to_string()));
            i += 1;
        }
    }
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for (idx, (kind, _)) in toks.iter().enumerate() {
        match kind {
            Tok::L => stack.push(idx),
            Tok::R => {
                let Some(open) = stack.pop() else {
                    return s.to_owned();
                };
                pairs.push((open, idx));
            }
            _ => {}
        }
    }
    if !stack.is_empty() {
        return s.to_owned();
    }
    let top_op = |open: usize, close: usize| -> u8 {
        let mut depth = 0i32;
        let mut case = 0i32;
        let mut between = 0i32;
        let mut and = false;
        let mut or = false;
        let mut comma = false;
        for (kind, text) in &toks[open + 1..close] {
            match kind {
                Tok::L => depth += 1,
                Tok::R => depth -= 1,
                Tok::Word if text.eq_ignore_ascii_case("case") => case += 1,
                Tok::Word if text.eq_ignore_ascii_case("end") => case = (case - 1).max(0),
                Tok::Word if depth == 0 && case == 0 => {
                    if text.eq_ignore_ascii_case("between") {
                        between += 1;
                    } else if text.eq_ignore_ascii_case("and") {
                        if between > 0 {
                            between -= 1;
                        } else {
                            and = true;
                        }
                    } else if text.eq_ignore_ascii_case("or") {
                        or = true;
                    }
                }
                Tok::Other if text == "," && depth == 0 && case == 0 => comma = true,
                _ => {}
            }
        }
        if comma || (and && or) {
            0
        } else if or {
            2
        } else if and {
            1
        } else {
            0
        }
    };
    let ctx_at = |idx: usize| -> (i32, i32) {
        let mut depth = 0i32;
        let mut case = 0i32;
        for (kind, text) in &toks[..idx] {
            match kind {
                Tok::L => depth += 1,
                Tok::R => depth -= 1,
                Tok::Word if text.eq_ignore_ascii_case("case") => case += 1,
                Tok::Word if text.eq_ignore_ascii_case("end") => {
                    case = (case - 1).max(0)
                }
                _ => {}
            }
        }
        (depth, case)
    };
    let between_at = |idx: usize| -> bool {
        let (at_depth, at_case) = ctx_at(idx);
        let mut depth = 0i32;
        let mut case = 0i32;
        let mut pending = 0i32;
        for (kind, text) in &toks[..idx] {
            match kind {
                Tok::L => depth += 1,
                Tok::R => depth -= 1,
                Tok::Word if text.eq_ignore_ascii_case("case") => case += 1,
                Tok::Word if text.eq_ignore_ascii_case("end") => {
                    case = (case - 1).max(0)
                }
                Tok::Word if depth == at_depth && case == at_case => {
                    if text.eq_ignore_ascii_case("between") {
                        pending += 1;
                    } else if text.eq_ignore_ascii_case("and") && pending > 0 {
                        pending -= 1;
                    }
                }
                Tok::Other if text == "," && depth == at_depth && case == at_case => {
                    pending = 0;
                }
                _ => {}
            }
        }
        pending > 0
    };
    let prev_ok = |open: usize, op: u8| -> bool {
        if open == 0 {
            return true;
        }
        let (kind, text) = &toks[open - 1];
        match kind {
            Tok::L => true,
            Tok::Other => text == "," || text == "[",
            Tok::Word => {
                if ["case", "when", "then", "else"]
                    .iter()
                    .any(|w| text.eq_ignore_ascii_case(*w))
                {
                    true
                } else if text.eq_ignore_ascii_case("and") {
                    op == 1 && !between_at(open - 1)
                } else if text.eq_ignore_ascii_case("or") {
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    };
    let next_ok = |close: usize, op: u8| -> bool {
        let idx = close + 1;
        let Some((kind, text)) = toks.get(idx) else {
            return true;
        };
        match kind {
            Tok::R => true,
            Tok::Other => text == "," || text == "]",
            Tok::Word => {
                if ["when", "then", "else", "end"]
                    .iter()
                    .any(|w| text.eq_ignore_ascii_case(*w))
                {
                    true
                } else if text.eq_ignore_ascii_case("and") {
                    op == 1 && !between_at(idx)
                } else if text.eq_ignore_ascii_case("or") {
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    };
    let mut drop = vec![false; toks.len()];
    for (open, close) in pairs {
        let op = top_op(open, close);
        if op == 0 {
            continue;
        }
        if prev_ok(open, op) && next_ok(close, op) {
            drop[open] = true;
            drop[close] = true;
        }
    }
    let mut out = String::new();
    let mut prev: Option<Tok> = None;
    for (idx, (kind, text)) in toks.iter().enumerate() {
        if drop[idx] {
            continue;
        }
        if let Some(p) = prev {
            let pword = matches!(p, Tok::Word | Tok::Num | Tok::Str | Tok::Ident);
            let wordlike = matches!(kind, Tok::Word | Tok::Num | Tok::Str | Tok::Ident);
            if (pword && wordlike)
                || (p == Tok::Word && *kind == Tok::L)
                || (p == Tok::R && wordlike)
            {
                out.push(' ');
            }
        }
        out.push_str(text);
        prev = Some(*kind);
    }
    out
}

#[test]
fn bool_flat_cases() {
    let keep = [
        "active AND (a AND b) IS TRUE",
        "(a AND b) IS TRUE",
        "x AND (a OR b) IS FALSE",
        "(a AND b)=flag",
        "flag=(a AND b)",
        "x OR (a OR b) AND y",
        "x AND (a OR b) OR c",
        "(a OR b) AND c",
        "x AND (a OR b)",
        "x AND (a OR b AND c)",
        "(a AND b OR c) AND d",
        "NOT (a AND b)",
        "x AND NOT (a OR b)",
        "(a AND b)::bool",
        "(a AND b)[1]",
        "v BETWEEN lo AND (a AND b)",
        "v BETWEEN (a AND b) AND hi",
        "x AND (a AND b,c)",
        "CASE WHEN (a OR b) AND c THEN d ELSE e END",
        "CASE WHEN x THEN (a OR b) AND d ELSE e END",
        "(CASE WHEN a THEN b ELSE c END) AND d",
        "f (v BETWEEN lo AND (a AND b))",
    ];
    for input in keep {
        assert_eq!(bool_flat(input), input, "must keep grouping: {input}");
    }
    let flat = [
        ("a AND (b AND c)", "a AND b AND c"),
        ("(a AND b) AND c", "a AND b AND c"),
        ("a AND (b AND c) AND d", "a AND b AND c AND d"),
        ("a OR (b OR c)", "a OR b OR c"),
        ("(a OR b) OR c", "a OR b OR c"),
        ("x OR (a AND b)", "x OR a AND b"),
        ("x OR (a AND b) AND y", "x OR a AND b AND y"),
        ("(a AND b) OR c", "a AND b OR c"),
        ("x AND (a AND b) OR c", "x AND a AND b OR c"),
        ("(a AND b) AND (c AND d)", "a AND b AND c AND d"),
        ("((a AND b))", "(a AND b)"),
        ("CHECK ((a AND b) AND c)", "CHECK (a AND b AND c)"),
        (
            "candidate AND (band AND brand)",
            "candidate AND band AND brand",
        ),
        ("x AND ((a AND b) AND c)", "x AND a AND b AND c"),
        (
            "CASE WHEN (a AND b) THEN c ELSE d END",
            "CASE WHEN a AND b THEN c ELSE d END",
        ),
        (
            "CASE WHEN x THEN (a AND b) ELSE c END",
            "CASE WHEN x THEN a AND b ELSE c END",
        ),
        (
            "x AND (CASE WHEN a THEN b OR c END AND d)",
            "x AND CASE WHEN a THEN b OR c END AND d",
        ),
        ("arr[(a AND b)]", "arr[a AND b]"),
        ("ARRAY[(a OR b), c]", "ARRAY[a OR b,c]"),
        ("f((a AND b))", "f (a AND b)"),
        (
            "v BETWEEN lo AND ((a AND b))",
            "v BETWEEN lo AND (a AND b)",
        ),
        (
            "x AND ('(a AND b)' = y AND z)",
            "x AND '(a AND b)'=y AND z",
        ),
        (
            "CASE (a AND b) WHEN TRUE THEN c END",
            "CASE a AND b WHEN TRUE THEN c END",
        ),
        (
            "x BETWEEN lo AND hi AND (a AND b)",
            "x BETWEEN lo AND hi AND a AND b",
        ),
        ("a AND (b AND c IS TRUE)", "a AND b AND c IS TRUE"),
    ];
    for (input, want) in flat {
        assert_eq!(bool_flat(input), want, "must flatten safely: {input}");
    }
}

async fn integrity_digest(pool: &DatabasePool) -> (usize, i64, String, Vec<String>) {
    let tables: Vec<(String, String)> = sqlx::query_as(
        "SELECT schemaname,tablename FROM pg_tables WHERE schemaname NOT IN ('pg_catalog','information_schema') ORDER BY 1,2",
    )
    .fetch_all(pool.raw())
    .await
    .expect("probe user tables must be readable");
    let mut lines: Vec<String> = Vec::new();
    let mut rows: i64 = 0;
    for (schema, table) in &tables {
        let row = sqlx::query(AssertSqlSafe(format!(
            "SELECT count(*) AS n,md5(coalesce(string_agg(md5(t::text),'' ORDER BY md5(t::text)),'<empty>')) AS h FROM {}.{} t",
            qident(schema),
            qident(table)
        )))
        .fetch_one(pool.raw())
        .await
        .expect("probe table digest must be readable");
        let count: i64 = row.get::<i64, _>("n");
        rows += count;
        lines.push(format!(
            "{schema}.{table}|{count}|{}",
            row.get::<String, _>("h")
        ));
    }
    let cols: Vec<(
        String,
        String,
        String,
        i32,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
    )> = sqlx::query_as(
        "SELECT table_schema,table_name,column_name,ordinal_position,data_type,udt_schema,udt_name,is_nullable,coalesce(column_default,'<none>'),coalesce(character_maximum_length::text,'<null>'),coalesce(character_octet_length::text,'<null>'),coalesce(numeric_precision::text,'<null>'),coalesce(numeric_scale::text,'<null>'),coalesce(datetime_precision::text,'<null>') FROM information_schema.columns WHERE table_schema NOT IN ('pg_catalog','information_schema') ORDER BY 1,2,4",
    )
    .fetch_all(pool.raw())
    .await
    .expect("probe column fingerprint must be readable");
    for (schema, table, col, pos, kind, udt_schema, udt, nullable, default, maxlen, octlen, prec, scale, dtprec) in &cols {
        lines.push(format!(
            "col|{schema}.{table}|{col}|{pos}|{kind}|{udt_schema}.{udt}|{nullable}|{default}|{maxlen}|{octlen}|{prec}|{scale}|{dtprec}"
        ));
    }
    let cons: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT constraint_schema,table_schema,table_name,constraint_name,constraint_type FROM information_schema.table_constraints WHERE constraint_schema NOT IN ('pg_catalog','information_schema') AND table_schema NOT IN ('pg_catalog','information_schema') ORDER BY 1,2,3,4,5",
    )
    .fetch_all(pool.raw())
    .await
    .expect("probe constraint fingerprint must be readable");
    for (cschema, schema, table, name, kind) in &cons {
        lines.push(format!("con|{cschema}.{schema}.{table}|{name}|{kind}"));
    }
    let kcu: Vec<(String, String, String, String, String, i32)> = sqlx::query_as(
        "SELECT constraint_schema,constraint_name,table_schema,table_name,column_name,ordinal_position FROM information_schema.key_column_usage WHERE constraint_schema NOT IN ('pg_catalog','information_schema') AND table_schema NOT IN ('pg_catalog','information_schema') ORDER BY 1,2,3,4,6,5",
    )
    .fetch_all(pool.raw())
    .await
    .expect("probe key column fingerprint must be readable");
    for (cschema, name, schema, table, col, pos) in &kcu {
        lines.push(format!("kcu|{cschema}.{name}|{schema}.{table}|{col}|{pos}"));
    }
    let ccu: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT constraint_schema,constraint_name,table_schema,table_name,column_name FROM information_schema.constraint_column_usage WHERE constraint_schema NOT IN ('pg_catalog','information_schema') AND table_schema NOT IN ('pg_catalog','information_schema') ORDER BY 1,2,3,4,5",
    )
    .fetch_all(pool.raw())
    .await
    .expect("probe constraint column fingerprint must be readable");
    for (cschema, name, schema, table, col) in &ccu {
        lines.push(format!("ccu|{cschema}.{name}|{schema}.{table}|{col}"));
    }
    let chk: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT n.nspname,c.conname,pg_get_constraintdef(c.oid) FROM pg_catalog.pg_constraint c LEFT JOIN pg_catalog.pg_class t ON t.oid=c.conrelid LEFT JOIN pg_catalog.pg_type ty ON ty.oid=c.contypid JOIN pg_catalog.pg_namespace n ON n.oid=coalesce(t.relnamespace,ty.typnamespace) WHERE c.contype='c' AND n.nspname NOT IN ('pg_catalog','information_schema') ORDER BY 1,2",
    )
    .fetch_all(pool.raw())
    .await
    .expect("probe check constraint fingerprint must be readable");
    for (cschema, name, clause) in &chk {
        lines.push(format!("chk|{cschema}.{name}|{}", bool_flat(clause)));
    }
    let idx: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT schemaname,tablename,indexname,indexdef FROM pg_indexes WHERE schemaname NOT IN ('pg_catalog','information_schema') ORDER BY 1,2,3",
    )
    .fetch_all(pool.raw())
    .await
    .expect("probe index fingerprint must be readable");
    for (schema, table, name, def) in &idx {
        lines.push(format!("idx|{schema}.{table}|{name}|{def}"));
    }
    let seqs: Vec<(String, String, String, String, String, String, String, String, String)> = sqlx::query_as(
        "SELECT s.sequence_schema,s.sequence_name,s.data_type,coalesce(s.start_value::text,'<null>'),coalesce(s.minimum_value::text,'<null>'),coalesce(s.maximum_value::text,'<null>'),coalesce(s.increment::text,'<null>'),coalesce(ps.seqcache::text,'<null>'),s.cycle_option FROM information_schema.sequences s JOIN pg_catalog.pg_class c ON c.relname=s.sequence_name AND c.relkind='S' JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace AND n.nspname=s.sequence_schema JOIN pg_catalog.pg_sequence ps ON ps.seqrelid=c.oid WHERE s.sequence_schema NOT IN ('pg_catalog','information_schema') ORDER BY 1,2",
    )
    .fetch_all(pool.raw())
    .await
    .expect("probe sequence metadata must be readable");
    for (schema, seq, kind, start, min, max, inc, cache, cycle) in &seqs {
        let state = sqlx::query(AssertSqlSafe(format!(
            "SELECT last_value::text AS lv,is_called AS ic FROM {}.{}",
            qident(schema),
            qident(seq)
        )))
        .fetch_one(pool.raw())
        .await
        .expect("probe sequence state must be readable");
        lines.push(format!(
            "seq|{schema}.{seq}|{}|{}|{kind}|{start}|{min}|{max}|{inc}|{cache}|{cycle}",
            state.get::<String, _>("lv"),
            state.get::<bool, _>("ic")
        ));
    }
    let digest: String = sqlx::query_scalar(
        "SELECT md5(coalesce(string_agg(line,'' ORDER BY line),'<none>')) FROM unnest($1::text[]) AS line",
    )
    .bind(&lines)
    .fetch_one(pool.raw())
    .await
    .expect("probe integrity digest must be computed");
    (tables.len(), rows, digest, lines)
}

fn assert_scope(fixture: &Fixture, product: &str) {
    let raw = std::fs::read_to_string(scope_path(&fixture.registry))
        .expect("registry scope must be written");
    let scope: Value = serde_json::from_str(&raw).expect("registry scope must be json");
    let entries = scope["entries"].as_array().expect("registry scope entries");
    assert_eq!(entries.len(), 1, "registry scope holds one entry");
    let entry = &entries[0];
    let version = fixture.version.to_string();
    assert_eq!(entry["holding"], HOLDING, "scope holding");
    assert_eq!(entry["company"], COMPANY, "scope company");
    assert_eq!(entry["product"], product, "scope product");
    assert_eq!(entry["version"], version.as_str(), "scope version");
    assert_eq!(entry["digest"], fixture.digest, "scope digest");
    assert_eq!(entry["command_id"], fixture.command_id, "scope command id");
}

fn assert_scope_entry(
    registry: &Path,
    product: &str,
    version: &str,
    digest: &str,
    command_id: &str,
) {
    let raw = std::fs::read_to_string(scope_path(registry))
        .expect("registry scope must be written");
    let scope: Value = serde_json::from_str(&raw).expect("registry scope must be json");
    let entries = scope["entries"].as_array().expect("registry scope entries");
    assert_eq!(entries.len(), 1, "registry scope holds one entry");
    let entry = &entries[0];
    assert_eq!(entry["holding"], HOLDING, "scope holding");
    assert_eq!(entry["company"], COMPANY, "scope company");
    assert_eq!(entry["product"], product, "scope product");
    assert_eq!(entry["version"], version, "scope version");
    assert_eq!(entry["digest"], digest, "scope digest");
    assert_eq!(entry["command_id"], command_id, "scope command id");
}

fn load_registry_at(path: &Path) -> Registry {
    FileStore::new(path)
        .load()
        .expect("probe registry must load")
        .expect("probe registry must exist")
}

fn assert_active_at(path: &Path, product: &str, version: Version) {
    let product_id = ProductId::new(product.to_owned()).expect("probe product id must be valid");
    let registry = load_registry_at(path);
    assert_eq!(
        registry.active_version(&product_id),
        Some(version),
        "probe registry active version"
    );
}

fn assert_target_at(path: &Path, product: &str, version: Option<Version>) {
    let product_id = ProductId::new(product.to_owned()).expect("probe product id must be valid");
    let registry = load_registry_at(path);
    assert_eq!(
        registry
            .rollback_target(&product_id)
            .map(|manifest| manifest.version),
        version,
        "probe registry rollback target"
    );
}

struct ProbeTrust(Ed25519Trust);

impl TrustPort for ProbeTrust {
    fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
        self.0.verify(manifest)
    }
}

fn trust_from_file(path: &Path) -> ProbeTrust {
    let raw = std::fs::read_to_string(path).expect("probe trust config must be readable");
    let snapshot: Value = serde_json::from_str(&raw).expect("probe trust config must be json");
    let issued_at_unix = snapshot["issued_at_unix"]
        .as_u64()
        .expect("probe trust issued_at_unix must be present");
    let max_age_secs = snapshot["max_age_secs"]
        .as_u64()
        .expect("probe trust max_age_secs must be present");
    let entries = snapshot["entries"]
        .as_array()
        .expect("probe trust entries must be present");
    let mut trusted = Vec::with_capacity(entries.len());
    for entry in entries {
        let text = |field: &str| {
            entry[field]
                .as_str()
                .unwrap_or_else(|| panic!("probe trust entry {field} must be present"))
                .to_owned()
        };
        let product_id = ProductId::new(text("product_id")).expect("probe trust product must parse");
        let mut trusted_entry = TrustedEntry::new(
            text("publisher"),
            text("owner"),
            product_id,
            &text("public_key_hex"),
        )
        .expect("probe trust entry must parse");
        if entry["revoked"].as_bool() == Some(true) {
            trusted_entry = trusted_entry.revoked();
        }
        if let Some(expires_at) = entry["expires_at_unix"].as_u64() {
            trusted_entry = trusted_entry.expires_at(expires_at);
        }
        trusted.push(trusted_entry);
    }
    ProbeTrust(
        Ed25519Trust::from_snapshot(
            TrustSnapshot::new(trusted, issued_at_unix, max_age_secs),
            now_secs(),
        )
        .expect("probe trust snapshot must be fresh"),
    )
}

async fn run_pg_tool(tool: PathBuf, args: Vec<String>) -> std::process::Output {
    assert!(exec_ok(&tool), "probe PostgreSQL tool must be executable");
    tokio::task::spawn_blocking(move || {
        Command::new(tool)
            .args(&args)
            .env_clear()
            .output()
            .expect("probe PostgreSQL tool spawn failed")
    })
    .await
    .expect("probe PostgreSQL tool task failed")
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
) -> usize {
    let roots = canonical_product_modules(product).expect("canonical product roots");
    let dir = std::env::temp_dir().join(format!("erpx-product-probe-{product}-{token}"));
    let registry_path = dir.join("registry.json");
    let fixture = write_fixture(
        &dir,
        product,
        roots,
        socket,
        port,
        name,
        Version::new(1, 0, 0),
        3,
        format!("probe-{product}-{token}"),
        None,
        &registry_path,
    );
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
        !scope_path(&fixture.registry).exists(),
        "empty registry denial must not write scope"
    );
    assert_no_pending(&fixture);
    seed_registry(&fixture, roots);
    let app_role = format!("erpx_probe_{product}_app");
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE {} OWNER {} TEMPLATE template0",
        qident(name),
        qident(MIGRATION)
    )))
    .execute(&mut *admin)
    .await
    .unwrap();
    sqlx::raw_sql(AssertSqlSafe(format!(
        "REVOKE CONNECT ON DATABASE {} FROM PUBLIC; GRANT CONNECT,TEMPORARY ON DATABASE {} TO {}; COMMENT ON DATABASE {} IS {}",
        qident(name),
        qident(name),
        qident(&app_role),
        qident(name),
        qlit(lease)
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
        "ALTER DEFAULT PRIVILEGES FOR ROLE {} IN SCHEMA public GRANT SELECT,INSERT,UPDATE,DELETE ON TABLES TO {}; ALTER DEFAULT PRIVILEGES FOR ROLE {} IN SCHEMA public GRANT USAGE,SELECT ON SEQUENCES TO {}; GRANT USAGE ON SCHEMA public TO {}",
        qident(MIGRATION),
        qident(&app_role),
        qident(MIGRATION),
        qident(&app_role),
        qident(&app_role)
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
    let before = registry_snapshot(&fixture);
    assert!(
        before.0.is_some() && before.1.is_some(),
        "registry and scope must exist before the migration-role denial"
    );
    assert_active_at(&fixture.registry, product, Version::new(1, 0, 0));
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
    assert_eq!(
        registry_snapshot(&fixture),
        before,
        "migration-role denial must not mutate registry or scope bytes"
    );
    assert_active_at(&fixture.registry, product, Version::new(1, 0, 0));
    assert_selection(&app_pool, product).await;
    assert_no_pending(&fixture);
    let upgrade_dir = dir.join("upgrade");
    let upgrade = write_fixture(
        &upgrade_dir,
        product,
        roots,
        socket,
        port,
        name,
        Version::new(2, 0, 0),
        3,
        format!("probe-{product}-{token}-v2"),
        Some(fixture.signing_key.clone()),
        &fixture.registry,
    );
    let upgraded_output = run_install(
        bin.to_path_buf(),
        install_args(&upgrade, product, &upgrade.databases),
    )
    .await;
    assert_receipt(&upgraded_output, &upgrade, product, "already_default");
    assert_scope(&upgrade, product);
    assert_no_pending(&upgrade);
    assert_selection(&app_pool, product).await;
    assert_active_at(&fixture.registry, product, Version::new(2, 0, 0));
    let product_id = ProductId::new(product.to_owned()).expect("probe product id must be valid");
    let clone_path = dir.join("registry-clone.json");
    std::fs::copy(&fixture.registry, &clone_path).expect("probe registry clone must be written");
    let revoked_text =
        std::fs::read_to_string(&upgrade.trust).expect("probe upgrade trust must be readable");
    let mut revoked_json: Value =
        serde_json::from_str(&revoked_text).expect("probe upgrade trust must be json");
    revoked_json["entries"][0]["revoked"] = json!(true);
    let revoked_trust_path = dir.join("trust-revoked.json");
    std::fs::write(&revoked_trust_path, revoked_json.to_string())
        .expect("probe revoked trust must be written");
    let revoked_trust = trust_from_file(&revoked_trust_path);
    let mut clone_registry = load_registry_at(&clone_path);
    let clone_before = file_bytes(&clone_path);
    assert_eq!(
        clone_registry.rollback(&revoked_trust, &product_id),
        Err(CatalogError::Trust(TrustError::Revoked)),
        "revoked trust must deny rollback"
    );
    assert_eq!(
        file_bytes(&clone_path),
        clone_before,
        "revoked rollback denial must not mutate the cloned registry"
    );
    assert_active_at(&clone_path, product, Version::new(2, 0, 0));
    assert_active_at(&fixture.registry, product, Version::new(2, 0, 0));
    let sentinel = sqlx::query(
        "INSERT INTO default_workflow_selections (company_id,product,workflow,version,origin,created_at,updated_at) VALUES ($1,$2,'approve',3,'default',1700000000,1700000000)",
    )
    .bind("company-probe-sentinel")
    .bind(product)
    .execute(migration_pool.raw())
    .await
    .expect("probe sentinel must be inserted before dump");
    assert_eq!(
        sentinel.rows_affected(),
        1,
        "probe sentinel must insert exactly one row"
    );
    let snapshot = selection_rows(&app_pool, product).await;
    let pre_dump = integrity_digest(&migration_pool).await;
    assert!(
        pre_dump.0 > 0 && pre_dump.1 >= 2,
        "probe restore digest must be non-vacuous: tables={} rows={}",
        pre_dump.0,
        pre_dump.1
    );
    let extensions: Vec<(String, String)> =
        sqlx::query_as("SELECT extname,extversion FROM pg_extension ORDER BY extname")
            .fetch_all(migration_pool.raw())
            .await
            .expect("probe source extensions must be readable");
    assert!(
        !extensions.is_empty(),
        "probe source database must report its extensions before dump"
    );
    let migration_super: bool =
        sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname=$1")
            .bind(MIGRATION)
            .fetch_one(&mut *admin)
            .await
            .expect("probe migration superuser flag must be readable");
    if !migration_super {
        let untrusted: Vec<String> = sqlx::query_scalar(
            "SELECT e.extname FROM pg_extension e LEFT JOIN pg_available_extension_versions ae ON ae.name=e.extname AND ae.version=e.extversion WHERE e.extname<>'plpgsql' AND (ae.name IS NULL OR NOT ae.trusted) ORDER BY e.extname",
        )
        .fetch_all(migration_pool.raw())
        .await
        .expect("probe source extension trust must be readable");
        assert!(
            untrusted.is_empty(),
            "untrusted extensions cannot restore as the non-superuser migration role: {untrusted:?}"
        );
    }
    let pg_bin = outer_pg();
    let dump_path = dir.join("probe.dump");
    let socket_text = socket
        .to_str()
        .expect("probe socket directory must be utf8")
        .to_owned();
    let port_text = port.to_string();
    let dump_file = dump_path
        .to_str()
        .expect("probe dump path must be utf8")
        .to_owned();
    let dumped = run_pg_tool(
        pg_bin.join("pg_dump"),
        vec![
            "--format".to_owned(),
            "custom".to_owned(),
            "--file".to_owned(),
            dump_file.clone(),
            "--host".to_owned(),
            socket_text.clone(),
            "--port".to_owned(),
            port_text.clone(),
            "--username".to_owned(),
            MIGRATION.to_owned(),
            "--dbname".to_owned(),
            name.to_owned(),
        ],
    )
    .await;
    assert!(
        dumped.status.success(),
        "pg_dump must succeed: {}",
        String::from_utf8_lossy(&dumped.stderr)
    );
    let dump_len = std::fs::metadata(&dump_path)
        .expect("probe dump must exist")
        .len();
    assert!(dump_len > 0, "probe dump must not be empty");
    let restored = format!("{name}r");
    assert!(
        restored.len() <= 63,
        "probe restored database name must fit identifier limits"
    );
    let restore_lease = format!("erpx-product-probe-restore:{token}");
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE {} OWNER {} TEMPLATE template0",
        qident(&restored),
        qident(MIGRATION)
    )))
    .execute(&mut *admin)
    .await
    .unwrap();
    sqlx::raw_sql(AssertSqlSafe(format!(
        "REVOKE CONNECT ON DATABASE {} FROM PUBLIC; GRANT CONNECT,TEMPORARY ON DATABASE {} TO {}; COMMENT ON DATABASE {} IS {}",
        qident(&restored),
        qident(&restored),
        qident(&app_role),
        qident(&restored),
        qlit(&restore_lease)
    )))
    .execute(&mut *admin)
    .await
    .unwrap();
    let restore_migration_pool = connect_pool(
        &DatabaseConfig::from_options(options(socket, port, MIGRATION, &restored)).unwrap(),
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
        .push(restore_migration_pool.clone());
    sqlx::raw_sql(AssertSqlSafe(format!(
        "ALTER DEFAULT PRIVILEGES FOR ROLE {} IN SCHEMA public GRANT SELECT,INSERT,UPDATE,DELETE ON TABLES TO {}; ALTER DEFAULT PRIVILEGES FOR ROLE {} IN SCHEMA public GRANT USAGE,SELECT ON SEQUENCES TO {}; GRANT USAGE ON SCHEMA public TO {}",
        qident(MIGRATION),
        qident(&app_role),
        qident(MIGRATION),
        qident(&app_role),
        qident(&app_role)
    )))
    .execute(restore_migration_pool.raw())
    .await
    .unwrap();
    let restored_dump = run_pg_tool(
        pg_bin.join("pg_restore"),
        vec![
            "--no-owner".to_owned(),
            "--exit-on-error".to_owned(),
            "--host".to_owned(),
            socket_text,
            "--port".to_owned(),
            port_text,
            "--username".to_owned(),
            MIGRATION.to_owned(),
            "--dbname".to_owned(),
            restored.clone(),
            dump_file,
        ],
    )
    .await;
    assert!(
        restored_dump.status.success(),
        "pg_restore must succeed: {}",
        String::from_utf8_lossy(&restored_dump.stderr)
    );
    std::fs::remove_file(&dump_path).expect("probe dump must be removed after use");
    let restore_app_pool = connect_pool(
        &DatabaseConfig::from_options(options(socket, port, &app_role, &restored)).unwrap(),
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
        .push(restore_app_pool.clone());
    let restored_digest = integrity_digest(&restore_migration_pool).await;
    if (restored_digest.0, restored_digest.1, &restored_digest.2)
        != (pre_dump.0, pre_dump.1, &pre_dump.2)
    {
        eprintln!(
            "DIGEST_DIFF lines pre={} restored={}",
            pre_dump.3.len(),
            restored_digest.3.len()
        );
        let mut shown = 0;
        for (before, after) in pre_dump.3.iter().zip(restored_digest.3.iter()) {
            if before != after && shown < 10 {
                eprintln!("DIGEST_DIFF pre={before} restored={after}");
                shown += 1;
            }
        }
    }
    assert_eq!(
        (restored_digest.0, restored_digest.1, restored_digest.2),
        (pre_dump.0, pre_dump.1, pre_dump.2.clone()),
        "restored integrity digest must match the pre-dump digest"
    );
    assert_eq!(
        selection_rows(&restore_app_pool, product).await,
        snapshot,
        "restored selection must match the pre-dump snapshot"
    );
    let restored_extensions: Vec<(String, String)> =
        sqlx::query_as("SELECT extname,extversion FROM pg_extension ORDER BY extname")
            .fetch_all(restore_migration_pool.raw())
            .await
            .expect("restored extensions must be readable");
    assert_eq!(
        restored_extensions, extensions,
        "restored extensions must match the pre-dump snapshot"
    );
    let source_digest = integrity_digest(&migration_pool).await;
    assert_eq!(
        (source_digest.0, source_digest.1, source_digest.2),
        (pre_dump.0, pre_dump.1, pre_dump.2.clone()),
        "restore must not mutate the source digest"
    );
    let good_trust = trust_from_file(&upgrade.trust);
    let scope_before_rollback = file_bytes(&scope_path(&fixture.registry));
    assert!(
        scope_before_rollback.is_some(),
        "probe scope must exist before library rollback"
    );
    let mut registry = load_registry_at(&fixture.registry);
    let rolled_back = registry
        .rollback(&good_trust, &product_id)
        .expect("probe rollback must succeed with good trust");
    assert_eq!(
        rolled_back.version,
        Version::new(1, 0, 0),
        "probe rollback must return v1"
    );
    FileStore::new(&fixture.registry)
        .save(&registry)
        .expect("probe rollback must persist");
    assert_active_at(&fixture.registry, product, Version::new(1, 0, 0));
    let mut reloaded = load_registry_at(&fixture.registry);
    assert_eq!(
        reloaded.rollback(&good_trust, &product_id),
        Err(CatalogError::NothingToRollBack(product_id.clone())),
        "second rollback must report nothing to roll back"
    );
    let scope_raw = std::fs::read_to_string(scope_path(&fixture.registry))
        .expect("probe registry scope must be readable after rollback");
    let scope_json: Value =
        serde_json::from_str(&scope_raw).expect("probe registry scope must be json");
    let scope_version = scope_json["entries"][0]["version"]
        .as_str()
        .expect("probe scope version must be present")
        .to_owned();
    assert_eq!(
        file_bytes(&scope_path(&fixture.registry)),
        scope_before_rollback,
        "library rollback must not rewrite scope; only a full product-install rollback writes scope"
    );
    assert_selection(&app_pool, product).await;
    assert_eq!(scope_version, "2.0.0", "probe scope must stay at v2 after rollback");
    let reinstall = write_fixture(
        &dir.join("reinstall-v2"),
        product,
        roots,
        socket,
        port,
        name,
        Version::new(2, 0, 0),
        3,
        format!("probe-{product}-{token}-v2-again"),
        Some(fixture.signing_key.clone()),
        &fixture.registry,
    );
    let reinstall_output = run_install(
        bin.to_path_buf(),
        install_args(&reinstall, product, &reinstall.databases),
    )
    .await;
    assert_receipt(&reinstall_output, &reinstall, product, "already_default");
    assert_scope(&reinstall, product);
    assert_no_pending(&reinstall);
    assert_active_at(&fixture.registry, product, Version::new(2, 0, 0));
    assert_target_at(&fixture.registry, product, Some(Version::new(1, 0, 0)));
    assert_selection(&app_pool, product).await;
    let v3 = write_fixture(
        &dir.join("v3"),
        product,
        roots,
        socket,
        port,
        name,
        Version::new(3, 0, 0),
        3,
        format!("probe-{product}-{token}-v3"),
        Some(fixture.signing_key.clone()),
        &fixture.registry,
    );
    let v3_output = run_install(
        bin.to_path_buf(),
        install_args(&v3, product, &v3.databases),
    )
    .await;
    assert_receipt(&v3_output, &v3, product, "already_default");
    assert_scope(&v3, product);
    assert_no_pending(&v3);
    assert_active_at(&fixture.registry, product, Version::new(3, 0, 0));
    assert_target_at(&fixture.registry, product, Some(Version::new(2, 0, 0)));
    assert_selection(&app_pool, product).await;
    let v4 = write_fixture(
        &dir.join("v4"),
        product,
        roots,
        socket,
        port,
        name,
        Version::new(4, 0, 0),
        3,
        format!("probe-{product}-{token}-v4"),
        Some(fixture.signing_key.clone()),
        &fixture.registry,
    );
    let v4_output = run_install(
        bin.to_path_buf(),
        install_args(&v4, product, &v4.databases),
    )
    .await;
    assert_receipt(&v4_output, &v4, product, "already_default");
    assert_scope(&v4, product);
    assert_no_pending(&v4);
    assert_active_at(&fixture.registry, product, Version::new(4, 0, 0));
    assert_target_at(&fixture.registry, product, Some(Version::new(3, 0, 0)));
    assert_selection(&app_pool, product).await;
    let denied_command = format!("probe-{product}-{token}-rollback-denied");
    let before_denied = registry_snapshot(&fixture);
    let selection_before_denied = selection_rows(&app_pool, product).await;
    let denied_rollback = run_rollback(
        bin.to_path_buf(),
        rollback_args(
            product,
            &revoked_trust_path,
            &v4.databases,
            &fixture.registry,
            &denied_command,
        ),
    )
    .await;
    assert!(
        !denied_rollback.status.success(),
        "revoked trust must deny product-rollback"
    );
    let stderr = String::from_utf8_lossy(&denied_rollback.stderr);
    assert!(
        stderr.contains("PRODUCT_ROLLBACK_UNVERIFIED"),
        "revoked rollback must report unverified: {stderr}"
    );
    assert_eq!(
        registry_snapshot(&fixture),
        before_denied,
        "denied rollback must not mutate registry or scope"
    );
    assert_eq!(
        selection_rows(&app_pool, product).await,
        selection_before_denied,
        "denied rollback must not mutate the selection"
    );
    assert_active_at(&fixture.registry, product, Version::new(4, 0, 0));
    assert_target_at(&fixture.registry, product, Some(Version::new(3, 0, 0)));
    assert_no_pending(&fixture);
    set_selection(&app_pool, product, "custom", 2, "published").await;
    let preserved_command = format!("probe-{product}-{token}-rollback-v3");
    let preserved_args = rollback_args(
        product,
        &v3.trust,
        &v3.databases,
        &fixture.registry,
        &preserved_command,
    );
    let preserved_output = run_rollback(bin.to_path_buf(), preserved_args.clone()).await;
    assert_rollback_receipt(
        &preserved_output,
        &v3,
        product,
        "preserved",
        "custom",
        2,
        &preserved_command,
    );
    assert_eq!(
        selection_rows(&app_pool, product).await,
        vec![(
            COMPANY.to_owned(),
            product.to_owned(),
            "custom".to_owned(),
            2,
            "published".to_owned()
        )],
        "published selection must survive rollback unchanged"
    );
    assert_active_at(&fixture.registry, product, Version::new(3, 0, 0));
    assert_target_at(&fixture.registry, product, Some(Version::new(2, 0, 0)));
    assert_scope_entry(
        &fixture.registry,
        product,
        "3.0.0",
        &v3.digest,
        &preserved_command,
    );
    assert_no_pending(&fixture);
    let selection_before_replay = selection_rows(&app_pool, product).await;
    let replay_output = run_rollback(bin.to_path_buf(), preserved_args).await;
    assert_rollback_receipt(
        &replay_output,
        &v3,
        product,
        "preserved",
        "custom",
        2,
        &preserved_command,
    );
    assert_eq!(
        selection_rows(&app_pool, product).await,
        selection_before_replay,
        "replayed rollback must not mutate the selection"
    );
    assert_active_at(&fixture.registry, product, Version::new(3, 0, 0));
    assert_target_at(&fixture.registry, product, Some(Version::new(2, 0, 0)));
    assert_scope_entry(
        &fixture.registry,
        product,
        "3.0.0",
        &v3.digest,
        &preserved_command,
    );
    assert_no_pending(&fixture);
    set_selection(&app_pool, product, "approve", 2, "default").await;
    let cas_command = format!("probe-{product}-{token}-rollback-v2");
    let cas_output = run_rollback(
        bin.to_path_buf(),
        rollback_args(
            product,
            &reinstall.trust,
            &reinstall.databases,
            &fixture.registry,
            &cas_command,
        ),
    )
    .await;
    assert_rollback_receipt(
        &cas_output,
        &reinstall,
        product,
        "installed",
        "approve",
        3,
        &cas_command,
    );
    assert_selection(&app_pool, product).await;
    assert_active_at(&fixture.registry, product, Version::new(2, 0, 0));
    assert_target_at(&fixture.registry, product, Some(Version::new(1, 0, 0)));
    assert_scope_entry(
        &fixture.registry,
        product,
        "2.0.0",
        &reinstall.digest,
        &cas_command,
    );
    assert_no_pending(&fixture);
    let default_command = format!("probe-{product}-{token}-rollback-v1");
    let default_args = rollback_args(
        product,
        &fixture.trust,
        &fixture.databases,
        &fixture.registry,
        &default_command,
    );
    let default_output = run_rollback(bin.to_path_buf(), default_args.clone()).await;
    assert_rollback_receipt(
        &default_output,
        &fixture,
        product,
        "already_default",
        "approve",
        3,
        &default_command,
    );
    assert_selection(&app_pool, product).await;
    assert_active_at(&fixture.registry, product, Version::new(1, 0, 0));
    assert_target_at(&fixture.registry, product, None);
    assert_scope_entry(
        &fixture.registry,
        product,
        "1.0.0",
        &fixture.digest,
        &default_command,
    );
    assert_no_pending(&fixture);
    for (stale, stale_command) in [(&v3, &preserved_command), (&reinstall, &cas_command)] {
        let before_stale = registry_snapshot(&fixture);
        let selection_before_stale = selection_rows(&app_pool, product).await;
        let stale_output = run_rollback(
            bin.to_path_buf(),
            rollback_args(
                product,
                &stale.trust,
                &stale.databases,
                &fixture.registry,
                stale_command,
            ),
        )
        .await;
        assert!(
            !stale_output.status.success(),
            "stale recorded rollback must not reapply: {stale_command}"
        );
        let stderr = String::from_utf8_lossy(&stale_output.stderr);
        assert!(
            stderr.contains("PRODUCT_ROLLBACK_COMMAND_CONFLICT"),
            "stale recorded rollback must report command conflict: {stderr}"
        );
        assert_eq!(
            registry_snapshot(&fixture),
            before_stale,
            "stale recorded rollback must not mutate registry or scope"
        );
        assert_eq!(
            selection_rows(&app_pool, product).await,
            selection_before_stale,
            "stale recorded rollback must not mutate the selection"
        );
        assert_active_at(&fixture.registry, product, Version::new(1, 0, 0));
        assert_target_at(&fixture.registry, product, None);
    }
    assert_scope_entry(
        &fixture.registry,
        product,
        "1.0.0",
        &fixture.digest,
        &default_command,
    );
    assert_no_pending(&fixture);
    let before_wrong_holding = registry_snapshot(&fixture);
    let selection_before_wrong_holding = selection_rows(&app_pool, product).await;
    let wrong_holding_output = run_rollback(
        bin.to_path_buf(),
        with_holding(default_args.clone(), "h002"),
    )
    .await;
    assert!(
        !wrong_holding_output.status.success(),
        "wrong-holding replay must fail closed"
    );
    let stderr = String::from_utf8_lossy(&wrong_holding_output.stderr);
    assert!(
        stderr.contains("PRODUCT_ROLLBACK_REGISTRY_SCOPE_CONFLICT"),
        "wrong-holding replay must report scope conflict: {stderr}"
    );
    assert_eq!(
        registry_snapshot(&fixture),
        before_wrong_holding,
        "wrong-holding replay must not mutate registry or scope"
    );
    assert_eq!(
        selection_rows(&app_pool, product).await,
        selection_before_wrong_holding,
        "wrong-holding replay must not mutate the selection"
    );
    assert_no_pending(&fixture);
    let pending_path = rollback_pending_path(&fixture.registry, &default_command);
    let manifest_text = std::fs::read_to_string(&fixture.manifest)
        .expect("probe manifest must be readable");
    std::fs::write(
        &pending_path,
        json!({
            "format": 1,
            "operation": "rollback",
            "command_id": &default_command,
            "product": product,
            "version": "1.0.0",
            "digest": &fixture.digest,
            "holding": "h002",
            "company": COMPANY,
            "manifest": &manifest_text,
        })
        .to_string(),
    )
    .expect("probe rollback pending must be written");
    let before_pending = registry_snapshot(&fixture);
    let selection_before_pending = selection_rows(&app_pool, product).await;
    let pending_output = run_rollback(bin.to_path_buf(), default_args.clone()).await;
    assert!(
        !pending_output.status.success(),
        "pending-holding mismatch must fail closed"
    );
    let stderr = String::from_utf8_lossy(&pending_output.stderr);
    assert!(
        stderr.contains("PRODUCT_ROLLBACK_PENDING_CONFLICT"),
        "pending-holding mismatch must report pending conflict: {stderr}"
    );
    assert_eq!(
        registry_snapshot(&fixture),
        before_pending,
        "pending-holding mismatch must not mutate registry or scope"
    );
    assert_eq!(
        selection_rows(&app_pool, product).await,
        selection_before_pending,
        "pending-holding mismatch must not mutate the selection"
    );
    std::fs::remove_file(&pending_path).expect("probe rollback pending must be removed");
    assert_no_pending(&fixture);
    let scope_before_reuse = file_bytes(&scope_path(&fixture.registry))
        .expect("probe scope must exist before command-reuse craft");
    let mut scope_json: Value = serde_json::from_str(
        std::str::from_utf8(&scope_before_reuse).expect("probe scope must be utf8"),
    )
    .expect("probe scope must be json");
    scope_json["entries"][0]["version"] = json!("9.9.9");
    std::fs::write(scope_path(&fixture.registry), scope_json.to_string())
        .expect("probe scope command-reuse craft must be written");
    let before_reuse = registry_snapshot(&fixture);
    let selection_before_reuse = selection_rows(&app_pool, product).await;
    let reuse_output = run_rollback(bin.to_path_buf(), default_args.clone()).await;
    assert!(
        !reuse_output.status.success(),
        "scope command reuse must fail closed"
    );
    let stderr = String::from_utf8_lossy(&reuse_output.stderr);
    assert!(
        stderr.contains("PRODUCT_ROLLBACK_REGISTRY_SCOPE_CONFLICT"),
        "scope command reuse must report scope conflict: {stderr}"
    );
    assert_eq!(
        registry_snapshot(&fixture),
        before_reuse,
        "scope command reuse must not mutate registry or scope"
    );
    assert_eq!(
        selection_rows(&app_pool, product).await,
        selection_before_reuse,
        "scope command reuse must not mutate the selection"
    );
    std::fs::write(scope_path(&fixture.registry), &scope_before_reuse)
        .expect("probe scope must be restored");
    assert_scope_entry(
        &fixture.registry,
        product,
        "1.0.0",
        &fixture.digest,
        &default_command,
    );
    assert_no_pending(&fixture);
    let replay_output = run_rollback(bin.to_path_buf(), default_args).await;
    assert_rollback_receipt(
        &replay_output,
        &fixture,
        product,
        "already_default",
        "approve",
        3,
        &default_command,
    );
    assert_selection(&app_pool, product).await;
    assert_active_at(&fixture.registry, product, Version::new(1, 0, 0));
    assert_target_at(&fixture.registry, product, None);
    assert_scope_entry(
        &fixture.registry,
        product,
        "1.0.0",
        &fixture.digest,
        &default_command,
    );
    assert_no_pending(&fixture);
    println!("PRODUCT_PROBE_LIFECYCLE product={product} upgraded=2.0.0 rollback=1.0.0 scope_after_rollback={scope_version}");
    println!("PRODUCT_PROBE product={product} db={name} outcome=installed replay=already_default negative=denied real_rollback=1.0.0");
    println!(
        "PRODUCT_RESTORE product={product} tables={} rows={} digest={} verdict=match",
        pre_dump.0, pre_dump.1, pre_dump.2
    );
    1
}

async fn verify_reciprocal_product_roles(admin: &mut PgConnection, socket: &Path, port: u16) {
    let pair = [
        ("finance", "erpx_probe_finance_app"),
        ("crm", "erpx_probe_crm_app"),
    ];
    for (product, role) in pair {
        assert!(
            canonical_product_modules(product).is_some(),
            "reciprocal role {role} must be a canonical product"
        );
    }
    let roles: Vec<String> = pair.iter().map(|(_, role)| (*role).to_owned()).collect();
    let found = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM pg_roles WHERE rolname = ANY($1) AND rolcanlogin AND NOT rolsuper AND NOT rolcreatedb AND NOT rolcreaterole AND NOT rolbypassrls",
    )
    .bind(roles)
    .fetch_one(&mut *admin)
    .await
    .expect("reciprocal product roles must be queryable");
    assert_eq!(
        found, 2,
        "both existing reciprocal product roles must be provisioned login roles"
    );
    let token = token();
    let mut names = Vec::new();
    let mut leases = Vec::new();
    for (slot, (_, role)) in pair.iter().enumerate() {
        let suffix = if slot == 0 { "a" } else { "b" };
        let name = format!("erpx_probe_roles_{suffix}_{token}");
        assert!(
            name.len() <= 63,
            "reciprocal database name must fit identifier limits"
        );
        let lease = format!("erpx-product-probe-roles:{token}:{suffix}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE {} OWNER {} TEMPLATE template0",
            qident(&name),
            qident(MIGRATION)
        )))
        .execute(&mut *admin)
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE {} FROM PUBLIC; GRANT CONNECT,TEMPORARY ON DATABASE {} TO {}; COMMENT ON DATABASE {} IS {}",
            qident(&name),
            qident(&name),
            qident(*role),
            qident(&name),
            qlit(&lease)
        )))
        .execute(&mut *admin)
        .await
        .unwrap();
        names.push(name);
        leases.push(lease);
    }
    let mut migration_pools = Vec::new();
    for ((product, role), name) in pair.iter().zip(&names) {
        let pool = connect_pool(
            &DatabaseConfig::from_options(options(socket, port, MIGRATION, name)).unwrap(),
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(10),
            },
        )
        .await
        .unwrap();
        sqlx::query("CREATE TABLE arch03_role_sentinel (label text NOT NULL)")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO arch03_role_sentinel VALUES ($1)")
            .bind(format!("arch03-{product}-sentinel"))
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE ALL ON TABLE arch03_role_sentinel FROM PUBLIC; GRANT USAGE ON SCHEMA public TO {}; GRANT SELECT ON TABLE arch03_role_sentinel TO {}",
            qident(*role),
            qident(*role)
        )))
        .execute(pool.raw())
        .await
        .unwrap();
        migration_pools.push(pool);
    }
    for (role, name, want) in [
        (pair[0].1, &names[0], true),
        (pair[1].1, &names[0], false),
        (pair[0].1, &names[1], false),
        (pair[1].1, &names[1], true),
    ] {
        let can: bool = sqlx::query_scalar::<_, bool>(
            "SELECT has_database_privilege($1, $2, 'CONNECT')",
        )
        .bind(role)
        .bind(name)
        .fetch_one(&mut *admin)
        .await
        .expect("reciprocal database privilege must be queryable");
        assert_eq!(
            can, want,
            "reciprocal CONNECT privilege for {role} on {name} must be {want}"
        );
    }
    for (index, pool) in migration_pools.iter().enumerate() {
        for (role, want) in [(pair[0].1, index == 0), (pair[1].1, index == 1)] {
            let can: bool = sqlx::query_scalar::<_, bool>(
                "SELECT has_table_privilege($1, 'arch03_role_sentinel', 'SELECT')",
            )
            .bind(role)
            .fetch_one(pool.raw())
            .await
            .expect("reciprocal table privilege must be queryable");
            assert_eq!(
                can, want,
                "reciprocal SELECT privilege for {role} on {} must be {want}",
                names[index]
            );
        }
    }
    let mut app_pools = Vec::new();
    for ((product, role), name) in pair.iter().zip(&names) {
        let pool = connect_pool(
            &DatabaseConfig::from_options(options(socket, port, *role, name)).unwrap(),
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(10),
            },
        )
        .await
        .unwrap();
        let label: String = sqlx::query_scalar::<_, String>("SELECT label FROM arch03_role_sentinel")
            .fetch_one(pool.raw())
            .await
            .expect("own reciprocal sentinel must be readable");
        assert_eq!(
            label,
            format!("arch03-{product}-sentinel"),
            "own reciprocal sentinel must match {product}"
        );
        app_pools.push(pool);
    }
    for index in 0..2 {
        let cross_role = pair[index].1;
        let cross_name = &names[1 - index];
        match PgConnection::connect_with(&options(socket, port, cross_role, cross_name)).await {
            Ok(_) => panic!("reciprocal role {cross_role} must not connect to {cross_name}"),
            Err(error) => {
                assert!(
                    error.as_database_error().and_then(|e| e.code()).as_deref() == Some("42501")
                        || error.to_string().contains("permission denied"),
                    "reciprocal cross connect {cross_role} to {cross_name} must be denied: {error:?}"
                );
            }
        }
    }
    for pool in app_pools {
        pool.close().await;
    }
    for pool in migration_pools {
        pool.close().await;
    }
    drop_db(&mut *admin, &names[0], &leases[0]).await;
    drop_db(&mut *admin, &names[1], &leases[1]).await;
    println!(
        "PRODUCT_ROLES_RECIPROCAL products=finance,crm own=ok cross_connect=denied cross_table=denied"
    );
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
        match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE {}", qident(name))))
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

async fn drop_db_if_present(admin: &mut PgConnection, name: &str, lease: &str) {
    let present: Option<String> =
        sqlx::query_scalar("SELECT datname FROM pg_database WHERE datname=$1")
            .bind(name)
            .fetch_optional(&mut *admin)
            .await
            .expect("probe database presence must be queryable");
    if present.is_some() {
        drop_db(admin, name, lease).await;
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
        let pg_bin = outer_pg();
        assert!(
            exec_ok(&pg_bin.join("pg_dump")),
            "probe pg_dump must be executable before any product runs"
        );
        assert!(
            exec_ok(&pg_bin.join("pg_restore")),
            "probe pg_restore must be executable before any product runs"
        );
        let mut restores = 0usize;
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
            let restored = format!("{name}r");
            let restore_lease = format!("erpx-product-probe-restore:{token}");
            let restored_cleanup =
                run_guarded(drop_db_if_present(&mut admin, &restored, &restore_lease)).await;
            let cleanup = run_guarded(drop_db(&mut admin, &name, &lease)).await;
            let dir = std::env::temp_dir().join(format!("erpx-product-probe-{product}-{token}"));
            let _ = std::fs::remove_dir_all(&dir);
            match outcome {
                Err(panic) => {
                    if let Err(cleanup_panic) = restored_cleanup {
                        eprintln!(
                            "owned probe restored database cleanup failed after test panic: {}",
                            panic_text(&cleanup_panic)
                        );
                    }
                    if let Err(cleanup_panic) = cleanup {
                        eprintln!(
                            "owned probe database cleanup failed after test panic: {}",
                            panic_text(&cleanup_panic)
                        );
                    }
                    std::panic::resume_unwind(panic);
                }
                Ok(found) => match restored_cleanup {
                    Err(panic) => {
                        if let Err(cleanup_panic) = cleanup {
                            eprintln!(
                                "owned probe database cleanup failed after restored cleanup panic: {}",
                                panic_text(&cleanup_panic)
                            );
                        }
                        std::panic::resume_unwind(panic);
                    }
                    Ok(()) => {
                        if let Err(panic) = cleanup {
                            std::panic::resume_unwind(panic);
                        }
                        restores += found;
                    }
                },
            }
        }
        assert_eq!(
            restores,
            products.len(),
            "every selected product must complete exactly one confirmed lifecycle restore"
        );
        verify_reciprocal_product_roles(&mut admin, &socket, port).await;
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
            && [
                "postgres",
                "initdb",
                "pg_ctl",
                "psql",
                "pg_config",
                "pg_dump",
                "pg_restore",
            ]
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

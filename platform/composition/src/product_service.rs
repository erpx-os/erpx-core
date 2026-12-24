use erpx_catalog::{
    Error as CatalogError, FileStore, Manifest, ProductId, Receipt as RegistryReceipt, Registry,
    RegistryStore, StoreError, TrustPort,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseBinding, DatabaseConfig, DatabaseManifest, PgTransactionError, PoolLimits,
    connect_pool,
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use erpx_workflow_server::public::default_workflow::{Outcome, Selection};
use serde::{Deserialize, Serialize};
use sqlx::Connection;
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct Args {
    pub product: String,
    pub manifest: PathBuf,
    pub package: PathBuf,
    pub trust: PathBuf,
    pub listen: SocketAddr,
}

fn value(value: &str) -> bool {
    !value.is_empty() && !value.starts_with("--")
}

pub fn parse(arguments: &[String]) -> Result<Args, String> {
    let (product, manifest, package, trust, listen) = match arguments {
        [
            command,
            product_flag,
            product,
            manifest_flag,
            manifest,
            package_flag,
            package,
            trust_flag,
            trust,
            listen_flag,
            listen,
        ] if command == "product-api"
            && product_flag == "--product"
            && manifest_flag == "--manifest"
            && package_flag == "--package"
            && trust_flag == "--trust"
            && listen_flag == "--listen"
            && value(product)
            && value(manifest)
            && value(package)
            && value(trust)
            && value(listen) =>
        {
            (
                product.clone(),
                PathBuf::from(manifest),
                PathBuf::from(package),
                PathBuf::from(trust),
                listen.clone(),
            )
        }
        _ => return Err(crate::cli_usage()),
    };
    if !manifest.is_absolute() || !package.is_absolute() || !trust.is_absolute() {
        return Err("PRODUCT_PATH_NOT_ABSOLUTE".to_owned());
    }
    let listen = erpx_platform_runtime_server::public::validate_foundation_address(&listen)?;
    Ok(Args {
        product,
        manifest,
        package,
        trust,
        listen,
    })
}

fn verified_binding(
    manifest: &Manifest,
    policy: &erpx_platform_composition::catalog_verify::TrustedPolicy,
) -> Option<erpx_platform_composition::module_assembly::ApprovedBinding> {
    policy
        .approved_roots(&manifest.publisher, &manifest.owner, &manifest.product_id)
        .map(|roots| erpx_platform_composition::module_assembly::ApprovedBinding {
            product_id: manifest.product_id.as_str().to_owned(),
            modules: roots.iter().cloned().collect(),
        })
}

fn require_exact_roots(
    manifest: &Manifest,
    binding: Option<&erpx_platform_composition::module_assembly::ApprovedBinding>,
) -> Result<(), String> {
    let Some(binding) = binding else {
        return Ok(());
    };
    if binding.product_id != manifest.product_id.as_str() {
        return Err("PRODUCT_UNAPPROVED_MODULE".to_owned());
    }
    let approved: std::collections::BTreeSet<&str> =
        binding.modules.iter().map(String::as_str).collect();
    let declared: std::collections::BTreeSet<&str> = manifest
        .depends_on
        .iter()
        .map(|dependency| dependency.module.as_str())
        .collect();
    if approved.len() != binding.modules.len()
        || declared.len() != manifest.depends_on.len()
        || declared != approved {
        return Err("PRODUCT_UNAPPROVED_MODULE".to_owned());
    }
    Ok(())
}

fn resolve_verified(
    manifest: &Manifest,
    binding: Option<&erpx_platform_composition::module_assembly::ApprovedBinding>,
) -> Result<Vec<String>, String> {
    require_exact_roots(manifest, binding)?;
    let declared: Vec<&str> = manifest
        .depends_on
        .iter()
        .map(|dependency| dependency.module.as_str())
        .collect();
    let resolved = match binding {
        Some(binding) => erpx_platform_composition::module_assembly::resolve_bound_product_modules(
            manifest.product_id.as_str(),
            &declared,
            binding,
        ),
        None => erpx_platform_composition::module_assembly::resolve_product_modules(
            manifest.product_id.as_str(),
            &declared,
        ),
    };
    resolved.map_err(str::to_owned)
}

async fn standalone_admission_pool(
    manifest: &Manifest,
    trust: &dyn TrustPort,
    company: Option<&CompanyId>,
    database_manifest: Option<&Path>,
    holding: Option<&str>,
) -> Result<
    Option<(
        erpx_platform_composition::workflow_install::MandatoryWorkflowAdmission,
        erpx_platform_runtime_server::public::postgres::DatabasePool,
    )>,
    String,
> {
    let (Some(company), Some(database_manifest), Some(holding)) =
        (company, database_manifest, holding)
    else {
        return Ok(None);
    };
    let admission =
        erpx_platform_composition::workflow_install::MandatoryWorkflowAdmission::from_verified_manifest(
            trust,
            manifest,
            company,
        )
        .map_err(|error| error.code.to_owned())?;
    let raw = tokio::fs::read_to_string(database_manifest)
        .await
        .map_err(|_| "PRODUCT_API_DATABASE_MANIFEST_INVALID".to_owned())?;
    let document_manifest = DatabaseManifest::parse(&raw)
        .map_err(|_| "PRODUCT_API_DATABASE_MANIFEST_INVALID".to_owned())?;
    let document: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|_| "PRODUCT_API_DATABASE_MANIFEST_INVALID".to_owned())?;
    let configuration = product_database(
        &document_manifest,
        &document,
        holding,
        company.as_str(),
        manifest.product_id.as_str(),
        "PRODUCT_API_PRODUCT_DATABASE_MISMATCH",
        "PRODUCT_API_HOLDING_DATABASE_UNAVAILABLE",
    )?;
    let pool = connect_pool(
        &configuration,
        PoolLimits {
            max_connections: 4,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "PRODUCT_API_DATABASE_UNAVAILABLE".to_owned())?;
    Ok(Some((admission, pool)))
}

pub async fn run(arguments: &[String]) -> Result<(), String> {
    let args = parse(arguments)?;
    let (manifest, policy) =
        erpx_platform_composition::catalog_verify::verify_product_files_with_policy(
            &args.product,
            &args.manifest,
            &args.package,
            &args.trust,
        )?;
    let binding = verified_binding(&manifest, &policy);
    require_exact_roots(&manifest, binding.as_ref())?;
    let trust =
        erpx_platform_composition::workflow_install::SignedManifestTrust::new(policy.into_trust());
    let admission_pool = standalone_admission_pool(&manifest, &trust, None, None, None).await?;
    let declared: Vec<&str> = manifest
        .depends_on
        .iter()
        .map(|dependency| dependency.module.as_str())
        .collect();
    let router = match (&admission_pool, binding.as_ref()) {
        (Some((admission, pool)), binding) => {
            erpx_platform_composition::module_assembly::assemble_product_guarded(
                manifest.product_id.as_str(),
                &declared,
                binding,
                Arc::new(admission.clone()),
                pool.clone(),
            )
        }
        (None, Some(binding)) => {
            erpx_platform_composition::module_assembly::assemble_bound_for_product(
                manifest.product_id.as_str(),
                &declared,
                binding,
            )
        }
        (None, None) => erpx_platform_composition::module_assembly::assemble_for_product(
            manifest.product_id.as_str(),
            &declared,
        ),
    }
    .map_err(str::to_owned)?;
    let listener = tokio::net::TcpListener::bind(args.listen)
        .await
        .map_err(|_| "PRODUCT_API_LISTEN_FAILED".to_owned())?;
    eprintln!(
        "signed product {} {} listening on {}; readiness remains unavailable.",
        manifest.product_id, manifest.version, args.listen
    );
    let served = axum::serve(listener, router)
        .with_graceful_shutdown(crate::shutdown())
        .await
        .map_err(|_| "PRODUCT_API_HTTP_FAILED".to_owned());
    if let Some((_admission, pool)) = admission_pool {
        pool.close().await;
    }
    served
}

#[derive(Debug)]
pub struct InstallArgs {
    pub product: String,
    pub manifest: PathBuf,
    pub package: PathBuf,
    pub trust: PathBuf,
    pub database_manifest: PathBuf,
    pub holding: String,
    pub company: CompanyId,
    pub registry: PathBuf,
    pub command_id: String,
    pub host_major: u32,
}

fn valid_command_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.starts_with('.')
        && !value.ends_with('.')
        && !value.contains("..")
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn parse_install(arguments: &[String]) -> Result<InstallArgs, String> {
    let (
        product,
        manifest,
        package,
        trust,
        database_manifest,
        holding,
        company,
        registry,
        command_id,
        host_major,
    ) = match arguments {
        [
            command,
            product_flag,
            product,
            manifest_flag,
            manifest,
            package_flag,
            package,
            trust_flag,
            trust,
            database_flag,
            database_manifest,
            holding_flag,
            holding,
            company_flag,
            company,
            registry_flag,
            registry,
            command_flag,
            command_id,
        ] if command == "product-install"
            && product_flag == "--product"
            && manifest_flag == "--manifest"
            && package_flag == "--package"
            && trust_flag == "--trust"
            && database_flag == "--database-manifest"
            && holding_flag == "--holding"
            && company_flag == "--company"
            && registry_flag == "--registry"
            && command_flag == "--command-id"
            && value(product)
            && value(manifest)
            && value(package)
            && value(trust)
            && value(database_manifest)
            && value(holding)
            && value(company)
            && value(registry)
            && value(command_id) =>
        {
            (
                product.clone(),
                PathBuf::from(manifest),
                PathBuf::from(package),
                PathBuf::from(trust),
                PathBuf::from(database_manifest),
                holding.clone(),
                company.clone(),
                PathBuf::from(registry),
                command_id.clone(),
                None,
            )
        }
        [
            command,
            product_flag,
            product,
            manifest_flag,
            manifest,
            package_flag,
            package,
            trust_flag,
            trust,
            database_flag,
            database_manifest,
            holding_flag,
            holding,
            company_flag,
            company,
            registry_flag,
            registry,
            command_flag,
            command_id,
            host_flag,
            host_major,
        ] if command == "product-install"
            && product_flag == "--product"
            && manifest_flag == "--manifest"
            && package_flag == "--package"
            && trust_flag == "--trust"
            && database_flag == "--database-manifest"
            && holding_flag == "--holding"
            && company_flag == "--company"
            && registry_flag == "--registry"
            && command_flag == "--command-id"
            && host_flag == "--host-major"
            && value(product)
            && value(manifest)
            && value(package)
            && value(trust)
            && value(database_manifest)
            && value(holding)
            && value(company)
            && value(registry)
            && value(command_id)
            && value(host_major) =>
        {
            (
                product.clone(),
                PathBuf::from(manifest),
                PathBuf::from(package),
                PathBuf::from(trust),
                PathBuf::from(database_manifest),
                holding.clone(),
                company.clone(),
                PathBuf::from(registry),
                command_id.clone(),
                Some(host_major.clone()),
            )
        }
        _ => return Err(crate::cli_usage()),
    };
    if !manifest.is_absolute()
        || !package.is_absolute()
        || !trust.is_absolute()
        || !database_manifest.is_absolute()
        || !registry.is_absolute()
    {
        return Err("PRODUCT_PATH_NOT_ABSOLUTE".to_owned());
    }
    if !valid_command_id(&command_id) {
        return Err("PRODUCT_INSTALL_COMMAND_ID_INVALID".to_owned());
    }
    if HoldingId::new(holding.clone()).is_err() {
        return Err("PRODUCT_INSTALL_HOLDING_INVALID".to_owned());
    }
    let host_major = match host_major {
        None => 3,
        Some(raw) => raw
            .parse::<u32>()
            .ok()
            .filter(|major| *major > 0)
            .ok_or_else(|| "PRODUCT_INSTALL_HOST_MAJOR_INVALID".to_owned())?,
    };
    let company =
        CompanyId::new(company).map_err(|_| "PRODUCT_INSTALL_COMPANY_INVALID".to_owned())?;
    Ok(InstallArgs {
        product,
        manifest,
        package,
        trust,
        database_manifest,
        holding,
        company,
        registry,
        command_id,
        host_major,
    })
}

fn outcome_parts(outcome: &Outcome) -> (&'static str, &Selection) {
    match outcome {
        Outcome::Installed(selection) => ("installed", selection),
        Outcome::Preserved(selection) => ("preserved", selection),
        Outcome::AlreadyDefault(selection) => ("already_default", selection),
    }
}

async fn execute_install(
    pool: &erpx_platform_runtime_server::public::postgres::DatabasePool,
    expected_database: &str,
    trust: &erpx_platform_composition::workflow_install::SignedManifestTrust,
    manifest: &erpx_catalog::Manifest,
    args: &InstallArgs,
) -> Result<serde_json::Value, String> {
    const UNAVAILABLE: &str = "PRODUCT_INSTALL_DATABASE_UNAVAILABLE";
    const PERSISTENCE: &str = "WORKFLOW_INSTALL_PERSISTENCE_FAILED";
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| UNAVAILABLE.to_owned())?;
    let actual: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| UNAVAILABLE.to_owned())?;
    if actual != expected_database {
        return Err("PRODUCT_INSTALL_DATABASE_IDENTITY_MISMATCH".to_owned());
    }
    let schema_ready: bool =
        sqlx::query_scalar("SELECT to_regclass('public.default_workflow_selections') IS NOT NULL")
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| "PRODUCT_INSTALL_SCHEMA_UNAVAILABLE".to_owned())?;
    if !schema_ready {
        return Err("PRODUCT_INSTALL_SCHEMA_UNAVAILABLE".to_owned());
    }
    let mut transaction = connection
        .begin()
        .await
        .map_err(|_| PERSISTENCE.to_owned())?;
    let installed =
        erpx_platform_composition::workflow_install::install_signed_product_default_workflow(
            &mut transaction,
            trust,
            manifest,
            &args.company,
        )
        .await;
    match installed {
        Ok(outcome) => {
            transaction
                .commit()
                .await
                .map_err(|_| PERSISTENCE.to_owned())?;
            let (state, selection) = outcome_parts(&outcome);
            Ok(serde_json::json!({
                "product": manifest.product_id.to_string(),
                "version": manifest.version.to_string(),
                "holding": args.holding,
                "company": args.company.as_str(),
                "outcome": state,
                "workflow": selection.workflow,
                "workflow_version": selection.version,
            }))
        }
        Err(error) => {
            transaction
                .rollback()
                .await
                .map_err(|_| PERSISTENCE.to_owned())?;
            Err(match error {
                PgTransactionError::Business(error) => error.code.to_owned(),
                PgTransactionError::Persistence(_) => PERSISTENCE.to_owned(),
            })
        }
    }
}

const REGISTRY_UNAVAILABLE: &str = "PRODUCT_INSTALL_REGISTRY_UNAVAILABLE";
const PENDING_UNAVAILABLE: &str = "PRODUCT_INSTALL_PENDING_UNAVAILABLE";
const PENDING_INVALID: &str = "PRODUCT_INSTALL_PENDING_INVALID";
const PENDING_CONFLICT: &str = "PRODUCT_INSTALL_PENDING_CONFLICT";
const REGISTRY_PENDING: &str = "PRODUCT_INSTALL_REGISTRY_PENDING";
const WORKFLOW_PERSISTENCE_FAILED: &str = "WORKFLOW_INSTALL_PERSISTENCE_FAILED";
const SCOPE_INVALID: &str = "PRODUCT_INSTALL_REGISTRY_SCOPE_INVALID";
const SCOPE_CONFLICT: &str = "PRODUCT_INSTALL_REGISTRY_SCOPE_CONFLICT";
const SCOPE_UNAVAILABLE: &str = "PRODUCT_INSTALL_REGISTRY_SCOPE_UNAVAILABLE";
const DEFAULT_WORKFLOW_MISSING: &str = "WORKFLOW_INSTALL_DEFAULT_WORKFLOW_MISSING";

fn registry_code(error: &CatalogError) -> &'static str {
    match error {
        CatalogError::Trust(_) => "PRODUCT_INSTALL_UNVERIFIED",
        CatalogError::DuplicateInstall { .. } => "PRODUCT_INSTALL_DUPLICATE",
        CatalogError::IdentityConflict { .. } => "PRODUCT_INSTALL_IDENTITY_CONFLICT",
        CatalogError::CommandConflict(_) => "PRODUCT_INSTALL_COMMAND_CONFLICT",
        CatalogError::InvalidManifest(_) => "PRODUCT_INSTALL_MANIFEST_INVALID",
        _ => "PRODUCT_INSTALL_REGISTRY_DENIED",
    }
}

fn load_registry_snapshot(store: &FileStore, host_major: u32) -> Result<Registry, String> {
    match store.load() {
        Ok(Some(registry)) => Ok(registry),
        Ok(None) => Ok(Registry::new(host_major)),
        Err(_) => Err(REGISTRY_UNAVAILABLE.to_owned()),
    }
}

fn registry_preflight(
    registry: &Registry,
    trust: &dyn TrustPort,
    command_id: &str,
    manifest: &Manifest,
    scope: &Scope,
    args: &InstallArgs,
) -> Result<(), String> {
    if manifest.default_workflow.is_none() {
        return Err(DEFAULT_WORKFLOW_MISSING.to_owned());
    }
    check_scope(scope, args, manifest)?;
    let mut probe = registry.clone();
    probe
        .install(trust, command_id, manifest.clone())
        .map_err(|error| registry_code(&error).to_owned())?;
    probe
        .enable(trust, &manifest.product_id)
        .map_err(|error| registry_code(&error).to_owned())?;
    Ok(())
}

fn register_enabled(
    store: &FileStore,
    trust: &dyn TrustPort,
    command_id: &str,
    manifest: &Manifest,
    host_major: u32,
) -> Result<RegistryReceipt, String> {
    for _ in 0..3 {
        let mut registry = match store.load() {
            Ok(Some(registry)) => registry,
            Ok(None) => Registry::new(host_major),
            Err(StoreError::StaleWrite) => continue,
            Err(_) => return Err(REGISTRY_PENDING.to_owned()),
        };
        let receipt = registry
            .install(trust, command_id, manifest.clone())
            .map_err(|error| registry_code(&error).to_owned())?;
        registry
            .enable(trust, &manifest.product_id)
            .map_err(|error| registry_code(&error).to_owned())?;
        match store.save(&registry) {
            Ok(()) => return Ok(receipt),
            Err(StoreError::StaleWrite) => continue,
            Err(_) => return Err(REGISTRY_PENDING.to_owned()),
        }
    }
    Err(REGISTRY_PENDING.to_owned())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    format: u32,
    entries: Vec<ScopeEntry>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ScopeEntry {
    holding: String,
    company: String,
    product: String,
    version: String,
    digest: String,
    command_id: String,
}

fn scope_path(registry: &Path) -> PathBuf {
    let mut path = registry.as_os_str().to_owned();
    path.push(".scope.json");
    PathBuf::from(path)
}

fn read_scope(path: &Path) -> Result<Scope, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Scope {
                format: 1,
                entries: Vec::new(),
            });
        }
        Err(_) => return Err(SCOPE_INVALID.to_owned()),
    };
    if bytes.len() > 1_048_576 {
        return Err(SCOPE_INVALID.to_owned());
    }
    let scope: Scope = serde_json::from_slice(&bytes).map_err(|_| SCOPE_INVALID.to_owned())?;
    if scope.format != 1 {
        return Err(SCOPE_INVALID.to_owned());
    }
    for (index, entry) in scope.entries.iter().enumerate() {
        let valid = HoldingId::new(entry.holding.clone()).is_ok()
            && CompanyId::new(entry.company.clone()).is_ok()
            && ProductId::new(entry.product.clone()).is_ok()
            && !entry.version.is_empty()
            && !entry.digest.is_empty()
            && valid_command_id(&entry.command_id)
            && !scope.entries[..index].iter().any(|prior| {
                prior.holding == entry.holding
                    && prior.company == entry.company
                    && prior.product == entry.product
            });
        if !valid {
            return Err(SCOPE_INVALID.to_owned());
        }
    }
    Ok(scope)
}

fn check_scope(scope: &Scope, args: &InstallArgs, manifest: &Manifest) -> Result<(), String> {
    if let Some(entry) = scope
        .entries
        .iter()
        .find(|entry| entry.product == manifest.product_id.as_str())
    {
        let same_tenant = entry.holding == args.holding && entry.company == args.company.as_str();
        let matches = entry.version == manifest.version.to_string()
            && entry.digest == manifest.digest;
        if !same_tenant || (entry.command_id == args.command_id && !matches) {
            return Err(SCOPE_CONFLICT.to_owned());
        }
    }
    Ok(())
}

fn registry_lock(registry: &Path) -> std::io::Result<std::fs::File> {
    if let Some(parent) = registry
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut lock = registry.as_os_str().to_owned();
    lock.push(".lock");
    let lock = PathBuf::from(lock);
    match std::fs::symlink_metadata(&lock) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "registry lock path is not a regular file",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&lock)?;
    file.lock()?;
    Ok(file)
}

fn write_scope(registry: &Path, args: &InstallArgs, manifest: &Manifest) -> Result<(), String> {
    let _lock = registry_lock(registry).map_err(|_| SCOPE_UNAVAILABLE.to_owned())?;
    write_scope_locked(registry, args, manifest)
}

fn write_scope_locked(
    registry: &Path,
    args: &InstallArgs,
    manifest: &Manifest,
) -> Result<(), String> {
    let path = scope_path(registry);
    let mut scope = read_scope(&path)?;
    check_scope(&scope, args, manifest)?;
    let entry = ScopeEntry {
        holding: args.holding.clone(),
        company: args.company.as_str().to_owned(),
        product: manifest.product_id.as_str().to_owned(),
        version: manifest.version.to_string(),
        digest: manifest.digest.clone(),
        command_id: args.command_id.clone(),
    };
    if let Some(existing) = scope.entries.iter_mut().find(|existing| {
        existing.holding == entry.holding
            && existing.company == entry.company
            && existing.product == entry.product
    }) {
        *existing = entry;
    } else {
        scope.entries.push(entry);
    }
    let bytes = serde_json::to_vec(&scope).map_err(|_| SCOPE_UNAVAILABLE.to_owned())?;
    write_pending_atomic(&path, &bytes).map_err(|_| SCOPE_UNAVAILABLE.to_owned())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    format: u32,
    command_id: String,
    product: String,
    version: String,
    holding: String,
    company: String,
    manifest: String,
}

fn pending_path(registry: &Path, command_id: &str) -> PathBuf {
    let mut path = registry.as_os_str().to_owned();
    path.push(format!(".{command_id}.pending.json"));
    PathBuf::from(path)
}

fn pending_record(args: &InstallArgs, manifest: &Manifest) -> Result<Pending, String> {
    Ok(Pending {
        format: 1,
        command_id: args.command_id.clone(),
        product: manifest.product_id.as_str().to_owned(),
        version: manifest.version.to_string(),
        holding: args.holding.clone(),
        company: args.company.as_str().to_owned(),
        manifest: manifest
            .to_json()
            .map_err(|_| PENDING_UNAVAILABLE.to_owned())?,
    })
}

fn create_pending_temp(path: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..16 {
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let ticks = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0);
        let mut temp = path.as_os_str().to_owned();
        temp.push(format!(".tmp-{}-{ticks}-{next}", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&temp) {
            Ok(file) => return Ok((PathBuf::from(temp), file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "unique pending temp file unavailable",
    ))
}

fn write_pending(path: &Path, pending: &Pending) -> Result<(), String> {
    let bytes = serde_json::to_vec(pending).map_err(|_| PENDING_UNAVAILABLE.to_owned())?;
    write_pending_atomic(path, &bytes).map_err(|_| PENDING_UNAVAILABLE.to_owned())
}

fn write_pending_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent)?;
    }
    let (temp, mut file) = create_pending_temp(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    std::fs::rename(&temp, path)?;
    let directory = parent.unwrap_or_else(|| Path::new("."));
    if let Ok(directory) = std::fs::File::open(directory) {
        let _ = directory.sync_all();
    }
    Ok(())
}

fn read_pending(path: &Path) -> Result<Option<Pending>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(PENDING_INVALID.to_owned()),
    };
    if bytes.len() > 1_048_576 {
        return Err(PENDING_INVALID.to_owned());
    }
    let pending: Pending =
        serde_json::from_slice(&bytes).map_err(|_| PENDING_INVALID.to_owned())?;
    if pending.format != 1 {
        return Err(PENDING_INVALID.to_owned());
    }
    Ok(Some(pending))
}

fn check_pending(pending: &Pending, args: &InstallArgs, manifest: &Manifest) -> Result<(), String> {
    let matches = pending.command_id == args.command_id
        && pending.product == manifest.product_id.as_str()
        && pending.version == manifest.version.to_string()
        && pending.holding == args.holding
        && pending.company == args.company.as_str()
        && Manifest::from_json(&pending.manifest).is_ok_and(|stored| stored == *manifest);
    if matches {
        Ok(())
    } else {
        Err(PENDING_CONFLICT.to_owned())
    }
}

fn remove_pending(path: &Path) {
    let _ = std::fs::remove_file(path);
}

fn pending_retained(error: &str) -> bool {
    error == WORKFLOW_PERSISTENCE_FAILED
}

fn product_db_key(holding: &str, company: &str, product: &str) -> Option<String> {
    let key = format!("{holding}_{company}_{product}_DB")
        .to_uppercase()
        .replace('-', "_");
    let valid = (3..=61).contains(&key.len())
        && key.as_bytes()[0].is_ascii_uppercase()
        && key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    valid.then_some(key)
}

fn product_database(
    manifest: &DatabaseManifest,
    document: &serde_json::Value,
    holding: &str,
    company: &str,
    product: &str,
    mismatch: &str,
    unavailable: &str,
) -> Result<DatabaseConfig, String> {
    let holding_database = manifest
        .database(DatabaseBinding::HoldingWrite(holding.to_owned()))
        .map_err(|_| unavailable.to_owned())?;
    let Some(key) = product_db_key(holding, company, product) else {
        return Ok(holding_database);
    };
    let Some(entry) = document
        .get("databases")
        .and_then(|databases| databases.get(&key))
    else {
        return Ok(holding_database);
    };
    let explicit = entry
        .as_str()
        .ok_or_else(|| mismatch.to_owned())
        .and_then(|url| DatabaseConfig::from_url(url).map_err(|_| mismatch.to_owned()))?;
    let name = explicit
        .database_name()
        .ok_or_else(|| mismatch.to_owned())?;
    if holding_database.database_name() == Some(name) {
        return Err(mismatch.to_owned());
    }
    for binding in [DatabaseBinding::ControlWrite, DatabaseBinding::ControlRead] {
        let control = manifest
            .database(binding)
            .map_err(|_| mismatch.to_owned())?;
        if control.database_name() == Some(name) {
            return Err(mismatch.to_owned());
        }
    }
    Ok(explicit)
}

fn install_db(
    manifest: &DatabaseManifest,
    document: &serde_json::Value,
    args: &InstallArgs,
    product: &str,
) -> Result<DatabaseConfig, String> {
    product_database(
        manifest,
        document,
        &args.holding,
        args.company.as_str(),
        product,
        "PRODUCT_INSTALL_PRODUCT_DATABASE_MISMATCH",
        "PRODUCT_INSTALL_HOLDING_DATABASE_UNAVAILABLE",
    )
}

pub async fn run_install(arguments: &[String]) -> Result<(), String> {
    let args = parse_install(arguments)?;
    let (manifest, policy) =
        erpx_platform_composition::catalog_verify::verify_product_files_with_policy(
            &args.product,
            &args.manifest,
            &args.package,
            &args.trust,
        )?;
    erpx_platform_composition::workflow_install::require_signed_company(&manifest, &args.company)
        .map_err(|error| error.code.to_owned())?;
    let binding = verified_binding(&manifest, &policy);
    resolve_verified(&manifest, binding.as_ref())?;
    let trust =
        erpx_platform_composition::workflow_install::SignedManifestTrust::new(policy.into_trust());
    let store = FileStore::new(args.registry.clone());
    let snapshot = load_registry_snapshot(&store, args.host_major)?;
    let scope = read_scope(&scope_path(&args.registry))?;
    registry_preflight(&snapshot, &trust, &args.command_id, &manifest, &scope, &args)?;
    let pending_path = pending_path(&args.registry, &args.command_id);
    match read_pending(&pending_path)? {
        Some(pending) => check_pending(&pending, &args, &manifest)?,
        None => write_pending(&pending_path, &pending_record(&args, &manifest)?)?,
    }
    let raw = tokio::fs::read_to_string(&args.database_manifest)
        .await
        .map_err(|_| "PRODUCT_INSTALL_DATABASE_MANIFEST_INVALID".to_owned())?;
    let database_manifest = DatabaseManifest::parse(&raw)
        .map_err(|_| "PRODUCT_INSTALL_DATABASE_MANIFEST_INVALID".to_owned())?;
    let document: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|_| "PRODUCT_INSTALL_DATABASE_MANIFEST_INVALID".to_owned())?;
    let configuration = install_db(
        &database_manifest,
        &document,
        &args,
        manifest.product_id.as_str(),
    )?;
    let expected_database = configuration
        .database_name()
        .ok_or_else(|| "PRODUCT_INSTALL_HOLDING_DATABASE_UNAVAILABLE".to_owned())?
        .to_owned();
    let pool = connect_pool(
        &configuration,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "PRODUCT_INSTALL_DATABASE_UNAVAILABLE".to_owned())?;
    let outcome = execute_install(&pool, &expected_database, &trust, &manifest, &args).await;
    pool.close().await;
    let mut receipt = match outcome {
        Ok(receipt) => receipt,
        Err(error) => {
            if !pending_retained(&error) {
                remove_pending(&pending_path);
            }
            return Err(error);
        }
    };
    let registered = write_scope(&args.registry, &args, &manifest)
        .and_then(|()| register_enabled(&store, &trust, &args.command_id, &manifest, args.host_major));
    match registered {
        Ok(registered) => {
            remove_pending(&pending_path);
            if let Some(fields) = receipt.as_object_mut() {
                fields.insert("command_id".to_owned(), serde_json::json!(args.command_id));
                fields.insert(
                    "registry_digest".to_owned(),
                    serde_json::json!(registered.digest),
                );
            }
            println!("{receipt}");
            Ok(())
        }
        Err(error) => {
            eprintln!(
                "{}",
                serde_json::json!({
                    "outcome": "pending_registry",
                    "error": error,
                    "command_id": args.command_id,
                    "product": manifest.product_id.to_string(),
                    "version": manifest.version.to_string(),
                    "holding": args.holding,
                    "company": args.company.as_str(),
                })
            );
            Err(REGISTRY_PENDING.to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().copied().map(str::to_owned).collect()
    }

    fn valid() -> Vec<String> {
        args(&[
            "product-api",
            "--product",
            "finance",
            "--manifest",
            "/absolute/manifest.json",
            "--package",
            "/absolute/package.bin",
            "--trust",
            "/absolute/trust.json",
            "--listen",
            "127.0.0.1:43117",
        ])
    }

    #[test]
    fn parses_product_api() {
        let parsed = parse(&valid()).expect("product-api invocation");
        assert_eq!(parsed.product, "finance");
        assert_eq!(parsed.manifest, PathBuf::from("/absolute/manifest.json"));
        assert_eq!(parsed.package, PathBuf::from("/absolute/package.bin"));
        assert_eq!(parsed.trust, PathBuf::from("/absolute/trust.json"));
        assert_eq!(parsed.listen.to_string(), "127.0.0.1:43117");
    }

    #[tokio::test]
    async fn admission_pool_absent_inputs_stay_none() {
        let manifest = signed_manifest(Version::new(1, 0, 0));
        let trust = PublisherTrust;
        let pool = standalone_admission_pool(&manifest, &trust, None, None, None)
            .await
            .expect("absent admission inputs");
        assert!(pool.is_none());
    }

    #[tokio::test]
    async fn admission_pool_missing_database_manifest_fails() {
        let manifest = signed_manifest(Version::new(1, 0, 0));
        let trust = PublisherTrust;
        let company = CompanyId::new("company-1").expect("company");
        let error = standalone_admission_pool(
            &manifest,
            &trust,
            Some(&company),
            Some(Path::new("/absolute/missing-databases.json")),
            Some("h001"),
        )
        .await
        .expect_err("missing database manifest");
        assert_eq!(error, "PRODUCT_API_DATABASE_MANIFEST_INVALID");
    }

    #[test]
    fn rejects_relative_paths() {
        let mut invocation = valid();
        invocation[4] = "relative/manifest.json".to_owned();
        assert_eq!(
            parse(&invocation).expect_err("relative manifest"),
            "PRODUCT_PATH_NOT_ABSOLUTE"
        );
        let mut invocation = valid();
        invocation[8] = "relative/trust.json".to_owned();
        assert_eq!(
            parse(&invocation).expect_err("relative trust"),
            "PRODUCT_PATH_NOT_ABSOLUTE"
        );
    }

    #[test]
    fn rejects_malformed_product_api() {
        let cases: Vec<Vec<String>> = vec![
            args(&["product-api"]),
            args(&["product-api", "--product", "finance"]),
            {
                let mut invocation = valid();
                invocation.push("extra".to_owned());
                invocation
            },
            {
                let mut invocation = valid();
                invocation[1] = "--manifest".to_owned();
                invocation[3] = "--product".to_owned();
                invocation
            },
            {
                let mut invocation = valid();
                invocation[2] = "--manifest".to_owned();
                invocation
            },
        ];
        for case in &cases {
            assert_eq!(
                parse(case).expect_err("malformed invocation"),
                crate::cli_usage()
            );
        }
    }

    #[test]
    fn rejects_reserved_listen_port() {
        for listen in [
            "127.0.0.1:3000",
            "127.0.0.1:3001",
            "127.0.0.1:3100",
            "127.0.0.1:3101",
            "127.0.0.1:3103",
            "127.0.0.1:5432",
            "127.0.0.1:5433",
            "127.0.0.1:5435",
            "127.0.0.1:8080",
            "127.0.0.1:3200",
            "127.0.0.1:3299",
            "127.0.0.1:0",
            "192.168.1.5:43117",
        ] {
            let mut invocation = valid();
            invocation[10] = listen.to_owned();
            assert_eq!(
                parse(&invocation).expect_err("reserved port"),
                "DISPOSABLE_FOUNDATION_PORT_REQUIRED",
                "{listen}"
            );
        }
        let mut invocation = valid();
        invocation[10] = "localhost:43117".to_owned();
        assert_eq!(
            parse(&invocation).expect_err("non-loopback listen"),
            "EXPLICIT_LOOPBACK_ADDRESS_REQUIRED"
        );
    }

    fn valid_install() -> Vec<String> {
        args(&[
            "product-install",
            "--product",
            "finance",
            "--manifest",
            "/absolute/manifest.json",
            "--package",
            "/absolute/package.bin",
            "--trust",
            "/absolute/trust.json",
            "--database-manifest",
            "/absolute/databases.json",
            "--holding",
            "h001",
            "--company",
            "company-1",
            "--registry",
            "/absolute/registry.json",
            "--command-id",
            "install-2026-001",
        ])
    }

    #[test]
    fn parses_product_install_with_typed_company() {
        let parsed = parse_install(&valid_install()).expect("product-install invocation");
        assert_eq!(parsed.product, "finance");
        assert_eq!(parsed.manifest, PathBuf::from("/absolute/manifest.json"));
        assert_eq!(parsed.package, PathBuf::from("/absolute/package.bin"));
        assert_eq!(parsed.trust, PathBuf::from("/absolute/trust.json"));
        assert_eq!(
            parsed.database_manifest,
            PathBuf::from("/absolute/databases.json")
        );
        assert_eq!(parsed.holding, "h001");
        assert_eq!(parsed.company.as_str(), "company-1");
        assert_eq!(parsed.registry, PathBuf::from("/absolute/registry.json"));
        assert_eq!(parsed.command_id, "install-2026-001");
        assert_eq!(parsed.host_major, 3);
    }

    #[test]
    fn install_validates_holding_syntax() {
        let mut invocation = valid_install();
        invocation[12] = "acme01".to_owned();
        assert_eq!(
            parse_install(&invocation).expect("holding id").holding,
            "acme01"
        );
        for raw in ["h\u{1}001", ""] {
            let mut invocation = valid_install();
            invocation[12] = raw.to_owned();
            if raw.is_empty() {
                assert_eq!(parse_install(&invocation).expect_err("empty holding"), crate::cli_usage());
            } else {
                assert_eq!(
                    parse_install(&invocation).expect_err("control holding"),
                    "PRODUCT_INSTALL_HOLDING_INVALID",
                    "{raw:?}"
                );
            }
        }
        let mut invocation = valid_install();
        invocation[12] = "x".repeat(201);
        assert_eq!(
            parse_install(&invocation).expect_err("oversized holding"),
            "PRODUCT_INSTALL_HOLDING_INVALID"
        );
    }

    #[test]
    fn parses_explicit_host_major_and_rejects_invalid_values() {
        let mut invocation = valid_install();
        invocation.extend(args(&["--host-major", "4"]));
        assert_eq!(
            parse_install(&invocation)
                .expect("explicit host major")
                .host_major,
            4
        );
        for raw in ["0", "three", "-1", "99999999999999999999"] {
            let mut invocation = valid_install();
            invocation.extend(args(&["--host-major", raw]));
            assert_eq!(
                parse_install(&invocation).expect_err("invalid host major"),
                "PRODUCT_INSTALL_HOST_MAJOR_INVALID",
                "{raw}"
            );
        }
        let mut invocation = valid_install();
        invocation.push("--host-major".to_owned());
        assert_eq!(
            parse_install(&invocation).expect_err("host major without value"),
            crate::cli_usage()
        );
    }

    #[test]
    fn rejects_invalid_command_ids() {
        for raw in [
            "../escape",
            "bad/id",
            "bad..id",
            ".hidden",
            "trailing.",
            "has space",
        ] {
            let mut invocation = valid_install();
            invocation[18] = raw.to_owned();
            assert_eq!(
                parse_install(&invocation).expect_err("invalid command id"),
                "PRODUCT_INSTALL_COMMAND_ID_INVALID",
                "{raw}"
            );
        }
        assert!(valid_command_id("install-2026-001"));
        assert!(valid_command_id("a_b.c-d9"));
        assert!(!valid_command_id(""));
        assert!(!valid_command_id(&"x".repeat(201)));
    }

    #[test]
    fn install_rejects_relative_paths() {
        let mut invocation = valid_install();
        invocation[10] = "relative/databases.json".to_owned();
        assert_eq!(
            parse_install(&invocation).expect_err("relative database manifest"),
            "PRODUCT_PATH_NOT_ABSOLUTE"
        );
        let mut invocation = valid_install();
        invocation[4] = "relative/manifest.json".to_owned();
        assert_eq!(
            parse_install(&invocation).expect_err("relative manifest"),
            "PRODUCT_PATH_NOT_ABSOLUTE"
        );
        let mut invocation = valid_install();
        invocation[16] = "relative/registry.json".to_owned();
        assert_eq!(
            parse_install(&invocation).expect_err("relative registry"),
            "PRODUCT_PATH_NOT_ABSOLUTE"
        );
    }

    #[test]
    fn install_rejects_malformed_invocation_and_invalid_company() {
        let cases: Vec<Vec<String>> = vec![
            args(&["product-install"]),
            args(&["product-install", "--product", "finance"]),
            {
                let mut invocation = valid_install();
                invocation.push("extra".to_owned());
                invocation
            },
            {
                let mut invocation = valid_install();
                invocation[1] = "--manifest".to_owned();
                invocation[3] = "--product".to_owned();
                invocation
            },
            {
                let mut invocation = valid_install();
                invocation[12] = "--company".to_owned();
                invocation
            },
        ];
        for case in &cases {
            assert_eq!(
                parse_install(case).expect_err("malformed invocation"),
                crate::cli_usage()
            );
        }
        let mut invocation = valid_install();
        invocation[14] = "bad\u{1}company".to_owned();
        assert_eq!(
            parse_install(&invocation).expect_err("invalid company"),
            "PRODUCT_INSTALL_COMPANY_INVALID"
        );
    }

    use erpx_catalog::{Migration, ProductId, Surface, TrustError, Version, WorkflowRef};

    struct PublisherTrust;

    impl TrustPort for PublisherTrust {
        fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
            match manifest
                .signature
                .as_deref()
                .and_then(|signature| signature.strip_prefix("sig:"))
            {
                Some(signer) => Ok(signer.to_string()),
                None => Err(TrustError::Unsigned),
            }
        }
    }

    fn signed_manifest(version: Version) -> Manifest {
        Manifest {
            schema: 1,
            product_id: ProductId::new("finance").unwrap(),
            owner: "finance-team".to_string(),
            publisher: "ERPX".to_string(),
            version,
            digest: "a".repeat(64),
            signature: Some("sig:test".to_string()),
            provides_api_major: 3,
            requires_api_major_min: 2,
            surfaces: vec![Surface::Standalone],
            permissions: Vec::new(),
            routes: vec!["/finance".to_string()],
            entrypoint: "/finance".to_string(),
            depends_on: Vec::new(),
            companies: vec!["company-1".to_string()],
            migration: Migration {
                id: "m1".to_string(),
                reversible: true,
            },
            default_workflow: Some(WorkflowRef::new("approve", 3).unwrap()),
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "erpx-product-service-{tag}-{}-{next}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn pending_args(registry: PathBuf, company: &str) -> InstallArgs {
        InstallArgs {
            product: "finance".to_string(),
            manifest: PathBuf::from("/absolute/manifest.json"),
            package: PathBuf::from("/absolute/package.bin"),
            trust: PathBuf::from("/absolute/trust.json"),
            database_manifest: PathBuf::from("/absolute/databases.json"),
            holding: "h001".to_string(),
            company: CompanyId::new(company).unwrap(),
            registry,
            command_id: "install-1".to_string(),
            host_major: 3,
        }
    }

    fn now_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    fn trust_entry(publisher: &str, owner: &str, product: &str, roots: Option<&[&str]>) -> String {
        let mut entry = serde_json::json!({
            "publisher": publisher,
            "owner": owner,
            "product_id": product,
            "public_key_hex": "ab".repeat(32),
        });
        if let Some(roots) = roots {
            entry["approved_module_roots"] = serde_json::json!(roots);
        }
        entry.to_string()
    }

    fn trust_file(tag: &str, entries: &[String], issued_at_unix: u64) -> PathBuf {
        let dir = temp_dir(tag);
        let path = dir.join("trust.json");
        let joined = entries.join(",");
        std::fs::write(
            &path,
            format!("{{\"issued_at_unix\":{issued_at_unix},\"max_age_secs\":3600,\"entries\":[{joined}]}}"),
        )
        .unwrap();
        path
    }

    fn manifest_roots(product: &str, publisher: &str, owner: &str, modules: &[&str]) -> Manifest {
        let mut manifest = signed_manifest(Version::new(1, 0, 0));
        manifest.product_id = ProductId::new(product).unwrap();
        manifest.publisher = publisher.to_string();
        manifest.owner = owner.to_string();
        manifest.depends_on = modules
            .iter()
            .map(|module| erpx_catalog::Dependency {
                module: module.to_string(),
                min_version: Version::new(1, 0, 0),
            })
            .collect();
        manifest
    }

    #[test]
    fn registry_errors_map_to_stable_codes() {
        let product = ProductId::new("finance").unwrap();
        let version = Version::new(1, 0, 0);
        assert_eq!(
            registry_code(&CatalogError::Trust(TrustError::Unsigned)),
            "PRODUCT_INSTALL_UNVERIFIED"
        );
        assert_eq!(
            registry_code(&CatalogError::DuplicateInstall {
                product: product.clone(),
                version,
            }),
            "PRODUCT_INSTALL_DUPLICATE"
        );
        assert_eq!(
            registry_code(&CatalogError::IdentityConflict {
                product: product.clone(),
                version,
            }),
            "PRODUCT_INSTALL_IDENTITY_CONFLICT"
        );
        assert_eq!(
            registry_code(&CatalogError::CommandConflict("install-1".to_owned())),
            "PRODUCT_INSTALL_COMMAND_CONFLICT"
        );
        assert_eq!(
            registry_code(&CatalogError::InvalidManifest("bad".to_owned())),
            "PRODUCT_INSTALL_MANIFEST_INVALID"
        );
        assert_eq!(
            registry_code(&CatalogError::NotFound(product)),
            "PRODUCT_INSTALL_REGISTRY_DENIED"
        );
    }

    #[test]
    fn preflight_proves_gates_without_mutating_registry() {
        let trust = PublisherTrust;
        let mut registry = Registry::new(3);
        let scope = Scope {
            format: 1,
            entries: Vec::new(),
        };
        let args = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        let candidate = signed_manifest(Version::new(1, 0, 0));
        registry_preflight(&registry, &trust, "install-1", &candidate, &scope, &args).unwrap();
        assert_eq!(registry.staged_version(&candidate.product_id), None);
        let enabled = signed_manifest(Version::new(1, 5, 0));
        registry
            .install(&trust, "install-2", enabled.clone())
            .unwrap();
        registry.enable(&trust, &enabled.product_id).unwrap();
        registry_preflight(&registry, &trust, "install-2", &enabled, &scope, &args).unwrap();
        let downgrade = signed_manifest(Version::new(1, 4, 0));
        assert_eq!(
            registry_preflight(&registry, &trust, "install-3", &downgrade, &scope, &args)
                .expect_err("downgrade preflight"),
            "PRODUCT_INSTALL_REGISTRY_DENIED"
        );
        assert_eq!(
            registry.active_version(&enabled.product_id),
            Some(Version::new(1, 5, 0))
        );
        assert_eq!(
            registry.staged_version(&enabled.product_id),
            Some(Version::new(1, 5, 0))
        );
    }

    #[test]
    fn register_enabled_persists_activation_and_replays_idempotently() {
        let dir = temp_dir("register");
        let store = FileStore::new(dir.join("registry.json"));
        let trust = PublisherTrust;
        let manifest = signed_manifest(Version::new(1, 0, 0));
        let receipt = register_enabled(&store, &trust, "install-1", &manifest, 3).unwrap();
        assert_eq!(receipt.digest, manifest.digest);
        assert_eq!(receipt.version, manifest.version);
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(
            loaded.active_version(&manifest.product_id),
            Some(Version::new(1, 0, 0))
        );
        let replayed = register_enabled(&store, &trust, "install-1", &manifest, 3).unwrap();
        assert_eq!(replayed.digest, manifest.digest);
        let conflict = register_enabled(
            &store,
            &trust,
            "install-1",
            &signed_manifest(Version::new(1, 1, 0)),
            3,
        )
        .expect_err("command conflict");
        assert_eq!(conflict, "PRODUCT_INSTALL_COMMAND_CONFLICT");
        let reloaded = store.load().unwrap().unwrap();
        assert_eq!(
            reloaded.active_version(&manifest.product_id),
            Some(Version::new(1, 0, 0))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_round_trip_matches_and_detects_conflicts() {
        let dir = temp_dir("pending");
        let registry = dir.join("registry.json");
        let pending_file = pending_path(&registry, "install-1");
        assert_eq!(
            pending_file,
            dir.join("registry.json.install-1.pending.json")
        );
        assert!(read_pending(&pending_file).unwrap().is_none());
        let manifest = signed_manifest(Version::new(1, 0, 0));
        let args = pending_args(registry.clone(), "company-1");
        write_pending(&pending_file, &pending_record(&args, &manifest).unwrap()).unwrap();
        let stored = read_pending(&pending_file).unwrap().unwrap();
        check_pending(&stored, &args, &manifest).unwrap();
        let other_company = pending_args(registry.clone(), "company-2");
        assert_eq!(
            check_pending(&stored, &other_company, &manifest).expect_err("company mismatch"),
            "PRODUCT_INSTALL_PENDING_CONFLICT"
        );
        let other_version = signed_manifest(Version::new(1, 1, 0));
        assert_eq!(
            check_pending(&stored, &args, &other_version).expect_err("manifest mismatch"),
            "PRODUCT_INSTALL_PENDING_CONFLICT"
        );
        std::fs::write(&pending_file, "not json").unwrap();
        assert_eq!(
            read_pending(&pending_file).err().expect("corrupt pending"),
            "PRODUCT_INSTALL_PENDING_INVALID"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scope_blocks_second_company_on_same_registry_file_only() {
        let dir = temp_dir("scope-two-companies");
        let registry = dir.join("registry.json");
        let mut manifest = signed_manifest(Version::new(1, 0, 0));
        manifest.companies = vec!["company-1".to_string(), "company-2".to_string()];
        let first = pending_args(registry.clone(), "company-1");
        write_scope(&registry, &first, &manifest).unwrap();
        write_scope(&registry, &first, &manifest).unwrap();
        let second = pending_args(registry.clone(), "company-2");
        assert_eq!(
            write_scope(&registry, &second, &manifest).expect_err("second company"),
            SCOPE_CONFLICT
        );
        let stored = read_scope(&scope_path(&registry)).unwrap();
        assert_eq!(stored.entries.len(), 1);
        assert_eq!(stored.entries[0].holding, "h001");
        assert_eq!(stored.entries[0].company, "company-1");
        assert_eq!(
            registry_preflight(
                &Registry::new(3),
                &PublisherTrust,
                "install-1",
                &manifest,
                &stored,
                &second,
            )
            .expect_err("second company preflight"),
            SCOPE_CONFLICT
        );
        let own_registry = dir.join("registry-company-2.json");
        write_scope(&own_registry, &second, &manifest).unwrap();
        let own = read_scope(&scope_path(&own_registry)).unwrap();
        assert_eq!(own.entries.len(), 1);
        assert_eq!(own.entries[0].company, "company-2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scope_blocks_wrong_holding_on_same_registry_file_only() {
        let dir = temp_dir("scope-wrong-holding");
        let registry = dir.join("registry.json");
        let manifest = signed_manifest(Version::new(1, 0, 0));
        let owner = pending_args(registry.clone(), "company-1");
        write_scope(&registry, &owner, &manifest).unwrap();
        let mut wrong = pending_args(registry.clone(), "company-1");
        wrong.holding = "h002".to_owned();
        assert_eq!(
            write_scope(&registry, &wrong, &manifest).expect_err("wrong holding"),
            SCOPE_CONFLICT
        );
        let stored = read_scope(&scope_path(&registry)).unwrap();
        assert_eq!(stored.entries.len(), 1);
        assert_eq!(stored.entries[0].holding, "h001");
        let own_registry = dir.join("registry-h002.json");
        write_scope(&own_registry, &wrong, &manifest).unwrap();
        let own = read_scope(&scope_path(&own_registry)).unwrap();
        assert_eq!(own.entries[0].holding, "h002");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scope_same_tenant_upgrade_updates_entry_and_command_reuse_conflicts() {
        let dir = temp_dir("scope-upgrade");
        let registry = dir.join("registry.json");
        let first = pending_args(registry.clone(), "company-1");
        write_scope(&registry, &first, &signed_manifest(Version::new(1, 0, 0))).unwrap();
        let mut upgrade = pending_args(registry.clone(), "company-1");
        upgrade.command_id = "install-2".to_owned();
        write_scope(&registry, &upgrade, &signed_manifest(Version::new(1, 1, 0))).unwrap();
        let stored = read_scope(&scope_path(&registry)).unwrap();
        assert_eq!(stored.entries.len(), 1);
        assert_eq!(stored.entries[0].version, "1.1.0");
        assert_eq!(stored.entries[0].command_id, "install-2");
        assert_eq!(
            write_scope(&registry, &upgrade, &signed_manifest(Version::new(1, 2, 0)))
                .expect_err("command reuse"),
            SCOPE_CONFLICT
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_scope_writers_lose_no_entries() {
        let dir = temp_dir("scope-concurrent");
        let registry = dir.join("registry.json");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        std::thread::scope(|scope| {
            for index in 0..8 {
                let barrier = barrier.clone();
                let registry = registry.clone();
                scope.spawn(move || {
                    let product = format!("prod-{index}");
                    let manifest = manifest_roots(&product, "p", "o", &[]);
                    let mut args = pending_args(registry.clone(), "company-1");
                    args.command_id = format!("install-{index}");
                    barrier.wait();
                    write_scope(&registry, &args, &manifest).unwrap();
                });
            }
        });
        let stored = read_scope(&scope_path(&registry)).unwrap();
        let mut products: Vec<&str> = stored
            .entries
            .iter()
            .map(|entry| entry.product.as_str())
            .collect();
        products.sort_unstable();
        assert_eq!(
            products,
            [
                "prod-0", "prod-1", "prod-2", "prod-3", "prod-4", "prod-5", "prod-6", "prod-7"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preflight_rejects_manifest_without_default_workflow_before_scope_write() {
        let dir = temp_dir("scope-missing-default");
        let registry = dir.join("registry.json");
        let mut manifest = signed_manifest(Version::new(1, 0, 0));
        manifest.default_workflow = None;
        let args = pending_args(registry.clone(), "company-1");
        let scope = read_scope(&scope_path(&registry)).unwrap();
        assert_eq!(
            registry_preflight(
                &Registry::new(3),
                &PublisherTrust,
                "install-1",
                &manifest,
                &scope,
                &args,
            )
            .expect_err("missing default workflow"),
            "WORKFLOW_INSTALL_DEFAULT_WORKFLOW_MISSING"
        );
        assert!(!scope_path(&registry).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_or_duplicate_scope_fails_closed() {
        let dir = temp_dir("scope-corrupt");
        let registry = dir.join("registry.json");
        let path = scope_path(&registry);
        assert_eq!(path, dir.join("registry.json.scope.json"));
        assert!(read_scope(&path).unwrap().entries.is_empty());
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(read_scope(&path).err().expect("corrupt scope"), SCOPE_INVALID);
        std::fs::write(
            &path,
            "{\"format\":1,\"entries\":[{\"holding\":\"h001\",\"company\":\"company-1\",\"product\":\"finance\",\"version\":\"1.0.0\",\"digest\":\"aaa\",\"command_id\":\"install-1\"},{\"holding\":\"h001\",\"company\":\"company-1\",\"product\":\"finance\",\"version\":\"1.0.0\",\"digest\":\"aaa\",\"command_id\":\"install-1\"}]}",
        )
        .unwrap();
        assert_eq!(
            read_scope(&path).err().expect("duplicate scope entry"),
            SCOPE_INVALID
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_is_retained_only_for_ambiguous_database_outcomes() {
        assert!(pending_retained("WORKFLOW_INSTALL_PERSISTENCE_FAILED"));
        assert!(!pending_retained("PRODUCT_INSTALL_DATABASE_UNAVAILABLE"));
        assert!(!pending_retained("PRODUCT_INSTALL_SCHEMA_UNAVAILABLE"));
        assert!(!pending_retained("WORKFLOW_INSTALL_COMPANY_NOT_PINNED"));
    }

    fn db_document(explicit: bool) -> serde_json::Value {
        let mut databases = serde_json::json!({
            "CONTROL_DB": "postgres://u:p@localhost/control_db",
            "CONTROL_READ_DB": "postgres://u:p@localhost/control_read_db",
            "H001_WRITE": "postgres://u:p@localhost/holding_db",
            "H001_READ": "postgres://u:p@localhost/holding_read_db",
        });
        if explicit {
            databases["H001_COMPANY_1_FINANCE_DB"] =
                serde_json::json!("postgres://u:p@localhost/company_finance_db");
        }
        serde_json::json!({
            "version": 1,
            "databases": databases,
            "slots": [{ "id": "h001", "write": "H001_WRITE", "read": "H001_READ", "files": "H001_FILES" }],
        })
    }

    #[test]
    fn product_db_key_normalizes_holding_company_and_product() {
        assert_eq!(
            product_db_key("h001", "company-1", "finance").as_deref(),
            Some("H001_COMPANY_1_FINANCE_DB")
        );
        assert_eq!(product_db_key("h.001", "company-1", "finance"), None);
        assert_eq!(product_db_key("", "company-1", "finance"), None);
        assert_eq!(
            product_db_key(&"h".repeat(40), "company-1", "finance"),
            None
        );
    }

    #[test]
    fn install_db_prefers_explicit_product_database_over_holding() {
        let args = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        let document = db_document(true);
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        let resolved = install_db(&manifest, &document, &args, "finance").unwrap();
        assert_eq!(resolved.database_name(), Some("company_finance_db"));
    }

    #[test]
    fn install_db_keeps_holding_database_without_explicit_binding() {
        let args = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        let document = db_document(false);
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        let resolved = install_db(&manifest, &document, &args, "finance").unwrap();
        assert_eq!(resolved.database_name(), Some("holding_db"));
        let other_company = pending_args(PathBuf::from("/absolute/registry.json"), "company-9");
        let explicit_document = db_document(true);
        let manifest = DatabaseManifest::parse(&explicit_document.to_string()).unwrap();
        let resolved =
            install_db(&manifest, &explicit_document, &other_company, "finance").unwrap();
        assert_eq!(resolved.database_name(), Some("holding_db"));
    }

    #[test]
    fn install_db_rejects_unknown_holding_even_with_explicit_binding() {
        let mut args = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        args.holding = "h002".to_owned();
        let document = db_document(true);
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        assert_eq!(
            install_db(&manifest, &document, &args, "finance")
                .err()
                .expect("unknown holding"),
            "PRODUCT_INSTALL_HOLDING_DATABASE_UNAVAILABLE"
        );
    }

    #[test]
    fn binding_derives_from_verified_manifest_identity() {
        let path = trust_file(
            "binding-identity",
            &[trust_entry("p", "o", "finance", Some(&["pos", "finance"]))],
            now_secs(),
        );
        let manifest = manifest_roots("finance", "p", "o", &["finance", "pos"]);
        let policy =
            erpx_platform_composition::catalog_verify::load_trusted_policy(&path)
                .ok()
                .expect("trusted policy");
        let binding = verified_binding(&manifest, &policy).expect("approved binding");
        assert_eq!(binding.product_id, "finance");
        assert_eq!(binding.modules, vec!["finance".to_string(), "pos".to_string()]);
        let mut other_publisher = manifest.clone();
        other_publisher.publisher = "other".to_string();
        assert!(verified_binding(&other_publisher, &policy).is_none());
        let mut other_owner = manifest.clone();
        other_owner.owner = "other".to_string();
        assert!(verified_binding(&other_owner, &policy).is_none());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn binding_distinguishes_unrestricted_from_empty_roots() {
        let path = trust_file(
            "binding-empty",
            &[
                trust_entry("p", "o", "finance", None),
                trust_entry("p", "o", "external.example.kitchen", Some(&[])),
            ],
            now_secs(),
        );
        let canonical = manifest_roots("finance", "p", "o", &["finance"]);
        let policy =
            erpx_platform_composition::catalog_verify::load_trusted_policy(&path)
                .ok()
                .expect("trusted policy");
        assert!(verified_binding(&canonical, &policy).is_none());
        let external = manifest_roots("external.example.kitchen", "p", "o", &[]);
        let binding = verified_binding(&external, &policy).expect("empty binding");
        assert_eq!(binding.product_id, "external.example.kitchen");
        assert!(binding.modules.is_empty());
        require_exact_roots(&external, Some(&binding)).unwrap();
        assert_eq!(
            resolve_verified(&external, Some(&binding)).expect_err("empty external binding"),
            "PRODUCT_EXTERNAL_BINDING_REQUIRED"
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn restricted_roots_require_exact_declared_set() {
        use erpx_platform_composition::module_assembly::ApprovedBinding;
        let binding = ApprovedBinding {
            product_id: "finance".to_string(),
            modules: vec!["finance".to_string()],
        };
        let exact = manifest_roots("finance", "p", "o", &["finance"]);
        require_exact_roots(&exact, Some(&binding)).unwrap();
        let cases: [&[&str]; 4] = [&[], &["pos"], &["finance", "pos"], &["finance", "finance"]];
        for modules in cases {
            let manifest = manifest_roots("finance", "p", "o", modules);
            assert_eq!(
                require_exact_roots(&manifest, Some(&binding)).expect_err("inexact roots"),
                "PRODUCT_UNAPPROVED_MODULE",
                "{modules:?}"
            );
        }
        let restricted = ApprovedBinding {
            product_id: "finance".to_string(),
            modules: vec!["pos".to_string()],
        };
        assert_eq!(
            resolve_verified(&exact, Some(&restricted)).expect_err("restricted canonical mismatch"),
            "PRODUCT_UNAPPROVED_MODULE"
        );
        let wrong_product = ApprovedBinding {
            product_id: "pos".to_string(),
            modules: vec!["finance".to_string()],
        };
        assert_eq!(
            require_exact_roots(&exact, Some(&wrong_product)).expect_err("wrong binding product"),
            "PRODUCT_UNAPPROVED_MODULE"
        );
        let unknown_external = manifest_roots("external.example.kitchen", "p", "o", &["bogus"]);
        let unknown_binding = ApprovedBinding {
            product_id: "external.example.kitchen".to_string(),
            modules: vec!["bogus".to_string()],
        };
        assert_eq!(
            resolve_verified(&unknown_external, Some(&unknown_binding))
                .expect_err("unknown external root"),
            "PRODUCT_MODULE_UNKNOWN"
        );
    }

    #[test]
    fn unverified_roots_fail_closed() {
        let external = manifest_roots("external.example.kitchen", "p", "o", &["pos"]);
        assert_eq!(
            resolve_verified(&external, None).expect_err("unapproved external"),
            "PRODUCT_EXTERNAL_BINDING_REQUIRED"
        );
        let wrong_canonical = manifest_roots("finance", "p", "o", &["legal"]);
        assert_eq!(
            resolve_verified(&wrong_canonical, None).expect_err("wrong canonical roots"),
            "PRODUCT_MODULE_MISMATCH"
        );
        let unknown = manifest_roots("finance", "p", "o", &["bogus"]);
        assert_eq!(
            resolve_verified(&unknown, None).expect_err("unknown module"),
            "PRODUCT_MODULE_UNKNOWN"
        );
    }

    #[test]
    fn exact_approved_roots_resolve_for_canonical_and_external() {
        let path = trust_file(
            "binding-exact",
            &[trust_entry("p", "o", "external.example.kitchen", Some(&["pos"]))],
            now_secs(),
        );
        let external = manifest_roots("external.example.kitchen", "p", "o", &["pos"]);
        let policy =
            erpx_platform_composition::catalog_verify::load_trusted_policy(&path)
                .ok()
                .expect("trusted policy");
        let binding = verified_binding(&external, &policy).expect("external binding");
        let resolved = resolve_verified(&external, Some(&binding)).unwrap();
        assert!(resolved.contains(&"erpx-server-pos".to_string()));
        assert!(resolved.contains(&"erpx-server-runtime".to_string()));
        assert!(!resolved.contains(&"erpx-server-finance".to_string()));
        let canonical = manifest_roots("finance", "p", "o", &["finance"]);
        let canonical_resolved = resolve_verified(&canonical, None).unwrap();
        assert!(canonical_resolved.contains(&"erpx-server-finance".to_string()));
        assert!(!canonical_resolved.contains(&"erpx-server-legal".to_string()));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn trust_load_failures_map_to_trust_codes() {
        let dir = temp_dir("binding-missing");
        let manifest_path = dir.join("manifest.json");
        let manifest = manifest_roots("finance", "p", "o", &["finance"]);
        std::fs::write(&manifest_path, manifest.to_json().unwrap()).unwrap();
        let package_path = dir.join("package.bin");
        std::fs::write(&package_path, b"package").unwrap();
        let missing = dir.join("missing.json");
        assert_eq!(
            erpx_platform_composition::catalog_verify::verify_product_files_with_policy(
                "finance",
                &manifest_path,
                &package_path,
                &missing,
            )
            .err()
            .expect("missing trust"),
            "TRUST_CONFIG_UNAVAILABLE"
        );
        let conflict = trust_file(
            "binding-conflict",
            &[
                trust_entry("p", "o", "finance", Some(&["pos"])),
                trust_entry("p", "o", "finance", Some(&["finance"])),
            ],
            now_secs(),
        );
        assert_eq!(
            erpx_platform_composition::catalog_verify::verify_product_files_with_policy(
                "finance",
                &manifest_path,
                &package_path,
                &conflict,
            )
            .err()
            .expect("conflicting roots"),
            "TRUST_CONFIG_INVALID"
        );
        let stale = trust_file(
            "binding-stale",
            &[trust_entry("p", "o", "finance", Some(&["finance"]))],
            now_secs() - 7200,
        );
        assert_eq!(
            erpx_platform_composition::catalog_verify::verify_product_files_with_policy(
                "finance",
                &manifest_path,
                &package_path,
                &stale,
            )
            .err()
            .expect("stale trust"),
            "TRUST_SNAPSHOT_STALE"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(conflict.parent().unwrap());
        let _ = std::fs::remove_dir_all(stale.parent().unwrap());
    }

    #[test]
    fn binding_uses_snapshot_not_reread_file() {
        let path = trust_file(
            "binding-snapshot",
            &[trust_entry("p", "o", "finance", Some(&["pos"]))],
            now_secs(),
        );
        let policy =
            erpx_platform_composition::catalog_verify::load_trusted_policy(&path)
                .ok()
                .expect("trusted policy");
        let swapped = trust_file(
            "binding-snapshot-swapped",
            &[trust_entry("p", "o", "finance", Some(&["finance"]))],
            now_secs(),
        );
        std::fs::copy(&swapped, &path).unwrap();
        let manifest = manifest_roots("finance", "p", "o", &["pos"]);
        let binding = verified_binding(&manifest, &policy).expect("snapshot binding");
        assert_eq!(binding.modules, vec!["pos".to_string()]);
        let fresh =
            erpx_platform_composition::catalog_verify::load_trusted_policy(&path)
                .ok()
                .expect("trusted policy");
        let fresh_binding = verified_binding(&manifest, &fresh).expect("fresh binding");
        assert_eq!(fresh_binding.modules, vec!["finance".to_string()]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        let _ = std::fs::remove_dir_all(swapped.parent().unwrap());
    }
}

use erpx_catalog::{
    ChangeRejection, Error as CatalogError, FileStore, Manifest, ProductId,
    Receipt as RegistryReceipt, Registry, RegistryStore, StoreError, TrustPort,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseBinding, DatabaseConfig, DatabaseManifest, PgTransactionError, PoolLimits,
    connect_pool,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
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
    pub database_manifest: Option<PathBuf>,
    pub holding: Option<String>,
    pub company: Option<CompanyId>,
}

fn value(value: &str) -> bool {
    !value.is_empty() && !value.starts_with("--")
}

pub fn parse(arguments: &[String]) -> Result<Args, String> {
    let (
        product,
        manifest,
        package,
        trust,
        listen,
        database_manifest,
        holding,
        company,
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
                None,
                None,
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
            listen_flag,
            listen,
            database_flag,
            database_manifest,
            holding_flag,
            holding,
            company_flag,
            company,
        ] if command == "product-api"
            && product_flag == "--product"
            && manifest_flag == "--manifest"
            && package_flag == "--package"
            && trust_flag == "--trust"
            && listen_flag == "--listen"
            && database_flag == "--database-manifest"
            && holding_flag == "--holding"
            && company_flag == "--company"
            && value(product)
            && value(manifest)
            && value(package)
            && value(trust)
            && value(listen)
            && value(database_manifest)
            && value(holding)
            && value(company) =>
        {
            (
                product.clone(),
                PathBuf::from(manifest),
                PathBuf::from(package),
                PathBuf::from(trust),
                listen.clone(),
                Some(PathBuf::from(database_manifest)),
                Some(holding.clone()),
                Some(company.clone()),
            )
        }
        _ => return Err(crate::cli_usage()),
    };
    if !manifest.is_absolute()
        || !package.is_absolute()
        || !trust.is_absolute()
        || database_manifest
            .as_ref()
            .is_some_and(|path| !path.is_absolute())
    {
        return Err("PRODUCT_PATH_NOT_ABSOLUTE".to_owned());
    }
    if let Some(raw) = &holding {
        if HoldingId::new(raw.clone()).is_err() {
            return Err("PRODUCT_API_HOLDING_INVALID".to_owned());
        }
    }
    let company = match company {
        None => None,
        Some(raw) => Some(
            CompanyId::new(raw).map_err(|_| "PRODUCT_API_COMPANY_INVALID".to_owned())?,
        ),
    };
    let listen = erpx_platform_runtime_server::public::validate_foundation_address(&listen)?;
    Ok(Args {
        product,
        manifest,
        package,
        trust,
        listen,
        database_manifest,
        holding,
        company,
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

fn verify_with_pinned(
    product: &str,
    manifest: &Path,
    package: &Path,
    trust: &Path,
    mismatch: &str,
) -> Result<
    (
        Manifest,
        erpx_platform_composition::catalog_verify::TrustedPolicy,
        Vec<String>,
    ),
    String,
> {
    for _ in 0..3 {
        let before = std::fs::read_to_string(trust).ok();
        let (manifest, policy) =
            erpx_platform_composition::catalog_verify::verify_product_files_with_policy(
                product, manifest, package, trust,
            )?;
        let after = std::fs::read_to_string(trust).ok();
        match (&before, &after) {
            (Some(before), Some(after)) if before == after => {
                let pinned =
                    pinned_from_str(before).ok_or_else(|| mismatch.to_owned())?;
                return Ok((manifest, policy, pinned));
            }
            _ => continue,
        }
    }
    Err(mismatch.to_owned())
}

async fn verify_startup_database(
    args: &Args,
    manifest: &Manifest,
    trust: &erpx_platform_composition::workflow_install::SignedManifestTrust,
    pinned: &[String],
) -> Result<
    (
        erpx_platform_composition::workflow_install::MandatoryWorkflowAdmission,
        erpx_platform_runtime_server::public::postgres::DatabasePool,
    ),
    String,
> {
    let (Some(database_manifest), Some(holding), Some(company)) =
        (&args.database_manifest, &args.holding, &args.company)
    else {
        return Err(crate::cli_usage());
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
    let database_manifest_doc = DatabaseManifest::parse(&raw)
        .map_err(|_| "PRODUCT_API_DATABASE_MANIFEST_INVALID".to_owned())?;
    let document: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|_| "PRODUCT_API_DATABASE_MANIFEST_INVALID".to_owned())?;
    let configuration = startup_db(
        &database_manifest_doc,
        &document,
        holding,
        company.as_str(),
        manifest.product_id.as_str(),
        pinned,
    )?;
    let expected_database = configuration
        .database_name()
        .ok_or_else(|| "PRODUCT_API_PRODUCT_DATABASE_MISMATCH".to_owned())?
        .to_owned();
    let expected_role = product_role(
        &document,
        holding,
        company.as_str(),
        manifest.product_id.as_str(),
    )
    .ok_or_else(|| "PRODUCT_API_PRODUCT_DATABASE_MISMATCH".to_owned())?;
    let pool = connect_pool(
        &configuration,
        PoolLimits {
            max_connections: 4,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "PRODUCT_API_DATABASE_UNAVAILABLE".to_owned())?;
    let outcome: Result<(), String> = async {
        use sqlx::Row as _;
        let mut connection = pool
            .raw()
            .acquire()
            .await
            .map_err(|_| "PRODUCT_API_DATABASE_UNAVAILABLE".to_owned())?;
        let identity = sqlx::query(SESSION_IDENTITY_QUERY)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| "PRODUCT_API_DATABASE_UNAVAILABLE".to_owned())?;
        let database: String = identity
            .try_get("database")
            .map_err(|_| "PRODUCT_API_DATABASE_UNAVAILABLE".to_owned())?;
        let role: String = identity
            .try_get("role")
            .map_err(|_| "PRODUCT_API_DATABASE_UNAVAILABLE".to_owned())?;
        let privileged: bool = identity
            .try_get("privileged")
            .map_err(|_| "PRODUCT_API_DATABASE_UNAVAILABLE".to_owned())?;
        if !session_isolated(
            &expected_database,
            &expected_role,
            &database,
            &role,
            privileged,
        ) {
            return Err("PRODUCT_API_DATABASE_IDENTITY_MISMATCH".to_owned());
        }
        let mut transaction = connection
            .begin()
            .await
            .map_err(|_| "PRODUCT_API_DATABASE_UNAVAILABLE".to_owned())?;
        let verified = admission
            .run_authorized(
                &mut transaction,
                company,
                move |connection, _selection| {
                    Box::pin(async move {
                        let unavailable = |code: &'static str, message: &'static str| {
                            PgTransactionError::Business(BusinessError::new(
                                FailureKind::Unavailable,
                                code,
                                message,
                            ))
                        };
                        let schema_ready: bool = sqlx::query_scalar(
                            "SELECT to_regclass('public.default_workflow_selections') IS NOT NULL",
                        )
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| {
                            unavailable(
                                "PRODUCT_API_SCHEMA_UNAVAILABLE",
                                "The product database schema is unavailable.",
                            )
                        })?;
                        if !schema_ready {
                            return Err(unavailable(
                                "PRODUCT_API_SCHEMA_UNAVAILABLE",
                                "The product database schema is unavailable.",
                            ));
                        }
                        Ok::<(), PgTransactionError<BusinessError>>(())
                    })
                },
            )
            .await;
        match verified {
            Ok(()) => transaction
                .commit()
                .await
                .map_err(|_| "PRODUCT_API_DATABASE_UNAVAILABLE".to_owned()),
            Err(error) => {
                transaction
                    .rollback()
                    .await
                    .map_err(|_| "PRODUCT_API_DATABASE_UNAVAILABLE".to_owned())?;
                Err(match error {
                    PgTransactionError::Business(error) => error.code.to_owned(),
                    PgTransactionError::Persistence(_) => {
                        "PRODUCT_API_WORKFLOW_ADMISSION_UNAVAILABLE".to_owned()
                    }
                })
            }
        }
    }
    .await;
    match outcome {
        Ok(()) => Ok((admission, pool)),
        Err(error) => {
            pool.close().await;
            Err(error)
        }
    }
}

pub async fn run(arguments: &[String]) -> Result<(), String> {
    let args = parse(arguments)?;
    let (manifest, policy, pinned) = verify_with_pinned(
        &args.product,
        &args.manifest,
        &args.package,
        &args.trust,
        "PRODUCT_API_PRODUCT_DATABASE_MISMATCH",
    )?;
    let binding = verified_binding(&manifest, &policy);
    require_exact_roots(&manifest, binding.as_ref())?;
    let mut admission_pool = None;
    if args.database_manifest.is_some() {
        let trust =
            erpx_platform_composition::workflow_install::SignedManifestTrust::new(policy.into_trust());
        admission_pool = Some(verify_startup_database(&args, &manifest, &trust, &pinned).await?);
    }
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
    expected_role: &str,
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
    use sqlx::Row as _;
    let identity = sqlx::query(SESSION_IDENTITY_QUERY)
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| UNAVAILABLE.to_owned())?;
    let database: String = identity
        .try_get("database")
        .map_err(|_| UNAVAILABLE.to_owned())?;
    let role: String = identity
        .try_get("role")
        .map_err(|_| UNAVAILABLE.to_owned())?;
    let privileged: bool = identity
        .try_get("privileged")
        .map_err(|_| UNAVAILABLE.to_owned())?;
    if !session_isolated(
        expected_database,
        expected_role,
        &database,
        &role,
        privileged,
    ) {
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

fn install_applied(
    registry: &Registry,
    receipt: &RegistryReceipt,
    command_id: &str,
    manifest: &Manifest,
) -> bool {
    receipt.command_id == command_id
        && receipt.product_id == manifest.product_id
        && receipt.version == manifest.version
        && receipt.digest == manifest.digest
        && registry.active_version(&manifest.product_id) == Some(manifest.version)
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
    let receipt = probe
        .install(trust, command_id, manifest.clone())
        .map_err(|error| registry_code(&error).to_owned())?;
    probe
        .enable(trust, &manifest.product_id)
        .map_err(|error| registry_code(&error).to_owned())?;
    if !install_applied(&probe, &receipt, command_id, manifest) {
        return Err(
            registry_code(&CatalogError::CommandConflict(command_id.to_owned())).to_owned(),
        );
    }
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
        if !install_applied(&registry, &receipt, command_id, manifest) {
            return Err(
                registry_code(&CatalogError::CommandConflict(command_id.to_owned())).to_owned(),
            );
        }
        match store.save(&registry) {
            Ok(()) => return Ok(receipt),
            Err(StoreError::StaleWrite) => continue,
            Err(_) => return Err(REGISTRY_PENDING.to_owned()),
        }
    }
    Err(REGISTRY_PENDING.to_owned())
}

fn claim_install_pending(
    args: &InstallArgs,
    store: &FileStore,
    trust: &dyn TrustPort,
    manifest: &Manifest,
) -> Result<(), String> {
    let _lock =
        registry_lock(&args.registry).map_err(|_| PENDING_UNAVAILABLE.to_owned())?;
    let fresh = load_registry_snapshot(store, args.host_major)?;
    let scope = read_scope(&scope_path(&args.registry))?;
    registry_preflight(&fresh, trust, &args.command_id, manifest, &scope, args)?;
    check_no_other_install_pending(
        &args.registry,
        &args.command_id,
        manifest.product_id.as_str(),
    )?;
    let path = pending_path(&args.registry, &args.command_id);
    match read_pending(&path)? {
        Some(pending) => check_pending(&pending, args, manifest),
        None => write_pending(&path, &pending_record(args, manifest)?),
    }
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

fn canonical_segment(value: &str, hyphen: bool) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || (hyphen && b == b'-'))
}

fn product_db_key(holding: &str, company: &str, product: &str) -> Option<String> {
    if !canonical_segment(holding, false)
        || !canonical_segment(company, true)
        || !canonical_segment(product, true)
    {
        return None;
    }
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

fn owns_product_db_key(key: &str, holding: &str, company: &str, product: &str) -> bool {
    let prefix = format!("{}_", holding.to_uppercase());
    let suffix = format!("_{}_DB", product.to_uppercase().replace('-', "_"));
    key.strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix(&suffix))
        .is_some_and(|middle| middle.to_lowercase().replace('_', "-") == company)
}

const SESSION_IDENTITY_QUERY: &str = "SELECT current_database()::text AS database,current_user::text AS role,(EXISTS(SELECT 1 FROM pg_roles WHERE rolname=current_user AND (rolsuper OR rolcreatedb OR rolcreaterole OR rolbypassrls)) OR EXISTS(SELECT 1 FROM pg_database JOIN pg_roles ON pg_roles.oid=pg_database.datdba WHERE pg_database.datname=current_database() AND pg_roles.rolname=current_user)) AS privileged";

fn session_isolated(
    expected_db: &str,
    expected_role: &str,
    database: &str,
    role: &str,
    privileged: bool,
) -> bool {
    !privileged
        && !expected_db.is_empty()
        && !expected_role.is_empty()
        && expected_db == database
        && expected_role == role
}

fn url_role(url: &str) -> Option<String> {
    if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
        return None;
    }
    let authority = url.split("://").nth(1)?;
    let authority = authority
        .split(|ch| matches!(ch, '/' | '?' | '#'))
        .next()?;
    let userinfo = authority.rsplit_once('@')?.0;
    let raw = userinfo.split(':').next()?;
    if raw.is_empty() {
        return None;
    }
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            decoded.push(u8::from_str_radix(raw.get(index + 1..index + 3)?, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    let user = String::from_utf8(decoded).ok()?;
    (!user.is_empty() && !user.chars().any(char::is_control)).then_some(user)
}

fn product_role(
    document: &serde_json::Value,
    holding: &str,
    company: &str,
    product: &str,
) -> Option<String> {
    let key = product_db_key(holding, company, product)?;
    let url = document.get("databases")?.get(&key)?.as_str()?;
    url_role(url)
}

fn pinned_from_str(raw: &str) -> Option<Vec<String>> {
    let document: serde_json::Value = serde_json::from_str(raw).ok()?;
    let entries = document.get("entries")?.as_array()?;
    let mut pinned = std::collections::BTreeSet::new();
    for entry in entries {
        let product = entry.get("product_id")?.as_str()?;
        if ProductId::new(product).is_ok() && canonical_segment(product, true) {
            pinned.insert(product.to_owned());
        }
    }
    Some(pinned.into_iter().collect())
}

#[cfg(test)]
fn pinned_products(trust: &Path) -> Option<Vec<String>> {
    let raw = std::fs::read_to_string(trust).ok()?;
    pinned_from_str(&raw)
}

fn key_ambiguous(
    key: &str,
    holding: &str,
    company: &str,
    product: &str,
    pinned: &[String],
) -> bool {
    let prefix = format!("{}_", holding.to_uppercase());
    let suffix = format!("_{}_DB", product.to_uppercase().replace('-', "_"));
    if !key.ends_with(&suffix) {
        return true;
    }
    let Some(middle) = key
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix("_DB"))
    else {
        return true;
    };
    let segments: Vec<String> = middle.split('_').map(str::to_lowercase).collect();
    let own = company.split('-').count();
    (1..segments.len()).any(|split| {
        if split == own {
            return false;
        }
        let tail = segments[split..].join("-");
        pinned.iter().any(|candidate| candidate == &tail)
            || erpx_platform_composition::module_assembly::canonical_product_modules(&tail)
                .is_some()
    })
}

fn resolve_product_db(
    manifest: &DatabaseManifest,
    document: &serde_json::Value,
    holding: &str,
    company: &str,
    product: &str,
    pinned: &[String],
    mismatch: &str,
    required: &str,
    holding_unavailable: &str,
) -> Result<DatabaseConfig, String> {
    let holding_config = manifest
        .database(DatabaseBinding::HoldingWrite(holding.to_owned()))
        .map_err(|_| holding_unavailable.to_owned())?;
    let Some(key) = product_db_key(holding, company, product) else {
        return Err(mismatch.to_owned());
    };
    if !owns_product_db_key(&key, holding, company, product) {
        return Err(mismatch.to_owned());
    }
    let Some(entry) = document
        .get("databases")
        .and_then(|databases| databases.get(&key))
    else {
        return Err(required.to_owned());
    };
    if key_ambiguous(&key, holding, company, product, pinned) {
        return Err(mismatch.to_owned());
    }
    let explicit = entry
        .as_str()
        .ok_or_else(|| mismatch.to_owned())
        .and_then(|url| DatabaseConfig::from_url(url).map_err(|_| mismatch.to_owned()))?;
    let name = explicit
        .database_name()
        .ok_or_else(|| mismatch.to_owned())?;
    if holding_config.database_name() == Some(name) {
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
    pinned: &[String],
) -> Result<DatabaseConfig, String> {
    resolve_product_db(
        manifest,
        document,
        &args.holding,
        args.company.as_str(),
        product,
        pinned,
        "PRODUCT_INSTALL_PRODUCT_DATABASE_MISMATCH",
        "PRODUCT_INSTALL_PRODUCT_DATABASE_REQUIRED",
        "PRODUCT_INSTALL_HOLDING_DATABASE_UNAVAILABLE",
    )
}

fn startup_db(
    manifest: &DatabaseManifest,
    document: &serde_json::Value,
    holding: &str,
    company: &str,
    product: &str,
    pinned: &[String],
) -> Result<DatabaseConfig, String> {
    resolve_product_db(
        manifest,
        document,
        holding,
        company,
        product,
        pinned,
        "PRODUCT_API_PRODUCT_DATABASE_MISMATCH",
        "PRODUCT_API_PRODUCT_DATABASE_REQUIRED",
        "PRODUCT_API_HOLDING_DATABASE_UNAVAILABLE",
    )
}

pub async fn run_install(arguments: &[String]) -> Result<(), String> {
    let args = parse_install(arguments)?;
    let (manifest, policy, pinned) = verify_with_pinned(
        &args.product,
        &args.manifest,
        &args.package,
        &args.trust,
        "PRODUCT_INSTALL_PRODUCT_DATABASE_MISMATCH",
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
        &pinned,
    )?;
    let expected_database = configuration
        .database_name()
        .ok_or_else(|| "PRODUCT_INSTALL_HOLDING_DATABASE_UNAVAILABLE".to_owned())?
        .to_owned();
    let expected_role = product_role(
        &document,
        &args.holding,
        args.company.as_str(),
        manifest.product_id.as_str(),
    )
    .ok_or_else(|| "PRODUCT_INSTALL_PRODUCT_DATABASE_MISMATCH".to_owned())?;
    let pool = connect_pool(
        &configuration,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "PRODUCT_INSTALL_DATABASE_UNAVAILABLE".to_owned())?;
    let pending_path = pending_path(&args.registry, &args.command_id);
    claim_install_pending(&args, &store, &trust, &manifest)?;
    let outcome =
        execute_install(&pool, &expected_database, &expected_role, &trust, &manifest, &args).await;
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

const ROLLBACK_REGISTRY_UNAVAILABLE: &str = "PRODUCT_ROLLBACK_REGISTRY_UNAVAILABLE";
const ROLLBACK_NOTHING: &str = "PRODUCT_ROLLBACK_NOTHING_TO_ROLL_BACK";
const ROLLBACK_PENDING_UNAVAILABLE: &str = "PRODUCT_ROLLBACK_PENDING_UNAVAILABLE";
const ROLLBACK_PENDING_INVALID: &str = "PRODUCT_ROLLBACK_PENDING_INVALID";
const ROLLBACK_PENDING_CONFLICT: &str = "PRODUCT_ROLLBACK_PENDING_CONFLICT";
const ROLLBACK_REGISTRY_PENDING: &str = "PRODUCT_ROLLBACK_REGISTRY_PENDING";
const ROLLBACK_SCOPE_INVALID: &str = "PRODUCT_ROLLBACK_REGISTRY_SCOPE_INVALID";
const ROLLBACK_SCOPE_CONFLICT: &str = "PRODUCT_ROLLBACK_REGISTRY_SCOPE_CONFLICT";
const ROLLBACK_SCOPE_UNAVAILABLE: &str = "PRODUCT_ROLLBACK_REGISTRY_SCOPE_UNAVAILABLE";
const ROLLBACK_PRODUCT_MISMATCH: &str = "PRODUCT_ROLLBACK_PRODUCT_MISMATCH";
const ROLLBACK_HOST_MISMATCH: &str = "PRODUCT_ROLLBACK_HOST_MISMATCH";
const ROLLBACK_OPERATION: &str = "rollback";

fn rollback_code(error: &CatalogError) -> &'static str {
    match error {
        CatalogError::Trust(_) => "PRODUCT_ROLLBACK_UNVERIFIED",
        CatalogError::CommandConflict(_) => "PRODUCT_ROLLBACK_COMMAND_CONFLICT",
        CatalogError::NotFound(_) => "PRODUCT_ROLLBACK_NOT_FOUND",
        CatalogError::NothingToRollBack(_) => ROLLBACK_NOTHING,
        CatalogError::InvalidManifest(_) => "PRODUCT_ROLLBACK_MANIFEST_INVALID",
        CatalogError::ChangeDenied(ChangeRejection::IrreversibleDowngrade { .. }) => {
            "PRODUCT_ROLLBACK_IRREVERSIBLE"
        }
        CatalogError::ChangeDenied(ChangeRejection::DowngradeAcrossApiMajor { .. }) => {
            "PRODUCT_ROLLBACK_CROSS_MAJOR_DENIED"
        }
        _ => "PRODUCT_ROLLBACK_REGISTRY_DENIED",
    }
}

fn rollback_scope_code(code: &str) -> &'static str {
    match code {
        SCOPE_CONFLICT => ROLLBACK_SCOPE_CONFLICT,
        SCOPE_UNAVAILABLE => ROLLBACK_SCOPE_UNAVAILABLE,
        _ => ROLLBACK_SCOPE_INVALID,
    }
}

fn load_pinned_policy(
    trust: &Path,
    mismatch: &str,
) -> Result<
    (
        erpx_platform_composition::catalog_verify::TrustedPolicy,
        Vec<String>,
    ),
    String,
> {
    for _ in 0..3 {
        let before = std::fs::read_to_string(trust).ok();
        let policy = erpx_platform_composition::catalog_verify::load_trusted_policy(trust)
            .map_err(|error| match error {
                erpx_platform_composition::catalog_verify::Fail::Unavailable => {
                    "TRUST_CONFIG_UNAVAILABLE"
                }
                erpx_platform_composition::catalog_verify::Fail::Invalid => {
                    "TRUST_CONFIG_INVALID"
                }
                erpx_platform_composition::catalog_verify::Fail::Stale => {
                    "TRUST_SNAPSHOT_STALE"
                }
            })?;
        let after = std::fs::read_to_string(trust).ok();
        match (&before, &after) {
            (Some(before), Some(after)) if before == after => {
                let pinned =
                    pinned_from_str(before).ok_or_else(|| mismatch.to_owned())?;
                return Ok((policy, pinned));
            }
            _ => continue,
        }
    }
    Err(mismatch.to_owned())
}

fn load_rollback_snapshot(store: &FileStore, product_id: &ProductId) -> Result<Registry, String> {
    match store.load() {
        Ok(Some(registry)) => Ok(registry),
        Ok(None) => Err(
            rollback_code(&CatalogError::NothingToRollBack(product_id.clone())).to_owned(),
        ),
        Err(_) => Err(ROLLBACK_REGISTRY_UNAVAILABLE.to_owned()),
    }
}

#[derive(Debug)]
pub struct RollbackArgs {
    pub product: String,
    pub trust: PathBuf,
    pub database_manifest: PathBuf,
    pub holding: String,
    pub company: CompanyId,
    pub registry: PathBuf,
    pub command_id: String,
}

pub fn parse_rollback(arguments: &[String]) -> Result<RollbackArgs, String> {
    let (product, trust, database_manifest, holding, company, registry, command_id) = match arguments
    {
        [
            command,
            product_flag,
            product,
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
        ] if command == "product-rollback"
            && product_flag == "--product"
            && trust_flag == "--trust"
            && database_flag == "--database-manifest"
            && holding_flag == "--holding"
            && company_flag == "--company"
            && registry_flag == "--registry"
            && command_flag == "--command-id"
            && value(product)
            && value(trust)
            && value(database_manifest)
            && value(holding)
            && value(company)
            && value(registry)
            && value(command_id) =>
        {
            (
                product.clone(),
                PathBuf::from(trust),
                PathBuf::from(database_manifest),
                holding.clone(),
                company.clone(),
                PathBuf::from(registry),
                command_id.clone(),
            )
        }
        _ => return Err(crate::cli_usage()),
    };
    if !trust.is_absolute() || !database_manifest.is_absolute() || !registry.is_absolute() {
        return Err("PRODUCT_ROLLBACK_PATH_NOT_ABSOLUTE".to_owned());
    }
    if !valid_command_id(&command_id) {
        return Err("PRODUCT_ROLLBACK_COMMAND_ID_INVALID".to_owned());
    }
    if HoldingId::new(holding.clone()).is_err() {
        return Err("PRODUCT_ROLLBACK_HOLDING_INVALID".to_owned());
    }
    let company =
        CompanyId::new(company).map_err(|_| "PRODUCT_ROLLBACK_COMPANY_INVALID".to_owned())?;
    Ok(RollbackArgs {
        product,
        trust,
        database_manifest,
        holding,
        company,
        registry,
        command_id,
    })
}

fn check_scope_rollback(
    scope: &Scope,
    args: &RollbackArgs,
    expected: &Manifest,
) -> Result<(), String> {
    if let Some(entry) = scope
        .entries
        .iter()
        .find(|entry| entry.product == expected.product_id.as_str())
    {
        let same_tenant = entry.holding == args.holding && entry.company == args.company.as_str();
        let matches = entry.version == expected.version.to_string()
            && entry.digest == expected.digest;
        if !same_tenant || (entry.command_id == args.command_id && !matches) {
            return Err(ROLLBACK_SCOPE_CONFLICT.to_owned());
        }
    }
    Ok(())
}

fn write_rollback_scope(
    registry: &Path,
    args: &RollbackArgs,
    expected: &Manifest,
) -> Result<(), String> {
    let _lock =
        registry_lock(registry).map_err(|_| ROLLBACK_SCOPE_UNAVAILABLE.to_owned())?;
    write_rollback_scope_locked(registry, args, expected)
}

fn write_rollback_scope_locked(
    registry: &Path,
    args: &RollbackArgs,
    expected: &Manifest,
) -> Result<(), String> {
    let path = scope_path(registry);
    let mut scope = read_scope(&path).map_err(|code| rollback_scope_code(&code).to_owned())?;
    check_scope_rollback(&scope, args, expected)?;
    let entry = ScopeEntry {
        holding: args.holding.clone(),
        company: args.company.as_str().to_owned(),
        product: expected.product_id.as_str().to_owned(),
        version: expected.version.to_string(),
        digest: expected.digest.clone(),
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
    let bytes = serde_json::to_vec(&scope).map_err(|_| ROLLBACK_SCOPE_UNAVAILABLE.to_owned())?;
    write_pending_atomic(&path, &bytes).map_err(|_| ROLLBACK_SCOPE_UNAVAILABLE.to_owned())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RollbackPending {
    format: u32,
    operation: String,
    command_id: String,
    product: String,
    version: String,
    digest: String,
    holding: String,
    company: String,
    manifest: String,
}

fn rollback_pending_path(registry: &Path, command_id: &str) -> PathBuf {
    let mut path = registry.as_os_str().to_owned();
    path.push(format!(".{command_id}.rollback.pending.json"));
    PathBuf::from(path)
}

fn rollback_pending_record(
    args: &RollbackArgs,
    expected: &Manifest,
) -> Result<RollbackPending, String> {
    Ok(RollbackPending {
        format: 1,
        operation: ROLLBACK_OPERATION.to_owned(),
        command_id: args.command_id.clone(),
        product: expected.product_id.as_str().to_owned(),
        version: expected.version.to_string(),
        digest: expected.digest.clone(),
        holding: args.holding.clone(),
        company: args.company.as_str().to_owned(),
        manifest: expected
            .to_json()
            .map_err(|_| ROLLBACK_PENDING_UNAVAILABLE.to_owned())?,
    })
}

fn read_rollback_pending(path: &Path) -> Result<Option<RollbackPending>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ROLLBACK_PENDING_INVALID.to_owned()),
    };
    if bytes.len() > 1_048_576 {
        return Err(ROLLBACK_PENDING_INVALID.to_owned());
    }
    let pending: RollbackPending =
        serde_json::from_slice(&bytes).map_err(|_| ROLLBACK_PENDING_INVALID.to_owned())?;
    if pending.format != 1 || pending.operation != ROLLBACK_OPERATION {
        return Err(ROLLBACK_PENDING_INVALID.to_owned());
    }
    Ok(Some(pending))
}

fn write_rollback_pending(path: &Path, pending: &RollbackPending) -> Result<(), String> {
    let bytes =
        serde_json::to_vec(pending).map_err(|_| ROLLBACK_PENDING_UNAVAILABLE.to_owned())?;
    write_pending_atomic(path, &bytes).map_err(|_| ROLLBACK_PENDING_UNAVAILABLE.to_owned())
}

fn expected_from_rollback_pending(
    pending: &RollbackPending,
    args: &RollbackArgs,
) -> Result<Manifest, String> {
    let expected = Manifest::from_json(&pending.manifest)
        .map_err(|_| ROLLBACK_PENDING_INVALID.to_owned())?;
    let matches = pending.operation == ROLLBACK_OPERATION
        && pending.command_id == args.command_id
        && pending.product == args.product
        && pending.version == expected.version.to_string()
        && pending.digest == expected.digest
        && pending.holding == args.holding
        && pending.company == args.company.as_str()
        && expected.product_id.as_str() == pending.product;
    if matches {
        Ok(expected)
    } else {
        Err(ROLLBACK_PENDING_CONFLICT.to_owned())
    }
}

fn check_rollback_pending(
    pending: &RollbackPending,
    args: &RollbackArgs,
    expected: &Manifest,
) -> Result<(), String> {
    let stored = expected_from_rollback_pending(pending, args)?;
    if stored == *expected {
        Ok(())
    } else {
        Err(ROLLBACK_PENDING_CONFLICT.to_owned())
    }
}

fn check_rollback_still_current(
    fresh: &Registry,
    product_id: &ProductId,
    command_id: &str,
    expected: &Manifest,
) -> Result<(), String> {
    if let Some((recorded, receipt)) = fresh.recorded_rollback(command_id) {
        let valid = receipt.command_id == command_id
            && receipt.product_id == *product_id
            && recorded.product_id == *product_id
            && receipt.version == recorded.version
            && receipt.digest == recorded.digest
            && recorded == *expected;
        if valid {
            return Ok(());
        }
        return Err(
            rollback_code(&CatalogError::CommandConflict(command_id.to_owned())).to_owned(),
        );
    }
    match fresh.rollback_target(product_id) {
        Some(current) if current == *expected => Ok(()),
        Some(_) => Err(
            rollback_code(&CatalogError::CommandConflict(command_id.to_owned())).to_owned(),
        ),
        None => Err(
            rollback_code(&CatalogError::NothingToRollBack(product_id.clone())).to_owned(),
        ),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingKind {
    Install,
    Rollback,
}

#[derive(Debug, PartialEq, Eq)]
enum PendingBlock {
    Unavailable,
    Invalid,
    Conflict,
}

fn pending_name_bytes(name: &std::ffi::OsStr) -> Vec<u8> {
    #[cfg(unix)]
    fn bytes(name: &std::ffi::OsStr) -> Vec<u8> {
        use std::os::unix::ffi::OsStrExt;
        name.as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    fn bytes(name: &std::ffi::OsStr) -> Vec<u8> {
        name.to_string_lossy().into_owned().into_bytes()
    }
    bytes(name)
}

fn strip_prefix_bytes<'a>(value: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    value
        .starts_with(prefix)
        .then(|| &value[prefix.len()..])
}

fn strip_suffix_bytes<'a>(value: &'a [u8], suffix: &[u8]) -> Option<&'a [u8]> {
    value
        .ends_with(suffix)
        .then(|| &value[..value.len() - suffix.len()])
}

fn classify_pending_name(
    name: &[u8],
    prefix: &[u8],
) -> Result<Option<(String, PendingKind)>, PendingBlock> {
    let Some(rest) = strip_prefix_bytes(name, prefix) else {
        return Ok(None);
    };
    let (segment, kind) =
        if let Some(segment) = strip_suffix_bytes(rest, b".rollback.pending.json") {
            (segment, PendingKind::Rollback)
        } else if let Some(segment) = strip_suffix_bytes(rest, b".pending.json") {
            (segment, PendingKind::Install)
        } else {
            return Ok(None);
        };
    let Ok(segment) = std::str::from_utf8(segment) else {
        return Err(PendingBlock::Invalid);
    };
    if !valid_command_id(segment) {
        return Err(PendingBlock::Invalid);
    }
    Ok(Some((segment.to_owned(), kind)))
}

fn scan_other_pendings(
    registry: &Path,
    command_id: &str,
    product: &str,
    own: PendingKind,
) -> Result<(), PendingBlock> {
    let file_name = registry
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(PendingBlock::Unavailable)?;
    let prefix = format!("{file_name}.");
    let parent = registry
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let entries = std::fs::read_dir(parent).map_err(|_| PendingBlock::Unavailable)?;
    for entry in entries {
        let entry = entry.map_err(|_| PendingBlock::Unavailable)?;
        let name = pending_name_bytes(&entry.file_name());
        let Some((segment, kind)) = classify_pending_name(&name, prefix.as_bytes())? else {
            continue;
        };
        if segment.as_str() == command_id {
            if kind != own {
                return Err(PendingBlock::Conflict);
            }
            continue;
        }
        let (other_command, other_product) = match kind {
            PendingKind::Install => match read_pending(&entry.path()) {
                Ok(Some(pending)) => (pending.command_id, pending.product),
                Ok(None) => continue,
                Err(_) => return Err(PendingBlock::Invalid),
            },
            PendingKind::Rollback => match read_rollback_pending(&entry.path()) {
                Ok(Some(pending)) => (pending.command_id, pending.product),
                Ok(None) => continue,
                Err(_) => return Err(PendingBlock::Invalid),
            },
        };
        if other_command.as_str() != segment.as_str() {
            return Err(PendingBlock::Invalid);
        }
        if other_product == product {
            return Err(PendingBlock::Conflict);
        }
    }
    Ok(())
}

fn check_no_other_install_pending(
    registry: &Path,
    command_id: &str,
    product: &str,
) -> Result<(), String> {
    scan_other_pendings(registry, command_id, product, PendingKind::Install).map_err(|block| {
        match block {
            PendingBlock::Unavailable => PENDING_UNAVAILABLE.to_owned(),
            PendingBlock::Invalid => PENDING_INVALID.to_owned(),
            PendingBlock::Conflict => PENDING_CONFLICT.to_owned(),
        }
    })
}

fn check_no_other_rollback_pending(
    registry: &Path,
    args: &RollbackArgs,
) -> Result<(), String> {
    scan_other_pendings(registry, &args.command_id, &args.product, PendingKind::Rollback)
        .map_err(|block| match block {
            PendingBlock::Unavailable => ROLLBACK_PENDING_UNAVAILABLE.to_owned(),
            PendingBlock::Invalid => ROLLBACK_PENDING_INVALID.to_owned(),
            PendingBlock::Conflict => ROLLBACK_PENDING_CONFLICT.to_owned(),
        })
}

fn rollback_expected(
    snapshot: &Registry,
    pending_expected: Option<Manifest>,
    product_id: &ProductId,
    command_id: &str,
) -> Result<Manifest, String> {
    if let Some(expected) = pending_expected {
        return Ok(expected);
    }
    if let Some((manifest, receipt)) = snapshot.recorded_rollback(command_id) {
        let valid = receipt.command_id == command_id
            && receipt.product_id == *product_id
            && manifest.product_id == *product_id
            && receipt.version == manifest.version
            && receipt.digest == manifest.digest;
        if !valid {
            return Err(
                rollback_code(&CatalogError::CommandConflict(command_id.to_owned()))
                    .to_owned(),
            );
        }
        return Ok(manifest);
    }
    snapshot.rollback_target(product_id).ok_or_else(|| {
        rollback_code(&CatalogError::NothingToRollBack(product_id.clone())).to_owned()
    })
}

fn rollback_applied(
    registry: &Registry,
    receipt: &RegistryReceipt,
    command_id: &str,
    product_id: &ProductId,
    expected: &Manifest,
) -> bool {
    receipt.command_id == command_id
        && receipt.product_id == *product_id
        && receipt.version == expected.version
        && receipt.digest == expected.digest
        && registry.staged_version(product_id) == Some(expected.version)
}

fn rollback_preflight(
    registry: &Registry,
    trust: &dyn TrustPort,
    command_id: &str,
    product_id: &ProductId,
    expected: &Manifest,
    scope: &Scope,
    args: &RollbackArgs,
) -> Result<RegistryReceipt, String> {
    if expected.product_id != *product_id || args.product != product_id.as_str() {
        return Err(ROLLBACK_PRODUCT_MISMATCH.to_owned());
    }
    if expected.default_workflow.is_none() {
        return Err(DEFAULT_WORKFLOW_MISSING.to_owned());
    }
    erpx_platform_composition::workflow_install::require_signed_company(expected, &args.company)
        .map_err(|error| error.code.to_owned())?;
    check_scope_rollback(scope, args, expected)?;
    let mut probe = registry.clone();
    let receipt = probe
        .rollback_to(trust, command_id, product_id, expected)
        .map_err(|error| rollback_code(&error).to_owned())?;
    if rollback_applied(&probe, &receipt, command_id, product_id, expected) {
        Ok(receipt)
    } else {
        Err(rollback_code(&CatalogError::CommandConflict(
            command_id.to_owned(),
        ))
        .to_owned())
    }
}

fn register_rolled_back(
    store: &FileStore,
    trust: &dyn TrustPort,
    command_id: &str,
    product_id: &ProductId,
    expected: &Manifest,
    trusted_host: u32,
) -> Result<RegistryReceipt, String> {
    for _ in 0..3 {
        let mut registry = match store.load() {
            Ok(Some(registry)) => registry,
            Ok(None) => {
                return Err(
                    rollback_code(&CatalogError::NothingToRollBack(product_id.clone()))
                        .to_owned(),
                )
            }
            Err(StoreError::StaleWrite) => continue,
            Err(_) => return Err(ROLLBACK_REGISTRY_PENDING.to_owned()),
        };
        if registry.host_api_major() != trusted_host {
            return Err(ROLLBACK_HOST_MISMATCH.to_owned());
        }
        let receipt = registry
            .rollback_to(trust, command_id, product_id, expected)
            .map_err(|error| rollback_code(&error).to_owned())?;
        if !rollback_applied(&registry, &receipt, command_id, product_id, expected) {
            return Err(
                rollback_code(&CatalogError::CommandConflict(command_id.to_owned()))
                    .to_owned(),
            );
        }
        match store.save(&registry) {
            Ok(()) => return Ok(receipt),
            Err(StoreError::StaleWrite) => continue,
            Err(_) => return Err(ROLLBACK_REGISTRY_PENDING.to_owned()),
        }
    }
    Err(ROLLBACK_REGISTRY_PENDING.to_owned())
}

fn rollback_db(
    manifest: &DatabaseManifest,
    document: &serde_json::Value,
    args: &RollbackArgs,
    product: &str,
    pinned: &[String],
) -> Result<DatabaseConfig, String> {
    resolve_product_db(
        manifest,
        document,
        &args.holding,
        args.company.as_str(),
        product,
        pinned,
        "PRODUCT_ROLLBACK_PRODUCT_DATABASE_MISMATCH",
        "PRODUCT_ROLLBACK_PRODUCT_DATABASE_REQUIRED",
        "PRODUCT_ROLLBACK_HOLDING_DATABASE_UNAVAILABLE",
    )
}

async fn execute_rollback(
    pool: &erpx_platform_runtime_server::public::postgres::DatabasePool,
    expected_database: &str,
    expected_role: &str,
    trust: &erpx_platform_composition::workflow_install::SignedManifestTrust,
    expected: &Manifest,
    args: &RollbackArgs,
) -> Result<serde_json::Value, String> {
    const UNAVAILABLE: &str = "PRODUCT_ROLLBACK_DATABASE_UNAVAILABLE";
    const PERSISTENCE: &str = "WORKFLOW_INSTALL_PERSISTENCE_FAILED";
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| UNAVAILABLE.to_owned())?;
    use sqlx::Row as _;
    let identity = sqlx::query(SESSION_IDENTITY_QUERY)
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| UNAVAILABLE.to_owned())?;
    let database: String = identity
        .try_get("database")
        .map_err(|_| UNAVAILABLE.to_owned())?;
    let role: String = identity
        .try_get("role")
        .map_err(|_| UNAVAILABLE.to_owned())?;
    let privileged: bool = identity
        .try_get("privileged")
        .map_err(|_| UNAVAILABLE.to_owned())?;
    if !session_isolated(
        expected_database,
        expected_role,
        &database,
        &role,
        privileged,
    ) {
        return Err("PRODUCT_ROLLBACK_DATABASE_IDENTITY_MISMATCH".to_owned());
    }
    let schema_ready: bool =
        sqlx::query_scalar("SELECT to_regclass('public.default_workflow_selections') IS NOT NULL")
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| "PRODUCT_ROLLBACK_SCHEMA_UNAVAILABLE".to_owned())?;
    if !schema_ready {
        return Err("PRODUCT_ROLLBACK_SCHEMA_UNAVAILABLE".to_owned());
    }
    let mut transaction = connection
        .begin()
        .await
        .map_err(|_| PERSISTENCE.to_owned())?;
    let installed =
        erpx_platform_composition::workflow_install::install_signed_product_default_workflow(
            &mut transaction,
            trust,
            expected,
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
                "product": expected.product_id.to_string(),
                "version": expected.version.to_string(),
                "holding": args.holding,
                "company": args.company.as_str(),
                "operation": ROLLBACK_OPERATION,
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

pub async fn run_rollback(arguments: &[String]) -> Result<(), String> {
    let args = parse_rollback(arguments)?;
    let product_id = ProductId::new(args.product.clone())
        .map_err(|error| rollback_code(&error).to_owned())?;
    let (policy, pinned) = load_pinned_policy(&args.trust, "PRODUCT_ROLLBACK_PINNED_TRUST_MISMATCH")?;
    let store = FileStore::new(args.registry.clone());
    let snapshot = load_rollback_snapshot(&store, &product_id)?;
    let trusted_host = snapshot.host_api_major();
    let pending_path = rollback_pending_path(&args.registry, &args.command_id);
    let pending_expected = {
        let _lock =
            registry_lock(&args.registry).map_err(|_| ROLLBACK_PENDING_UNAVAILABLE.to_owned())?;
        match read_rollback_pending(&pending_path)? {
            Some(pending) => Some(expected_from_rollback_pending(&pending, &args)?),
            None => None,
        }
    };
    let expected =
        rollback_expected(&snapshot, pending_expected, &product_id, &args.command_id)?;
    if expected.product_id != product_id {
        return Err(ROLLBACK_PRODUCT_MISMATCH.to_owned());
    }
    if expected.default_workflow.is_none() {
        return Err(DEFAULT_WORKFLOW_MISSING.to_owned());
    }
    erpx_platform_composition::workflow_install::require_signed_company(&expected, &args.company)
        .map_err(|error| error.code.to_owned())?;
    let binding = verified_binding(&expected, &policy);
    resolve_verified(&expected, binding.as_ref())?;
    let trust =
        erpx_platform_composition::workflow_install::SignedManifestTrust::new(policy.into_trust());
    let scope = read_scope(&scope_path(&args.registry))
        .map_err(|code| rollback_scope_code(&code).to_owned())?;
    rollback_preflight(
        &snapshot,
        &trust,
        &args.command_id,
        &product_id,
        &expected,
        &scope,
        &args,
    )?;
    let raw = tokio::fs::read_to_string(&args.database_manifest)
        .await
        .map_err(|_| "PRODUCT_ROLLBACK_DATABASE_MANIFEST_INVALID".to_owned())?;
    let database_manifest = DatabaseManifest::parse(&raw)
        .map_err(|_| "PRODUCT_ROLLBACK_DATABASE_MANIFEST_INVALID".to_owned())?;
    let document: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|_| "PRODUCT_ROLLBACK_DATABASE_MANIFEST_INVALID".to_owned())?;
    let configuration = rollback_db(
        &database_manifest,
        &document,
        &args,
        expected.product_id.as_str(),
        &pinned,
    )?;
    let expected_database = configuration
        .database_name()
        .ok_or_else(|| "PRODUCT_ROLLBACK_HOLDING_DATABASE_UNAVAILABLE".to_owned())?
        .to_owned();
    let expected_role = product_role(
        &document,
        &args.holding,
        args.company.as_str(),
        expected.product_id.as_str(),
    )
    .ok_or_else(|| ROLLBACK_PRODUCT_MISMATCH.to_owned())?;
    let pool = connect_pool(
        &configuration,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "PRODUCT_ROLLBACK_DATABASE_UNAVAILABLE".to_owned())?;
    let pending_result = {
        match registry_lock(&args.registry) {
            Err(_) => Err(ROLLBACK_PENDING_UNAVAILABLE.to_owned()),
            Ok(_lock) => {
                let revalidate = || -> Result<(), String> {
                    let fresh = load_rollback_snapshot(&store, &product_id)?;
                    if fresh.host_api_major() != trusted_host {
                        return Err(ROLLBACK_HOST_MISMATCH.to_owned());
                    }
                    check_rollback_still_current(
                        &fresh,
                        &product_id,
                        &args.command_id,
                        &expected,
                    )?;
                    check_no_other_rollback_pending(&args.registry, &args)?;
                    match read_rollback_pending(&pending_path)? {
                        Some(pending) => check_rollback_pending(&pending, &args, &expected),
                        None => write_rollback_pending(
                            &pending_path,
                            &rollback_pending_record(&args, &expected)?,
                        ),
                    }
                };
                revalidate()
            }
        }
    };
    if let Err(error) = pending_result {
        pool.close().await;
        return Err(error);
    }
    let outcome =
        execute_rollback(&pool, &expected_database, &expected_role, &trust, &expected, &args).await;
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
    let registered = write_rollback_scope(&args.registry, &args, &expected).and_then(|()| {
        register_rolled_back(
            &store,
            &trust,
            &args.command_id,
            &product_id,
            &expected,
            trusted_host,
        )
    });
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
                    "product": expected.product_id.to_string(),
                    "version": expected.version.to_string(),
                    "holding": args.holding,
                    "company": args.company.as_str(),
                })
            );
            Err(ROLLBACK_REGISTRY_PENDING.to_owned())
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

    fn valid_bound() -> Vec<String> {
        let mut invocation = valid();
        invocation.extend(args(&[
            "--database-manifest",
            "/absolute/databases.json",
            "--holding",
            "h001",
            "--company",
            "company-1",
        ]));
        invocation
    }

    #[test]
    fn parses_product_api() {
        let parsed = parse(&valid()).expect("product-api invocation");
        assert_eq!(parsed.product, "finance");
        assert_eq!(parsed.manifest, PathBuf::from("/absolute/manifest.json"));
        assert_eq!(parsed.package, PathBuf::from("/absolute/package.bin"));
        assert_eq!(parsed.trust, PathBuf::from("/absolute/trust.json"));
        assert_eq!(parsed.listen.to_string(), "127.0.0.1:43117");
        assert_eq!(parsed.database_manifest, None);
        assert_eq!(parsed.holding, None);
        assert_eq!(parsed.company, None);
    }

    #[test]
    fn parses_bound_product_api_with_database_trio() {
        let parsed = parse(&valid_bound()).expect("bound product-api invocation");
        assert_eq!(
            parsed.database_manifest,
            Some(PathBuf::from("/absolute/databases.json"))
        );
        assert_eq!(parsed.holding.as_deref(), Some("h001"));
        assert_eq!(parsed.company.as_ref().map(CompanyId::as_str), Some("company-1"));
    }

    #[test]
    fn rejects_partial_startup_database_trio() {
        let mut only_database = valid();
        only_database.extend(args(&["--database-manifest", "/absolute/databases.json"]));
        let mut without_company = valid();
        without_company.extend(args(&[
            "--database-manifest",
            "/absolute/databases.json",
            "--holding",
            "h001",
        ]));
        let mut missing_company_value = valid_bound();
        missing_company_value[16] = "--company".to_owned();
        let mut swapped_flags = valid();
        swapped_flags.extend(args(&[
            "--holding",
            "h001",
            "--database-manifest",
            "/absolute/databases.json",
            "--company",
            "company-1",
        ]));
        for case in [
            only_database,
            without_company,
            missing_company_value,
            swapped_flags,
        ] {
            assert_eq!(
                parse(&case).expect_err("partial startup database trio"),
                crate::cli_usage()
            );
        }
    }

    #[test]
    fn rejects_invalid_bound_startup_values() {
        let mut invocation = valid_bound();
        invocation[12] = "relative/databases.json".to_owned();
        assert_eq!(
            parse(&invocation).expect_err("relative database manifest"),
            "PRODUCT_PATH_NOT_ABSOLUTE"
        );
        let mut invocation = valid_bound();
        invocation[14] = "h\u{1}001".to_owned();
        assert_eq!(
            parse(&invocation).expect_err("invalid holding"),
            "PRODUCT_API_HOLDING_INVALID"
        );
        let mut invocation = valid_bound();
        invocation[16] = "bad\u{1}company".to_owned();
        assert_eq!(
            parse(&invocation).expect_err("invalid company"),
            "PRODUCT_API_COMPANY_INVALID"
        );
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
            product_db_key(&"h".repeat(41), "company-1", "finance"),
            None
        );
    }

    #[test]
    fn product_db_key_rejects_case_hyphen_and_underscore_collisions() {
        assert_eq!(product_db_key("h001", "Company-1", "finance"), None);
        assert_eq!(product_db_key("h001", "COMPANY-1", "finance"), None);
        assert_eq!(product_db_key("h001", "company_1", "finance"), None);
        assert_eq!(product_db_key("h001", "company-1", "Finance"), None);
        assert_eq!(product_db_key("h001", "company-1", "finance_core"), None);
        assert_eq!(product_db_key("H001", "company-1", "finance"), None);
        assert_eq!(product_db_key("h-001", "company-1", "finance"), None);
        assert_eq!(product_db_key("h_001", "company-1", "finance"), None);
        assert_eq!(
            product_db_key("h001", "company-1", "legal-portal").as_deref(),
            Some("H001_COMPANY_1_LEGAL_PORTAL_DB")
        );
        assert!(owns_product_db_key(
            "H001_COMPANY_1_FINANCE_DB",
            "h001",
            "company-1",
            "finance"
        ));
        assert!(!owns_product_db_key(
            "H001_COMPANY_1_FINANCE_DB",
            "h001",
            "company_1",
            "finance"
        ));
        assert!(!owns_product_db_key(
            "H001_COMPANY_1_FINANCE_DB",
            "h001",
            "Company-1",
            "finance"
        ));
        assert!(!owns_product_db_key(
            "H001_COMPANY_1_FINANCE_DB",
            "h001",
            "company-1",
            "people"
        ));
    }

    #[test]
    fn install_db_prefers_explicit_product_database_over_holding() {
        let args = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        let document = db_document(true);
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        let resolved = install_db(&manifest, &document, &args, "finance", &[]).unwrap();
        assert_eq!(resolved.database_name(), Some("company_finance_db"));
    }

    #[test]
    fn install_db_keeps_holding_database_without_explicit_binding() {
        let args = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        let document = db_document(false);
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        assert_eq!(
            install_db(&manifest, &document, &args, "finance", &[])
                .err()
                .expect("install must not fall back to the holding database"),
            "PRODUCT_INSTALL_PRODUCT_DATABASE_REQUIRED"
        );
        let other_company = pending_args(PathBuf::from("/absolute/registry.json"), "company-9");
        let explicit_document = db_document(true);
        let manifest = DatabaseManifest::parse(&explicit_document.to_string()).unwrap();
        assert_eq!(
            install_db(&manifest, &explicit_document, &other_company, "finance", &[])
                .err()
                .expect("other company has no explicit binding"),
            "PRODUCT_INSTALL_PRODUCT_DATABASE_REQUIRED"
        );
    }

    #[test]
    fn install_and_startup_select_exact_same_product_database() {
        let args = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        let document = db_document(true);
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        assert_eq!(
            install_db(&manifest, &document, &args, "finance", &[])
                .unwrap()
                .database_name(),
            startup_db(&manifest, &document, "h001", "company-1", "finance", &[])
                .unwrap()
                .database_name()
        );
        let shared = db_document(false);
        let shared_manifest = DatabaseManifest::parse(&shared.to_string()).unwrap();
        assert_eq!(
            install_db(&shared_manifest, &shared, &args, "finance", &[]).err(),
            Some("PRODUCT_INSTALL_PRODUCT_DATABASE_REQUIRED".to_owned())
        );
        assert_eq!(
            startup_db(&shared_manifest, &shared, "h001", "company-1", "finance", &[]).err(),
            Some("PRODUCT_API_PRODUCT_DATABASE_REQUIRED".to_owned())
        );
        let mut colliding = db_document(true);
        colliding["databases"]["H001_COMPANY_1_FINANCE_DB"] =
            serde_json::json!("postgres://u:p@localhost/holding_db");
        assert_eq!(
            install_db(&manifest, &colliding, &args, "finance", &[]).err(),
            Some("PRODUCT_INSTALL_PRODUCT_DATABASE_MISMATCH".to_owned())
        );
        assert_eq!(
            startup_db(&manifest, &colliding, "h001", "company-1", "finance", &[]).err(),
            Some("PRODUCT_API_PRODUCT_DATABASE_MISMATCH".to_owned())
        );
        let mut control = db_document(true);
        control["databases"]["H001_COMPANY_1_FINANCE_DB"] =
            serde_json::json!("postgres://u:p@localhost/control_db");
        assert_eq!(
            install_db(&manifest, &control, &args, "finance", &[]).err(),
            Some("PRODUCT_INSTALL_PRODUCT_DATABASE_MISMATCH".to_owned())
        );
        assert_eq!(
            startup_db(&manifest, &control, "h001", "company-1", "finance", &[]).err(),
            Some("PRODUCT_API_PRODUCT_DATABASE_MISMATCH".to_owned())
        );
    }

    #[test]
    fn install_db_rejects_unknown_holding_even_with_explicit_binding() {
        let mut args = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        args.holding = "h002".to_owned();
        let document = db_document(true);
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        assert_eq!(
            install_db(&manifest, &document, &args, "finance", &[])
                .err()
                .expect("unknown holding"),
            "PRODUCT_INSTALL_HOLDING_DATABASE_UNAVAILABLE"
        );
    }

    #[test]
    fn startup_db_requires_verified_explicit_product_database() {
        let document = db_document(true);
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        let resolved =
            startup_db(&manifest, &document, "h001", "company-1", "finance", &[]).unwrap();
        assert_eq!(resolved.database_name(), Some("company_finance_db"));
        let shared = db_document(false);
        let shared_manifest = DatabaseManifest::parse(&shared.to_string()).unwrap();
        assert_eq!(
            startup_db(&shared_manifest, &shared, "h001", "company-1", "finance", &[])
                .err()
                .expect("holding fallback is not product ownership"),
            "PRODUCT_API_PRODUCT_DATABASE_REQUIRED"
        );
        assert_eq!(
            startup_db(&manifest, &document, "h001", "company-9", "finance", &[])
                .err()
                .expect("other company has no explicit binding"),
            "PRODUCT_API_PRODUCT_DATABASE_REQUIRED"
        );
        let mut colliding = db_document(true);
        colliding["databases"]["H001_COMPANY_1_FINANCE_DB"] =
            serde_json::json!("postgres://u:p@localhost/holding_db");
        assert_eq!(
            startup_db(&manifest, &colliding, "h001", "company-1", "finance", &[])
                .err()
                .expect("explicit binding collides with holding database"),
            "PRODUCT_API_PRODUCT_DATABASE_MISMATCH"
        );
        assert_eq!(
            startup_db(&manifest, &document, "h002", "company-1", "finance", &[])
                .err()
                .expect("unknown holding"),
            "PRODUCT_API_HOLDING_DATABASE_UNAVAILABLE"
        );
    }

    #[test]
    fn startup_db_never_borrows_another_products_database_when_own_key_missing() {
        let mut document = db_document(false);
        document["databases"]["H001_COMPANY_1_POS_DB"] =
            serde_json::json!("postgres://u:p@localhost/company_pos_db");
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        assert_eq!(
            startup_db(&manifest, &document, "h001", "company-1", "pos", &[])
                .unwrap()
                .database_name(),
            Some("company_pos_db")
        );
        assert_eq!(
            startup_db(&manifest, &document, "h001", "company-1", "finance", &[])
                .err()
                .expect("own key missing must not borrow another product database"),
            "PRODUCT_API_PRODUCT_DATABASE_REQUIRED"
        );
        let args = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        assert_eq!(
            install_db(&manifest, &document, &args, "finance", &[])
                .err()
                .expect("install must not borrow another product database"),
            "PRODUCT_INSTALL_PRODUCT_DATABASE_REQUIRED"
        );
    }

    #[test]
    fn ambiguous_company_encodings_never_reuse_another_companys_database() {
        let document = db_document(true);
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        for raw in ["company_1", "Company-1", "COMPANY-1"] {
            let args = pending_args(PathBuf::from("/absolute/registry.json"), raw);
            assert_eq!(
                install_db(&manifest, &document, &args, "finance", &[])
                    .err()
                    .expect("ambiguous company must not fall back to the holding database"),
                "PRODUCT_INSTALL_PRODUCT_DATABASE_MISMATCH",
                "{raw}"
            );
            assert_eq!(
                startup_db(&manifest, &document, "h001", raw, "finance", &[])
                    .err()
                    .expect("ambiguous company must not reuse the canonical binding"),
                "PRODUCT_API_PRODUCT_DATABASE_MISMATCH",
                "{raw}"
            );
        }
        let canonical = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        assert_eq!(
            install_db(&manifest, &document, &canonical, "finance", &[])
                .unwrap()
                .database_name(),
            Some("company_finance_db")
        );
    }

    #[test]
    fn startup_session_requires_exact_database_role_and_unprivileged_principal() {
        assert!(session_isolated("db1", "db1_app", "db1", "db1_app", false));
        for (database, role, privileged) in [
            ("db2", "db1_app", false),
            ("db1", "postgres", false),
            ("db1", "erpx_test_admin", false),
            ("db1", "db1_migration", false),
            ("db1", "db1_app", true),
            ("", "db1_app", false),
            ("db1", "", false),
        ] {
            assert!(
                !session_isolated("db1", "db1_app", database, role, privileged),
                "{database} {role} {privileged}"
            );
        }
        assert!(!session_isolated("", "db1_app", "", "db1_app", false));
        assert!(!session_isolated("db1", "", "db1", "", false));
    }

    #[test]
    fn url_role_extracts_exact_username() {
        assert_eq!(
            url_role("postgres://db1_app:pw@localhost/db1").as_deref(),
            Some("db1_app")
        );
        assert_eq!(
            url_role("postgresql://db1_app:pw@localhost/db1").as_deref(),
            Some("db1_app")
        );
        for (url, expected) in [
            ("postgres://%64b1_app:pw@localhost/db1", "db1_app"),
            ("postgres://db1_app%40evil:pw@localhost/db1", "db1_app@evil"),
            ("postgres://db1_app:p%40w@localhost/db1", "db1_app"),
            ("postgres://db1_app:p@w@localhost/db1", "db1_app"),
        ] {
            assert_eq!(url_role(url).as_deref(), Some(expected), "{url}");
        }
        for url in [
            "postgres://:pw@localhost/db1",
            "postgres://localhost/db1",
            "postgres://db1_%zz_app:pw@localhost/db1",
            "postgres://db1_%:pw@localhost/db1",
            "postgres://db1%ff_app:pw@localhost/db1",
            "mysql://db1_app:pw@localhost/db1",
        ] {
            assert_eq!(url_role(url), None, "{url}");
        }
    }

    #[test]
    fn install_session_uses_exact_product_role_and_rejects_privileged_owner() {
        let mut document = db_document(true);
        document["databases"]["H001_COMPANY_1_FINANCE_DB"] =
            serde_json::json!("postgres://finance_app:pw@localhost/company_finance_db");
        assert_eq!(
            product_role(&document, "h001", "company-1", "finance").as_deref(),
            Some("finance_app")
        );
        for url in [
            "postgres://%66inance_app:pw@localhost/company_finance_db",
            "postgres://finance_app:p%40w@localhost/company_finance_db",
            "postgres://finance_app:p@w@localhost/company_finance_db",
        ] {
            document["databases"]["H001_COMPANY_1_FINANCE_DB"] = serde_json::json!(url);
            assert_eq!(
                product_role(&document, "h001", "company-1", "finance").as_deref(),
                Some("finance_app"),
                "{url}"
            );
        }
        for url in [
            "postgres://company_finance_db",
            "postgres://finance%zz_app:pw@localhost/company_finance_db",
        ] {
            document["databases"]["H001_COMPANY_1_FINANCE_DB"] = serde_json::json!(url);
            assert_eq!(
                product_role(&document, "h001", "company-1", "finance"),
                None,
                "{url}"
            );
        }
        for predicate in ["rolsuper", "rolbypassrls", "datdba"] {
            assert!(SESSION_IDENTITY_QUERY.contains(predicate), "{predicate}");
        }
        document["databases"]["H001_COMPANY_1_FINANCE_DB"] =
            serde_json::json!("postgres://finance_app:pw@localhost/company_finance_db");
        let expected_role =
            product_role(&document, "h001", "company-1", "finance").expect("exact product role");
        assert!(session_isolated(
            "company_finance_db",
            &expected_role,
            "company_finance_db",
            "finance_app",
            false
        ));
        for (database, role, privileged) in [
            ("holding_db", "finance_app", false),
            ("company_finance_db", "postgres", false),
            ("company_finance_db", "finance_migration", false),
            ("company_finance_db", "finance_app", true),
        ] {
            assert!(
                !session_isolated("company_finance_db", &expected_role, database, role, privileged),
                "{database} {role} {privileged}"
            );
        }
    }

    #[test]
    fn hyphen_boundary_cannot_reuse_canonical_product_database() {
        let document = db_document(true);
        let manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        assert_eq!(
            startup_db(&manifest, &document, "h001", "company", "1-finance", &[])
                .err()
                .expect("shifted boundary must not reuse canonical binding"),
            "PRODUCT_API_PRODUCT_DATABASE_MISMATCH"
        );
        let shifted = pending_args(PathBuf::from("/absolute/registry.json"), "company");
        assert_eq!(
            install_db(&manifest, &document, &shifted, "1-finance", &[])
                .err()
                .expect("install must not reuse canonical binding"),
            "PRODUCT_INSTALL_PRODUCT_DATABASE_MISMATCH"
        );
        assert_eq!(
            startup_db(&manifest, &document, "h001", "company-1", "finance", &[])
                .unwrap()
                .database_name(),
            Some("company_finance_db")
        );
        let canonical = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        assert_eq!(
            install_db(&manifest, &document, &canonical, "finance", &[])
                .unwrap()
                .database_name(),
            Some("company_finance_db")
        );
        let mut acme = db_document(false);
        acme["databases"]["H001_ACME_FINANCE_POS_DB"] =
            serde_json::json!("postgres://u:p@localhost/acme_pos_db");
        let acme_manifest = DatabaseManifest::parse(&acme.to_string()).unwrap();
        assert_eq!(
            startup_db(&acme_manifest, &acme, "h001", "acme-finance", "pos", &[])
                .unwrap()
                .database_name(),
            Some("acme_pos_db")
        );
        let mut legal = db_document(false);
        legal["databases"]["H001_COMPANY_1_LEGAL_PORTAL_DB"] =
            serde_json::json!("postgres://u:p@localhost/legal_portal_db");
        let legal_manifest = DatabaseManifest::parse(&legal.to_string()).unwrap();
        let pinned = vec!["legal-portal".to_string()];
        assert_eq!(
            startup_db(
                &legal_manifest,
                &legal,
                "h001",
                "company",
                "1-legal-portal",
                &pinned
            )
            .err()
            .expect("shifted boundary must not reuse pinned product binding"),
            "PRODUCT_API_PRODUCT_DATABASE_MISMATCH"
        );
        let shifted_legal = pending_args(PathBuf::from("/absolute/registry.json"), "company");
        assert_eq!(
            install_db(&legal_manifest, &legal, &shifted_legal, "1-legal-portal", &pinned)
                .err()
                .expect("install must not reuse pinned product binding"),
            "PRODUCT_INSTALL_PRODUCT_DATABASE_MISMATCH"
        );
        assert_eq!(
            startup_db(
                &legal_manifest,
                &legal,
                "h001",
                "company-1",
                "legal-portal",
                &pinned
            )
            .unwrap()
            .database_name(),
            Some("legal_portal_db")
        );
        let legal_owner = pending_args(PathBuf::from("/absolute/registry.json"), "company-1");
        assert_eq!(
            install_db(&legal_manifest, &legal, &legal_owner, "legal-portal", &pinned)
                .unwrap()
                .database_name(),
            Some("legal_portal_db")
        );
    }

    #[test]
    fn pinned_products_reads_trust_entries_that_can_own_a_key() {
        let path = trust_file(
            "pinned-products",
            &[
                trust_entry("p", "o", "legal-portal", None),
                trust_entry("p", "o", "external.example.kitchen", Some(&[])),
                trust_entry("p", "o", "finance", None),
            ],
            now_secs(),
        );
        assert_eq!(
            pinned_products(&path),
            Some(vec!["finance".to_string(), "legal-portal".to_string()])
        );
        assert_eq!(pinned_products(&path.with_extension("missing")), None);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pinned_captured_at_verification_survives_trust_file_swap() {
        use erpx_catalog::SealPort as _;
        let dir = temp_dir("pinned-snapshot-swap");
        let key = erpx_catalog::RingSeal.generate().unwrap();
        let hex = hex::encode(key.public_key());
        let package = b"package";
        let mut manifest = manifest_roots("finance", "ERPX", "finance-team", &["finance"]);
        manifest.digest = erpx_catalog::package_digest(package);
        manifest.signature = None;
        manifest.signature = Some(erpx_catalog::sign(key.pkcs8(), &manifest).unwrap());
        let manifest_path = dir.join("manifest.json");
        std::fs::write(&manifest_path, manifest.to_json().unwrap()).unwrap();
        let package_path = dir.join("package.bin");
        std::fs::write(&package_path, package).unwrap();
        let finance = serde_json::json!({
            "publisher": "ERPX",
            "owner": "finance-team",
            "product_id": "finance",
            "public_key_hex": hex,
        })
        .to_string();
        let legal = trust_entry("p", "o", "legal-portal", None);
        let trust_path = trust_file(
            "pinned-snapshot-swap-trust",
            &[finance.clone(), legal],
            now_secs(),
        );
        let (_, _, pinned) = verify_with_pinned(
            "finance",
            &manifest_path,
            &package_path,
            &trust_path,
            "PRODUCT_API_PRODUCT_DATABASE_MISMATCH",
        )
        .unwrap();
        assert_eq!(
            pinned,
            vec!["finance".to_string(), "legal-portal".to_string()]
        );
        let swapped = trust_file("pinned-snapshot-swapped", &[finance], now_secs());
        std::fs::copy(&swapped, &trust_path).unwrap();
        assert_eq!(
            pinned_products(&trust_path),
            Some(vec!["finance".to_string()])
        );
        let mut document = db_document(false);
        document["databases"]["H001_COMPANY_1_LEGAL_PORTAL_DB"] =
            serde_json::json!("postgres://u:p@localhost/legal_portal_db");
        let database_manifest = DatabaseManifest::parse(&document.to_string()).unwrap();
        assert_eq!(
            startup_db(
                &database_manifest,
                &document,
                "h001",
                "company",
                "1-legal-portal",
                &pinned
            )
            .err()
            .expect("shifted boundary must not reuse pinned product binding"),
            "PRODUCT_API_PRODUCT_DATABASE_MISMATCH"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(trust_path.parent().unwrap());
        let _ = std::fs::remove_dir_all(swapped.parent().unwrap());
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

    #[tokio::test]
    async fn install_rejects_mismatched_database_owner_before_pending_write() {
        use erpx_catalog::SealPort as _;
        let dir = temp_dir("install-mismatch");
        let key = erpx_catalog::RingSeal.generate().unwrap();
        let hex = hex::encode(key.public_key());
        let package = b"package";
        let mut manifest = manifest_roots("finance", "ERPX", "finance-team", &["finance"]);
        manifest.digest = erpx_catalog::package_digest(package);
        manifest.signature = None;
        manifest.signature = Some(erpx_catalog::sign(key.pkcs8(), &manifest).unwrap());
        let manifest_path = dir.join("manifest.json");
        std::fs::write(&manifest_path, manifest.to_json().unwrap()).unwrap();
        let package_path = dir.join("package.bin");
        std::fs::write(&package_path, package).unwrap();
        let entry = serde_json::json!({
            "publisher": "ERPX",
            "owner": "finance-team",
            "product_id": "finance",
            "public_key_hex": hex,
        })
        .to_string();
        let trust_path = trust_file("install-mismatch-trust", &[entry], now_secs());
        let mut document = db_document(true);
        document["databases"]["H001_COMPANY_1_FINANCE_DB"] =
            serde_json::json!("postgres://u:p@localhost/holding_db");
        let database_path = dir.join("databases.json");
        std::fs::write(&database_path, document.to_string()).unwrap();
        let registry = dir.join("registry.json");
        let mut seeded = Registry::new(3);
        seeded
            .add_module("finance", Version::new(1, 0, 0))
            .unwrap();
        FileStore::new(&registry).save(&seeded).unwrap();
        let invocation = args(&[
            "product-install",
            "--product",
            "finance",
            "--manifest",
            manifest_path.to_str().unwrap(),
            "--package",
            package_path.to_str().unwrap(),
            "--trust",
            trust_path.to_str().unwrap(),
            "--database-manifest",
            database_path.to_str().unwrap(),
            "--holding",
            "h001",
            "--company",
            "company-1",
            "--registry",
            registry.to_str().unwrap(),
            "--command-id",
            "install-1",
        ]);
        assert_eq!(
            run_install(&invocation)
                .await
                .expect_err("mismatched database owner"),
            "PRODUCT_INSTALL_DATABASE_MANIFEST_INVALID"
        );
        assert!(!pending_path(&registry, "install-1").exists());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(trust_path.parent().unwrap());
    }

    #[tokio::test]
    async fn startup_database_missing_manifest_fails() {
        use erpx_catalog::SealPort as _;
        let dir = temp_dir("startup-missing-manifest");
        let key = erpx_catalog::RingSeal.generate().unwrap();
        let hex = hex::encode(key.public_key());
        let package = b"package";
        let mut manifest = manifest_roots("finance", "ERPX", "finance-team", &["finance"]);
        manifest.digest = erpx_catalog::package_digest(package);
        manifest.signature = None;
        manifest.signature = Some(erpx_catalog::sign(key.pkcs8(), &manifest).unwrap());
        let manifest_path = dir.join("manifest.json");
        std::fs::write(&manifest_path, manifest.to_json().unwrap()).unwrap();
        let package_path = dir.join("package.bin");
        std::fs::write(&package_path, package).unwrap();
        let entry = serde_json::json!({
            "publisher": "ERPX",
            "owner": "finance-team",
            "product_id": "finance",
            "public_key_hex": hex,
        })
        .to_string();
        let trust_path = trust_file("startup-missing-manifest-trust", &[entry], now_secs());
        let (manifest, policy, pinned) = verify_with_pinned(
            "finance",
            &manifest_path,
            &package_path,
            &trust_path,
            "PRODUCT_API_PRODUCT_DATABASE_MISMATCH",
        )
        .unwrap();
        let trust = erpx_platform_composition::workflow_install::SignedManifestTrust::new(
            policy.into_trust(),
        );
        let mut bound = parse(&valid_bound()).unwrap();
        bound.database_manifest = Some(dir.join("missing-databases.json"));
        assert_eq!(
            verify_startup_database(&bound, &manifest, &trust, &pinned)
                .await
                .expect_err("missing database manifest"),
            "PRODUCT_API_DATABASE_MANIFEST_INVALID"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(trust_path.parent().unwrap());
    }

    struct RevokingTrust;

    impl TrustPort for RevokingTrust {
        fn verify(&self, _manifest: &Manifest) -> Result<String, TrustError> {
            Err(TrustError::Revoked)
        }
    }

    fn rollback_manifest(version: Version, digest: char, reversible: bool) -> Manifest {
        let mut manifest = signed_manifest(version);
        manifest.digest = digest.to_string().repeat(64);
        manifest.migration.reversible = reversible;
        manifest
    }

    fn seed_rollback_registry(manifests: &[Manifest]) -> Registry {
        let mut registry = Registry::new(3);
        for (index, manifest) in manifests.iter().enumerate() {
            registry
                .install(
                    &PublisherTrust,
                    &format!("install-{}", index + 1),
                    manifest.clone(),
                )
                .unwrap();
            registry.enable(&PublisherTrust, &manifest.product_id).unwrap();
        }
        registry
    }

    fn rollback_test_args(registry: PathBuf, company: &str) -> RollbackArgs {
        RollbackArgs {
            product: "finance".to_owned(),
            trust: PathBuf::from("/absolute/trust.json"),
            database_manifest: PathBuf::from("/absolute/databases.json"),
            holding: "h001".to_owned(),
            company: CompanyId::new(company).unwrap(),
            registry,
            command_id: "rollback-1".to_owned(),
        }
    }

    fn empty_scope() -> Scope {
        Scope {
            format: 1,
            entries: Vec::new(),
        }
    }

    fn valid_rollback() -> Vec<String> {
        args(&[
            "product-rollback",
            "--product",
            "finance",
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
            "rollback-1",
        ])
    }

    #[test]
    fn parses_product_rollback_without_caller_host_override() {
        let parsed = parse_rollback(&valid_rollback()).expect("product-rollback invocation");
        assert_eq!(parsed.product, "finance");
        assert_eq!(parsed.trust, PathBuf::from("/absolute/trust.json"));
        assert_eq!(
            parsed.database_manifest,
            PathBuf::from("/absolute/databases.json")
        );
        assert_eq!(parsed.holding, "h001");
        assert_eq!(parsed.company.as_str(), "company-1");
        assert_eq!(parsed.registry, PathBuf::from("/absolute/registry.json"));
        assert_eq!(parsed.command_id, "rollback-1");
        let mut override_attempt = valid_rollback();
        override_attempt.extend(args(&["--host-major", "3"]));
        assert_eq!(
            parse_rollback(&override_attempt).expect_err("host override"),
            crate::cli_usage()
        );
        let mut invocation = valid_rollback();
        invocation[12] = "relative/registry.json".to_owned();
        assert_eq!(
            parse_rollback(&invocation).expect_err("relative registry"),
            "PRODUCT_ROLLBACK_PATH_NOT_ABSOLUTE"
        );
        let mut invocation = valid_rollback();
        invocation[14] = "bad..id".to_owned();
        assert_eq!(
            parse_rollback(&invocation).expect_err("invalid command id"),
            "PRODUCT_ROLLBACK_COMMAND_ID_INVALID"
        );
        let mut invocation = valid_rollback();
        invocation[8] = "h\u{1}001".to_owned();
        assert_eq!(
            parse_rollback(&invocation).expect_err("invalid holding"),
            "PRODUCT_ROLLBACK_HOLDING_INVALID"
        );
        let mut invocation = valid_rollback();
        invocation[10] = "bad\u{1}company".to_owned();
        assert_eq!(
            parse_rollback(&invocation).expect_err("invalid company"),
            "PRODUCT_ROLLBACK_COMPANY_INVALID"
        );
    }

    #[test]
    fn rollback_missing_registry_fails_closed_without_creating_file() {
        let dir = temp_dir("rollback-missing");
        let registry = dir.join("registry.json");
        let store = FileStore::new(&registry);
        let product = ProductId::new("finance").unwrap();
        match load_rollback_snapshot(&store, &product) {
            Ok(_) => panic!("missing registry"),
            Err(e) => assert_eq!(e, ROLLBACK_NOTHING),
        }
        assert!(!registry.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_preflight_rejects_unpinned_company_and_missing_workflow() {
        let older = rollback_manifest(Version::new(1, 4, 0), 'a', true);
        let newer = rollback_manifest(Version::new(1, 5, 0), 'b', true);
        let registry = seed_rollback_registry(&[older.clone(), newer]);
        let product = ProductId::new("finance").unwrap();
        let unpinned = rollback_test_args(PathBuf::from("/absolute/registry.json"), "company-2");
        assert_eq!(
            rollback_preflight(
                &registry,
                &PublisherTrust,
                "rollback-1",
                &product,
                &older,
                &empty_scope(),
                &unpinned,
            )
            .expect_err("unpinned company"),
            "WORKFLOW_INSTALL_COMPANY_NOT_PINNED"
        );
        let mut without_workflow = older.clone();
        without_workflow.default_workflow = None;
        let pinned = rollback_test_args(PathBuf::from("/absolute/registry.json"), "company-1");
        assert_eq!(
            rollback_preflight(
                &registry,
                &PublisherTrust,
                "rollback-1",
                &product,
                &without_workflow,
                &empty_scope(),
                &pinned,
            )
            .expect_err("missing default workflow"),
            DEFAULT_WORKFLOW_MISSING
        );
    }

    #[test]
    fn rollback_preflight_rejects_revoked_signer_and_keeps_command_reusable() {
        let older = rollback_manifest(Version::new(1, 4, 0), 'a', true);
        let newer = rollback_manifest(Version::new(1, 5, 0), 'b', true);
        let registry = seed_rollback_registry(&[older.clone(), newer]);
        let product = ProductId::new("finance").unwrap();
        let args = rollback_test_args(PathBuf::from("/absolute/registry.json"), "company-1");
        assert_eq!(
            rollback_preflight(
                &registry,
                &RevokingTrust,
                "rollback-1",
                &product,
                &older,
                &empty_scope(),
                &args,
            )
            .expect_err("revoked signer"),
            "PRODUCT_ROLLBACK_UNVERIFIED"
        );
        assert_eq!(
            registry.active_version(&product),
            Some(Version::new(1, 5, 0))
        );
        let receipt = rollback_preflight(
            &registry,
            &PublisherTrust,
            "rollback-1",
            &product,
            &older,
            &empty_scope(),
            &args,
        )
        .unwrap();
        assert_eq!(receipt.version, Version::new(1, 4, 0));
        assert_eq!(
            registry.active_version(&product),
            Some(Version::new(1, 5, 0))
        );
    }

    #[test]
    fn rollback_preflight_rejects_cross_tenant_scope_and_accepts_same_tenant() {
        let mut older = rollback_manifest(Version::new(1, 4, 0), 'a', true);
        let mut newer = rollback_manifest(Version::new(1, 5, 0), 'b', true);
        older.companies = vec!["company-1".to_owned(), "company-2".to_owned()];
        newer.companies = vec!["company-1".to_owned(), "company-2".to_owned()];
        let registry = seed_rollback_registry(&[older.clone(), newer.clone()]);
        let product = ProductId::new("finance").unwrap();
        let scope = Scope {
            format: 1,
            entries: vec![ScopeEntry {
                holding: "h001".to_owned(),
                company: "company-1".to_owned(),
                product: "finance".to_owned(),
                version: "1.5.0".to_owned(),
                digest: newer.digest.clone(),
                command_id: "install-2".to_owned(),
            }],
        };
        let other_company =
            rollback_test_args(PathBuf::from("/absolute/registry.json"), "company-2");
        assert_eq!(
            rollback_preflight(
                &registry,
                &PublisherTrust,
                "rollback-1",
                &product,
                &older,
                &scope,
                &other_company,
            )
            .expect_err("cross tenant scope"),
            ROLLBACK_SCOPE_CONFLICT
        );
        let same_company =
            rollback_test_args(PathBuf::from("/absolute/registry.json"), "company-1");
        let receipt = rollback_preflight(
            &registry,
            &PublisherTrust,
            "rollback-1",
            &product,
            &older,
            &scope,
            &same_company,
        )
        .unwrap();
        assert_eq!(receipt.version, Version::new(1, 4, 0));
    }

    #[test]
    fn rollback_preflight_denies_irreversible_and_cross_major_without_recording() {
        let older = rollback_manifest(Version::new(1, 4, 0), 'a', true);
        let irreversible = rollback_manifest(Version::new(1, 5, 0), 'b', false);
        let registry = seed_rollback_registry(&[older.clone(), irreversible]);
        let product = ProductId::new("finance").unwrap();
        let args = rollback_test_args(PathBuf::from("/absolute/registry.json"), "company-1");
        for _ in 0..2 {
            assert_eq!(
                rollback_preflight(
                    &registry,
                    &PublisherTrust,
                    "rollback-1",
                    &product,
                    &older,
                    &empty_scope(),
                    &args,
                )
                .expect_err("irreversible downgrade"),
                "PRODUCT_ROLLBACK_IRREVERSIBLE"
            );
        }
        assert_eq!(
            registry.active_version(&product),
            Some(Version::new(1, 5, 0))
        );
        assert_eq!(registry.rollback_target(&product), Some(older.clone()));
        let mut older_major = rollback_manifest(Version::new(1, 4, 0), 'a', true);
        older_major.provides_api_major = 2;
        let newer_major = rollback_manifest(Version::new(1, 5, 0), 'b', true);
        let registry = seed_rollback_registry(&[older_major.clone(), newer_major]);
        assert_eq!(
            rollback_preflight(
                &registry,
                &PublisherTrust,
                "rollback-1",
                &product,
                &older_major,
                &empty_scope(),
                &args,
            )
            .expect_err("cross major downgrade"),
            "PRODUCT_ROLLBACK_CROSS_MAJOR_DENIED"
        );
        assert_eq!(
            registry.active_version(&product),
            Some(Version::new(1, 5, 0))
        );
    }

    #[test]
    fn rollback_pending_round_trip_binds_operation_product_and_tenant() {
        let dir = temp_dir("rollback-pending");
        let registry = dir.join("registry.json");
        let pending_file = rollback_pending_path(&registry, "rollback-1");
        assert_eq!(
            pending_file,
            dir.join("registry.json.rollback-1.rollback.pending.json")
        );
        assert!(read_rollback_pending(&pending_file).unwrap().is_none());
        let manifest = rollback_manifest(Version::new(1, 4, 0), 'b', true);
        let args = rollback_test_args(registry.clone(), "company-1");
        write_rollback_pending(
            &pending_file,
            &rollback_pending_record(&args, &manifest).unwrap(),
        )
        .unwrap();
        let stored = read_rollback_pending(&pending_file).unwrap().unwrap();
        check_rollback_pending(&stored, &args, &manifest).unwrap();
        assert_eq!(expected_from_rollback_pending(&stored, &args).unwrap(), manifest);
        let other_company = rollback_test_args(registry.clone(), "company-2");
        assert_eq!(
            expected_from_rollback_pending(&stored, &other_company)
                .expect_err("company mismatch"),
            ROLLBACK_PENDING_CONFLICT
        );
        let raw = std::fs::read_to_string(&pending_file).unwrap();
        std::fs::write(
            &pending_file,
            raw.replace("\"operation\":\"rollback\"", "\"operation\":\"install\""),
        )
        .unwrap();
        assert_eq!(
            read_rollback_pending(&pending_file).err().expect("wrong operation"),
            ROLLBACK_PENDING_INVALID
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_register_retry_after_save_reverifies_pending_target_before_peek() {
        let dir = temp_dir("rollback-register-retry");
        let registry_path = dir.join("registry.json");
        let store = FileStore::new(&registry_path);
        let oldest = rollback_manifest(Version::new(1, 3, 0), 'a', true);
        let target = rollback_manifest(Version::new(1, 4, 0), 'b', true);
        let newest = rollback_manifest(Version::new(1, 5, 0), 'c', true);
        store
            .save(&seed_rollback_registry(&[
                oldest.clone(),
                target.clone(),
                newest,
            ]))
            .unwrap();
        let product = ProductId::new("finance").unwrap();
        let args = rollback_test_args(registry_path.clone(), "company-1");
        let pending_file = rollback_pending_path(&registry_path, "rollback-1");
        write_rollback_pending(
            &pending_file,
            &rollback_pending_record(&args, &target).unwrap(),
        )
        .unwrap();
        let receipt = register_rolled_back(
            &store,
            &PublisherTrust,
            "rollback-1",
            &product,
            &target,
            3,
        )
        .unwrap();
        assert_eq!(receipt.version, Version::new(1, 4, 0));
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(
            loaded.active_version(&product),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(loaded.rollback_target(&product), Some(oldest.clone()));
        let stored = read_rollback_pending(&pending_file).unwrap().unwrap();
        let retry_expected = expected_from_rollback_pending(&stored, &args).unwrap();
        assert_eq!(retry_expected, target);
        assert_ne!(loaded.rollback_target(&product), Some(retry_expected.clone()));
        let replayed = register_rolled_back(
            &store,
            &PublisherTrust,
            "rollback-1",
            &product,
            &retry_expected,
            3,
        )
        .unwrap();
        assert_eq!(replayed, receipt);
        let reloaded = store.load().unwrap().unwrap();
        assert_eq!(
            reloaded.active_version(&product),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(
            reloaded.staged_version(&product),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(reloaded.rollback_target(&product), Some(oldest));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_register_rejects_stale_expected_and_untrusted_host() {
        let dir = temp_dir("rollback-register-stale");
        let registry_path = dir.join("registry.json");
        let store = FileStore::new(&registry_path);
        let target = rollback_manifest(Version::new(1, 4, 0), 'a', true);
        let newest = rollback_manifest(Version::new(1, 5, 0), 'b', true);
        store
            .save(&seed_rollback_registry(&[target.clone(), newest]))
            .unwrap();
        let product = ProductId::new("finance").unwrap();
        let stale = rollback_manifest(Version::new(1, 3, 0), 'c', true);
        assert_eq!(
            register_rolled_back(&store, &PublisherTrust, "rollback-1", &product, &stale, 3)
                .expect_err("stale expected"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        assert_eq!(
            register_rolled_back(&store, &PublisherTrust, "rollback-1", &product, &target, 99)
                .expect_err("untrusted host"),
            ROLLBACK_HOST_MISMATCH
        );
        let receipt = register_rolled_back(
            &store,
            &PublisherTrust,
            "rollback-1",
            &product,
            &target,
            3,
        )
        .unwrap();
        assert_eq!(receipt.version, Version::new(1, 4, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_preflight_never_reapplies_recorded_target_to_newer_scope() {
        let dir = temp_dir("rollback-never-reapply");
        let registry_path = dir.join("registry.json");
        let store = FileStore::new(&registry_path);
        let oldest = rollback_manifest(Version::new(1, 3, 0), 'a', true);
        let target = rollback_manifest(Version::new(1, 4, 0), 'b', true);
        let newest = rollback_manifest(Version::new(1, 5, 0), 'c', true);
        store
            .save(&seed_rollback_registry(&[oldest, target.clone(), newest]))
            .unwrap();
        let product = ProductId::new("finance").unwrap();
        let args = rollback_test_args(registry_path.clone(), "company-1");
        register_rolled_back(
            &store,
            &PublisherTrust,
            "rollback-1",
            &product,
            &target,
            3,
        )
        .unwrap();
        let mut loaded = store.load().unwrap().unwrap();
        let newer = rollback_manifest(Version::new(1, 6, 0), 'd', true);
        loaded.install(&PublisherTrust, "install-9", newer.clone()).unwrap();
        loaded.enable(&PublisherTrust, &product).unwrap();
        store.save(&loaded).unwrap();
        let snapshot = store.load().unwrap().unwrap();
        assert_eq!(
            snapshot.active_version(&product),
            Some(Version::new(1, 6, 0))
        );
        assert_eq!(
            rollback_preflight(
                &snapshot,
                &PublisherTrust,
                "rollback-1",
                &product,
                &target,
                &empty_scope(),
                &args,
            )
            .expect_err("recorded target on newer scope"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        assert_eq!(
            snapshot.active_version(&product),
            Some(Version::new(1, 6, 0))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn completed_rollback(tag: &str) -> (PathBuf, PathBuf, RegistryReceipt, Manifest, Manifest) {
        let dir = temp_dir(tag);
        let registry_path = dir.join("registry.json");
        let store = FileStore::new(&registry_path);
        let oldest = rollback_manifest(Version::new(1, 3, 0), 'a', true);
        let target = rollback_manifest(Version::new(1, 4, 0), 'b', true);
        let newest = rollback_manifest(Version::new(1, 5, 0), 'c', true);
        store
            .save(&seed_rollback_registry(&[
                oldest.clone(),
                target.clone(),
                newest,
            ]))
            .unwrap();
        let product = ProductId::new("finance").unwrap();
        let receipt = register_rolled_back(
            &store,
            &PublisherTrust,
            "rollback-1",
            &product,
            &target,
            3,
        )
        .unwrap();
        (dir, registry_path, receipt, target, oldest)
    }

    fn completed_scope(target: &Manifest) -> Scope {
        Scope {
            format: 1,
            entries: vec![ScopeEntry {
                holding: "h001".to_owned(),
                company: "company-1".to_owned(),
                product: "finance".to_owned(),
                version: target.version.to_string(),
                digest: target.digest.clone(),
                command_id: "rollback-1".to_owned(),
            }],
        }
    }

    #[test]
    fn recorded_expected_uses_recorded_target_over_deeper_peek() {
        let (dir, registry_path, receipt, target, oldest) =
            completed_rollback("rollback-recorded-expected");
        let store = FileStore::new(&registry_path);
        let snapshot = store.load().unwrap().unwrap();
        let product = ProductId::new("finance").unwrap();
        assert_eq!(snapshot.rollback_target(&product), Some(oldest.clone()));
        assert_eq!(
            snapshot.recorded_rollback("rollback-1"),
            Some((target.clone(), receipt))
        );
        assert_eq!(
            rollback_expected(&snapshot, None, &product, "rollback-1").unwrap(),
            target
        );
        assert_eq!(
            rollback_expected(&snapshot, None, &product, "rollback-2").unwrap(),
            oldest
        );
        assert_eq!(
            rollback_expected(
                &snapshot,
                Some(target.clone()),
                &product,
                "rollback-1"
            )
            .unwrap(),
            target
        );
        let other = ProductId::new("pos").unwrap();
        assert_eq!(
            rollback_expected(&snapshot, None, &other, "rollback-1")
                .expect_err("recorded product mismatch"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recorded_retry_replays_receipt_without_double_pop() {
        let (dir, registry_path, receipt, target, oldest) =
            completed_rollback("rollback-recorded-replay");
        let store = FileStore::new(&registry_path);
        let snapshot = store.load().unwrap().unwrap();
        let product = ProductId::new("finance").unwrap();
        let args = rollback_test_args(registry_path.clone(), "company-1");
        let expected = rollback_expected(&snapshot, None, &product, "rollback-1").unwrap();
        assert_eq!(expected, target);
        let scope = completed_scope(&target);
        let probed = rollback_preflight(
            &snapshot,
            &PublisherTrust,
            "rollback-1",
            &product,
            &expected,
            &scope,
            &args,
        )
        .unwrap();
        assert_eq!(probed, receipt);
        assert_eq!(
            snapshot.active_version(&product),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(
            snapshot.staged_version(&product),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(snapshot.rollback_target(&product), Some(oldest.clone()));
        let replayed = register_rolled_back(
            &store,
            &PublisherTrust,
            "rollback-1",
            &product,
            &expected,
            3,
        )
        .unwrap();
        assert_eq!(replayed, receipt);
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(
            loaded.active_version(&product),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(
            loaded.staged_version(&product),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(loaded.rollback_target(&product), Some(oldest));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recorded_retry_rejects_revoked_unpinned_and_wrong_holding() {
        let (dir, registry_path, _receipt, target, _oldest) =
            completed_rollback("rollback-recorded-rejects");
        let store = FileStore::new(&registry_path);
        let snapshot = store.load().unwrap().unwrap();
        let product = ProductId::new("finance").unwrap();
        let expected = rollback_expected(&snapshot, None, &product, "rollback-1").unwrap();
        assert_eq!(expected, target);
        let scope = completed_scope(&target);
        let args = rollback_test_args(registry_path.clone(), "company-1");
        assert_eq!(
            rollback_preflight(
                &snapshot,
                &RevokingTrust,
                "rollback-1",
                &product,
                &expected,
                &scope,
                &args,
            )
            .expect_err("revoked recorded target"),
            "PRODUCT_ROLLBACK_UNVERIFIED"
        );
        let unpinned = rollback_test_args(registry_path.clone(), "company-2");
        assert_eq!(
            rollback_preflight(
                &snapshot,
                &PublisherTrust,
                "rollback-1",
                &product,
                &expected,
                &scope,
                &unpinned,
            )
            .expect_err("unpinned recorded company"),
            "WORKFLOW_INSTALL_COMPANY_NOT_PINNED"
        );
        let mut wrong_holding = rollback_test_args(registry_path.clone(), "company-1");
        wrong_holding.holding = "h002".to_owned();
        assert_eq!(
            rollback_preflight(
                &snapshot,
                &PublisherTrust,
                "rollback-1",
                &product,
                &expected,
                &scope,
                &wrong_holding,
            )
            .expect_err("wrong holding scope"),
            ROLLBACK_SCOPE_CONFLICT
        );
        assert_eq!(
            snapshot.active_version(&product),
            Some(Version::new(1, 4, 0))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recorded_retry_never_reapplies_to_newer_active_or_staged() {
        let (dir, registry_path, _receipt, target, _oldest) =
            completed_rollback("rollback-recorded-newer-active");
        let store = FileStore::new(&registry_path);
        let product = ProductId::new("finance").unwrap();
        let mut loaded = store.load().unwrap().unwrap();
        let newer = rollback_manifest(Version::new(1, 6, 0), 'd', true);
        loaded
            .install(&PublisherTrust, "install-9", newer.clone())
            .unwrap();
        loaded.enable(&PublisherTrust, &product).unwrap();
        store.save(&loaded).unwrap();
        let snapshot = store.load().unwrap().unwrap();
        let args = rollback_test_args(registry_path.clone(), "company-1");
        let expected = rollback_expected(&snapshot, None, &product, "rollback-1").unwrap();
        assert_eq!(expected, target);
        assert_eq!(
            rollback_preflight(
                &snapshot,
                &PublisherTrust,
                "rollback-1",
                &product,
                &expected,
                &empty_scope(),
                &args,
            )
            .expect_err("recorded target on newer active"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        assert_eq!(
            register_rolled_back(
                &store,
                &PublisherTrust,
                "rollback-1",
                &product,
                &expected,
                3,
            )
            .expect_err("register recorded target on newer active"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        let reloaded = store.load().unwrap().unwrap();
        assert_eq!(
            reloaded.active_version(&product),
            Some(Version::new(1, 6, 0))
        );
        assert_eq!(
            reloaded.staged_version(&product),
            Some(Version::new(1, 6, 0))
        );
        let _ = std::fs::remove_dir_all(&dir);
        let (dir, registry_path, receipt, target, _oldest) =
            completed_rollback("rollback-recorded-newer-staged");
        let store = FileStore::new(&registry_path);
        let mut loaded = store.load().unwrap().unwrap();
        let newer = rollback_manifest(Version::new(1, 6, 0), 'd', true);
        loaded.install(&PublisherTrust, "install-9", newer).unwrap();
        store.save(&loaded).unwrap();
        let snapshot = store.load().unwrap().unwrap();
        let args = rollback_test_args(registry_path.clone(), "company-1");
        let expected = rollback_expected(&snapshot, None, &product, "rollback-1").unwrap();
        assert_eq!(expected, target);
        assert_eq!(
            rollback_preflight(
                &snapshot,
                &PublisherTrust,
                "rollback-1",
                &product,
                &expected,
                &empty_scope(),
                &args,
            )
            .expect_err("recorded target on newer staged"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        assert_eq!(
            register_rolled_back(
                &store,
                &PublisherTrust,
                "rollback-1",
                &product,
                &expected,
                3,
            )
            .expect_err("register recorded target on newer staged"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        let reloaded = store.load().unwrap().unwrap();
        assert_eq!(
            reloaded.active_version(&product),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(
            reloaded.staged_version(&product),
            Some(Version::new(1, 6, 0))
        );
        assert_eq!(
            reloaded.recorded_rollback("rollback-1"),
            Some((target, receipt))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recorded_retry_pending_and_scope_mismatches_fail_closed() {
        let (dir, registry_path, _receipt, target, oldest) =
            completed_rollback("rollback-recorded-pending-mismatch");
        let store = FileStore::new(&registry_path);
        let snapshot = store.load().unwrap().unwrap();
        let product = ProductId::new("finance").unwrap();
        let args = rollback_test_args(registry_path.clone(), "company-1");
        let pending_file = rollback_pending_path(&registry_path, "rollback-1");
        write_rollback_pending(
            &pending_file,
            &rollback_pending_record(&args, &target).unwrap(),
        )
        .unwrap();
        let stored = read_rollback_pending(&pending_file).unwrap().unwrap();
        let mut wrong_holding = rollback_test_args(registry_path.clone(), "company-1");
        wrong_holding.holding = "h002".to_owned();
        assert_eq!(
            expected_from_rollback_pending(&stored, &wrong_holding)
                .expect_err("pending holding mismatch"),
            ROLLBACK_PENDING_CONFLICT
        );
        assert_eq!(
            expected_from_rollback_pending(&stored, &args).unwrap(),
            target
        );
        assert_eq!(
            rollback_expected(&snapshot, Some(oldest.clone()), &product, "rollback-1")
                .unwrap(),
            oldest
        );
        assert_eq!(
            rollback_preflight(
                &snapshot,
                &PublisherTrust,
                "rollback-1",
                &product,
                &oldest,
                &empty_scope(),
                &args,
            )
            .expect_err("pending target differs from recorded"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        assert_eq!(
            rollback_preflight(
                &snapshot,
                &PublisherTrust,
                "rollback-1",
                &product,
                &oldest,
                &completed_scope(&target),
                &args,
            )
            .expect_err("scope command reuse on recorded target"),
            ROLLBACK_SCOPE_CONFLICT
        );
        assert_eq!(
            snapshot.active_version(&product),
            Some(Version::new(1, 4, 0))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_revalidation_rejects_peek_superseded_by_other_command() {
        let dir = temp_dir("rollback-revalidate-superseded");
        let registry_path = dir.join("registry.json");
        let store = FileStore::new(&registry_path);
        let oldest = rollback_manifest(Version::new(1, 3, 0), 'a', true);
        let target = rollback_manifest(Version::new(1, 4, 0), 'b', true);
        let newest = rollback_manifest(Version::new(1, 5, 0), 'c', true);
        store
            .save(&seed_rollback_registry(&[
                oldest.clone(),
                target.clone(),
                newest,
            ]))
            .unwrap();
        let product = ProductId::new("finance").unwrap();
        let stale_snapshot = store.load().unwrap().unwrap();
        let expected = rollback_expected(
            &stale_snapshot,
            Some(target.clone()),
            &product,
            "rollback-1",
        )
        .unwrap();
        assert_eq!(expected, target);
        register_rolled_back(
            &store,
            &PublisherTrust,
            "rollback-2",
            &product,
            &target,
            3,
        )
        .unwrap();
        let fresh = store.load().unwrap().unwrap();
        assert_eq!(fresh.rollback_target(&product), Some(oldest));
        assert_eq!(
            check_rollback_still_current(&fresh, &product, "rollback-1", &expected)
                .expect_err("superseded peek"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        check_rollback_still_current(&fresh, &product, "rollback-2", &target).unwrap();
        assert_eq!(
            fresh.active_version(&product),
            Some(Version::new(1, 4, 0))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_revalidation_accepts_peek_and_rejects_stale_or_missing() {
        let older = rollback_manifest(Version::new(1, 4, 0), 'a', true);
        let newer = rollback_manifest(Version::new(1, 5, 0), 'b', true);
        let registry = seed_rollback_registry(&[older.clone(), newer]);
        let product = ProductId::new("finance").unwrap();
        check_rollback_still_current(&registry, &product, "rollback-1", &older).unwrap();
        let stale = rollback_manifest(Version::new(1, 3, 0), 'c', true);
        assert_eq!(
            check_rollback_still_current(&registry, &product, "rollback-1", &stale)
                .expect_err("stale target"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        let single =
            seed_rollback_registry(&[rollback_manifest(Version::new(1, 5, 0), 'b', true)]);
        assert_eq!(single.rollback_target(&product), None);
        assert_eq!(
            check_rollback_still_current(&single, &product, "rollback-1", &older)
                .expect_err("missing history"),
            ROLLBACK_NOTHING
        );
        let (dir, registry_path, _receipt, target, oldest) =
            completed_rollback("rollback-revalidate-recorded");
        let store = FileStore::new(&registry_path);
        let snapshot = store.load().unwrap().unwrap();
        check_rollback_still_current(&snapshot, &product, "rollback-1", &target).unwrap();
        assert_eq!(
            check_rollback_still_current(&snapshot, &product, "rollback-1", &oldest)
                .expect_err("recorded mismatch"),
            "PRODUCT_ROLLBACK_COMMAND_CONFLICT"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_exclusion_blocks_other_command_pending_for_same_product() {
        let dir = temp_dir("rollback-exclusion");
        let registry_path = dir.join("registry.json");
        let manifest = rollback_manifest(Version::new(1, 4, 0), 'b', true);
        let mut other_args = rollback_test_args(registry_path.clone(), "company-1");
        other_args.command_id = "rollback-2".to_owned();
        let other_pending = rollback_pending_path(&registry_path, "rollback-2");
        write_rollback_pending(
            &other_pending,
            &rollback_pending_record(&other_args, &manifest).unwrap(),
        )
        .unwrap();
        let args = rollback_test_args(registry_path.clone(), "company-1");
        assert_eq!(
            check_no_other_rollback_pending(&registry_path, &args)
                .expect_err("other in-flight"),
            ROLLBACK_PENDING_CONFLICT
        );
        assert!(read_rollback_pending(&other_pending).unwrap().is_some());
        check_no_other_rollback_pending(&registry_path, &other_args).unwrap();
        let mut other_product_args = rollback_test_args(registry_path.clone(), "company-1");
        other_product_args.command_id = "rollback-3".to_owned();
        let mut other_product = rollback_pending_record(&other_product_args, &manifest).unwrap();
        other_product.product = "pos".to_owned();
        write_rollback_pending(
            &rollback_pending_path(&registry_path, "rollback-3"),
            &other_product,
        )
        .unwrap();
        std::fs::remove_file(&other_pending).unwrap();
        check_no_other_rollback_pending(&registry_path, &args).unwrap();
        std::fs::write(
            rollback_pending_path(&registry_path, "rollback-9"),
            "not json",
        )
        .unwrap();
        assert_eq!(
            check_no_other_rollback_pending(&registry_path, &args)
                .expect_err("broken other pending"),
            ROLLBACK_PENDING_INVALID
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_scan_rejects_cross_operation_reuse_and_other_product() {
        let dir = temp_dir("pending-scan-symmetric");
        let registry = dir.join("registry.json");
        let manifest = signed_manifest(Version::new(1, 0, 0));
        let mut install_args = pending_args(registry.clone(), "company-1");
        install_args.command_id = "shared-1".to_owned();
        write_pending(
            &pending_path(&registry, "shared-1"),
            &pending_record(&install_args, &manifest).unwrap(),
        )
        .unwrap();
        let mut shared_rollback = rollback_test_args(registry.clone(), "company-1");
        shared_rollback.command_id = "shared-1".to_owned();
        assert_eq!(
            check_no_other_rollback_pending(&registry, &shared_rollback)
                .expect_err("cross operation command reuse"),
            ROLLBACK_PENDING_CONFLICT
        );
        let mut other_rollback = rollback_test_args(registry.clone(), "company-1");
        other_rollback.command_id = "rollback-1".to_owned();
        assert_eq!(
            check_no_other_rollback_pending(&registry, &other_rollback)
                .expect_err("install pending same product"),
            ROLLBACK_PENDING_CONFLICT
        );
        check_no_other_install_pending(&registry, "install-9", "pos").unwrap();
        check_no_other_install_pending(&registry, "shared-1", "finance").unwrap();
        write_rollback_pending(
            &rollback_pending_path(&registry, "shared-1"),
            &rollback_pending_record(&shared_rollback, &manifest).unwrap(),
        )
        .unwrap();
        assert_eq!(
            check_no_other_install_pending(&registry, "shared-1", "finance")
                .expect_err("rollback pending reuses install command"),
            PENDING_CONFLICT
        );
        remove_pending(&pending_path(&registry, "shared-1"));
        remove_pending(&rollback_pending_path(&registry, "shared-1"));
        std::fs::write(pending_path(&registry, "install-7"), "not json").unwrap();
        assert_eq!(
            check_no_other_rollback_pending(&registry, &other_rollback)
                .expect_err("corrupt install pending"),
            ROLLBACK_PENDING_INVALID
        );
        assert_eq!(
            check_no_other_install_pending(&registry, "install-9", "finance")
                .expect_err("corrupt other install pending"),
            PENDING_INVALID
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_scan_rejects_filename_command_mismatch_as_invalid() {
        let dir = temp_dir("pending-scan-mismatch");
        let registry = dir.join("registry.json");
        let manifest = rollback_manifest(Version::new(1, 4, 0), 'b', true);
        let rollback_args = rollback_test_args(registry.clone(), "company-1");
        let mut embedded = rollback_test_args(registry.clone(), "company-1");
        embedded.command_id = "rollback-2".to_owned();
        write_rollback_pending(
            &rollback_pending_path(&registry, "rollback-3"),
            &rollback_pending_record(&embedded, &manifest).unwrap(),
        )
        .unwrap();
        assert_eq!(
            check_no_other_rollback_pending(&registry, &rollback_args)
                .expect_err("rollback filename command mismatch"),
            ROLLBACK_PENDING_INVALID
        );
        assert_eq!(
            check_no_other_install_pending(&registry, "install-9", "finance")
                .expect_err("rollback filename command mismatch"),
            PENDING_INVALID
        );
        std::fs::remove_file(rollback_pending_path(&registry, "rollback-3")).unwrap();
        let mut embedded_install = pending_args(registry.clone(), "company-1");
        embedded_install.command_id = "install-2".to_owned();
        write_pending(
            &pending_path(&registry, "install-3"),
            &pending_record(&embedded_install, &manifest).unwrap(),
        )
        .unwrap();
        assert_eq!(
            check_no_other_install_pending(&registry, "install-9", "finance")
                .expect_err("install filename command mismatch"),
            PENDING_INVALID
        );
        assert_eq!(
            check_no_other_rollback_pending(&registry, &rollback_args)
                .expect_err("install filename command mismatch"),
            ROLLBACK_PENDING_INVALID
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_scan_fails_closed_on_malformed_pending_names() {
        let dir = temp_dir("pending-scan-malformed");
        let registry = dir.join("registry.json");
        let rollback_args = rollback_test_args(registry.clone(), "company-1");
        for name in [
            "registry.json..pending.json",
            "registry.json..hidden.pending.json",
            "registry.json.bad..segment.pending.json",
            "registry.json.bad-segment!.pending.json",
            "registry.json.bad..segment.rollback.pending.json",
            "registry.json..rollback.pending.json",
        ] {
            let path = dir.join(name);
            std::fs::write(&path, "not json").unwrap();
            assert_eq!(
                check_no_other_install_pending(&registry, "install-9", "finance")
                    .expect_err("malformed pending name"),
                PENDING_INVALID
            );
            assert_eq!(
                check_no_other_rollback_pending(&registry, &rollback_args)
                    .expect_err("malformed pending name"),
                ROLLBACK_PENDING_INVALID
            );
            std::fs::remove_file(&path).unwrap();
        }
        for name in [
            "registry.json.scope.json",
            "registry.json.bad..segment.pending.json.tmp-1-2",
            "registry.json.bad..segment.rollback.pending.json.tmp-1-2",
            "other.json.bad..segment.pending.json",
            "registry.json2.bad..segment.pending.json",
        ] {
            let path = dir.join(name);
            std::fs::write(&path, "not json").unwrap();
            check_no_other_install_pending(&registry, "install-9", "finance").unwrap();
            check_no_other_rollback_pending(&registry, &rollback_args).unwrap();
            std::fs::remove_file(&path).unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            assert_eq!(
                classify_pending_name(
                    b"registry.json.install-1.pending.json",
                    b"registry.json.",
                ),
                Ok(Some(("install-1".to_owned(), PendingKind::Install)))
            );
            assert_eq!(
                classify_pending_name(
                    b"registry.json.rollback-1.rollback.pending.json",
                    b"registry.json.",
                ),
                Ok(Some(("rollback-1".to_owned(), PendingKind::Rollback)))
            );
            for (suffix, malformed) in [
                (b".pending.json".to_vec(), true),
                (b".rollback.pending.json".to_vec(), true),
                (b".pending.json.tmp-9".to_vec(), false),
            ] {
                let mut bytes = b"registry.json.".to_vec();
                bytes.push(0xff);
                bytes.extend_from_slice(&suffix);
                let name = std::ffi::OsString::from_vec(bytes);
                let classified =
                    classify_pending_name(&pending_name_bytes(&name), b"registry.json.");
                if malformed {
                    assert_eq!(classified, Err(PendingBlock::Invalid));
                } else {
                    assert_eq!(classified, Ok(None));
                }
                #[cfg(target_os = "linux")]
                {
                    let path = dir.join(name);
                    std::fs::write(&path, "not json").unwrap();
                    if malformed {
                        assert_eq!(
                            check_no_other_install_pending(&registry, "install-9", "finance")
                                .expect_err("non-utf8 pending name"),
                            PENDING_INVALID
                        );
                        assert_eq!(
                            check_no_other_rollback_pending(&registry, &rollback_args)
                                .expect_err("non-utf8 pending name"),
                            ROLLBACK_PENDING_INVALID
                        );
                    } else {
                        check_no_other_install_pending(&registry, "install-9", "finance").unwrap();
                        check_no_other_rollback_pending(&registry, &rollback_args).unwrap();
                    }
                    std::fs::remove_file(&path).unwrap();
                }
            }
            for bytes in [
                {
                    let mut bytes = b"unrelated-".to_vec();
                    bytes.push(0xff);
                    bytes.extend_from_slice(b".pending.json");
                    bytes
                },
                {
                    let mut bytes = b"registry.json.".to_vec();
                    bytes.push(0xff);
                    bytes.extend_from_slice(b".txt");
                    bytes
                },
            ] {
                let name = std::ffi::OsString::from_vec(bytes);
                assert_eq!(
                    classify_pending_name(&pending_name_bytes(&name), b"registry.json."),
                    Ok(None)
                );
                #[cfg(target_os = "linux")]
                {
                    let path = dir.join(name);
                    std::fs::write(&path, "not json").unwrap();
                    check_no_other_install_pending(&registry, "install-9", "finance").unwrap();
                    check_no_other_rollback_pending(&registry, &rollback_args).unwrap();
                    std::fs::remove_file(&path).unwrap();
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_replay_with_divergent_active_fails_closed() {
        let dir = temp_dir("install-replay-divergent");
        let store = FileStore::new(dir.join("registry.json"));
        let trust = PublisherTrust;
        let first = rollback_manifest(Version::new(1, 0, 0), 'a', true);
        let second = rollback_manifest(Version::new(1, 1, 0), 'b', true);
        register_enabled(&store, &trust, "install-1", &first, 3).unwrap();
        let mut registry = store.load().unwrap().unwrap();
        registry.install(&trust, "install-2", second.clone()).unwrap();
        registry.enable(&trust, &second.product_id).unwrap();
        store.save(&registry).unwrap();
        let args = pending_args(dir.join("registry.json"), "company-1");
        assert_eq!(
            registry_preflight(&registry, &trust, "install-1", &first, &empty_scope(), &args)
                .expect_err("divergent replay preflight"),
            "PRODUCT_INSTALL_COMMAND_CONFLICT"
        );
        assert_eq!(
            register_enabled(&store, &trust, "install-1", &first, 3)
                .expect_err("divergent replay register"),
            "PRODUCT_INSTALL_COMMAND_CONFLICT"
        );
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(
            loaded.active_version(&first.product_id),
            Some(Version::new(1, 1, 0))
        );
        assert_eq!(
            loaded.staged_version(&first.product_id),
            Some(Version::new(1, 1, 0))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_claim_rechecks_fresh_registry_before_writing_pending() {
        let dir = temp_dir("install-claim-recheck");
        let registry = dir.join("registry.json");
        let store = FileStore::new(&registry);
        let trust = PublisherTrust;
        let active = rollback_manifest(Version::new(1, 5, 0), 'b', true);
        store.save(&seed_rollback_registry(&[active])).unwrap();
        let mut stale = pending_args(registry.clone(), "company-1");
        stale.command_id = "install-9".to_owned();
        let stale_manifest = rollback_manifest(Version::new(1, 4, 0), 'a', true);
        assert_eq!(
            claim_install_pending(&stale, &store, &trust, &stale_manifest)
                .expect_err("stale downgrade"),
            "PRODUCT_INSTALL_REGISTRY_DENIED"
        );
        assert!(!pending_path(&registry, "install-9").exists());
        let mut upgrade = pending_args(registry.clone(), "company-1");
        upgrade.command_id = "install-10".to_owned();
        let upgrade_manifest = rollback_manifest(Version::new(1, 6, 0), 'c', true);
        claim_install_pending(&upgrade, &store, &trust, &upgrade_manifest).unwrap();
        assert!(pending_path(&registry, "install-10").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_claims_race_same_product_only_one_wins() {
        let dir = temp_dir("install-claim-race");
        let registry = dir.join("registry.json");
        let store = FileStore::new(registry.clone());
        let manifest = signed_manifest(Version::new(1, 0, 0));
        let trust = PublisherTrust;
        let store_ref = &store;
        let manifest_ref = &manifest;
        let trust_ref = &trust;
        let results = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for index in 0..4 {
                let results = results.clone();
                let registry = registry.clone();
                scope.spawn(move || {
                    let mut args = pending_args(registry, "company-1");
                    args.command_id = format!("install-{index}");
                    let outcome =
                        claim_install_pending(&args, store_ref, trust_ref, manifest_ref);
                    results.lock().unwrap().push((args.command_id, outcome));
                });
            }
        });
        let results = results.lock().unwrap();
        assert_eq!(results.len(), 4);
        assert_eq!(
            results
                .iter()
                .filter(|(_, outcome)| outcome.is_ok())
                .count(),
            1
        );
        assert!(results
            .iter()
            .filter(|(_, outcome)| outcome.is_err())
            .all(|(_, outcome)| outcome
                .as_ref()
                .expect_err("claim conflict")
                .as_str()
                == PENDING_CONFLICT));
        let (winner, _) = results
            .iter()
            .find(|(_, outcome)| outcome.is_ok())
            .expect("one winner");
        assert!(pending_path(&registry, winner).exists());
        drop(results);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_and_rollback_claims_race_same_product_only_one_wins() {
        let dir = temp_dir("mixed-claim-race");
        let registry = dir.join("registry.json");
        let store = FileStore::new(registry.clone());
        let manifest = signed_manifest(Version::new(1, 0, 0));
        let trust = PublisherTrust;
        let mut install_args = pending_args(registry.clone(), "company-1");
        install_args.command_id = "mixed-install".to_owned();
        let mut rollback_args = rollback_test_args(registry.clone(), "company-1");
        rollback_args.command_id = "mixed-rollback".to_owned();
        let store_ref = &store;
        let manifest_ref = &manifest;
        let trust_ref = &trust;
        let install_ref = &install_args;
        let rollback_ref = &rollback_args;
        let registry_ref = &registry;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        std::thread::scope(|scope| {
            let b1 = barrier.clone();
            let install_handle = scope.spawn(move || {
                b1.wait();
                claim_install_pending(install_ref, store_ref, trust_ref, manifest_ref)
            });
            let b2 = barrier.clone();
            let rollback_handle = scope.spawn(move || {
                b2.wait();
                (|| -> Result<(), String> {
                    let _lock = registry_lock(registry_ref)
                        .map_err(|_| ROLLBACK_PENDING_UNAVAILABLE.to_owned())?;
                    check_no_other_rollback_pending(registry_ref, rollback_ref)?;
                    write_rollback_pending(
                        &rollback_pending_path(registry_ref, &rollback_ref.command_id),
                        &rollback_pending_record(rollback_ref, manifest_ref)?,
                    )
                })()
            });
            let install_outcome = install_handle.join().unwrap();
            let rollback_outcome = rollback_handle.join().unwrap();
            assert_ne!(install_outcome.is_ok(), rollback_outcome.is_ok());
            if install_outcome.is_ok() {
                assert_eq!(
                    rollback_outcome.expect_err("rollback loses"),
                    ROLLBACK_PENDING_CONFLICT
                );
                assert!(pending_path(&registry, "mixed-install").exists());
                assert!(!rollback_pending_path(&registry, "mixed-rollback").exists());
            } else {
                assert_eq!(
                    install_outcome.expect_err("install loses"),
                    PENDING_CONFLICT
                );
                assert!(rollback_pending_path(&registry, "mixed-rollback").exists());
                assert!(!pending_path(&registry, "mixed-install").exists());
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}

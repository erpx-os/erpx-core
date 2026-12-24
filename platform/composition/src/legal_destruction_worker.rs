//! Concrete retained-destruction bridge and one-shot worker.
//!
//! Byte deletion goes through the Files destruction port
//! (`MinioDestructionStore::from_env` with a `LocalOriginalStore` fallback,
//! or the local store alone when MinIO is not configured) over the exact
//! manifest keys, fail-closed on any store or configuration error.
use crate::legal_owner_bridge::LegalWorkerIdentifiers;
use crate::legal_owner_policy::{ActualExternalPolicy, LegalOwnerConfiguration, scope_error};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_files_server::public::canonical_original::{LocalOriginalStore, MinioDestructionStore};
use erpx_files_server::public::attachment_destruction::{
    PgAttachmentDestruction, PgAttachmentDestructionPort, RecordRetirement,
};
use erpx_legal_server::public::legal_read_plan::{
    LEGAL_RD_RUNTIME_PRESERVATION, plan_legal_read,
};
use erpx_legal_server::public::{
    CurrentDestructionSource, DestructionLedgerEntry, LEGAL_RD_DESTRUCTION_MANIFEST,
    LEGAL_RD_RUNTIME_MUTATION, LegalDestructionExecution, LegalDestructionManifest,
    LegalRetentionUnit, LockedDestructionSource, PgIndependentReview, PgLegalDestructionBridge,
    PgLegalDestructionManifestBridge, PgLegalDestructionValidate, RetirementRecord,
    RuntimePreservationDestruction,
    assert_destruction, dispatch_legal_runtime_mutation, execute_with_sources,
    legal_destruction_candidate, read_legal_destruction_manifest, read_legal_queued_authority,
    record_policy::*, require_independent_review,
};
use erpx_platform_administration_server::public::legal_release::current_legal_release_catalogue;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PgTransactionError, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use erpx_pms_server::public::scheduled_legal::ScheduledReleaseMode;
use serde::Deserialize;
use sqlx::{Connection, PgConnection, Row};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_DESTRUCTION_STORE_UNAVAILABLE",
        "The retained destruction byte store is unavailable.",
    )
    .into()
}

fn scoped(configured: &str, company: &str) -> Result<(), Error> {
    if configured != company {
        return Err(scope_error().into());
    }
    Ok(())
}

fn drained(count: usize) -> Result<(), &'static str> {
    if count == 0 {
        return Err("LEGAL_OWNER_SCOPE_CHANGED");
    }
    Ok(())
}

pub struct ConcreteLegalDestructionBridge {
    configuration: LegalOwnerConfiguration,
    now: i64,
    files_root: Option<PathBuf>,
    files: PgAttachmentDestruction,
}

impl PgLegalDestructionBridge for ConcreteLegalDestructionBridge {
    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        _destruction: &str,
    ) -> Result<(), Error> {
        scoped(self.configuration.company_id.as_str(), company)?;
        self.configuration.lock_sources(c).await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('legal-files',0))")
            .execute(&mut *c)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("legal:{company}"))
            .execute(&mut *c)
            .await?;
        Ok(())
    }

    async fn assert_current(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        destruction: &str,
    ) -> Result<(), Error> {
        if company != self.configuration.company_id.as_str() {
            return Err(scope_error().into());
        }
        let authority = read_legal_queued_authority(c, company, destruction).await?;
        require_independent_review(
            &mut PgIndependentReview::new(c),
            authority.actor_id(),
            authority.requested_by(),
            company,
        )
        .await?;
        let kind: Option<String> =
            sqlx::query_scalar("SELECT kind FROM legal_items WHERE id=$1 AND company_id=$2")
                .bind(authority.item_id())
                .bind(company)
                .fetch_optional(&mut *c)
                .await?;
        let kind = kind.as_deref().ok_or_else(scope_error)?;
        let mut policy = ActualExternalPolicy(self.configuration.clone());
        if !policy
            .release(c, &self.configuration.company_id, self.now)
            .await?
            .allowed
        {
            return Err(scope_error().into());
        }
        let requirements = [legal_kind_capability(kind)?, "legal.documents"]
            .into_iter()
            .map(|capability| LegalPurchaseRequirement {
                capability: capability.to_owned(),
                purpose: LegalPurchasePurpose::History,
            })
            .collect::<Vec<_>>();
        policy
            .purchases(
                c,
                &self.configuration.company_id,
                &requirements,
                self.configuration.commercial_mode,
                self.now,
            )
            .await?;
        Ok(())
    }

    async fn locked_source(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
        source: &str,
    ) -> Result<Option<LockedDestructionSource>, Error> {
        Ok(self
            .files
            .locked_source(c, company, item, source)
            .await?
            .map(|fact| LockedDestructionSource {
                object_key: fact.object_key,
                checksum: fact.checksum,
                state: fact.state,
                legal_hold: fact.legal_hold,
            }))
    }

    async fn link_current(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
        source: &str,
        link: &str,
    ) -> Result<bool, Error> {
        self.files.link_current(c, company, item, source, link).await
    }

    async fn source_shared(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
        source: &str,
    ) -> Result<bool, Error> {
        self.files.source_shared(c, company, item, source).await
    }

    async fn retained_ledger(
        &mut self,
        c: &mut PgConnection,
        source: &str,
    ) -> Result<Vec<DestructionLedgerEntry>, Error> {
        Ok(self
            .files
            .retained_ledger(c, source)
            .await?
            .into_iter()
            .map(|entry| DestructionLedgerEntry {
                id: entry.id,
                object_key: entry.object_key,
                bytes: entry.bytes,
                variant: entry.variant,
            })
            .collect())
    }

    async fn object_shared(
        &mut self,
        c: &mut PgConnection,
        source: &str,
        key: &str,
    ) -> Result<bool, Error> {
        self.files.object_shared(c, source, key).await
    }

    async fn destroy(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        destruction: &str,
        manifest: &LegalDestructionManifest,
    ) -> Result<(), Error> {
        // Re-verify authority immediately before deleting (bridge trait
        // contract); the caller already validated the manifest in this unit.
        self.assert_current(c, company, destruction).await?;
        if manifest.keys.is_empty() {
            return Ok(());
        }
        let configured = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        // Local fallback: the validated runtime `filesRoot` when threaded
        // through, else the same derived root as `HoldingOriginalStore`.
        let local: Option<Arc<LocalOriginalStore>> = match &self.files_root {
            Some(root) => Some(Arc::new(
                LocalOriginalStore::open(root, 8).map_err(|_| unavailable())?,
            )),
            None => {
                let holding = self.configuration.holding_id.as_str();
                if holding.is_empty()
                    || holding == "."
                    || holding == ".."
                    || holding.contains('/')
                    || holding.contains('\\')
                    || holding.contains('\0')
                {
                    return Err(unavailable());
                }
                let data = std::env::var_os("ERPX_DATA_DIR")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(".runtime/local"));
                std::env::current_dir().ok().and_then(|cwd| {
                    LocalOriginalStore::open(&cwd.join(data).join("files").join(holding), 8)
                        .ok()
                }).map(Arc::new)
            }
        };
        if configured("ERPX_MINIO_ENDPOINT").is_none() {
            // Local-only deployment (mirrors `HoldingOriginalStore`): any
            // partial MinIO configuration fails closed instead of deleting
            // only some copies.
            if ["ERPX_MINIO_BUCKET", "ERPX_MINIO_ACCESS_KEY", "ERPX_MINIO_SECRET_KEY"]
                .iter()
                .any(|name| configured(name).is_some())
            {
                return Err(unavailable());
            }
            let local = local.ok_or_else(unavailable)?;
            local.destroy_preserved(&manifest.keys).await?;
            return Ok(());
        }
        let environment = match self.configuration.release_mode {
            ScheduledReleaseMode::Production => "production".to_owned(),
            ScheduledReleaseMode::Development => {
                std::env::var("ERPX_ENVIRONMENT").unwrap_or_else(|_| "local".to_owned())
            }
        };
        let store = MinioDestructionStore::from_env(
            &environment,
            &self.configuration.holding_id,
            local,
        )?;
        store.destroy_preserved(&manifest.keys).await?;
        Ok(())
    }

    // No `seal` override: the in-crate trait default (w152) drives the
    // application seal over these three Files primitives, preserving exact
    // TS sequencing, event ids and details.
    async fn retire_source(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        source: &str,
        now: i64,
    ) -> Result<(), Error> {
        self.files.retire_source(c, company, source, now).await
    }

    async fn retire_ledger(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        source: &str,
        now: i64,
    ) -> Result<(), Error> {
        self.files.retire_ledger(c, company, source, now).await
    }

    async fn record_retirement(
        &mut self,
        c: &mut PgConnection,
        req: RetirementRecord<'_>,
    ) -> Result<(), Error> {
        self.files
            .record_retirement(c, req.company, req.source, RecordRetirement {
                action: req.action,
                event_id: req.event_id,
                details: req.details,
                now: req.now,
            })
            .await
    }
}

impl PgLegalDestructionManifestBridge for ConcreteLegalDestructionBridge {
    async fn prepare_manifest(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        _item: &str,
    ) -> Result<(), Error> {
        scoped(self.configuration.company_id.as_str(), company)?;
        self.configuration.lock_sources(c).await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('legal-files',0))")
            .execute(&mut *c)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("legal:{company}"))
            .execute(&mut *c)
            .await?;
        Ok(())
    }

    async fn canonical_source(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
        source: &str,
    ) -> Result<Option<CurrentDestructionSource>, Error> {
        Ok(self
            .files
            .canonical_source(c, company, item, source)
            .await?
            .map(|fact| CurrentDestructionSource {
                object_key: fact.object_key,
                checksum: fact.checksum,
                state: fact.state,
                legal_hold: fact.legal_hold,
            }))
    }

    async fn stored_ledger(
        &mut self,
        c: &mut PgConnection,
        source: &str,
    ) -> Result<Vec<DestructionLedgerEntry>, Error> {
        Ok(self
            .files
            .stored_ledger(c, source)
            .await?
            .into_iter()
            .map(|entry| DestructionLedgerEntry {
                id: entry.id,
                object_key: entry.object_key,
                bytes: entry.bytes,
                variant: entry.variant,
            })
            .collect())
    }
}

/// Dispatch kinds registered by this worker: the composite manifest read
/// (`read_legal_destruction_manifest`, w101), the runtime-preservation
/// validate/assert read (`legal_rd_runtime_preservation`, w154) and the
/// runtime-mutation assertion (`legal_rd_runtime_mutation`).
pub const LEGAL_DESTRUCTION_DISPATCH_KINDS: [&str; 3] = [
    LEGAL_RD_DESTRUCTION_MANIFEST,
    LEGAL_RD_RUNTIME_PRESERVATION,
    LEGAL_RD_RUNTIME_MUTATION,
];

fn invalid_kind() -> Error {
    BusinessError::invalid(
        "LEGAL_READ_PLAN_INVALID",
        "Use one bounded native Legal read plan.",
    )
    .into()
}

/// `?` -> `$n` renumber for planned Legal read statements (sibling pattern:
/// `work_probe::renumber`).
fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Native `legal_rd_runtime_preservation` row read on the caller's unit:
/// executing, approved, hold-free destruction -> parsed manifest row.
async fn runtime_preservation_row(
    c: &mut PgConnection,
    destruction: &str,
) -> Result<Option<RuntimePreservationDestruction>, Error> {
    let planned = plan_legal_read(
        LEGAL_RD_RUNTIME_PRESERVATION,
        &[serde_json::Value::String(destruction.to_owned())],
    )
    .map_err(PgTransactionError::Business)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(renumber(&planned.sql)));
    for value in &planned.values {
        query = match value {
            serde_json::Value::Null => query.bind(Option::<String>::None),
            serde_json::Value::Bool(flag) => query.bind(flag),
            serde_json::Value::Number(number) => match number.as_i64() {
                Some(int) => query.bind(int),
                None => return Err(invalid_kind()),
            },
            serde_json::Value::String(text) => query.bind(text.clone()),
            _ => return Err(invalid_kind()),
        };
    }
    let row = query.fetch_optional(&mut *c).await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let manifest: LegalDestructionManifest =
        serde_json::from_value(row.try_get::<serde_json::Value, _>("manifest")?).map_err(|_| {
            BusinessError::new(
                FailureKind::Conflict,
                "LEGAL_DESTRUCTION_MANIFEST",
                "The destruction manifest is unavailable.",
            )
        })?;
    Ok(Some(RuntimePreservationDestruction {
        manifest,
        item_id: row.try_get("item_id")?,
        company_id: row.try_get("company_id")?,
    }))
}

/// Read dispatch (`legal_rd_destruction_manifest`): serializable unit +
/// manifest bridge -> `read_legal_destruction_manifest` JSON value.
pub async fn dispatch_legal_destruction_read(
    pool: &DatabasePool,
    configuration: LegalOwnerConfiguration,
    kind: &str,
    company: &str,
    item: &str,
    now: i64,
) -> Result<serde_json::Value, Error> {
    if kind != LEGAL_RD_DESTRUCTION_MANIFEST {
        return Err(invalid_kind());
    }
    if company != configuration.company_id.as_str() {
        return Err(scope_error().into());
    }
    let mut connection = pool.raw().acquire().await?;
    let mut transaction = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await?;
    let mut bridge = ConcreteLegalDestructionBridge {
        configuration,
        now,
        files_root: None,
        files: PgAttachmentDestruction,
    };
    let result = read_legal_destruction_manifest(&mut transaction, &mut bridge, company, item).await;
    match result {
        Ok(value) => {
            transaction.commit().await?;
            Ok(value)
        }
        Err(error) => {
            let _ = transaction.rollback().await;
            Err(error)
        }
    }
}

/// Validate/assert dispatch (`legal_rd_runtime_preservation`): in one
/// serializable unit, fence sources, take the retention lease
/// (`LegalRetentionUnit` + `require_current`, the Rust
/// `requireLegalRetentionDeletion` lease/`assertCurrent`), supply the row
/// via the native read, then `assert_destruction` over
/// `PgLegalDestructionValidate` (row -> scope -> in-crate validate).
pub async fn dispatch_legal_destruction_validate(
    pool: &DatabasePool,
    configuration: LegalOwnerConfiguration,
    kind: &str,
    company: &str,
    destruction: &str,
    keys: &[String],
    now: i64,
) -> Result<(), Error> {
    if kind != LEGAL_RD_RUNTIME_PRESERVATION {
        return Err(invalid_kind());
    }
    if company != configuration.company_id.as_str() {
        return Err(scope_error().into());
    }
    let mut connection = pool.raw().acquire().await?;
    let mut transaction = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await?;
    let mut bridge = ConcreteLegalDestructionBridge {
        configuration,
        now,
        files_root: None,
        files: PgAttachmentDestruction,
    };
    let result: Result<(), Error> = async {
        bridge.prepare(&mut transaction, company, destruction).await?;
        let unit = LegalRetentionUnit::read(&mut transaction, company, destruction).await?;
        unit.require_current(&mut transaction).await?;
        let row = runtime_preservation_row(&mut transaction, destruction).await?;
        if row
            .as_ref()
            .is_some_and(|row| row.company_id != company)
        {
            return Err(scope_error().into());
        }
        let mut facts = PgLegalDestructionValidate::new(&mut transaction, &mut bridge);
        assert_destruction(&mut facts, keys, row.as_ref()).await?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => {
            transaction.commit().await?;
            Ok(())
        }
        Err(error) => {
            let _ = transaction.rollback().await;
            Err(error)
        }
    }
}

/// Mutation dispatch (`legal_rd_runtime_mutation`): in one serializable
/// unit, run the native `assert_runtime_mutation` handler (Files advisory
/// lock, pending-owner probes, hold probes, in that order) over `keys`.
/// Sibling to `dispatch_legal_destruction_validate`; the Holding is already
/// selected by `dispatch_once_file` via the exact `--holding` filter, so no
/// Company scope check applies here and `configuration` is retained only for
/// signature parity with the sibling dispatch fns.
pub async fn dispatch_legal_mutation_assert(
    pool: &DatabasePool,
    _configuration: LegalOwnerConfiguration,
    kind: &str,
    keys: &[String],
) -> Result<(), Error> {
    if kind != LEGAL_RD_RUNTIME_MUTATION {
        return Err(invalid_kind());
    }
    let mut connection = pool.raw().acquire().await?;
    let mut transaction = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await?;
    let result = dispatch_legal_runtime_mutation(&mut transaction, keys).await;
    match result {
        Ok(()) => {
            transaction.commit().await?;
            Ok(())
        }
        Err(error) => {
            let _ = transaction.rollback().await;
            Err(error)
        }
    }
}

/// One-shot drain: select the next Company candidate, then run the native
/// two-phase execution with this bridge.
pub async fn run_once(
    pool: &DatabasePool,
    configuration: LegalOwnerConfiguration,
    company: &str,
    now: i64,
) -> Result<LegalDestructionExecution, Error> {
    run_once_with_files_root(pool, configuration, company, now, None).await
}

async fn run_once_with_files_root(
    pool: &DatabasePool,
    configuration: LegalOwnerConfiguration,
    company: &str,
    now: i64,
    files_root: Option<PathBuf>,
) -> Result<LegalDestructionExecution, Error> {
    if company != configuration.company_id.as_str() {
        return Err(scope_error().into());
    }
    let mut connection = pool.raw().acquire().await?;
    let mut transaction = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await?;
    let candidate = legal_destruction_candidate(&mut transaction, company).await?;
    transaction.rollback().await?;
    let Some(destruction) = candidate else {
        return Ok(LegalDestructionExecution::NoCandidate);
    };
    let bridge = ConcreteLegalDestructionBridge {
        configuration,
        now,
        files_root,
        files: PgAttachmentDestruction,
    };
    let mut identifiers = LegalWorkerIdentifiers;
    execute_with_sources(pool, bridge, company, &destruction, now, &mut identifiers).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DestructionRuntimeDocument {
    environment: String,
    holdings: Vec<DestructionRuntimeHolding>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DestructionRuntimeHolding {
    holding_id: String,
    company_id: String,
    database_url: String,
    files_root: PathBuf,
}

fn error_code(error: Error) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(error) => error.code,
    }
}

/// One bounded destruction drain over every configured Holding (or one exact
/// Holding), mirroring `legal_runtime_worker::run_once_file`. The runtime
/// configuration has no public entry accessor, so the validated file is
/// re-read here only to extract each Holding's database/company scope and
/// validated `filesRoot` for the local destruction fallback.
pub async fn run_once_file(
    path: &Path,
    only: Option<&str>,
) -> Result<serde_json::Value, &'static str> {
    crate::legal_runtime_worker::RuntimeLegalWorkerConfiguration::load(path)?;
    if !path.is_absolute() {
        return Err("PRIVATE_ABSOLUTE_WORKER_CONFIGURATION_REQUIRED");
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits());
    }
    let file = options
        .open(path)
        .map_err(|_| "PRIVATE_WORKER_CONFIGURATION_REQUIRED")?;
    let metadata = file
        .metadata()
        .map_err(|_| "PRIVATE_WORKER_CONFIGURATION_REQUIRED")?;
    if !metadata.is_file() || metadata.len() > 32 * 1024 {
        return Err("PRIVATE_WORKER_CONFIGURATION_REQUIRED");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("PRIVATE_WORKER_CONFIGURATION_REQUIRED");
        }
    }
    let mut json = String::new();
    file.take(32 * 1024 + 1)
        .read_to_string(&mut json)
        .map_err(|_| "LEGAL_RUNTIME_CONFIGURATION_INVALID")?;
    let document: DestructionRuntimeDocument =
        serde_json::from_str(&json).map_err(|_| "LEGAL_RUNTIME_CONFIGURATION_INVALID")?;
    let limits = PoolLimits {
        max_connections: 2,
        acquire_timeout: Duration::from_secs(5),
    };
    let mut results = Vec::new();
    for holding in &document.holdings {
        if only.is_some_and(|id| id != holding.holding_id) {
            continue;
        }
        let database = DatabaseConfig::from_url(&holding.database_url)
            .map_err(|_| "LEGAL_RUNTIME_DATABASE_INVALID")?;
        let pool = connect_pool(&database, limits)
            .await
            .map_err(|_| "LEGAL_RUNTIME_DATABASE_UNAVAILABLE")?;
        let configuration = LegalOwnerConfiguration {
            holding_id: HoldingId::new(&holding.holding_id)
                .map_err(|_| "LEGAL_RUNTIME_HOLDING_INVALID")?,
            company_id: CompanyId::new(&holding.company_id)
                .map_err(|_| "LEGAL_RUNTIME_HOLDING_INVALID")?,
            release_mode: if document.environment == "production" {
                ScheduledReleaseMode::Production
            } else {
                ScheduledReleaseMode::Development
            },
            commercial_mode: LegalCommercialMode::Enforced,
            artifact_version: "unbuilt".into(),
            release_catalogue: Arc::new(
                current_legal_release_catalogue().map_err(|_| "LEGAL_RELEASE_CATALOGUE_INVALID")?,
            ),
            purchase_catalogue: Arc::new(
                current_package_catalogue().map_err(|_| "LEGAL_PURCHASE_CATALOGUE_INVALID")?,
            ),
            engineering: None,
        };
        let now = i64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
        )
        .unwrap_or(i64::MAX);
        let outcome = run_once_with_files_root(
            &pool,
            configuration,
            &holding.company_id,
            now,
            Some(holding.files_root.clone()),
        )
        .await;
        pool.close().await;
        match outcome {
            Ok(execution) => results.push(serde_json::json!({
                "holdingId": holding.holding_id,
                "companyId": holding.company_id,
                "outcome": format!("{execution:?}"),
            })),
            Err(error) => return Err(error_code(error)),
        }
    }
    drained(results.len())?;
    Ok(serde_json::json!({
        "acceptance": false,
        "mode": "runtime-destruction",
        "holdings": results,
    }))
}

/// Private file entry for both w165 dispatch fns, mirroring `run_once_file`
/// above exactly: same validated private runtime configuration load
/// (absolute, no-follow, owner-only, bounded), per-Holding pool and
/// `LegalOwnerConfiguration`, and `now`. Selects the Holding whose company
/// matches the request (plus the optional exact-Holding filter) and routes
/// `kind` to `dispatch_legal_destruction_read` /
/// `dispatch_legal_destruction_validate` / `dispatch_legal_mutation_assert`,
/// which re-check kind and scope. The mutation kind instead requires the
/// exact `--holding` filter and ignores the Company selector.
/// The lead mounts this entry (CLI in `main.rs` or the private API); TS
/// retention rewire follows once mounted.
pub async fn dispatch_once_file(
    path: &Path,
    only: Option<&str>,
    kind: &str,
    company: &str,
    item: &str,
    destruction: &str,
    keys: &[String],
) -> Result<serde_json::Value, &'static str> {
    crate::legal_runtime_worker::RuntimeLegalWorkerConfiguration::load(path)?;
    if !path.is_absolute() {
        return Err("PRIVATE_ABSOLUTE_WORKER_CONFIGURATION_REQUIRED");
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits());
    }
    let file = options
        .open(path)
        .map_err(|_| "PRIVATE_WORKER_CONFIGURATION_REQUIRED")?;
    let metadata = file
        .metadata()
        .map_err(|_| "PRIVATE_WORKER_CONFIGURATION_REQUIRED")?;
    if !metadata.is_file() || metadata.len() > 32 * 1024 {
        return Err("PRIVATE_WORKER_CONFIGURATION_REQUIRED");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("PRIVATE_WORKER_CONFIGURATION_REQUIRED");
        }
    }
    let mut json = String::new();
    file.take(32 * 1024 + 1)
        .read_to_string(&mut json)
        .map_err(|_| "LEGAL_RUNTIME_CONFIGURATION_INVALID")?;
    let document: DestructionRuntimeDocument =
        serde_json::from_str(&json).map_err(|_| "LEGAL_RUNTIME_CONFIGURATION_INVALID")?;
    let limits = PoolLimits {
        max_connections: 2,
        acquire_timeout: Duration::from_secs(5),
    };
    // The mutation assertion is Holding-scoped, not Company-scoped: TS storage
    // callers select the exact Holding database unit via `--holding`.
    if kind == LEGAL_RD_RUNTIME_MUTATION && only.is_none() {
        return Err("LEGAL_RUNTIME_MUTATION_HOLDING_REQUIRED");
    }
    let mut results = Vec::new();
    for holding in &document.holdings {
        if only.is_some_and(|id| id != holding.holding_id) {
            continue;
        }
        if kind != LEGAL_RD_RUNTIME_MUTATION && holding.company_id.as_str() != company {
            continue;
        }
        let database = DatabaseConfig::from_url(&holding.database_url)
            .map_err(|_| "LEGAL_RUNTIME_DATABASE_INVALID")?;
        let pool = connect_pool(&database, limits)
            .await
            .map_err(|_| "LEGAL_RUNTIME_DATABASE_UNAVAILABLE")?;
        let configuration = LegalOwnerConfiguration {
            holding_id: HoldingId::new(&holding.holding_id)
                .map_err(|_| "LEGAL_RUNTIME_HOLDING_INVALID")?,
            company_id: CompanyId::new(&holding.company_id)
                .map_err(|_| "LEGAL_RUNTIME_HOLDING_INVALID")?,
            release_mode: if document.environment == "production" {
                ScheduledReleaseMode::Production
            } else {
                ScheduledReleaseMode::Development
            },
            commercial_mode: LegalCommercialMode::Enforced,
            artifact_version: "unbuilt".into(),
            release_catalogue: Arc::new(
                current_legal_release_catalogue().map_err(|_| "LEGAL_RELEASE_CATALOGUE_INVALID")?,
            ),
            purchase_catalogue: Arc::new(
                current_package_catalogue().map_err(|_| "LEGAL_PURCHASE_CATALOGUE_INVALID")?,
            ),
            engineering: None,
        };
        let now = i64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
        )
        .unwrap_or(i64::MAX);
        let outcome = match kind {
            LEGAL_RD_DESTRUCTION_MANIFEST => {
                dispatch_legal_destruction_read(&pool, configuration, kind, company, item, now)
                    .await
                    .map(|value| serde_json::json!({ "result": value }))
            }
            LEGAL_RD_RUNTIME_PRESERVATION => {
                dispatch_legal_destruction_validate(
                    &pool,
                    configuration,
                    kind,
                    company,
                    destruction,
                    keys,
                    now,
                )
                .await
                .map(|_| serde_json::json!({ "validated": true }))
            }
            LEGAL_RD_RUNTIME_MUTATION => {
                dispatch_legal_mutation_assert(&pool, configuration, kind, keys)
                    .await
                    .map(|_| serde_json::json!({ "asserted": true }))
            }
            _ => Err(invalid_kind()),
        };
        pool.close().await;
        match outcome {
            Ok(result) => results.push(serde_json::json!({
                "holdingId": holding.holding_id,
                "companyId": holding.company_id,
                "kind": kind,
                "result": result,
            })),
            Err(error) => return Err(error_code(error)),
        }
    }
    drained(results.len())?;
    Ok(serde_json::json!({
        "acceptance": false,
        "mode": "runtime-destruction-dispatch",
        "holdings": results,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_rejects_other_company() {
        assert!(scoped("co1", "co1").is_ok());
        assert!(scoped("co1", "co2").is_err());
    }

    #[test]
    fn drained_rejects_empty_selection() {
        assert_eq!(drained(0), Err("LEGAL_OWNER_SCOPE_CHANGED"));
        assert!(drained(1).is_ok());
    }
}

use crate::{
    adapters::{
        composition::compose_business_owners,
        migration_inventory::{EmbeddedMigrationInventory, EmbeddedOwnerRegistry},
    },
    application::inspection::{
        MigrationInventoryReader, OwnerCompositionCoverage, inspect_migration,
    },
};
use crate::public::malware_scan::{ClamScan, use_clamd_from_env};
use axum::{
    Json, Router,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Postgres, query_as, query_scalar};
use std::{
    collections::{BTreeMap, HashMap},
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::adapters::postgres::{
    PersistenceError,
    config::{DatabaseBinding, DatabaseManifest},
    control_plane::sql::JOBS_HEARTBEAT,
    migrations::{MigrationFile, MigrationTrack, inspect_migrations, load_migrations},
    pool::{DatabasePool, PoolLimits, connect_pool},
};

/// Jobs-heartbeat freshness retained verbatim from
/// `platform/workplace/src/routes/api/health/route.ts:26` (milliseconds).
pub const HEALTH_FRESH_MILLIS: i64 = 45_000;

/// Billing evidence counts, owner statement mirror of
/// `modules/billing/server/src/adapters/billing_owner_write.rs`
/// (`billing_rd_evidence_readiness_counts`). Pinned by test.
const BILLING_EVIDENCE_COUNTS_SQL: &str = "SELECT count(*) FILTER (WHERE source_state IN ('legacy_unscanned','quarantined','scanning','scan_error'))::bigint pending,count(*) FILTER (WHERE source_state='malware_rejected')::bigint sealed_malware FROM billing_evidence";

/// Latest final billing reconciliation, owner mirror of
/// `billing_rd_evidence_latest_final_reconciliation` (same owner file).
const BILLING_EVIDENCE_LATEST_SQL: &str = "SELECT ready,created_at FROM billing_evidence_reconciliation_runs WHERE mode='final' AND upload_frozen=true AND checksums_verified=true ORDER BY created_at DESC,id DESC LIMIT 1";

/// Latest final attachment reconciliation, owner mirror of
/// `modules/files/server/src/domain/files_wave1b.rs`
/// (`RD_FILES_APP_RECONCILIATION_READY`). Pinned by test.
const ATTACHMENT_RECONCILIATION_READY_SQL: &str = "SELECT ready FROM attachment_reconciliation_runs WHERE mode='final' AND upload_frozen=true AND checksums_verified=true ORDER BY created_at DESC LIMIT 1";

/// Bounded pools for health probes, after `operator_readiness_main`.
const HEALTH_POOL_LIMITS: PoolLimits = PoolLimits {
    max_connections: 2,
    acquire_timeout: Duration::from_secs(2),
};

/// Raw scanner probe result, before the readiness wrapper mapping in
/// `files-server/application/attachments/readiness.ts`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScannerRaw {
    pub enabled: bool,
    pub ready: bool,
    pub engine: Option<String>,
    pub definition_updated_at: Option<i64>,
    pub error: Option<String>,
}

/// Raw preview probe result, before the readiness wrapper mapping.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewRaw {
    pub ready: bool,
    pub error: Option<String>,
}

/// Billing evidence readiness facts (`billingEvidenceReadiness`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BillingEvidence {
    pub ready: bool,
    pub scan_ready: bool,
    pub reconciliation_ready: bool,
    pub pending: i64,
    pub sealed_malware: i64,
    pub reconciled_at: Option<i64>,
}

/// One `runtime_health` jobs row (`runtimeAppSources(env.CONTROL_DB).jobsHeartbeat()`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobsHeartbeat {
    pub heartbeat_at: i64,
    pub details_json: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClientSchema {
    pub schema_version: i64,
    pub schema_min: i64,
    pub schema_max: i64,
    pub ready: bool,
}

impl ClientSchema {
    pub fn unready() -> Self {
        Self {
            schema_version: 0,
            schema_min: 0,
            schema_max: 0,
            ready: false,
        }
    }
}

pub async fn pool_billing_evidence(
    pool: &DatabasePool,
) -> Result<BillingEvidence, PersistenceError> {
    let (pending, sealed_malware) = query_as::<Postgres, (i64, i64)>(BILLING_EVIDENCE_COUNTS_SQL)
        .fetch_one(pool.raw())
        .await?;
    let latest = query_as::<Postgres, (bool, i64)>(BILLING_EVIDENCE_LATEST_SQL)
        .fetch_optional(pool.raw())
        .await?;
    let scan_ready = pending == 0;
    let reconciliation_ready = latest.is_some_and(|(ready, _)| ready);
    Ok(BillingEvidence {
        ready: scan_ready && reconciliation_ready,
        scan_ready,
        reconciliation_ready,
        pending,
        sealed_malware,
        reconciled_at: latest.map(|(_, created_at)| created_at),
    })
}

pub async fn pool_pending_holdings(pools: &[DatabasePool]) -> Result<i64, PersistenceError> {
    let mut pending: i64 = 0;
    for pool in pools {
        let ready = query_scalar::<Postgres, bool>(ATTACHMENT_RECONCILIATION_READY_SQL)
            .fetch_optional(pool.raw())
            .await?;
        if ready != Some(true) {
            pending += 1;
        }
    }
    Ok(pending)
}

pub async fn pool_jobs_heartbeat(
    pool: &DatabasePool,
) -> Result<Option<JobsHeartbeat>, PersistenceError> {
    let row = query_as::<Postgres, (i64, String)>(JOBS_HEARTBEAT)
        .fetch_optional(pool.raw())
        .await?;
    Ok(row.map(|(heartbeat_at, details_json)| JobsHeartbeat {
        heartbeat_at,
        details_json,
    }))
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TrackProbe {
    files: usize,
    applied: Option<usize>,
    ready: bool,
    databases: Vec<String>,
}

fn min_pool_applied(values: &[Option<usize>]) -> usize {
    values
        .iter()
        .map(|value| value.unwrap_or(0))
        .min()
        .unwrap_or(0)
}

fn aggregate_schema(probes: &[TrackProbe]) -> ClientSchema {
    let mut total = 0i64;
    let mut version = 0i64;
    let mut ready = !probes.is_empty();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (index, probe) in probes.iter().enumerate() {
        total = total.saturating_add(probe.files as i64);
        version = version.saturating_add(probe.applied.unwrap_or(0).min(probe.files) as i64);
        if !probe.ready {
            ready = false;
        }
        for database in &probe.databases {
            if let Some(previous) = seen.insert(database.as_str(), index)
                && previous != index
            {
                ready = false;
            }
        }
    }
    ClientSchema {
        schema_version: version,
        schema_min: total,
        schema_max: total,
        ready,
    }
}

enum PoolSlot<'a> {
    Ready(&'a DatabasePool, Option<&'a str>),
    Failed(Option<&'a str>),
}

async fn probe_schema_track(
    track: MigrationTrack,
    files: &[MigrationFile],
    slots: &[PoolSlot<'_>],
) -> TrackProbe {
    let databases: Vec<String> = slots
        .iter()
        .filter_map(|slot| match slot {
            PoolSlot::Ready(_, name) | PoolSlot::Failed(name) => *name,
        })
        .map(str::to_owned)
        .collect();
    let mut ready = !files.is_empty() && !slots.is_empty();
    let mut applied_values = Vec::with_capacity(slots.len());
    for slot in slots {
        match slot {
            PoolSlot::Failed(_) => {
                ready = false;
                applied_values.push(None);
            }
            PoolSlot::Ready(pool, _) => match inspect_migrations(pool, track, files).await {
                Ok(status) => {
                    if !status.pending.is_empty() {
                        ready = false;
                    }
                    applied_values.push(Some(status.applied));
                }
                Err(_) => {
                    ready = false;
                    applied_values.push(None);
                }
            },
        }
    }
    TrackProbe {
        files: files.len(),
        applied: Some(min_pool_applied(&applied_values)),
        ready,
        databases,
    }
}

pub struct PoolSchemaTrack<'a> {
    pub track: MigrationTrack,
    pub files: &'a [MigrationFile],
    pub pools: Vec<(DatabasePool, Option<String>)>,
}

type PoolGroup<'a> = (
    MigrationTrack,
    &'a [MigrationFile],
    Vec<&'a (DatabasePool, Option<String>)>,
);

pub async fn pool_client_schema(tracks: &[PoolSchemaTrack<'_>]) -> ClientSchema {
    let mut grouped: Vec<PoolGroup<'_>> = Vec::new();
    for track in tracks {
        if let Some((_, _, pools)) = grouped
            .iter_mut()
            .find(|(existing, _, _)| existing == &track.track)
        {
            pools.extend(track.pools.iter());
        } else {
            grouped.push((track.track, track.files, track.pools.iter().collect()));
        }
    }
    let mut probes = Vec::with_capacity(grouped.len());
    for (track, files, pools) in &grouped {
        let slots: Vec<PoolSlot<'_>> = pools
            .iter()
            .map(|(pool, name)| PoolSlot::Ready(pool, name.as_deref()))
            .collect();
        probes.push(probe_schema_track(*track, files, &slots).await);
    }
    aggregate_schema(&probes)
}

/// Owner probes behind the public `/api/health` handler, in the exact step
/// order of the retained TypeScript route. [`EnvHealthSource`] serves the
/// default foundation router over the process environment and the
/// `ERPX_DATABASE_MANIFEST` pools; any probe failure maps to the TypeScript
/// `catch` (migration reset, retained billing/jobs facts).
pub trait HealthSource: Send + Sync + 'static {
    /// `attachmentsV2Enabled()`: `ERPX_ATTACHMENTS_V2 === "true"`.
    fn enabled(&self) -> bool;
    /// `attachmentUploadsFrozen()`: `ERPX_ATTACHMENT_UPLOAD_FREEZE === "true"`.
    fn upload_frozen(&self) -> bool;
    /// `environment.ERPX_CLAMAV_VERSION ?? "1.5.4"`.
    fn expected_clamav_version(&self) -> String {
        "1.5.4".to_owned()
    }
    /// Scanner and preview probes, both started together as in
    /// `attachmentRuntimeReadiness` (`Promise.all`).
    fn app_probes(&self) -> Pin<Box<dyn Future<Output = (ScannerRaw, PreviewRaw)> + Send + '_>>;
    /// `billingEvidenceReadiness(env)`.
    fn billing_evidence(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<BillingEvidence, PersistenceError>> + Send + '_>>;
    /// Count of registered holdings whose `finalReconciliation()` row is not
    /// ready; only called while attachments V2 is enabled (route.ts:21).
    fn pending_holdings(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<i64, PersistenceError>> + Send + '_>>;
    /// `runtimeAppSources(env.CONTROL_DB).jobsHeartbeat()`.
    fn jobs_heartbeat(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<Option<JobsHeartbeat>, PersistenceError>> + Send + '_>>;
    fn now_ms(&self) -> i64 {
        now_ms()
    }
    fn client_schema(&self) -> Pin<Box<dyn Future<Output = ClientSchema> + Send + '_>> {
        Box::pin(async { ClientSchema::unready() })
    }
    fn api_range(&self) -> (i64, i64) {
        (1, 1)
    }
    fn restore_barrier_pending(&self) -> bool {
        false
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Environment-backed probes: feature flags, the clamd/preview executable
/// checks, and the three database steps over manifest pools. Pools are
/// connected lazily and cached per binding for the process; a missing or
/// invalid manifest, an unreachable database, or a failed statement fails
/// that step closed, exactly as the TypeScript route degrades when its
/// control-plane reads throw.
#[derive(Clone, Default)]
pub struct EnvHealthSource {
    pools: Arc<Mutex<HashMap<String, DatabasePool>>>,
}

impl EnvHealthSource {
    /// `runtimeEnv()` manifest gate retained from
    /// `adapters/runtime/env.ts`: `ERPX_DATABASE_MANIFEST` must name an
    /// absolute manifest file.
    async fn manifest(&self) -> Result<DatabaseManifest, PersistenceError> {
        let path = std::env::var_os("ERPX_DATABASE_MANIFEST")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| PersistenceError::new("DATABASE_MANIFEST_UNAVAILABLE"))?;
        DatabaseManifest::load(path).await
    }

    async fn pool(
        &self,
        manifest: &DatabaseManifest,
        binding: DatabaseBinding,
        label: &str,
    ) -> Result<DatabasePool, PersistenceError> {
        let config = manifest.database(binding)?;
        let key = format!("{label}:{}", config.database_name().unwrap_or_default());
        let cached = self
            .pools
            .lock()
            .ok()
            .and_then(|pools| pools.get(&key).cloned());
        if let Some(pool) = cached {
            return Ok(pool);
        }
        let pool = connect_pool(&config, HEALTH_POOL_LIMITS).await?;
        if let Ok(mut pools) = self.pools.lock() {
            pools.insert(key, pool.clone());
        }
        Ok(pool)
    }

    async fn control_pool(
        &self,
        manifest: &DatabaseManifest,
    ) -> Result<DatabasePool, PersistenceError> {
        self.pool(manifest, DatabaseBinding::ControlWrite, "CONTROL_DB")
            .await
    }

    fn database_name(
        &self,
        manifest: &DatabaseManifest,
        binding: DatabaseBinding,
    ) -> Option<String> {
        manifest
            .database(binding)
            .ok()
            .and_then(|config| config.database_name().map(str::to_owned))
    }

    async fn schema(&self) -> ClientSchema {
        let Ok(manifest) = self.manifest().await else {
            return ClientSchema::unready();
        };
        let files = track_files().await;
        let holdings: Vec<String> = manifest.holdings().map(str::to_owned).collect();
        let tracks = [
            MigrationTrack::Control,
            MigrationTrack::ControlRead,
            MigrationTrack::HoldingWrite,
            MigrationTrack::HoldingRead,
        ];
        let mut probes = Vec::with_capacity(tracks.len());
        for track in tracks {
            let bindings: Vec<DatabaseBinding> = match track {
                MigrationTrack::Control => vec![DatabaseBinding::ControlWrite],
                MigrationTrack::ControlRead => vec![DatabaseBinding::ControlRead],
                MigrationTrack::HoldingWrite => holdings
                    .iter()
                    .map(|holding| DatabaseBinding::HoldingWrite(holding.clone()))
                    .collect(),
                MigrationTrack::HoldingRead => holdings
                    .iter()
                    .map(|holding| DatabaseBinding::HoldingRead(holding.clone()))
                    .collect(),
            };
            let names: Vec<Option<String>> = bindings
                .iter()
                .map(|binding| self.database_name(&manifest, binding.clone()))
                .collect();
            let Some(Some(track_files)) = files.get(track.as_str()) else {
                probes.push(TrackProbe {
                    files: 0,
                    applied: Some(0),
                    ready: false,
                    databases: names.into_iter().flatten().collect(),
                });
                continue;
            };
            let mut pools: Vec<Result<DatabasePool, PersistenceError>> =
                Vec::with_capacity(bindings.len());
            for binding in &bindings {
                let label = match binding {
                    DatabaseBinding::ControlWrite => "CONTROL_DB".to_owned(),
                    DatabaseBinding::ControlRead => "CONTROL_READ_DB".to_owned(),
                    DatabaseBinding::HoldingWrite(holding) => {
                        format!("HOLDING_WRITE:{holding}")
                    }
                    DatabaseBinding::HoldingRead(holding) => {
                        format!("HOLDING_READ:{holding}")
                    }
                };
                pools.push(self.pool(&manifest, binding.clone(), &label).await);
            }
            let slots: Vec<PoolSlot<'_>> = pools
                .iter()
                .zip(&names)
                .map(|(pool, name)| match pool {
                    Ok(pool) => PoolSlot::Ready(pool, name.as_deref()),
                    Err(_) => PoolSlot::Failed(name.as_deref()),
                })
                .collect();
            probes.push(probe_schema_track(track, track_files, &slots).await);
        }
        aggregate_schema(&probes)
    }
}

static TRACK_FILES: LazyLock<tokio::sync::OnceCell<BTreeMap<String, Option<Vec<MigrationFile>>>>> =
    LazyLock::new(tokio::sync::OnceCell::new);

async fn track_files() -> &'static BTreeMap<String, Option<Vec<MigrationFile>>> {
    TRACK_FILES
        .get_or_init(|| async {
            let root = Path::new("/nonexistent/erpx-migration-root-absent");
            let mut files = BTreeMap::new();
            for track in [
                MigrationTrack::Control,
                MigrationTrack::ControlRead,
                MigrationTrack::HoldingWrite,
                MigrationTrack::HoldingRead,
            ] {
                files.insert(
                    track.as_str().to_owned(),
                    load_migrations(&root, track).await.ok(),
                );
            }
            files
        })
        .await
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).ok().as_deref() == Some("true")
}

impl HealthSource for EnvHealthSource {
    fn enabled(&self) -> bool {
        env_flag("ERPX_ATTACHMENTS_V2")
    }

    fn upload_frozen(&self) -> bool {
        env_flag("ERPX_ATTACHMENT_UPLOAD_FREEZE")
    }

    fn expected_clamav_version(&self) -> String {
        std::env::var("ERPX_CLAMAV_VERSION").unwrap_or_else(|_| "1.5.4".to_owned())
    }

    fn app_probes(&self) -> Pin<Box<dyn Future<Output = (ScannerRaw, PreviewRaw)> + Send + '_>> {
        Box::pin(async { tokio::join!(probe_scanner(), async { probe_preview() }) })
    }

    fn billing_evidence(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<BillingEvidence, PersistenceError>> + Send + '_>> {
        Box::pin(async move {
            let manifest = self.manifest().await?;
            let pool = self.control_pool(&manifest).await?;
            pool_billing_evidence(&pool).await
        })
    }
    fn pending_holdings(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<i64, PersistenceError>> + Send + '_>> {
        Box::pin(async move {
            let manifest = self.manifest().await?;
            let mut pools = Vec::new();
            for holding in manifest.holdings() {
                let label = format!("HOLDING_WRITE:{holding}");
                pools.push(
                    self.pool(
                        &manifest,
                        DatabaseBinding::HoldingWrite(holding.to_owned()),
                        &label,
                    )
                    .await?,
                );
            }
            pool_pending_holdings(&pools).await
        })
    }
    fn client_schema(&self) -> Pin<Box<dyn Future<Output = ClientSchema> + Send + '_>> {
        Box::pin(self.schema())
    }

    fn jobs_heartbeat(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<Option<JobsHeartbeat>, PersistenceError>> + Send + '_>>
    {
        Box::pin(async move {
            let manifest = self.manifest().await?;
            let pool = self.control_pool(&manifest).await?;
            pool_jobs_heartbeat(&pool).await
        })
    }
}

/// JS `Number(value)` for the spellings the scanner bounds accept, including
/// the unsigned radix forms (`Number("-0x10")` is NaN, so a sign fails here).
fn js_number(value: &str) -> Option<f64> {
    let trimmed = value.trim();
    let radix = [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ]
    .iter()
    .find_map(|(prefix, radix)| {
        trimmed
            .strip_prefix(*prefix)
            .filter(|digits| {
                !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_alphanumeric())
            })
            .map(|digits| (digits, *radix))
    });
    match radix {
        Some((digits, radix)) => i64::from_str_radix(digits, radix).ok().map(|v| v as f64),
        None => trimmed.parse().ok(),
    }
}

/// `Number(value)` gated by `Number.isSafeInteger`, as the retained
/// scanner bounds its environment numbers (scanner.ts `boundedTimeout`).
fn js_safe_integer(value: &str) -> Option<i64> {
    let parsed: f64 = js_number(value)?;
    if !parsed.is_finite() || parsed.fract() != 0.0 || parsed.abs() > 9_007_199_254_740_991.0 {
        return None;
    }
    Some(parsed as i64)
}

fn bounded_timeout_ms(name: &str, fallback: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| js_safe_integer(&value))
        .filter(|value| (25..=fallback as i64).contains(value))
        .map(|value| value as u64)
        .unwrap_or(fallback)
}

async fn probe_scanner() -> ScannerRaw {
    let fail = |error: &str| ScannerRaw {
        enabled: true,
        ready: false,
        engine: None,
        definition_updated_at: None,
        error: Some(error.to_owned()),
    };
    let use_clamd = match use_clamd_from_env() {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    if use_clamd {
        return probe_scanner_clamd().await;
    }
    let scanner = match ClamScan::from_env() {
        Ok(scanner) => scanner,
        Err(error) => return fail(error),
    };
    match scanner.readiness(now_ms()).await {
        Ok(identity) => ScannerRaw {
            enabled: true,
            ready: true,
            engine: Some(identity.engine),
            definition_updated_at: Some(identity.definition_updated_at_ms),
            error: None,
        },
        Err(error) => fail(error),
    }
}

/// `attachmentScannerReadiness` with the scanner forced enabled, as the
/// readiness wrapper always probes clamd (readiness.ts). Failures return the
/// bounded `{enabled:true, ready:false, engine:null,
/// definitionUpdatedAt:null, error}` shape, never local paths.
async fn probe_scanner_clamd() -> ScannerRaw {
    let fail = |error: &str| ScannerRaw {
        enabled: true,
        ready: false,
        engine: None,
        definition_updated_at: None,
        error: Some(error.to_owned()),
    };
    let socket = std::env::var("ERPX_CLAMD_SOCKET").unwrap_or_default();
    if socket.is_empty() || !Path::new(&socket).is_absolute() {
        return fail("ERPX_CLAMD_SOCKET_REQUIRED");
    }
    let database_dir = std::env::var("ERPX_CLAMAV_DATABASE_DIR").unwrap_or_default();
    if database_dir.is_empty() || !Path::new(&database_dir).is_absolute() {
        return fail("ERPX_CLAMAV_DATABASE_DIR_REQUIRED");
    }
    let timeout = Duration::from_millis(bounded_timeout_ms("ERPX_CLAMD_COMMAND_TIMEOUT_MS", 5_000));
    // `Promise.all` settles on the first rejection; `try_join!` matches.
    let (pong, version, definition_updated_at) = match tokio::try_join!(
        clamd_command(&socket, "PING", timeout),
        clamd_command(&socket, "VERSION", timeout),
        async { newest_definition(Path::new(&database_dir)) },
    ) {
        Ok(outcomes) => outcomes,
        Err(error) => return fail(&error),
    };
    if pong != "PONG" {
        return fail("CLAMD_UNHEALTHY");
    }
    let max_age = std::env::var("ERPX_CLAMAV_MAX_DEFINITION_AGE_MS")
        .ok()
        .and_then(|value| js_safe_integer(&value))
        .filter(|value| *value >= 60_000)
        .unwrap_or(24 * 60 * 60_000);
    if now_ms().saturating_sub(definition_updated_at) > max_age {
        return fail("CLAMAV_DEFINITIONS_STALE");
    }
    ScannerRaw {
        enabled: true,
        ready: true,
        engine: Some(version),
        definition_updated_at: Some(definition_updated_at),
        error: None,
    }
}

async fn clamd_command(socket: &str, command: &str, timeout: Duration) -> Result<String, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let exchange = async {
        let mut stream = tokio::net::UnixStream::connect(socket)
            .await
            .map_err(|error| error.to_string())?;
        stream
            .write_all(format!("z{command}\0").as_bytes())
            .await
            .map_err(|error| error.to_string())?;
        let mut raw = Vec::new();
        let mut chunk = [0u8; 512];
        loop {
            let read = stream
                .read(&mut chunk)
                .await
                .map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..read]);
            if raw.contains(&0) {
                break;
            }
        }
        let end = raw.iter().position(|byte| *byte == 0).unwrap_or(raw.len());
        let response = String::from_utf8_lossy(&raw[..end]).trim().to_owned();
        if response.is_empty() {
            Err("CLAMD_EMPTY_RESPONSE".to_owned())
        } else {
            Ok(response)
        }
    };
    match tokio::time::timeout(timeout, exchange).await {
        Ok(result) => result,
        Err(_) => Err("CLAMD_TIMEOUT".to_owned()),
    }
}

fn newest_definition(directory: &Path) -> Result<i64, String> {
    let mut newest = 0i64;
    for name in ["daily.cvd", "daily.cld", "main.cvd", "main.cld"] {
        if let Ok(metadata) = std::fs::metadata(directory.join(name))
            && let Ok(modified) = metadata.modified()
            && let Ok(elapsed) = modified.duration_since(UNIX_EPOCH)
        {
            newest = newest.max(elapsed.as_millis() as i64);
        }
    }
    if newest == 0 {
        Err("CLAMAV_DEFINITIONS_MISSING".to_owned())
    } else {
        Ok(newest)
    }
}

/// `attachmentPreviewReadiness` over the process environment (preview.ts):
/// heif-convert and pdftoppm fall back to their Homebrew paths when unset,
/// while `ERPX_FILES_PREVIEW_BIN` has no default.
fn probe_preview() -> PreviewRaw {
    preview_from(
        std::env::var("ERPX_HEIF_CONVERT")
            .unwrap_or_else(|_| "/opt/homebrew/opt/libheif/bin/heif-convert".to_owned()),
        std::env::var("ERPX_PDFTOPPM_BIN")
            .unwrap_or_else(|_| "/opt/homebrew/bin/pdftoppm".to_owned()),
        std::env::var("ERPX_FILES_PREVIEW_BIN").ok(),
    )
}

/// Resolution order of preview.ts `executable()`: heif, then pdftoppm, then
/// the files-preview binary — each must be an absolute path (an unset or
/// empty preview binary fails closed) — then all three must be executable.
/// Only the bounded `{ready, error}` result leaves this probe; paths never
/// reach the response.
fn preview_from(heif: String, pdf: String, preview_bin: Option<String>) -> PreviewRaw {
    fn absolute(value: &str, required: &'static str) -> Result<PathBuf, String> {
        let path = PathBuf::from(value);
        if !path.is_absolute() {
            return Err(required.to_owned());
        }
        Ok(path)
    }
    fn executable_file(path: &Path) -> bool {
        #[cfg(unix)]
        {
            // `access(path, X_OK)` parity: any execute bit counts; the
            // effective-uid access check itself has no std equivalent.
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(path)
                .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            false
        }
    }
    let preview = match preview_bin.as_deref() {
        Some(value) => absolute(value, "ERPX_FILES_PREVIEW_BIN_ABSOLUTE_REQUIRED"),
        None => Err("ERPX_FILES_PREVIEW_BIN_ABSOLUTE_REQUIRED".to_owned()),
    };
    match (
        absolute(&heif, "ERPX_HEIF_CONVERT_ABSOLUTE_REQUIRED"),
        absolute(&pdf, "ERPX_PDFTOPPM_BIN_ABSOLUTE_REQUIRED"),
        preview,
    ) {
        (Err(error), _, _) => PreviewRaw {
            ready: false,
            error: Some(error),
        },
        (_, Err(error), _) => PreviewRaw {
            ready: false,
            error: Some(error),
        },
        (_, _, Err(error)) => PreviewRaw {
            ready: false,
            error: Some(error),
        },
        (Ok(heif), Ok(pdf), Ok(preview))
            if executable_file(&heif) && executable_file(&pdf) && executable_file(&preview) =>
        {
            PreviewRaw {
                ready: true,
                error: None,
            }
        }
        _ => PreviewRaw {
            ready: false,
            error: Some("ATTACHMENT_PREVIEW_UNAVAILABLE".to_owned()),
        },
    }
}

#[derive(Serialize)]
struct ScannerBody {
    enabled: bool,
    ready: bool,
    engine: Option<String>,
    #[serde(rename = "definitionUpdatedAt")]
    definition_updated_at: Option<i64>,
    error: Option<String>,
}

/// Readiness wrapper mapping (application/attachments/readiness.ts): pin the
/// engine version and bound the error vocabulary.
fn wrap_scanner(raw: ScannerRaw, expected_clamav: &str) -> ScannerBody {
    let engine_matches = !raw.ready
        || raw
            .engine
            .as_deref()
            .is_some_and(|engine| engine.starts_with(&format!("ClamAV {expected_clamav}/")));
    let kept = raw.error.clone().filter(|error| {
        [
            "CLAMD_",
            "CLAMAV_",
            "CLAMSCAN_",
            "ERPX_CLAMD_",
            "ERPX_CLAMAV_",
            "ERPX_CLAMSCAN_",
        ]
        .iter()
        .any(|prefix| error.starts_with(prefix))
    });
    let error = if !engine_matches {
        Some("CLAMAV_ENGINE_VERSION_MISMATCH".to_owned())
    } else if kept.is_some() {
        kept
    } else if raw.error.is_some() {
        Some("CLAMD_UNAVAILABLE".to_owned())
    } else {
        None
    };
    ScannerBody {
        enabled: raw.enabled,
        ready: raw.ready && engine_matches,
        engine: raw.engine,
        definition_updated_at: raw.definition_updated_at,
        error,
    }
}

#[derive(Serialize)]
struct PreviewBody {
    ready: bool,
    error: Option<String>,
}

fn wrap_preview(raw: PreviewRaw) -> PreviewBody {
    let kept = raw.error.clone().filter(|error| {
        error.starts_with("ERPX_HEIF_")
            || error.starts_with("ERPX_PDFTOPPM_")
            || error.starts_with("ERPX_FILES_PREVIEW_")
    });
    let error = if kept.is_some() {
        kept
    } else if raw.error.is_some() {
        Some("ATTACHMENT_PREVIEW_TOOLS_UNAVAILABLE".to_owned())
    } else {
        None
    };
    PreviewBody {
        ready: raw.ready,
        error,
    }
}

#[derive(Serialize)]
struct JobsBody {
    ready: bool,
    #[serde(rename = "heartbeatAt")]
    heartbeat_at: Option<i64>,
    #[serde(rename = "attachmentReady")]
    attachment_ready: bool,
    #[serde(rename = "uploadFrozen")]
    upload_frozen: Option<bool>,
}

impl JobsBody {
    fn unready() -> Self {
        Self {
            ready: false,
            heartbeat_at: None,
            attachment_ready: false,
            upload_frozen: None,
        }
    }
}

/// Route.ts:24-26: parse the heartbeat details, then require freshness
/// within 45s, attachment readiness, and the same upload freeze the jobs
/// worker restarted with. A parse failure is the caller's `catch` path.
fn assess_jobs(
    heartbeat: &JobsHeartbeat,
    app_upload_frozen: bool,
    now_ms: i64,
) -> Result<JobsBody, ()> {
    let details: Value = serde_json::from_str(&heartbeat.details_json).map_err(|_| ())?;
    // `JSON.parse("null").attachments` throws in the retained route and
    // lands in its `catch`; other non-objects read `undefined` instead.
    if details.is_null() {
        return Err(());
    }
    let attachments = details.get("attachments");
    let attachment_ready = attachments
        .and_then(|value| value.get("ready"))
        .is_some_and(|value| value.as_bool() == Some(true));
    let upload_frozen = attachments
        .and_then(|value| value.get("uploadFrozen"))
        .and_then(Value::as_bool);
    let ready = now_ms.saturating_sub(heartbeat.heartbeat_at) <= HEALTH_FRESH_MILLIS
        && attachment_ready
        && upload_frozen.is_some()
        && upload_frozen == Some(app_upload_frozen);
    Ok(JobsBody {
        ready,
        heartbeat_at: Some(heartbeat.heartbeat_at),
        attachment_ready,
        upload_frozen,
    })
}

#[derive(Serialize)]
struct MigrationBody {
    ready: bool,
    #[serde(rename = "pendingHoldings")]
    pending_holdings: i64,
}

#[derive(Serialize)]
struct BillingBody {
    ready: bool,
    #[serde(rename = "scanReady")]
    scan_ready: bool,
    #[serde(rename = "reconciliationReady")]
    reconciliation_ready: bool,
    pending: i64,
    #[serde(rename = "sealedMalware")]
    sealed_malware: i64,
    #[serde(rename = "reconciledAt")]
    reconciled_at: Option<i64>,
    #[serde(rename = "compatibilityReady")]
    compatibility_ready: bool,
}

impl BillingBody {
    fn unready() -> Self {
        Self {
            ready: false,
            scan_ready: false,
            reconciliation_ready: false,
            pending: -1,
            sealed_malware: -1,
            reconciled_at: None,
            compatibility_ready: false,
        }
    }

    fn from_evidence(evidence: BillingEvidence) -> Self {
        Self {
            ready: evidence.ready,
            scan_ready: evidence.scan_ready,
            reconciliation_ready: evidence.reconciliation_ready,
            pending: evidence.pending,
            sealed_malware: evidence.sealed_malware,
            reconciled_at: evidence.reconciled_at,
            compatibility_ready: evidence.scan_ready,
        }
    }
}

#[derive(Serialize)]
struct AttachmentsBody {
    enabled: bool,
    #[serde(rename = "uploadFrozen")]
    upload_frozen: bool,
    scanner: ScannerBody,
    preview: PreviewBody,
    jobs: JobsBody,
    migration: MigrationBody,
    billing: BillingBody,
}

/// `canonicalDestinationLinks` is the identity on this body: no key matches
/// the href pattern it rewrites (destination-links.ts:12-17).
#[derive(Serialize)]
struct ClientBody {
    #[serde(rename = "apiMin")]
    api_min: i64,
    #[serde(rename = "apiMax")]
    api_max: i64,
    #[serde(rename = "schemaVersion")]
    schema_version: i64,
    #[serde(rename = "schemaMin")]
    schema_min: i64,
    #[serde(rename = "schemaMax")]
    schema_max: i64,
    #[serde(rename = "writesAllowed")]
    writes_allowed: bool,
}

#[derive(Serialize)]
struct HealthBody {
    status: &'static str,
    client: ClientBody,
    attachments: AttachmentsBody,
}

#[derive(Clone)]
struct FoundationState {
    inventory: Arc<dyn MigrationInventoryReader + Send + Sync>,
    coverage: Arc<Vec<OwnerCompositionCoverage>>,
    health: Arc<dyn HealthSource>,
}

pub fn foundation_router() -> Router {
    foundation_router_with_inventory(EmbeddedMigrationInventory)
}

/// Only metadata is injectable. Actual composition coverage is source-owned.
pub fn foundation_router_with_inventory(
    reader: impl MigrationInventoryReader + Send + Sync + 'static,
) -> Router {
    foundation_router_inner(reader, true, Arc::new(EnvHealthSource::default()))
}

/// Foundation router with a composition-supplied health probe source.
pub fn foundation_router_with_health(source: impl HealthSource) -> Router {
    foundation_router_inner(EmbeddedMigrationInventory, true, Arc::new(source))
}

/// Foundation router without the migration-inventory `/api/ready` probe, for
/// assemblies that mount native operator readiness at the public path instead
/// (registering both would panic on the duplicate method route when merged).
pub fn foundation_router_without_ready() -> Router {
    foundation_router_inner(
        EmbeddedMigrationInventory,
        false,
        Arc::new(EnvHealthSource::default()),
    )
}

/// [`foundation_router_without_ready`] with a composition-supplied health
/// probe source.
pub fn foundation_router_without_ready_with_health(source: impl HealthSource) -> Router {
    foundation_router_inner(EmbeddedMigrationInventory, false, Arc::new(source))
}

fn foundation_router_inner(
    reader: impl MigrationInventoryReader + Send + Sync + 'static,
    include_ready: bool,
    source: Arc<dyn HealthSource>,
) -> Router {
    let composition = compose_business_owners();
    let mut router = Router::new().route("/api/health", get(health));
    if include_ready {
        router = router.route("/api/ready", get(ready));
    }
    router
        .fallback(not_found)
        .with_state(FoundationState {
            inventory: Arc::new(reader),
            coverage: Arc::new(composition.coverage),
            health: source,
        })
        .merge(composition.router)
}

/// Public readiness parity with `platform/workplace/.../health/route.ts`:
/// the same probe order, defaults, catch reset, 45s freshness, billing gate,
/// `200 ok` / `503 degraded` mapping, and `no-store` cache header.
async fn health(State(state): State<FoundationState>) -> Response {
    let source = state.health.as_ref();
    let enabled = source.enabled();
    let app_upload_frozen = source.upload_frozen();
    let (scanner_raw, preview_raw) = source.app_probes().await;
    let scanner = wrap_scanner(scanner_raw, &source.expected_clamav_version());
    let preview = wrap_preview(preview_raw);
    let app_ready = scanner.enabled && scanner.ready && preview.ready;

    let mut migration = MigrationBody {
        ready: !enabled,
        pending_holdings: 0,
    };
    let mut billing = BillingBody::unready();
    let mut jobs = JobsBody::unready();

    // The retained try block (route.ts:18-28): billing first, then the
    // per-holding final-reconciliation count while enabled, then the jobs
    // heartbeat. Any failure resets only the migration facts.
    let mut failed = false;
    match source.billing_evidence().await {
        Ok(evidence) => {
            billing = BillingBody::from_evidence(evidence);
            if enabled {
                match source.pending_holdings().await {
                    Ok(pending) => {
                        migration = MigrationBody {
                            ready: pending == 0,
                            pending_holdings: pending,
                        };
                    }
                    Err(_) => failed = true,
                }
            }
            if !failed {
                match source.jobs_heartbeat().await {
                    Ok(Some(heartbeat)) => {
                        match assess_jobs(&heartbeat, app_upload_frozen, source.now_ms()) {
                            Ok(assessed) => jobs = assessed,
                            Err(()) => failed = true,
                        }
                    }
                    Ok(None) => {}
                    Err(_) => failed = true,
                }
            }
        }
        Err(_) => failed = true,
    }
    if failed {
        migration = MigrationBody {
            ready: false,
            pending_holdings: -1,
        };
    }

    let billing_ready = billing.scan_ready && (!enabled || billing.reconciliation_ready);
    let ready =
        app_ready && jobs.ready && migration.ready && billing_ready && !source.restore_barrier_pending();
    let code = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let schema = source.client_schema().await;
    let (api_min, api_max) = source.api_range();
    let writes_allowed =
        schema.ready && migration.ready && !failed && !source.restore_barrier_pending();
    (
        code,
        [(header::CACHE_CONTROL, "no-store")],
        Json(HealthBody {
            status: if ready { "ok" } else { "degraded" },
            client: ClientBody {
                api_min,
                api_max,
                schema_version: schema.schema_version,
                schema_min: schema.schema_min,
                schema_max: schema.schema_max,
                writes_allowed,
            },
            attachments: AttachmentsBody {
                enabled,
                upload_frozen: app_upload_frozen,
                scanner,
                preview,
                jobs,
                migration,
                billing,
            },
        }),
    )
        .into_response()
}

async fn ready(State(state): State<FoundationState>) -> impl IntoResponse {
    let inspection = inspect_migration(
        state.inventory.as_ref(),
        &EmbeddedOwnerRegistry,
        &state.coverage,
    );
    let (is_ready, pending, readiness) = match inspection {
        Ok((_, readiness)) => (
            readiness.ready,
            readiness.pending_owners.clone(),
            Some(readiness),
        ),
        Err(_) => (false, Vec::new(), None),
    };
    let is_ready = is_ready && !state.health.restore_barrier_pending();
    let status = if is_ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let body = if is_ready {
        json!({"data":{"status":"ready","readiness":readiness},"acceptance":false})
    } else {
        json!({"error":{"code":"RUST_MIGRATION_INCOMPLETE","message":"The Rust foundation is not a migrated business backend."},"pendingOwners":pending,"readiness":readiness,"acceptance":false})
    };
    (
        status,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(body),
    )
}

async fn not_found() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
        ],
        "Not Found",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    /// Fixed healthy baseline mirroring `attachment-ops-health.test.ts`
    /// `beforeEach`: gate closed, scanner/preview ready, fresh heartbeat,
    /// billing scan ready without a final reconciliation receipt.
    #[derive(Clone)]
    struct Fixed {
        enabled: bool,
        frozen: bool,
        scanner: ScannerRaw,
        preview: PreviewRaw,
        billing: Result<BillingEvidence, PersistenceError>,
        pending: Result<i64, PersistenceError>,
        heartbeat: Result<Option<JobsHeartbeat>, PersistenceError>,
        now: i64,
        schema: ClientSchema,
        api: (i64, i64),
    }

    fn healthy() -> Fixed {
        let now = 1_000_000;
        Fixed {
            enabled: false,
            frozen: false,
            scanner: ScannerRaw {
                enabled: true,
                ready: true,
                engine: Some("ClamAV 1.5.4/test".to_owned()),
                definition_updated_at: Some(1),
                error: None,
            },
            preview: PreviewRaw {
                ready: true,
                error: None,
            },
            billing: Ok(BillingEvidence {
                ready: false,
                scan_ready: true,
                reconciliation_ready: false,
                pending: 0,
                sealed_malware: 0,
                reconciled_at: None,
            }),
            pending: Ok(0),
            heartbeat: Ok(Some(JobsHeartbeat {
                heartbeat_at: now,
                details_json: r#"{"attachments":{"ready":true,"uploadFrozen":false}}"#.to_owned(),
            })),
            now,
            schema: ClientSchema {
                schema_version: 3,
                schema_min: 3,
                schema_max: 3,
                ready: true,
            },
            api: (1, 1),
        }
    }

    impl HealthSource for Fixed {
        fn enabled(&self) -> bool {
            self.enabled
        }
        fn upload_frozen(&self) -> bool {
            self.frozen
        }
        fn app_probes(
            &self,
        ) -> Pin<Box<dyn Future<Output = (ScannerRaw, PreviewRaw)> + Send + '_>> {
            let scanner = self.scanner.clone();
            let preview = self.preview.clone();
            Box::pin(async move { (scanner, preview) })
        }
        fn billing_evidence(
            &self,
        ) -> Pin<Box<dyn Future<Output = Result<BillingEvidence, PersistenceError>> + Send + '_>>
        {
            let billing = self.billing.clone();
            Box::pin(async move { billing })
        }
        fn pending_holdings(
            &self,
        ) -> Pin<Box<dyn Future<Output = Result<i64, PersistenceError>> + Send + '_>> {
            let pending = self.pending.clone();
            Box::pin(async move { pending })
        }
        fn jobs_heartbeat(
            &self,
        ) -> Pin<
            Box<dyn Future<Output = Result<Option<JobsHeartbeat>, PersistenceError>> + Send + '_>,
        > {
            let heartbeat = self.heartbeat.clone();
            Box::pin(async move { heartbeat })
        }
        fn now_ms(&self) -> i64 {
            self.now
        }
        fn client_schema(&self) -> Pin<Box<dyn Future<Output = ClientSchema> + Send + '_>> {
            let schema = self.schema;
            Box::pin(async move { schema })
        }
        fn api_range(&self) -> (i64, i64) {
            self.api
        }
    }

    async fn get(source: Fixed) -> (StatusCode, String, Value) {
        let response = foundation_router_with_health(source)
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        assert_eq!(response.headers()["cache-control"], "no-store");
        let bytes = to_bytes(response.into_body(), 65_536).await.unwrap();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        (status, text, value)
    }

    fn client_key_set() -> std::collections::BTreeSet<String> {
        ["apiMax", "apiMin", "schemaMax", "schemaMin", "schemaVersion", "writesAllowed"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn client_keys(body: &Value) -> std::collections::BTreeSet<String> {
        body["client"].as_object().unwrap().keys().cloned().collect()
    }

    fn object_keys(value: &Value) -> std::collections::BTreeSet<String> {
        value.as_object().unwrap().keys().cloned().collect()
    }

    #[tokio::test]
    async fn client_object_is_additive_and_identical_when_degraded() {
        let (status, _, body) = get(healthy()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            object_keys(&body),
            ["attachments", "client", "status"]
                .into_iter()
                .map(str::to_owned)
                .collect::<std::collections::BTreeSet<_>>()
        );
        assert_eq!(
            object_keys(&body["attachments"]),
            [
                "billing",
                "enabled",
                "jobs",
                "migration",
                "preview",
                "scanner",
                "uploadFrozen"
            ]
            .into_iter()
            .map(str::to_owned)
            .collect::<std::collections::BTreeSet<_>>()
        );
        assert_eq!(client_keys(&body), client_key_set());
        assert_eq!(
            body["client"],
            json!({"apiMin": 1, "apiMax": 1, "schemaVersion": 3, "schemaMin": 3, "schemaMax": 3, "writesAllowed": true})
        );
        let mut degraded = healthy();
        degraded.scanner.ready = false;
        degraded.scanner.engine = None;
        degraded.scanner.definition_updated_at = None;
        degraded.scanner.error = Some("CLAMD_UNAVAILABLE".to_owned());
        let (status, _, degraded_body) = get(degraded).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(degraded_body["status"], "degraded");
        assert_eq!(degraded_body["client"], body["client"]);
    }

    #[tokio::test]
    async fn writes_allowed_follows_schema_migration_and_probe_readiness() {
        let mut unready = healthy();
        unready.schema.ready = false;
        let (status, _, body) = get(unready).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["client"]["writesAllowed"], false);
        let mut pending = healthy();
        pending.enabled = true;
        pending.pending = Ok(1);
        let (status, _, body) = get(pending).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["client"]["writesAllowed"], false);
        let mut failed = healthy();
        failed.billing = Err(PersistenceError::new("TEST_BILLING_FAILED"));
        let (status, _, body) = get(failed).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["client"]["writesAllowed"], false);
    }

    #[tokio::test]
    async fn without_ready_router_carries_the_client_object() {
        let response = foundation_router_without_ready_with_health(healthy())
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65_536).await.unwrap()).unwrap();
        assert_eq!(client_keys(&body), client_key_set());
        assert_eq!(
            body["client"],
            json!({"apiMin": 1, "apiMax": 1, "schemaVersion": 3, "schemaMin": 3, "schemaMax": 3, "writesAllowed": true})
        );
    }

    #[tokio::test]
    async fn second_version_source_emits_api_two_client_object() {
        let mut source = healthy();
        source.api = (2, 2);
        source.schema = ClientSchema {
            schema_version: 2,
            schema_min: 2,
            schema_max: 2,
            ready: true,
        };
        let (status, _, body) = get(source.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["client"],
            json!({"apiMin": 2, "apiMax": 2, "schemaVersion": 2, "schemaMin": 2, "schemaMax": 2, "writesAllowed": true})
        );
        let mut degraded = source;
        degraded.scanner.ready = false;
        degraded.scanner.engine = None;
        degraded.scanner.definition_updated_at = None;
        degraded.scanner.error = Some("CLAMD_UNAVAILABLE".to_owned());
        let (status, _, degraded_body) = get(degraded).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(degraded_body["client"], body["client"]);
    }

    #[tokio::test]
    async fn scanner_failure_degrades_even_while_the_ui_gate_is_closed() {
        let mut source = healthy();
        source.scanner.ready = false;
        source.scanner.engine = None;
        source.scanner.definition_updated_at = None;
        source.scanner.error = Some("CLAMD_UNAVAILABLE".to_owned());
        let (status, text, body) = get(source).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["status"], "degraded");
        assert_eq!(body["attachments"]["enabled"], false);
        assert_eq!(body["attachments"]["scanner"]["ready"], false);
        assert_eq!(
            body["attachments"]["preview"],
            json!({"ready": true, "error": null})
        );
        assert!(!text.contains("/private/"));

        let mut mismatched = healthy();
        mismatched.scanner.engine = Some("ClamAV 1.5.3/test".to_owned());
        let (status, _, body) = get(mismatched).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body["attachments"]["scanner"]["error"],
            "CLAMAV_ENGINE_VERSION_MISMATCH"
        );
    }

    #[tokio::test]
    async fn closed_gate_requires_only_billing_scan_compatibility() {
        let (status, _, body) = get(healthy()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
        assert_eq!(body["attachments"]["billing"]["compatibilityReady"], true);
        assert_eq!(body["attachments"]["billing"]["reconciliationReady"], false);
        assert_eq!(
            body["attachments"]["migration"],
            json!({"ready": true, "pendingHoldings": 0})
        );

        let mut source = healthy();
        source.billing = Ok(BillingEvidence {
            ready: false,
            scan_ready: false,
            reconciliation_ready: false,
            pending: 1,
            sealed_malware: 0,
            reconciled_at: None,
        });
        assert_eq!(get(source).await.0, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn open_gate_requires_holding_and_billing_receipts() {
        let mut source = healthy();
        source.enabled = true;
        source.pending = Ok(1);
        assert_eq!(get(source.clone()).await.0, StatusCode::SERVICE_UNAVAILABLE);
        source.pending = Ok(0);
        source.billing = Ok(BillingEvidence {
            ready: true,
            scan_ready: true,
            reconciliation_ready: true,
            pending: 0,
            sealed_malware: 0,
            reconciled_at: Some(1),
        });
        let (status, _, body) = get(source).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["attachments"]["migration"],
            json!({"ready": true, "pendingHoldings": 0})
        );
        assert_eq!(body["attachments"]["billing"]["ready"], true);
    }

    #[tokio::test]
    async fn jobs_must_be_fresh_and_share_the_upload_freeze() {
        let mut source = healthy();
        source.heartbeat = Ok(Some(JobsHeartbeat {
            heartbeat_at: source.now - HEALTH_FRESH_MILLIS - 1,
            details_json: r#"{"attachments":{"ready":true,"uploadFrozen":false}}"#.to_owned(),
        }));
        assert_eq!(get(source.clone()).await.0, StatusCode::SERVICE_UNAVAILABLE);

        source.heartbeat = Ok(Some(JobsHeartbeat {
            heartbeat_at: source.now,
            details_json: r#"{"attachments":{"ready":true,"uploadFrozen":false}}"#.to_owned(),
        }));
        source.frozen = true;
        assert_eq!(get(source.clone()).await.0, StatusCode::SERVICE_UNAVAILABLE);

        source.heartbeat = Ok(Some(JobsHeartbeat {
            heartbeat_at: source.now,
            details_json: r#"{"attachments":{"ready":true,"uploadFrozen":true}}"#.to_owned(),
        }));
        let (status, _, body) = get(source).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["attachments"]["jobs"]["ready"], true);
        assert_eq!(body["attachments"]["jobs"]["attachmentReady"], true);
        assert_eq!(body["attachments"]["jobs"]["uploadFrozen"], true);
    }

    #[tokio::test]
    async fn probe_failure_resets_only_migration_facts() {
        let mut source = healthy();
        source.billing = Err(PersistenceError::new("TEST_BILLING_FAILED"));
        let (status, _, body) = get(source).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body["attachments"]["migration"],
            json!({"ready": false, "pendingHoldings": -1})
        );
        assert_eq!(body["attachments"]["billing"]["pending"], -1);
        assert_eq!(body["attachments"]["billing"]["sealedMalware"], -1);
        assert_eq!(body["attachments"]["jobs"]["heartbeatAt"], Value::Null);

        let mut source = healthy();
        source.heartbeat = Ok(Some(JobsHeartbeat {
            heartbeat_at: source.now,
            details_json: "not json".to_owned(),
        }));
        let (status, _, body) = get(source).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body["attachments"]["migration"],
            json!({"ready": false, "pendingHoldings": -1})
        );
        assert_eq!(body["attachments"]["billing"]["scanReady"], true);
        assert_eq!(body["attachments"]["jobs"]["heartbeatAt"], Value::Null);
    }

    #[tokio::test]
    async fn default_foundation_router_degrades_closed() {
        let response = foundation_router()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65_536).await.unwrap()).unwrap();
        assert_eq!(body["status"], "degraded");
        assert_eq!(
            body["attachments"]["migration"],
            json!({"ready": false, "pendingHoldings": -1})
        );
        assert_eq!(client_keys(&body), client_key_set());
        assert_eq!(body["client"]["apiMin"], 1);
        assert_eq!(body["client"]["apiMax"], 1);
        assert_eq!(body["client"]["writesAllowed"], false);
        assert!(body["client"]["schemaVersion"].as_i64().is_some_and(|v| v >= 0));
        assert!(body["client"]["schemaMin"].as_i64().is_some_and(|v| v >= 0));
        assert!(body["client"]["schemaMax"].as_i64().is_some_and(|v| v >= 0));
        assert!(
            body["client"]["schemaMin"].as_i64().unwrap()
                <= body["client"]["schemaMax"].as_i64().unwrap()
        );
    }

    #[tokio::test]
    async fn null_jobs_details_land_in_the_route_catch() {
        // `JSON.parse("null").attachments` throws in the retained route:
        // jobs keeps its default facts and only migration resets.
        let mut source = healthy();
        source.heartbeat = Ok(Some(JobsHeartbeat {
            heartbeat_at: source.now,
            details_json: "null".to_owned(),
        }));
        let (status, _, body) = get(source).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body["attachments"]["migration"],
            json!({"ready": false, "pendingHoldings": -1})
        );
        assert_eq!(body["attachments"]["billing"]["scanReady"], true);
        assert_eq!(body["attachments"]["jobs"]["heartbeatAt"], Value::Null);
    }

    #[test]
    fn js_number_bounds_match_the_retained_scanner() {
        assert_eq!(js_safe_integer("100"), Some(100));
        assert_eq!(js_safe_integer(" 100 "), Some(100));
        assert_eq!(js_safe_integer("1e3"), Some(1_000));
        assert_eq!(js_safe_integer("-5"), Some(-5));
        assert_eq!(js_safe_integer("100.5"), None);
        assert_eq!(js_safe_integer("abc"), None);
        assert_eq!(js_safe_integer(""), None);
        assert_eq!(js_safe_integer("9007199254740992"), None);
        assert_eq!(js_safe_integer("0x3e8"), Some(1_000));
        assert_eq!(js_safe_integer("0X3E8"), Some(1_000));
        assert_eq!(js_safe_integer("0o1750"), Some(1_000));
        assert_eq!(js_safe_integer("0b1111101000"), Some(1_000));
        assert_eq!(js_safe_integer("0x"), None);
        assert_eq!(js_safe_integer("0xg"), None);
        assert_eq!(js_safe_integer("0x-10"), None);
        assert_eq!(js_safe_integer("-0x10"), None);
        assert_eq!(js_safe_integer("+100"), Some(100));
    }

    #[test]
    fn owner_sql_mirrors_stay_pinned_to_the_owning_statements() {
        let billing = include_str!(
            "../../../../../modules/billing/server/src/adapters/billing_owner_write.rs"
        );
        assert!(
            billing.contains(&format!(
                "BILLING_RD_EVIDENCE_READINESS_COUNTS => r####\"{BILLING_EVIDENCE_COUNTS_SQL}\"####"
            )),
            "billing counts mirror drifted from the owner statement"
        );
        assert!(
            billing.contains(&format!(
                "BILLING_RD_EVIDENCE_LATEST_FINAL_RECONCILIATION => r####\"{BILLING_EVIDENCE_LATEST_SQL}\"####"
            )),
            "billing latest mirror drifted from the owner statement"
        );
        let files = include_str!("../../../../../modules/files/server/src/domain/files_wave1b.rs");
        assert!(
            files.contains(&format!(
                "SQL_RD_FILES_APP_RECONCILIATION_READY: &str = \"{ATTACHMENT_RECONCILIATION_READY_SQL}\""
            )),
            "attachment reconciliation mirror drifted from the owner statement"
        );
        assert_eq!(
            JOBS_HEARTBEAT,
            "SELECT heartbeat_at,details_json FROM runtime_health WHERE service='jobs'"
        );
    }

    /// Byte-shape pins: key order and null rendering must match
    /// `JSON.stringify` of the retained route's object literal exactly
    /// (route.ts:32), not just field-by-field `Value` equality.
    #[tokio::test]
    async fn healthy_payload_bytes_match_the_ts_route() {
        let (status, text, _) = get(healthy()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            text,
            r#"{"status":"ok","client":{"apiMin":1,"apiMax":1,"schemaVersion":3,"schemaMin":3,"schemaMax":3,"writesAllowed":true},"attachments":{"enabled":false,"uploadFrozen":false,"scanner":{"enabled":true,"ready":true,"engine":"ClamAV 1.5.4/test","definitionUpdatedAt":1,"error":null},"preview":{"ready":true,"error":null},"jobs":{"ready":true,"heartbeatAt":1000000,"attachmentReady":true,"uploadFrozen":false},"migration":{"ready":true,"pendingHoldings":0},"billing":{"ready":false,"scanReady":true,"reconciliationReady":false,"pending":0,"sealedMalware":0,"reconciledAt":null,"compatibilityReady":true}}}"#
        );
    }

    #[tokio::test]
    async fn degraded_payload_bytes_match_the_ts_route() {
        let mut source = healthy();
        source.scanner.ready = false;
        source.scanner.engine = None;
        source.scanner.definition_updated_at = None;
        source.scanner.error = Some("CLAMD_UNAVAILABLE".to_owned());
        let (status, text, _) = get(source).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            text,
            r#"{"status":"degraded","client":{"apiMin":1,"apiMax":1,"schemaVersion":3,"schemaMin":3,"schemaMax":3,"writesAllowed":true},"attachments":{"enabled":false,"uploadFrozen":false,"scanner":{"enabled":true,"ready":false,"engine":null,"definitionUpdatedAt":null,"error":"CLAMD_UNAVAILABLE"},"preview":{"ready":true,"error":null},"jobs":{"ready":true,"heartbeatAt":1000000,"attachmentReady":true,"uploadFrozen":false},"migration":{"ready":true,"pendingHoldings":0},"billing":{"ready":false,"scanReady":true,"reconciliationReady":false,"pending":0,"sealedMalware":0,"reconciledAt":null,"compatibilityReady":true}}}"#
        );
    }

    #[tokio::test]
    async fn catch_reset_payload_bytes_match_the_ts_route() {
        // billingEvidenceReadiness throws: the route catch resets migration
        // only; billing and jobs keep their default facts (route.ts:16-28).
        let mut source = healthy();
        source.billing = Err(PersistenceError::new("TEST_BILLING_FAILED"));
        let (status, text, _) = get(source).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            text,
            r#"{"status":"degraded","client":{"apiMin":1,"apiMax":1,"schemaVersion":3,"schemaMin":3,"schemaMax":3,"writesAllowed":false},"attachments":{"enabled":false,"uploadFrozen":false,"scanner":{"enabled":true,"ready":true,"engine":"ClamAV 1.5.4/test","definitionUpdatedAt":1,"error":null},"preview":{"ready":true,"error":null},"jobs":{"ready":false,"heartbeatAt":null,"attachmentReady":false,"uploadFrozen":null},"migration":{"ready":false,"pendingHoldings":-1},"billing":{"ready":false,"scanReady":false,"reconciliationReady":false,"pending":-1,"sealedMalware":-1,"reconciledAt":null,"compatibilityReady":false}}}"#
        );
    }

    #[tokio::test]
    async fn jobs_freshness_boundary_is_inclusive() {
        // route.ts:26 uses `<= 45_000`: exactly `HEALTH_FRESH_MILLIS` old is
        // fresh; one millisecond more is stale (covered above).
        let mut source = healthy();
        source.heartbeat = Ok(Some(JobsHeartbeat {
            heartbeat_at: source.now - HEALTH_FRESH_MILLIS,
            details_json: r#"{"attachments":{"ready":true,"uploadFrozen":false}}"#.to_owned(),
        }));
        let (status, _, body) = get(source).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["attachments"]["jobs"]["ready"], true);
    }

    #[test]
    fn preview_wrapper_keeps_only_the_ts_error_vocabulary() {
        // readiness.ts:30 keeps ERPX_HEIF_*, ERPX_PDFTOPPM_* and
        // ERPX_FILES_PREVIEW_* verbatim; anything else (including Node fs
        // access messages, which embed local paths) collapses.
        let kept = |error: &str| {
            wrap_preview(PreviewRaw {
                ready: false,
                error: Some(error.to_owned()),
            })
            .error
        };
        assert_eq!(
            kept("ERPX_FILES_PREVIEW_BIN_ABSOLUTE_REQUIRED").as_deref(),
            Some("ERPX_FILES_PREVIEW_BIN_ABSOLUTE_REQUIRED")
        );
        assert_eq!(
            kept("ERPX_HEIF_CONVERT_ABSOLUTE_REQUIRED").as_deref(),
            Some("ERPX_HEIF_CONVERT_ABSOLUTE_REQUIRED")
        );
        assert_eq!(
            kept("ERPX_PDFTOPPM_BIN_ABSOLUTE_REQUIRED").as_deref(),
            Some("ERPX_PDFTOPPM_BIN_ABSOLUTE_REQUIRED")
        );
        assert_eq!(
            kept("EACCES: permission denied, access '/private/heif-convert'").as_deref(),
            Some("ATTACHMENT_PREVIEW_TOOLS_UNAVAILABLE")
        );
        assert_eq!(
            wrap_preview(PreviewRaw {
                ready: true,
                error: None,
            })
            .error,
            None
        );
    }

    #[test]
    fn preview_probe_requires_the_files_preview_binary() {
        // preview.ts:50-77 resolves heif, pdftoppm, then
        // ERPX_FILES_PREVIEW_BIN (no default) before any executable check;
        // the first failure wins.
        let exe = std::env::current_exe().unwrap();
        let exe = exe.to_string_lossy().into_owned();
        assert_eq!(
            preview_from(exe.clone(), exe.clone(), Some(exe.clone())),
            PreviewRaw {
                ready: true,
                error: None,
            }
        );
        assert_eq!(
            preview_from(exe.clone(), exe.clone(), None),
            PreviewRaw {
                ready: false,
                error: Some("ERPX_FILES_PREVIEW_BIN_ABSOLUTE_REQUIRED".to_owned()),
            }
        );
        assert_eq!(
            preview_from(exe.clone(), exe.clone(), Some(String::new()))
                .error
                .as_deref(),
            Some("ERPX_FILES_PREVIEW_BIN_ABSOLUTE_REQUIRED")
        );
        assert_eq!(
            preview_from(exe.clone(), "relative/pdftoppm".to_owned(), None)
                .error
                .as_deref(),
            Some("ERPX_PDFTOPPM_BIN_ABSOLUTE_REQUIRED")
        );
        assert_eq!(
            preview_from(
                "relative/heif-convert".to_owned(),
                "relative/pdftoppm".to_owned(),
                None,
            )
            .error
            .as_deref(),
            Some("ERPX_HEIF_CONVERT_ABSOLUTE_REQUIRED")
        );
        assert_eq!(
            preview_from(
                exe.clone(),
                exe.clone(),
                Some("/definitely/not/here".to_owned()),
            )
            .error
            .as_deref(),
            Some("ATTACHMENT_PREVIEW_UNAVAILABLE")
        );
    }

    fn track_probe(
        files: usize,
        applied: Option<usize>,
        ready: bool,
        databases: &[&str],
    ) -> TrackProbe {
        TrackProbe {
            files,
            applied,
            ready,
            databases: databases.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    fn inventory_count(track: &str) -> usize {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../migrations/postgres")
            .join(track);
        let count = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "sql"))
            .count();
        assert!(count > 0, "empty migration inventory for {track}");
        count
    }

    fn inventory_counts() -> (usize, usize, usize, usize, i64) {
        let control = inventory_count("control");
        let control_read = inventory_count("control-read");
        let holding_write = inventory_count("holding-write");
        let holding_read = inventory_count("holding-read");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../migrations/postgres/holding-write");
        assert!(
            std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .any(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("1114_")),
            "missing 1114 holding-write migration"
        );
        let total = (control + control_read + holding_write + holding_read) as i64;
        (control, control_read, holding_write, holding_read, total)
    }

    #[test]
    fn schema_aggregation_distinct_fully_applied_is_ready_at_total() {
        let (control, control_read, holding_write, holding_read, total) = inventory_counts();
        let probes = [
            track_probe(control, Some(control), true, &["control"]),
            track_probe(control_read, Some(control_read), true, &["control_read"]),
            track_probe(holding_write, Some(holding_write), true, &["holding"]),
            track_probe(holding_read, Some(holding_read), true, &["holding_read"]),
        ];
        assert_eq!(
            aggregate_schema(&probes),
            ClientSchema {
                schema_version: total,
                schema_min: total,
                schema_max: total,
                ready: true,
            }
        );
    }

    #[test]
    fn schema_aggregation_aliased_databases_are_capped_and_not_ready() {
        let (control, control_read, holding_write, holding_read, total) = inventory_counts();
        let writes_only = (control + holding_write) as i64;
        let inflated = [
            track_probe(control, Some(control), true, &["control"]),
            track_probe(control_read, Some(control), true, &["control"]),
            track_probe(holding_write, Some(holding_write), true, &["holding"]),
            track_probe(holding_read, Some(holding_write), true, &["holding"]),
        ];
        let schema = aggregate_schema(&inflated);
        assert_eq!(schema.schema_version, total);
        assert_eq!((schema.schema_min, schema.schema_max), (total, total));
        assert!(!schema.ready);
        let unmigrated = [
            track_probe(control, Some(control), true, &["control"]),
            track_probe(control_read, Some(0), false, &["control"]),
            track_probe(holding_write, Some(holding_write), true, &["holding"]),
            track_probe(holding_read, Some(0), false, &["holding"]),
        ];
        let schema = aggregate_schema(&unmigrated);
        assert_eq!(schema.schema_version, writes_only);
        assert!(!schema.ready);
        assert!(schema.schema_version <= schema.schema_max);
    }

    #[test]
    fn schema_aggregation_distinct_unmigrated_reads_and_strays() {
        let (control, control_read, holding_write, holding_read, total) = inventory_counts();
        let writes_only = (control + holding_write) as i64;
        let probes = [
            track_probe(control, Some(control), true, &["control"]),
            track_probe(control_read, Some(0), false, &["control_read"]),
            track_probe(holding_write, Some(holding_write), true, &["holding"]),
            track_probe(holding_read, Some(0), false, &["holding_read"]),
        ];
        let schema = aggregate_schema(&probes);
        assert_eq!(schema.schema_version, writes_only);
        assert_eq!((schema.schema_min, schema.schema_max), (total, total));
        assert!(!schema.ready);
        let stray = [track_probe(2, Some(999), true, &["only"])];
        assert_eq!(aggregate_schema(&stray).schema_version, 2);
        let missing = [
            track_probe(control, Some(control), true, &["control"]),
            track_probe(0, None, false, &["missing"]),
        ];
        let schema = aggregate_schema(&missing);
        assert_eq!(
            (schema.schema_version, schema.schema_min, schema.schema_max),
            (control as i64, control as i64, control as i64)
        );
        assert!(!schema.ready);
        assert_eq!(aggregate_schema(&[]), ClientSchema::unready());
    }

    #[test]
    fn min_pool_applied_uses_the_least_applied_pool() {
        assert_eq!(min_pool_applied(&[Some(426), Some(400)]), 400);
        assert_eq!(min_pool_applied(&[Some(426), None]), 0);
        assert_eq!(min_pool_applied(&[Some(7)]), 7);
        assert_eq!(min_pool_applied(&[]), 0);
    }
}

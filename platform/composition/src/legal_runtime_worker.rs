//! Durable native Legal processing worker for explicitly configured runtime
//! holdings.
//!
//! One reviewed private file names the Control/Holding databases, files roots,
//! Company scope and native document/PDF providers. The worker reloads that
//! file per tick, verifies the current schema and Holding bindings, probes the
//! providers and runs at most one claimed OCR/PDF job per Holding. It never
//! reads HTTP, a personal session or a TypeScript worker, and it has no
//! environment-variable fallback for any target.
use crate::legal_owner_policy::LegalOwnerConfiguration;
use crate::legal_worker_bootstrap::run_once;
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_identity_access_server::public::{
    AccountPolicy, HoldingOrigin,
    account_holding_bindings::{
        ConfiguredAccountHolding, ConfiguredHoldingRegistry, lock_holding_binding_sources,
    },
    effective_authority::PgQueuedWorkAuthorizer,
};
use erpx_legal_server::public::{
    BoundedDocumentExtractor, DocumentProcessLimits, DocumentToolConfiguration,
    record_policy::LegalCommercialMode,
};
#[cfg(feature = "legal-pdf-worker")]
use erpx_legal_server::public::{BoundedPdfVerifier, PdfProcessLimits};
use erpx_platform_administration_server::public::legal_release::current_legal_release_catalogue;
use erpx_pms_server::public::scheduled_legal::ScheduledReleaseMode;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PgRequestLease, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId, TimestampMillis};
use serde::Deserialize;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const DEFAULT_INTERVAL_MS: i64 = 5_000;
pub const MIN_INTERVAL_MS: i64 = 1_000;
pub const MAX_INTERVAL_MS: i64 = 300_000;
pub const MAX_BACKOFF_MS: i64 = 300_000;
const MAX_BACKOFF_SHIFT: u32 = 4;
const PENDING_WORK_SQL: &str = "SELECT EXISTS(SELECT 1 FROM legal_processing_jobs WHERE company_id=$1 AND ((attempts<3 AND state='queued') OR (state='running' AND lease_until<$2)))";
const SCHEMA_PRESENT_SQL: &str = "SELECT to_regclass('public.legal_processing_jobs') IS NOT NULL \
     AND to_regclass('public.legal_documents') IS NOT NULL \
     AND to_regclass('public.legal_document_inspections') IS NOT NULL \
     AND to_regclass('public.legal_access_events') IS NOT NULL \
     AND to_regclass('public.legal_items') IS NOT NULL \
     AND to_regclass('public.legal_settings') IS NOT NULL \
     AND to_regclass('public.company_package_grants') IS NOT NULL \
     AND to_regclass('public.attachments') IS NOT NULL \
     AND to_regclass('public.attachment_sets') IS NOT NULL \
     AND to_regclass('public.attachment_links') IS NOT NULL";

/// Durable worker cadence. A restart runs immediately, successful ticks keep
/// the configured interval, and transient failures back off exponentially up to
/// the same five-minute ceiling instead of stopping the worker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalWorkerSchedule {
    interval_ms: i64,
    next_due_at: i64,
    consecutive_failures: u32,
}

impl LegalWorkerSchedule {
    pub fn start(now: i64, interval_ms: i64) -> Result<Self, &'static str> {
        if !(MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&interval_ms) {
            return Err("LEGAL_WORKER_INTERVAL_INVALID");
        }
        Ok(Self {
            interval_ms,
            next_due_at: now,
            consecutive_failures: 0,
        })
    }
    pub fn interval_ms(&self) -> i64 {
        self.interval_ms
    }
    pub fn next_due_at(&self) -> i64 {
        self.next_due_at
    }
    pub fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }
    pub fn due(&self, now: i64) -> bool {
        now >= self.next_due_at
    }
    pub fn next_delay_ms(&self, now: i64) -> i64 {
        self.next_due_at.saturating_sub(now).max(0)
    }
    pub fn succeeded(&mut self, now: i64) {
        self.consecutive_failures = 0;
        self.next_due_at = now.saturating_add(self.interval_ms);
    }
    pub fn failed(&mut self, now: i64) {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        let shift = (self.consecutive_failures - 1).min(MAX_BACKOFF_SHIFT);
        let delay = self
            .interval_ms
            .saturating_mul(1_i64 << shift)
            .min(MAX_BACKOFF_MS);
        self.next_due_at = now.saturating_add(delay);
    }
    pub fn restart(&mut self, now: i64) {
        self.consecutive_failures = 0;
        self.next_due_at = now;
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RuntimeConfigurationDocument {
    version: u8,
    mode: String,
    environment: String,
    account_host: String,
    commercial_mode: String,
    control_database_url: String,
    temporary_root: PathBuf,
    document_binary: PathBuf,
    pdf_binary: Option<PathBuf>,
    tools: DocumentToolConfiguration,
    holdings: Vec<RuntimeHoldingDocument>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RuntimeHoldingDocument {
    holding_id: String,
    slug: String,
    host: String,
    company_id: String,
    database_url: String,
    files_root: PathBuf,
    write_binding: String,
    read_binding: String,
    files_binding: String,
}

#[derive(Clone)]
struct RuntimeHolding {
    registration: ConfiguredAccountHolding,
    host: String,
    company_id: CompanyId,
    database: DatabaseConfig,
    files_root: PathBuf,
}

/// No Deserialize or public fields: only the bounded parser below can produce a
/// runtime configuration. Debug never prints database credentials.
pub struct RuntimeLegalWorkerConfiguration {
    environment: String,
    control: DatabaseConfig,
    holdings: Arc<ConfiguredHoldingRegistry>,
    entries: Vec<RuntimeHolding>,
    temporary_root: PathBuf,
    document_binary: PathBuf,
    #[cfg(feature = "legal-pdf-worker")]
    pdf_binary: Option<PathBuf>,
    tools: DocumentToolConfiguration,
}

impl RuntimeLegalWorkerConfiguration {
    pub fn parse(json: &str) -> Result<Self, &'static str> {
        if json.len() > 32 * 1024 {
            return Err("LEGAL_RUNTIME_CONFIGURATION_INVALID");
        }
        let doc: RuntimeConfigurationDocument =
            serde_json::from_str(json).map_err(|_| "LEGAL_RUNTIME_CONFIGURATION_INVALID")?;
        if doc.version != 1
            || doc.mode != "runtime"
            || !["development", "production"].contains(&doc.environment.as_str())
            || doc.commercial_mode != "enforced"
            || doc.account_host.is_empty()
            || doc.account_host.len() > 253
            || doc
                .account_host
                .bytes()
                .any(|b| !b.is_ascii_alphanumeric() && !matches!(b, b'.' | b'-' | b':'))
            || doc.holdings.is_empty()
            || doc.holdings.len() > 8
        {
            return Err("LEGAL_RUNTIME_CONFIGURATION_INVALID");
        }
        for path in [
            &doc.temporary_root,
            &doc.document_binary,
            &doc.tools.pdftotext,
            &doc.tools.pdfinfo,
            &doc.tools.pdftoppm,
            &doc.tools.tesseract,
            &doc.tools.tessdata,
        ] {
            if !path.is_absolute() {
                return Err("LEGAL_RUNTIME_CONFIGURATION_INVALID");
            }
        }
        if doc
            .pdf_binary
            .as_ref()
            .is_some_and(|path| !path.is_absolute())
            || doc.pdf_binary.is_some() && !cfg!(feature = "legal-pdf-worker")
        {
            return Err("LEGAL_PDF_PROVIDER_NOT_CONFIGURED");
        }
        doc.tools
            .validate()
            .map_err(|_| "LEGAL_RUNTIME_TOOL_CONFIGURATION_INVALID")?;
        if !doc.document_binary.is_file() {
            return Err("LEGAL_DOCUMENT_PROVIDER_NOT_CONFIGURED");
        }
        #[cfg(feature = "legal-pdf-worker")]
        if doc.pdf_binary.as_ref().is_some_and(|path| !path.is_file()) {
            return Err("LEGAL_PDF_PROVIDER_NOT_CONFIGURED");
        }
        let control = runtime_database(&doc.control_database_url)?;
        let mut ids = std::collections::BTreeSet::new();
        let mut slugs = std::collections::BTreeSet::new();
        let mut hosts = std::collections::BTreeSet::new();
        let mut databases = std::collections::BTreeSet::new();
        let mut entries = Vec::with_capacity(doc.holdings.len());
        for holding in doc.holdings {
            let holding_id =
                HoldingId::new(&holding.holding_id).map_err(|_| "LEGAL_RUNTIME_HOLDING_INVALID")?;
            let company_id =
                CompanyId::new(&holding.company_id).map_err(|_| "LEGAL_RUNTIME_HOLDING_INVALID")?;
            if !ids.insert(holding.holding_id.clone())
                || !slugs.insert(holding.slug.clone())
                || !hosts.insert(holding.host.clone())
                || !databases.insert(holding.database_url.clone())
                || holding.slug.is_empty()
                || holding.slug.len() > 128
                || !holding.slug.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
                })
                || holding.host.is_empty()
                || holding.host.len() > 253
                || holding
                    .host
                    .bytes()
                    .any(|b| !b.is_ascii_alphanumeric() && !matches!(b, b'.' | b'-' | b':'))
                || [
                    &holding.write_binding,
                    &holding.read_binding,
                    &holding.files_binding,
                ]
                .iter()
                .any(|value| {
                    value.is_empty()
                        || value.len() > 128
                        || !value
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                })
                || !holding.files_root.is_absolute()
                || !holding.files_root.is_dir()
            {
                return Err("LEGAL_RUNTIME_HOLDING_INVALID");
            }
            entries.push(RuntimeHolding {
                registration: ConfiguredAccountHolding {
                    holding_id,
                    slug: holding.slug,
                    write_binding: holding.write_binding,
                    read_binding: holding.read_binding,
                    files_binding: holding.files_binding,
                },
                host: holding.host,
                company_id,
                database: runtime_database(&holding.database_url)?,
                files_root: holding.files_root,
            });
        }
        let policy = AccountPolicy {
            account_origin: format!("https://{}", doc.account_host),
            account_host: doc.account_host,
            environment: doc.environment.clone(),
            require_email_verification: true,
            holdings: entries
                .iter()
                .map(|holding| HoldingOrigin {
                    origin: format!("https://{}", holding.host),
                    host: holding.host.clone(),
                    audience: format!(
                        "holding:{}:{}:{}",
                        doc.environment,
                        holding.registration.holding_id.as_str(),
                        holding.host
                    ),
                })
                .collect(),
            products: vec![],
        };
        let holdings = Arc::new(
            ConfiguredHoldingRegistry::new(
                &policy,
                entries
                    .iter()
                    .map(|holding| holding.registration.clone())
                    .collect(),
            )
            .map_err(|_| "LEGAL_RUNTIME_HOLDING_INVALID")?,
        );
        Ok(Self {
            environment: doc.environment,
            control,
            holdings,
            entries,
            temporary_root: doc.temporary_root,
            document_binary: doc.document_binary,
            #[cfg(feature = "legal-pdf-worker")]
            pdf_binary: doc.pdf_binary,
            tools: doc.tools,
        })
    }

    pub fn load(path: &Path) -> Result<Self, &'static str> {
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
        Self::parse(&json)
    }
}

fn runtime_database(url: &str) -> Result<DatabaseConfig, &'static str> {
    let endpoint = url::Url::parse(url).map_err(|_| "LEGAL_RUNTIME_DATABASE_INVALID")?;
    if endpoint.scheme() != "postgresql"
        || endpoint.host_str() != Some("127.0.0.1")
        || endpoint.port() != Some(5432)
        || endpoint.password().is_none_or(str::is_empty)
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return Err("LEGAL_RUNTIME_DATABASE_INVALID");
    }
    DatabaseConfig::from_url(url).map_err(|_| "LEGAL_RUNTIME_DATABASE_INVALID")
}

struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> TimestampMillis {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        TimestampMillis::new(i64::try_from(millis).unwrap_or(i64::MAX))
    }
}

fn owner_configuration(
    holding: &RuntimeHolding,
    environment: &str,
) -> Result<LegalOwnerConfiguration, &'static str> {
    Ok(LegalOwnerConfiguration {
        holding_id: holding.registration.holding_id.clone(),
        company_id: holding.company_id.clone(),
        release_mode: if environment == "production" {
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
    })
}

fn holding_selected(holding_id: &str, only: Option<&str>) -> bool {
    only.is_none_or(|id| id == holding_id)
}

fn scope_known<'a>(ids: impl IntoIterator<Item = &'a str>, only: Option<&str>) -> bool {
    only.is_none_or(|id| ids.into_iter().any(|configured| configured == id))
}

fn note_failure(slot: &mut Option<&'static str>, code: &'static str) {
    if slot.is_none() {
        *slot = Some(code);
    }
}

/// The installed jobs/app roles intentionally cannot read `erpx_migrations`.
/// Runtime schema verification therefore checks the exact Legal/Files relations
/// the worker will touch; the installer retains the migration-set gate.
async fn verify_holding_schema(pool: &DatabasePool) -> Result<(), &'static str> {
    let present: bool = sqlx::query_scalar(SCHEMA_PRESENT_SQL)
        .fetch_one(pool.raw())
        .await
        .map_err(|_| "LEGAL_RUNTIME_SCHEMA_UNAVAILABLE")?;
    if present {
        Ok(())
    } else {
        Err("LEGAL_RUNTIME_SCHEMA_UNAVAILABLE")
    }
}

async fn verify_bindings(
    control: &DatabasePool,
    config: &RuntimeLegalWorkerConfiguration,
    only: Option<&str>,
) -> Result<(), &'static str> {
    let registry = config.holdings.clone();
    match only {
        None => PgRequestLease::new(control.clone())
            .run(move |connection| {
                Box::pin(async move {
                    lock_holding_binding_sources(connection).await?;
                    registry.verify_startup(connection).await
                })
            })
            .await
            .map_err(|_| "LEGAL_RUNTIME_HOLDING_BINDINGS_UNAVAILABLE"),
        Some(id) => {
            let holding_id = config
                .entries
                .iter()
                .find(|holding| holding.registration.holding_id.as_str() == id)
                .map(|holding| holding.registration.holding_id.clone())
                .ok_or("LEGAL_RUNTIME_HOLDING_NOT_CONFIGURED")?;
            let audience = registry
                .audience_for_holding(&holding_id)
                .map_err(|_| "LEGAL_RUNTIME_HOLDING_BINDINGS_UNAVAILABLE")?;
            PgRequestLease::new(control.clone())
                .run(move |connection| {
                    Box::pin(async move {
                        lock_holding_binding_sources(connection).await?;
                        registry.read_current(connection, &audience).await?;
                        Ok(())
                    })
                })
                .await
                .map_err(|_| "LEGAL_RUNTIME_HOLDING_BINDINGS_UNAVAILABLE")
        }
    }
}

fn failed_outcome(holding: &RuntimeHolding, code: &'static str) -> serde_json::Value {
    serde_json::json!({
        "holdingId": holding.registration.holding_id.as_str(),
        "companyId": holding.company_id.as_str(),
        "outcome": {"acceptance": false, "claimed": false, "error": code},
    })
}

fn cycle_report(results: Vec<serde_json::Value>) -> serde_json::Value {
    serde_json::json!({
        "acceptance": false,
        "mode": "runtime",
        "holdings": results,
    })
}

async fn run_cycle(
    config: &RuntimeLegalWorkerConfiguration,
    only: Option<&str>,
) -> Result<serde_json::Value, &'static str> {
    if !scope_known(
        config
            .entries
            .iter()
            .map(|holding| holding.registration.holding_id.as_str()),
        only,
    ) {
        return Err("LEGAL_RUNTIME_HOLDING_NOT_CONFIGURED");
    }
    let limits = PoolLimits {
        max_connections: 2,
        acquire_timeout: Duration::from_secs(5),
    };
    let control = connect_pool(&config.control, limits)
        .await
        .map_err(|_| "LEGAL_RUNTIME_DATABASE_UNAVAILABLE")?;
    let startup = verify_bindings(&control, config, only).await;
    if let Err(error) = startup {
        control.close().await;
        return Err(error);
    }
    let extractor = match BoundedDocumentExtractor::new(
        &config.document_binary,
        &config.temporary_root,
        config.tools.clone(),
        DocumentProcessLimits::default(),
    ) {
        Ok(extractor) => extractor,
        Err(_) => {
            control.close().await;
            return Err("LEGAL_DOCUMENT_PROVIDER_UNAVAILABLE");
        }
    };
    #[cfg(feature = "legal-pdf-worker")]
    let verifier = match config.pdf_binary.as_deref() {
        None => None,
        Some(binary) => match BoundedPdfVerifier::new(
            binary,
            &config.temporary_root,
            PdfProcessLimits::default(),
        ) {
            Ok(verifier) => Some(verifier),
            Err(_) => {
                extractor.shutdown_and_drain().await;
                control.close().await;
                return Err("LEGAL_PDF_PROVIDER_UNAVAILABLE");
            }
        },
    };
    let mut results = Vec::new();
    let mut failure: Option<&'static str> = None;
    for holding in &config.entries {
        if !holding_selected(holding.registration.holding_id.as_str(), only) {
            continue;
        }
        let pool = match connect_pool(&holding.database, limits).await {
            Ok(pool) => pool,
            Err(_) => {
                note_failure(&mut failure, "LEGAL_RUNTIME_DATABASE_UNAVAILABLE");
                results.push(failed_outcome(holding, "LEGAL_RUNTIME_DATABASE_UNAVAILABLE"));
                continue;
            }
        };
        if let Err(code) = verify_holding_schema(&pool).await {
            pool.close().await;
            note_failure(&mut failure, code);
            results.push(failed_outcome(holding, code));
            continue;
        }
        let now = SystemClock.now().get();
        let pending: bool = match sqlx::query_scalar(PENDING_WORK_SQL)
        .bind(holding.company_id.as_str())
        .bind(now)
        .fetch_one(pool.raw())
        .await
        {
            Ok(pending) => pending,
            Err(_) => {
                pool.close().await;
                note_failure(&mut failure, "LEGAL_RUNTIME_QUEUE_UNAVAILABLE");
                results.push(failed_outcome(holding, "LEGAL_RUNTIME_QUEUE_UNAVAILABLE"));
                continue;
            }
        };
        if !pending {
            pool.close().await;
            results.push(serde_json::json!({
                "holdingId": holding.registration.holding_id.as_str(),
                "companyId": holding.company_id.as_str(),
                "outcome": {"acceptance": false, "claimed": false, "skipped": "no-current-work"},
            }));
            continue;
        }
        let owner = match owner_configuration(holding, &config.environment) {
            Ok(owner) => owner,
            Err(code) => {
                pool.close().await;
                note_failure(&mut failure, code);
                results.push(failed_outcome(holding, code));
                continue;
            }
        };
        let outcome = run_once(
            &control,
            config.holdings.clone(),
            &pool,
            owner,
            &holding.files_root,
            &extractor,
            #[cfg(feature = "legal-pdf-worker")]
            verifier.as_ref(),
        )
        .await;
        pool.close().await;
        results.push(match outcome {
            Ok(report) => serde_json::json!({
                "holdingId": holding.registration.holding_id.as_str(),
                "companyId": holding.company_id.as_str(),
                "outcome": report,
            }),
            Err(code) => {
                note_failure(&mut failure, code);
                failed_outcome(holding, code)
            }
        });
    }
    #[cfg(feature = "legal-pdf-worker")]
    if let Some(verifier) = verifier {
        verifier.shutdown_and_drain().await;
    }
    extractor.shutdown_and_drain().await;
    control.close().await;
    match failure {
        Some(code) => {
            eprintln!("native Legal worker tick holdings: {}", cycle_report(results));
            Err(code)
        }
        None => Ok(cycle_report(results)),
    }
}

/// One bounded native cycle over every configured Holding (or one exact
/// Holding). Each invocation re-reads the private configuration and re-probes
/// the providers, so a replaced binary or revoked trust cannot be reused.
pub async fn run_once_file(
    path: &Path,
    only: Option<&str>,
) -> Result<serde_json::Value, &'static str> {
    let config = RuntimeLegalWorkerConfiguration::load(path)?;
    run_cycle(&config, only).await
}

/// Durable native Legal worker. Each tick re-reads the reviewed configuration;
/// a failure backs off and restarts instead of stopping the supervisor.
pub async fn run_loop_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send,
) -> Result<(), &'static str> {
    let mut shutdown = Box::pin(shutdown);
    let mut schedule = LegalWorkerSchedule::start(SystemClock.now().get(), DEFAULT_INTERVAL_MS)?;
    loop {
        let delay = schedule.next_delay_ms(SystemClock.now().get());
        if delay > 0 {
            tokio::select! {
                _ = &mut shutdown => return Ok(()),
                _ = tokio::time::sleep(Duration::from_millis(delay as u64)) => continue,
            }
        }
        match run_once_file(path, None).await {
            Ok(_) => schedule.succeeded(SystemClock.now().get()),
            Err(code) => {
                eprintln!("native Legal worker tick failed: {code}; retrying");
                schedule.failed(SystemClock.now().get());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PENDING_WORK_SQL, SCHEMA_PRESENT_SQL, RuntimeHolding, cycle_report, failed_outcome,
        holding_selected, note_failure, runtime_database, scope_known,
    };
    use erpx_identity_access_server::public::account_holding_bindings::ConfiguredAccountHolding;
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};
    use std::path::PathBuf;

    fn test_holding(id: &str) -> RuntimeHolding {
        RuntimeHolding {
            registration: ConfiguredAccountHolding {
                holding_id: HoldingId::new(id).unwrap(),
                slug: "acme".into(),
                write_binding: "H001_WRITE".into(),
                read_binding: "H001_READ".into(),
                files_binding: "H001_FILES".into(),
            },
            host: "acme.example.test".into(),
            company_id: CompanyId::new("c001").unwrap(),
            database: runtime_database("postgresql://u:p@127.0.0.1:5432/erpx_test").unwrap(),
            files_root: PathBuf::from("/tmp"),
        }
    }

    #[test]
    fn unconfigured_holding_scope_is_rejected() {
        let ids = ["h001", "h002"];
        assert!(scope_known(ids.iter().copied(), None));
        assert!(scope_known(ids.iter().copied(), Some("h002")));
        assert!(!scope_known(ids.iter().copied(), Some("h003")));
        assert!(!scope_known(ids.iter().copied(), Some("")));
        assert!(holding_selected("h001", None));
        assert!(holding_selected("h001", Some("h001")));
        assert!(!holding_selected("h001", Some("h002")));
    }

    #[test]
    fn first_holding_failure_wins_and_cycle_stays_failed() {
        let mut failure: Option<&'static str> = None;
        note_failure(&mut failure, "LEGAL_RUNTIME_DATABASE_UNAVAILABLE");
        note_failure(&mut failure, "LEGAL_RUNTIME_QUEUE_UNAVAILABLE");
        assert_eq!(failure, Some("LEGAL_RUNTIME_DATABASE_UNAVAILABLE"));
        let mut failure: Option<&'static str> = None;
        assert_eq!(failure, None);
        note_failure(&mut failure, "LEGAL_RUNTIME_QUEUE_UNAVAILABLE");
        assert_eq!(failure, Some("LEGAL_RUNTIME_QUEUE_UNAVAILABLE"));
    }

    #[test]
    fn expired_running_recovery_is_not_gated_by_attempts() {
        assert!(PENDING_WORK_SQL.contains("(attempts<3 AND state='queued')"));
        assert!(PENDING_WORK_SQL.contains("(state='running' AND lease_until<$2)"));
        assert!(!PENDING_WORK_SQL.contains("attempts<3 AND (state='queued' OR (state='running'"));
    }

    #[test]
    fn mixed_tick_report_keeps_failed_and_completed_holdings() {
        let report = cycle_report(vec![
            failed_outcome(&test_holding("h001"), "LEGAL_RUNTIME_SCHEMA_UNAVAILABLE"),
            serde_json::json!({
                "holdingId": "h002",
                "companyId": "c002",
                "outcome": {"acceptance": false, "claimed": true},
            }),
        ]);
        assert_eq!(report["acceptance"], false);
        assert_eq!(report["mode"], "runtime");
        let holdings = report["holdings"].as_array().unwrap();
        assert_eq!(holdings.len(), 2);
        assert_eq!(holdings[0]["holdingId"], "h001");
        assert_eq!(
            holdings[0]["outcome"]["error"],
            "LEGAL_RUNTIME_SCHEMA_UNAVAILABLE"
        );
        assert_eq!(holdings[1]["holdingId"], "h002");
        assert_eq!(holdings[1]["outcome"]["claimed"], true);
    }

    #[test]
    fn schema_gate_covers_every_runtime_relation() {
        for relation in [
            "legal_processing_jobs",
            "legal_documents",
            "legal_document_inspections",
            "legal_access_events",
            "legal_items",
            "legal_settings",
            "company_package_grants",
            "attachments",
            "attachment_sets",
            "attachment_links",
        ] {
            assert!(SCHEMA_PRESENT_SQL.contains(&format!("to_regclass('public.{relation}')")));
        }
    }
}

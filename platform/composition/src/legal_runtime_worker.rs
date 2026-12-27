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
    DatabaseConfig, DatabasePool, LeasedDevelopmentDatabase, MigrationTrack, PersistenceError,
    PgRequestLease, PoolLimits, connect_pool, load_migrations,
    verify_current_migration_inventory,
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
const HEALTH_TASK: &str = "documents";
const HEALTH_UNAVAILABLE: &str = "LEGAL_RUNTIME_HEALTH_UNAVAILABLE";
const HEALTH_START_SQL: &str = "INSERT INTO legal_runtime_health(task,heartbeat_at) VALUES($1,$2) ON CONFLICT(task) DO UPDATE SET heartbeat_at=excluded.heartbeat_at";
const HEALTH_SUCCESS_SQL: &str = "UPDATE legal_runtime_health SET heartbeat_at=$1,last_success_at=$2,failure_count=0,last_error=NULL WHERE task=$3";
const HEALTH_FAILURE_SQL: &str = "UPDATE legal_runtime_health SET heartbeat_at=$1,failure_count=failure_count+1,last_error=$2 WHERE task=$3";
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
    database: ValidatedDatabase,
    files_root: PathBuf,
}

#[derive(Clone)]
pub(crate) struct TestHarnessDatabase {
    configuration: DatabaseConfig,
    database: String,
    token: String,
}

impl TestHarnessDatabase {
    pub(crate) fn database_name(&self) -> &str {
        &self.database
    }

    pub(crate) fn test_token(&self) -> &str {
        &self.token
    }

    async fn connect(&self, limits: PoolLimits) -> Result<DatabasePool, PersistenceError> {
        let pool = connect_pool(&self.configuration, limits).await?;
        match self.attest(&pool).await {
            Ok(()) => Ok(pool),
            Err(error) => {
                pool.close().await;
                Err(error)
            }
        }
    }

    async fn attest(&self, pool: &DatabasePool) -> Result<(), PersistenceError> {
        use sqlx::Row as _;
        const INVALID: &str = "LEGAL_RUNTIME_DATABASE_INVALID";
        let row = sqlx::query("SELECT current_database() database,current_user::text role,session_user::text session_role,pg_get_userbyid(d.datdba)::text owner,r.rolsuper,r.rolcreaterole FROM pg_database d JOIN pg_roles r ON r.rolname=current_user WHERE d.datname=current_database()")
            .fetch_one(pool.raw())
            .await
            .map_err(|_| PersistenceError::new(INVALID))?;
        let ok = test_identity_matches(
            &self.database,
            &row.try_get::<String, _>("database")
                .map_err(|_| PersistenceError::new(INVALID))?,
            &row.try_get::<String, _>("role")
                .map_err(|_| PersistenceError::new(INVALID))?,
            &row.try_get::<String, _>("session_role")
                .map_err(|_| PersistenceError::new(INVALID))?,
            &row.try_get::<String, _>("owner")
                .map_err(|_| PersistenceError::new(INVALID))?,
            row.try_get::<bool, _>("rolsuper")
                .map_err(|_| PersistenceError::new(INVALID))?,
            row.try_get::<bool, _>("rolcreaterole")
                .map_err(|_| PersistenceError::new(INVALID))?,
        );
        if ok {
            Ok(())
        } else {
            Err(PersistenceError::new(INVALID))
        }
    }
}

fn test_identity_matches(
    expected: &str,
    database: &str,
    role: &str,
    session_role: &str,
    owner: &str,
    rolsuper: bool,
    rolcreaterole: bool,
) -> bool {
    expected == database
        && role == "erpx_test_admin"
        && session_role == role
        && owner == "erpx_test_admin"
        && !rolsuper
        && !rolcreaterole
}

#[derive(Clone)]
pub(crate) enum ValidatedDatabase {
    Durable(DatabaseConfig),
    Leased(LeasedDevelopmentDatabase),
    Test(TestHarnessDatabase),
}

impl ValidatedDatabase {
    pub(crate) async fn connect(
        &self,
        limits: PoolLimits,
    ) -> Result<DatabasePool, PersistenceError> {
        match self {
            Self::Durable(configuration) => connect_pool(configuration, limits).await,
            Self::Leased(database) => database.connect(limits).await,
            Self::Test(database) => database.connect(limits).await,
        }
    }

    pub(crate) fn database_name(&self) -> Option<&str> {
        match self {
            Self::Durable(configuration) => configuration.database_name(),
            Self::Leased(database) => Some(database.database_name()),
            Self::Test(database) => Some(database.database_name()),
        }
    }

    pub(crate) fn lease_token(&self) -> Option<&str> {
        match self {
            Self::Durable(_) | Self::Test(_) => None,
            Self::Leased(database) => Some(database.lease_token()),
        }
    }

    pub(crate) fn test_token(&self) -> Option<&str> {
        match self {
            Self::Durable(_) | Self::Leased(_) => None,
            Self::Test(database) => Some(database.test_token()),
        }
    }

    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Durable(_) => "durable",
            Self::Leased(_) => "leased",
            Self::Test(_) => "test",
        }
    }

    pub(crate) fn is_leased(&self) -> bool {
        matches!(self, Self::Leased(_))
    }

    pub(crate) fn needs_inventory(&self) -> bool {
        self.is_leased() || matches!(self, Self::Test(_))
    }
}

pub(crate) struct ValidatedHoldingSnapshot {
    pub(crate) holding_id: HoldingId,
    pub(crate) company_id: CompanyId,
    pub(crate) database: ValidatedDatabase,
    pub(crate) files_root: PathBuf,
}

/// No Deserialize or public fields: only the bounded parser below can produce a
/// runtime configuration. Debug never prints database credentials.
pub struct RuntimeLegalWorkerConfiguration {
    environment: String,
    control: ValidatedDatabase,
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
        let control = runtime_database(&doc.control_database_url, &doc.environment, "control_db")?;
        let mut leased_tokens = std::collections::BTreeSet::new();
        let mut kind: Option<&'static str> = None;
        let mut test_token: Option<String> = None;
        note_database(&mut kind, &mut test_token, &mut leased_tokens, &control)?;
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
            let slot = format!("{}_db", holding_id.as_str());
            let database = runtime_database(&holding.database_url, &doc.environment, &slot)?;
            note_database(&mut kind, &mut test_token, &mut leased_tokens, &database)?;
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
                database,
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

impl RuntimeLegalWorkerConfiguration {
    pub(crate) fn environment(&self) -> &str {
        &self.environment
    }

    pub(crate) fn control_database(&self) -> &ValidatedDatabase {
        &self.control
    }

    pub(crate) fn holding_snapshots(&self) -> Vec<ValidatedHoldingSnapshot> {
        self.entries
            .iter()
            .map(|holding| ValidatedHoldingSnapshot {
                holding_id: holding.registration.holding_id.clone(),
                company_id: holding.company_id.clone(),
                database: holding.database.clone(),
                files_root: holding.files_root.clone(),
            })
            .collect()
    }
}

fn leased_token(endpoint: &url::Url) -> Option<&str> {
    if endpoint.username() != "erpx_test_admin" {
        return None;
    }
    let token = endpoint.path().strip_prefix("/erpx_dev_rust_")?;
    if token.len() == 32
        && token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Some(token)
    } else {
        None
    }
}

fn note_leased_token(
    tokens: &mut std::collections::BTreeSet<String>,
    database: &ValidatedDatabase,
) -> Result<(), &'static str> {
    if let Some(token) = database.lease_token() {
        if !tokens.insert(token.to_owned()) {
            return Err("DISTINCT_CONTROL_AND_HOLDING_DATABASES_REQUIRED");
        }
    }
    Ok(())
}

fn note_database(
    kind: &mut Option<&'static str>,
    test_token: &mut Option<String>,
    leased_tokens: &mut std::collections::BTreeSet<String>,
    database: &ValidatedDatabase,
) -> Result<(), &'static str> {
    note_leased_token(leased_tokens, database)?;
    match *kind {
        None => *kind = Some(database.kind()),
        Some(previous) if previous == database.kind() => {}
        Some(_) => return Err("LEGAL_RUNTIME_DATABASE_INVALID"),
    }
    if let Some(token) = database.test_token() {
        match test_token.as_deref() {
            None => *test_token = Some(token.to_owned()),
            Some(previous) if previous == token => {}
            Some(_) => return Err("LEGAL_RUNTIME_DATABASE_INVALID"),
        }
    }
    Ok(())
}

fn test_name(endpoint: &url::Url) -> bool {
    endpoint
        .path()
        .strip_prefix("/erpx_test_")
        .is_some_and(|rest| rest.contains('_'))
}

fn test_token<'a>(endpoint: &'a url::Url, slot: &str) -> Option<&'a str> {
    if endpoint.username() != "erpx_test_admin"
        || !matches!(slot, "control_db" | "h001_db" | "h002_db" | "h003_db")
    {
        return None;
    }
    let (token, name_slot) = endpoint.path().strip_prefix("/erpx_test_")?.split_once('_')?;
    if token.len() == 10
        && token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        && name_slot == slot
    {
        Some(token)
    } else {
        None
    }
}

fn canonical_configuration(
    url: &str,
    endpoint: &url::Url,
) -> Result<DatabaseConfig, &'static str> {
    const INVALID: &str = "LEGAL_RUNTIME_DATABASE_INVALID";
    if !url.starts_with("postgresql://")
        || url.bytes().any(|byte| byte <= b' ' || byte == 0x7f)
    {
        return Err(INVALID);
    }
    let authority = url
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split(|ch| matches!(ch, '/' | '?' | '#'))
        .next()
        .unwrap_or("");
    if authority.matches('@').count() != 1 {
        return Err(INVALID);
    }
    let (userinfo, host) = authority.split_once('@').ok_or(INVALID)?;
    let (username, password) = userinfo.split_once(':').ok_or(INVALID)?;
    let port = endpoint.port().ok_or(INVALID)?;
    let canonical_host = format!("127.0.0.1:{port}");
    if username.is_empty()
        || username.contains('%')
        || endpoint.username() != username
        || password.is_empty()
        || host != canonical_host.as_str()
    {
        return Err(INVALID);
    }
    let configuration = DatabaseConfig::from_url(url).map_err(|_| INVALID)?;
    let database = configuration.database_name().ok_or(INVALID)?;
    let segment = endpoint.path().strip_prefix('/').ok_or(INVALID)?;
    if database.is_empty()
        || segment.is_empty()
        || segment != database
        || segment.contains('/')
        || segment.contains('%')
        || segment.contains('\\')
        || !url.ends_with(&format!("@127.0.0.1:{port}/{database}"))
    {
        return Err(INVALID);
    }
    Ok(configuration)
}

fn runtime_database(
    url: &str,
    environment: &str,
    slot: &str,
) -> Result<ValidatedDatabase, &'static str> {
    let endpoint = url::Url::parse(url).map_err(|_| "LEGAL_RUNTIME_DATABASE_INVALID")?;
    if endpoint.scheme() != "postgresql"
        || endpoint.host_str() != Some("127.0.0.1")
        || endpoint.password().is_none_or(str::is_empty)
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return Err("LEGAL_RUNTIME_DATABASE_INVALID");
    }
    let configuration = canonical_configuration(url, &endpoint)?;
    if test_name(&endpoint) {
        if environment != "development" || !matches!(endpoint.port(), Some(5432) | Some(49152)) {
            return Err("LEGAL_RUNTIME_DATABASE_INVALID");
        }
        let token = test_token(&endpoint, slot).ok_or("LEGAL_RUNTIME_DATABASE_INVALID")?;
        let database = format!("erpx_test_{token}_{slot}");
        if configuration.database_name() != Some(database.as_str()) {
            return Err("LEGAL_RUNTIME_DATABASE_INVALID");
        }
        return Ok(ValidatedDatabase::Test(TestHarnessDatabase {
            configuration,
            database,
            token: token.to_owned(),
        }));
    }
    let token = leased_token(&endpoint);
    let leased_position = endpoint.port() == Some(49152)
        || (environment == "development" && token.is_some() && endpoint.port() == Some(5432));
    if leased_position {
        if environment != "development" {
            return Err("LEGAL_RUNTIME_DATABASE_INVALID");
        }
        let token = token.ok_or("LEGAL_RUNTIME_DATABASE_INVALID")?;
        let leased = LeasedDevelopmentDatabase::parse_scoped(url, token, slot)
            .map_err(|_| "LEGAL_RUNTIME_DATABASE_INVALID")?;
        return Ok(ValidatedDatabase::Leased(leased));
    }
    if endpoint.port() != Some(5432) {
        return Err("LEGAL_RUNTIME_DATABASE_INVALID");
    }
    Ok(ValidatedDatabase::Durable(configuration))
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
pub(crate) async fn verify_holding_schema(pool: &DatabasePool) -> Result<(), &'static str> {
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

pub(crate) async fn verify_inventory(
    database: &ValidatedDatabase,
    pool: &DatabasePool,
    track: MigrationTrack,
) -> Result<(), &'static str> {
    if !database.needs_inventory() {
        return Ok(());
    }
    let root = Path::new("/nonexistent/erpx-migration-root-absent");
    let files = load_migrations(root, track)
        .await
        .map_err(|_| "LEGAL_RUNTIME_SCHEMA_UNAVAILABLE")?;
    verify_current_migration_inventory(pool, track, &files)
        .await
        .map_err(|_| "LEGAL_RUNTIME_SCHEMA_UNAVAILABLE")?;
    Ok(())
}

pub(crate) async fn verify_bindings(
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

async fn legal_health_started(pool: &DatabasePool, at: i64) -> Result<(), &'static str> {
    sqlx::query(HEALTH_START_SQL)
        .bind(HEALTH_TASK)
        .bind(at)
        .execute(pool.raw())
        .await
        .map_err(|_| HEALTH_UNAVAILABLE)?;
    Ok(())
}

async fn legal_health_succeeded(pool: &DatabasePool, at: i64) -> Result<(), &'static str> {
    sqlx::query(HEALTH_SUCCESS_SQL)
        .bind(at)
        .bind(at)
        .bind(HEALTH_TASK)
        .execute(pool.raw())
        .await
        .map_err(|_| HEALTH_UNAVAILABLE)?;
    Ok(())
}

async fn legal_health_failed(pool: &DatabasePool, at: i64, code: &str) -> Result<(), &'static str> {
    sqlx::query(HEALTH_FAILURE_SQL)
        .bind(at)
        .bind(code)
        .bind(HEALTH_TASK)
        .execute(pool.raw())
        .await
        .map_err(|_| HEALTH_UNAVAILABLE)?;
    Ok(())
}

async fn legal_health_note_failure(pool: &DatabasePool, code: &'static str) {
    let _ = legal_health_failed(pool, SystemClock.now().get(), code).await;
}

async fn run_cycle(
    config: &RuntimeLegalWorkerConfiguration,
    only: Option<&str>,
    record_health: bool,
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
    let control = config
        .control
        .connect(limits)
        .await
        .map_err(|_| "LEGAL_RUNTIME_DATABASE_UNAVAILABLE")?;
    if let Err(code) =
        verify_inventory(&config.control, &control, MigrationTrack::Control).await
    {
        control.close().await;
        return Err(code);
    }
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
        let pool = match holding.database.connect(limits).await {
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
        if record_health {
            if let Err(code) = legal_health_started(&pool, SystemClock.now().get()).await {
                legal_health_note_failure(&pool, code).await;
                pool.close().await;
                note_failure(&mut failure, code);
                results.push(failed_outcome(holding, code));
                continue;
            }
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
                if record_health {
                    legal_health_note_failure(&pool, "LEGAL_RUNTIME_QUEUE_UNAVAILABLE").await;
                }
                pool.close().await;
                note_failure(&mut failure, "LEGAL_RUNTIME_QUEUE_UNAVAILABLE");
                results.push(failed_outcome(holding, "LEGAL_RUNTIME_QUEUE_UNAVAILABLE"));
                continue;
            }
        };
        if !pending {
            if record_health {
                if let Err(code) =
                    legal_health_succeeded(&pool, SystemClock.now().get()).await
                {
                    legal_health_note_failure(&pool, code).await;
                    pool.close().await;
                    note_failure(&mut failure, code);
                    results.push(failed_outcome(holding, code));
                    continue;
                }
            }
            pool.close().await;
            results.push(serde_json::json!({
                "holdingId": holding.registration.holding_id.as_str(),
                "companyId": holding.company_id.as_str(),
                "outcome": {"acceptance": false, "claimed": false, "skipped": "no-current-work"},
            }));
            continue;
        }
        if let Err(code) = verify_inventory(
            &holding.database,
            &pool,
            MigrationTrack::HoldingWrite,
        )
        .await
        {
            if record_health {
                legal_health_note_failure(&pool, code).await;
            }
            pool.close().await;
            note_failure(&mut failure, code);
            results.push(failed_outcome(holding, code));
            continue;
        }
        let owner = match owner_configuration(holding, &config.environment) {
            Ok(owner) => owner,
            Err(code) => {
                if record_health {
                    legal_health_note_failure(&pool, code).await;
                }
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
        if record_health {
            match &outcome {
                Ok(_) => {
                    if let Err(code) =
                        legal_health_succeeded(&pool, SystemClock.now().get()).await
                    {
                        legal_health_note_failure(&pool, code).await;
                        pool.close().await;
                        note_failure(&mut failure, code);
                        results.push(failed_outcome(holding, code));
                        continue;
                    }
                }
                Err(code) => legal_health_note_failure(&pool, *code).await,
            }
        }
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
    run_cycle(&config, only, false).await
}

pub async fn run_owned_once_file(
    path: &Path,
    only: Option<&str>,
) -> Result<serde_json::Value, &'static str> {
    let config = RuntimeLegalWorkerConfiguration::load(path)?;
    run_cycle(&config, only, true).await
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
        match run_owned_once_file(path, None).await {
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
        PENDING_WORK_SQL, SCHEMA_PRESENT_SQL, RuntimeHolding, ValidatedDatabase, cycle_report,
        failed_outcome, holding_selected, note_database, note_failure, note_leased_token,
        runtime_database, scope_known, test_identity_matches,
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
            database: runtime_database(
                "postgresql://u:p@127.0.0.1:5432/erpx_test",
                "development",
                "h001_db",
            )
            .unwrap(),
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

    #[test]
    fn forwarded_test_port_accepts_only_development_leased_identity() {
        let token = "0123456789abcdef0123456789abcdef";
        let leased = format!("erpx_dev_rust_{token}");
        let forwarded = format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/{leased}");
        let config = runtime_database(&forwarded, "development", "h001_db").unwrap();
        assert_eq!(config.database_name(), Some(leased.as_str()));
        assert_eq!(config.lease_token(), Some(token));
        assert!(matches!(config, ValidatedDatabase::Leased(_)));
        assert!(
            matches!(
                runtime_database(
                    &format!("postgresql://erpx_test_admin:p@127.0.0.1:5432/{leased}"),
                    "development",
                    "h001_db",
                )
                .unwrap(),
                ValidatedDatabase::Leased(_)
            )
        );
        assert!(
            matches!(
                runtime_database(
                    "postgresql://u:p@127.0.0.1:5432/erpx_test",
                    "development",
                    "h001_db",
                )
                .unwrap(),
                ValidatedDatabase::Durable(_)
            )
        );
        for url in [
            format!("postgresql://u:p@127.0.0.1:49152/{leased}"),
            format!("postgresql://erpx_other:p@127.0.0.1:49152/{leased}"),
            format!("postgresql://erpx_test_admin@127.0.0.1:49152/{leased}"),
            format!("postgresql://erpx_test_admin:@127.0.0.1:49152/{leased}"),
            format!("postgres://erpx_test_admin:p@127.0.0.1:49152/{leased}"),
            format!("postgresql://erpx_test_admin:p@localhost:49152/{leased}"),
            format!("postgresql://erpx_test_admin:p@192.0.2.1:49152/{leased}"),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49153/{leased}"),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:5433/{leased}"),
            "postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_test".to_owned(),
            "postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_control".to_owned(),
            "postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_production".to_owned(),
            "postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_test_0123456789_control_db"
                .to_owned(),
            format!(
                "postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_rust_{}",
                &token[..31]
            ),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_rust_{token}0"),
            format!(
                "postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_rust_{}",
                token.to_uppercase()
            ),
            format!(
                "postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_rust_{}g",
                &token[..31]
            ),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/{leased}/"),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/{leased}/extra"),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/{leased}?sslmode=disable"),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/{leased}#x"),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_rust{token}"),
        ] {
            assert_eq!(
                runtime_database(&url, "development", "h001_db").err(),
                Some("LEGAL_RUNTIME_DATABASE_INVALID"),
                "{url}"
            );
        }
    }

    #[test]
    fn production_keeps_5432_pin_and_rejects_forwarded_test_port() {
        let token = "0123456789abcdef0123456789abcdef";
        let leased = format!("erpx_dev_rust_{token}");
        assert!(
            runtime_database(
                "postgresql://u:p@127.0.0.1:5432/erpx_test",
                "production",
                "control_db",
            )
            .is_ok()
        );
        assert!(
            matches!(
                runtime_database(
                    &format!("postgresql://erpx_test_admin:p@127.0.0.1:5432/{leased}"),
                    "production",
                    "control_db",
                )
                .unwrap(),
                ValidatedDatabase::Durable(_)
            )
        );
        for url in [
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/{leased}"),
            format!("postgresql://u:p@127.0.0.1:49152/{leased}"),
            "postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_test".to_owned(),
        ] {
            assert_eq!(
                runtime_database(&url, "production", "control_db").err(),
                Some("LEGAL_RUNTIME_DATABASE_INVALID"),
                "{url}"
            );
        }
    }

    #[test]
    fn forwarded_rejects_unslotable_positions() {
        let token = "0123456789abcdef0123456789abcdef";
        let forwarded =
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_rust_{token}");
        for slot in [
            "",
            "H001_db",
            "h001-db",
            "h001:db",
            "h001/db",
            " h001_db",
            "h001_db ",
            "h001_db_",
            "_h001_db",
            "1h001_db",
        ] {
            assert_eq!(
                runtime_database(&forwarded, "development", slot).err(),
                Some("LEGAL_RUNTIME_DATABASE_INVALID"),
                "{slot:?}"
            );
        }
        assert_eq!(
            runtime_database(&forwarded, "development", &"a".repeat(33)).err(),
            Some("LEGAL_RUNTIME_DATABASE_INVALID")
        );
        assert!(runtime_database(&forwarded, "development", "control_db").is_ok());
        assert!(runtime_database(&forwarded, "development", "h001_db").is_ok());
        assert_eq!(
            runtime_database(&forwarded, "production", "h001_db").err(),
            Some("LEGAL_RUNTIME_DATABASE_INVALID")
        );
    }

    #[test]
    fn duplicate_leased_tokens_are_rejected_across_positions() {
        let token = "0123456789abcdef0123456789abcdef";
        let other = "bbbb0000000000000000000000000000";
        let first = runtime_database(
            &format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_rust_{token}"),
            "development",
            "control_db",
        )
        .unwrap();
        let same_token_other_slot = runtime_database(
            &format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_rust_{token}"),
            "development",
            "h001_db",
        )
        .unwrap();
        let distinct = runtime_database(
            &format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_rust_{other}"),
            "development",
            "h001_db",
        )
        .unwrap();
        let durable = runtime_database(
            "postgresql://u:p@127.0.0.1:5432/erpx_test",
            "development",
            "h001_db",
        )
        .unwrap();
        let mut tokens = std::collections::BTreeSet::new();
        assert!(note_leased_token(&mut tokens, &first).is_ok());
        assert_eq!(
            note_leased_token(&mut tokens, &same_token_other_slot).err(),
            Some("DISTINCT_CONTROL_AND_HOLDING_DATABASES_REQUIRED")
        );
        assert!(note_leased_token(&mut tokens, &distinct).is_ok());
        assert!(note_leased_token(&mut tokens, &durable).is_ok());
        assert!(note_leased_token(&mut tokens, &durable).is_ok());
    }

    #[test]
    fn test_harness_accepts_exact_slots_on_either_port() {
        let token = "a1b2c3d4e5";
        for port in [5432, 49152] {
            for slot in ["control_db", "h001_db", "h002_db", "h003_db"] {
                let url =
                    format!("postgresql://erpx_test_admin:p@127.0.0.1:{port}/erpx_test_{token}_{slot}");
                let expected = format!("erpx_test_{token}_{slot}");
                let database = runtime_database(&url, "development", slot).unwrap();
                assert!(matches!(database, ValidatedDatabase::Test(_)), "{url}");
                assert_eq!(database.database_name(), Some(expected.as_str()));
                assert_eq!(database.test_token(), Some(token));
                assert_eq!(database.lease_token(), None);
                assert!(database.needs_inventory());
                assert!(!database.is_leased());
            }
        }
    }

    #[test]
    fn test_harness_rejects_swapped_slots_and_wrong_tokens() {
        let token = "a1b2c3d4e5";
        for (name_slot, slot) in [
            ("h001_db", "h002_db"),
            ("h002_db", "h003_db"),
            ("h003_db", "h001_db"),
            ("control_db", "h001_db"),
            ("h001_db", "control_db"),
        ] {
            let url =
                format!("postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_{token}_{name_slot}");
            assert_eq!(
                runtime_database(&url, "development", slot).err(),
                Some("LEGAL_RUNTIME_DATABASE_INVALID"),
                "{url} as {slot}"
            );
        }
        for (url, slot) in [
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_A1B2C3D4E5_h001_db"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e_h001_db"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5f_h001_db"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4eg_h001_db"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://u:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h001_db".to_owned(),
                "h001_db",
            ),
            (
                "postgresql://u:p@127.0.0.1:49152/erpx_test_a1b2c3d4e5_h001_db".to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h001_db"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgres://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h001_db"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin:p@localhost:5432/erpx_test_a1b2c3d4e5_h001_db"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:49153/erpx_test_a1b2c3d4e5_h001_db"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h001_db?sslmode=disable"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h001_db#x"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h001_db/"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h001_db_extra"
                    .to_owned(),
                "h001_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h004_db"
                    .to_owned(),
                "h004_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_control_read_db"
                    .to_owned(),
                "control_read_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h001_read_db"
                    .to_owned(),
                "h001_read_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h001_pos_db"
                    .to_owned(),
                "h001_pos_db",
            ),
            (
                "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_pos_db"
                    .to_owned(),
                "pos_db",
            ),
        ] {
            assert_eq!(
                runtime_database(&url, "development", slot).err(),
                Some("LEGAL_RUNTIME_DATABASE_INVALID"),
                "{url}"
            );
        }
        for port in [5432, 49152] {
            let url =
                format!("postgresql://erpx_test_admin:p@127.0.0.1:{port}/erpx_test_{token}_control_db");
            assert_eq!(
                runtime_database(&url, "production", "control_db").err(),
                Some("LEGAL_RUNTIME_DATABASE_INVALID"),
                "{url}"
            );
        }
    }

    #[test]
    fn mixed_database_kinds_and_wrong_test_tokens_are_rejected() {
        let token = "a1b2c3d4e5";
        let test = runtime_database(
            &format!("postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_{token}_control_db"),
            "development",
            "control_db",
        )
        .unwrap();
        let test_holding = runtime_database(
            &format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_test_{token}_h001_db"),
            "development",
            "h001_db",
        )
        .unwrap();
        let wrong_token = runtime_database(
            "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx_test_f5e4d3c2b1_h002_db",
            "development",
            "h002_db",
        )
        .unwrap();
        let leased = runtime_database(
            "postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx_dev_rust_0123456789abcdef0123456789abcdef",
            "development",
            "h001_db",
        )
        .unwrap();
        let durable = runtime_database(
            "postgresql://u:p@127.0.0.1:5432/erpx_test",
            "development",
            "h001_db",
        )
        .unwrap();
        assert!(!durable.needs_inventory());
        assert!(leased.needs_inventory());
        let mut kind = None;
        let mut noted_token: Option<String> = None;
        let mut tokens = std::collections::BTreeSet::new();
        assert!(note_database(&mut kind, &mut noted_token, &mut tokens, &test).is_ok());
        assert!(note_database(&mut kind, &mut noted_token, &mut tokens, &test_holding).is_ok());
        assert_eq!(
            note_database(&mut kind, &mut noted_token, &mut tokens, &wrong_token).err(),
            Some("LEGAL_RUNTIME_DATABASE_INVALID")
        );
        assert_eq!(
            note_database(&mut kind, &mut noted_token, &mut tokens, &durable).err(),
            Some("LEGAL_RUNTIME_DATABASE_INVALID")
        );
        assert_eq!(
            note_database(&mut kind, &mut noted_token, &mut tokens, &leased).err(),
            Some("LEGAL_RUNTIME_DATABASE_INVALID")
        );
        let mut kind = None;
        let mut noted_token: Option<String> = None;
        let mut tokens = std::collections::BTreeSet::new();
        assert!(note_database(&mut kind, &mut noted_token, &mut tokens, &durable).is_ok());
        assert!(note_database(&mut kind, &mut noted_token, &mut tokens, &durable).is_ok());
        assert_eq!(
            note_database(&mut kind, &mut noted_token, &mut tokens, &leased).err(),
            Some("LEGAL_RUNTIME_DATABASE_INVALID")
        );
    }

    #[test]
    fn test_identity_requires_exact_database_owner_and_session() {
        let database = "erpx_test_a1b2c3d4e5_h001_db";
        assert!(test_identity_matches(
            database,
            database,
            "erpx_test_admin",
            "erpx_test_admin",
            "erpx_test_admin",
            false,
            false,
        ));
        assert!(!test_identity_matches(
            database,
            "erpx_test_a1b2c3d4e5_h002_db",
            "erpx_test_admin",
            "erpx_test_admin",
            "erpx_test_admin",
            false,
            false,
        ));
        assert!(!test_identity_matches(
            database,
            database,
            "erpx_other",
            "erpx_other",
            "erpx_test_admin",
            false,
            false,
        ));
        assert!(!test_identity_matches(
            database,
            database,
            "erpx_test_admin",
            "erpx_other",
            "erpx_test_admin",
            false,
            false,
        ));
        assert!(!test_identity_matches(
            database,
            database,
            "erpx_test_admin",
            "erpx_test_admin",
            "erpx_other",
            false,
            false,
        ));
        assert!(!test_identity_matches(
            database,
            database,
            "erpx_test_admin",
            "erpx_test_admin",
            "erpx_test_admin",
            true,
            false,
        ));
        assert!(!test_identity_matches(
            database,
            database,
            "erpx_test_admin",
            "erpx_test_admin",
            "erpx_test_admin",
            false,
            true,
        ));
    }

    #[test]
    fn canonical_endpoint_rejects_ambiguous_database_and_username_forms() {
        let token = "0123456789abcdef0123456789abcdef";
        let leased = format!("erpx_dev_rust_{token}");
        for environment in ["development", "production"] {
            for url in [
                "postgresql://u:p@127.0.0.1:5432/erpx%5Ftest".to_owned(),
                "postgresql://u:p@127.0.0.1:5432/%65rpx_test".to_owned(),
                "postgresql://u:p@127.0.0.1:5432/erpx_test%2Fextra".to_owned(),
                "postgresql://u:p@127.0.0.1:5432/erpx_test/".to_owned(),
                "postgresql://u:p@127.0.0.1:5432//erpx_test".to_owned(),
                "postgresql://u:p@127.0.0.1:5432/./erpx_test".to_owned(),
                "postgresql://u:p@127.0.0.1:5432/../erpx_test".to_owned(),
                "postgresql://u:p@127.0.0.1:5432/erpx_test/extra".to_owned(),
                "postgresql://u:p@127.0.0.1:5432/erpx_test\\extra".to_owned(),
                "postgresql://u:p@127.0.0.1:5432".to_owned(),
                "postgresql://u:p@127.0.0.1:5432/".to_owned(),
                "postgresql://%75:p@127.0.0.1:5432/erpx_test".to_owned(),
                "postgresql://u:p@ss@127.0.0.1:5432/erpx_test".to_owned(),
                "postgresql://u@127.0.0.1:5432/erpx_test".to_owned(),
                "postgresql://:p@127.0.0.1:5432/erpx_test".to_owned(),
                "postgresql://u:p@127.0.0.1:05432/erpx_test".to_owned(),
                "postgresql://u:p@127.0.0.1/erpx_test".to_owned(),
                "postgresql://u:p@127.1:5432/erpx_test".to_owned(),
                "postgresql://u:p@127.0.0.1.:5432/erpx_test".to_owned(),
                "postgresql://u:p@2130706433:5432/erpx_test".to_owned(),
                "POSTGRESQL://u:p@127.0.0.1:5432/erpx_test".to_owned(),
                "postgresql://u:p@127.0.0.1:5432/erpx_\ttest".to_owned(),
                "postgresql://u:p@127.0.0.1:5432/erpx test".to_owned(),
            ] {
                assert_eq!(
                    runtime_database(&url, environment, "control_db").err(),
                    Some("LEGAL_RUNTIME_DATABASE_INVALID"),
                    "{url}"
                );
            }
        }
        for url in [
            format!("postgresql://%65rpx_test_admin:p@127.0.0.1:49152/{leased}"),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/erpx%5Fdev%5Frust_{token}"),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:49152/./{leased}"),
            format!("postgresql://erpx_test_admin:p@127.0.0.1:05432/{leased}"),
            format!("postgresql://erpx_test_admin:p@ss@127.0.0.1:49152/{leased}"),
        ] {
            assert_eq!(
                runtime_database(&url, "development", "h001_db").err(),
                Some("LEGAL_RUNTIME_DATABASE_INVALID"),
                "{url}"
            );
        }
        for url in [
            "postgresql://%65rpx_test_admin:p@127.0.0.1:5432/erpx_test_a1b2c3d4e5_h001_db"
                .to_owned(),
            "postgresql://erpx_test_admin:p@127.0.0.1:5432/erpx%5Ftest_a1b2c3d4e5_h001_db"
                .to_owned(),
            "postgresql://erpx_test_admin:p@127.0.0.1:49152/./erpx_test_a1b2c3d4e5_h001_db"
                .to_owned(),
            "postgresql://erpx_test_admin:p@127.0.0.1:049152/erpx_test_a1b2c3d4e5_h001_db"
                .to_owned(),
        ] {
            assert_eq!(
                runtime_database(&url, "development", "h001_db").err(),
                Some("LEGAL_RUNTIME_DATABASE_INVALID"),
                "{url}"
            );
        }
    }

    #[test]
    fn canonical_endpoint_preserves_legitimate_and_encoded_password_configs() {
        for environment in ["development", "production"] {
            let durable = runtime_database(
                "postgresql://app_user.1:p%40ss%3A%2Fword@127.0.0.1:5432/erpx_test",
                environment,
                "control_db",
            )
            .unwrap();
            assert!(matches!(durable, ValidatedDatabase::Durable(_)));
            assert_eq!(durable.database_name(), Some("erpx_test"));
        }
        let durable = runtime_database(
            "postgresql://u:p%25ss@127.0.0.1:5432/erpx_production",
            "production",
            "control_db",
        )
        .unwrap();
        assert!(matches!(durable, ValidatedDatabase::Durable(_)));
        assert_eq!(durable.database_name(), Some("erpx_production"));
        let plain = runtime_database(
            "postgresql://u:p@127.0.0.1:5432/erpx_test",
            "production",
            "control_db",
        )
        .unwrap();
        assert!(matches!(plain, ValidatedDatabase::Durable(_)));
        let token = "0123456789abcdef0123456789abcdef";
        let leased = format!("erpx_dev_rust_{token}");
        for port in [5432, 49152] {
            let url =
                format!("postgresql://erpx_test_admin:p%40ss@127.0.0.1:{port}/{leased}");
            let database = runtime_database(&url, "development", "h001_db").unwrap();
            assert!(matches!(database, ValidatedDatabase::Leased(_)), "{url}");
            assert_eq!(database.lease_token(), Some(token));
            assert_eq!(database.database_name(), Some(leased.as_str()));
            let test_url = format!(
                "postgresql://erpx_test_admin:p%40ss@127.0.0.1:{port}/erpx_test_a1b2c3d4e5_h001_db"
            );
            let test = runtime_database(&test_url, "development", "h001_db").unwrap();
            assert!(matches!(test, ValidatedDatabase::Test(_)), "{test_url}");
            assert_eq!(test.test_token(), Some("a1b2c3d4e5"));
        }
    }
}

//! Actual unmounted native Files worker. Operator mapping/provider paths are
//! trusted configuration; jobs select none of these roots, binaries or argv.
use crate::field_files_runtime_configuration::FieldFilesProviderTarget;
use crate::files_system_scan::{
    DevelopmentFilesScanConfiguration, DevelopmentFilesScanTransactions,
    assemble_development_files_scan,
};
use crate::runtime_database::IsolatedDatabaseBinding;
use erpx_files_server::public::{
    attachment_scan::{
        AttachmentSanitizationProvider, AttachmentScanEvidence, AttachmentScanFailure,
        AttachmentScanRunOutcome, AttachmentScanScope, AttachmentScanSettlement,
        AttachmentScanTransactions, LocalSanitizationStore, NativeAttachmentSanitizer,
        PreparedAttachmentScan, claim_field_attachment_scan, claim_non_field_attachment_scan,
        fail_current_attachment_scan, prepare_current_attachment_scan,
        retain_current_attachment_scan, run_next_attachment_scan,
    },
    malware_scanner::{ClamAvConfig, ClamAvScanner},
    preview::{BoundedPreviewRenderer, PreviewToolConfiguration},
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, PoolLimits, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, FailureKind, IdentifierSource, RecordId,
};
use sqlx::PgConnection;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::Mutex;
type Error = PgTransactionError<BusinessError>;

/// Trusted explicit provider configuration. No Deserialize, ambient .env,
/// fallback decoder, arbitrary URL, caller filesystem path or runtime activation.
#[derive(Clone)]
pub struct NativeFilesScanConfiguration {
    pub files_roots: BTreeMap<String, PathBuf>,
    pub temporary_root: PathBuf,
    pub preview_binary: PathBuf,
    pub preview_tools: PreviewToolConfiguration,
    pub scanner: ClamAvConfig,
}
/// Native operational assembly. The same bounded real provider is shared by all
/// submissions; current database authority is reacquired independently perphase.
pub struct NativeFilesScanWorker<C> {
    transactions: DevelopmentFilesScanTransactions<C>,
    sanitizer: NativeAttachmentSanitizer,
    clock: Arc<C>,
    admission: Arc<Mutex<()>>,
    stopping: Arc<AtomicBool>,
    field_only: bool,
}
impl<C> Clone for NativeFilesScanWorker<C> {
    fn clone(&self) -> Self {
        Self {
            transactions: self.transactions.clone(),
            sanitizer: self.sanitizer.clone(),
            clock: self.clock.clone(),
            admission: self.admission.clone(),
            stopping: self.stopping.clone(),
            field_only: self.field_only,
        }
    }
}
impl<C: Clock + Send + Sync + 'static> NativeFilesScanWorker<C> {
    /// Cursor advancement is operational metadata, never source authority.
    pub async fn next_field_candidate(&self) -> Result<Option<RecordId>, Error> {
        if !self.field_only {
            return Err(unavailable().into());
        }
        self.transactions.next_field_candidate().await
    }
    pub fn is_field_only(&self) -> bool {
        self.field_only
    }

    /// Select one pending project attachment scan for this worker scope.
    pub async fn next_project_candidate(&self) -> Result<Option<RecordId>, Error> {
        if self.field_only {
            return Err(unavailable().into());
        }
        self.transactions.next_project_candidate().await
    }

    pub async fn run_next(
        &self,
        source_filter: Option<&RecordId>,
    ) -> Result<AttachmentScanRunOutcome, Error> {
        if self.stopping.load(Ordering::Acquire) {
            return Err(unavailable().into());
        }
        let _admission = self
            .admission
            .clone()
            .try_lock_owned()
            .map_err(|_| busy())?;
        if self.stopping.load(Ordering::Acquire) {
            return Err(unavailable().into());
        }
        run_next_attachment_scan(
            &self.transactions,
            &self.sanitizer,
            self.clock.as_ref(),
            source_filter.map(RecordId::as_str),
        )
        .await
    }
    #[allow(dead_code)]
    pub(crate) fn cleanup_worker(
        &self,
        target: &FieldFilesProviderTarget,
    ) -> Result<crate::field_files_cleanup_worker::FieldFilesCleanupWorker<C>, BusinessError> {
        if !self.field_only {
            return Err(unavailable());
        }
        crate::field_files_cleanup_worker::FieldFilesCleanupWorker::bound(
            self.transactions.clone(),
            target,
            self.clock.clone(),
        )
    }
    #[allow(dead_code)]
    pub(crate) fn cleanup_scope(
        &self,
    ) -> &erpx_files_server::public::attachment_scan::AttachmentScanScope {
        self.transactions.scope()
    }
    pub fn sanitizer(&self) -> NativeAttachmentSanitizer {
        self.sanitizer.clone()
    }
    pub fn request_shutdown(&self) {
        self.stopping.store(true, Ordering::Release);
        self.sanitizer.request_shutdown();
    }
    pub async fn shutdown_and_drain(&self) {
        self.request_shutdown();
        // No DB lease or job admission is held by this wait. Active scans keep
        // their own ownership; cancellation never invents a terminal verdict.
        self.sanitizer.drain().await;
        let _finished = self.admission.lock().await;
        self.sanitizer.drain().await;
    }
    pub async fn close(self) {
        self.shutdown_and_drain().await;
        self.transactions.close().await;
    }
}

impl<C: Clock + Send + Sync + 'static>
    crate::field_attachment_intake_command::FieldIntakeProviderReadiness
    for NativeFilesScanWorker<C>
{
    fn probe(
        &self,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        crate::field_attachment_intake_command::FieldIntakeProviderStatus,
                        BusinessError,
                    >,
                > + Send
                + '_,
        >,
    > {
        Box::pin(async move {
            if self.stopping.load(Ordering::Acquire) {
                return Err(unavailable());
            }
            // Provider readiness is source-neutral and grants no record or job
            // authority. The transaction adapter keeps its claim partition.
            // The provider probes current ClamAV PING/VERSION and the bounded
            // preview executable/profile; these are not caller-supplied flags.
            self.sanitizer.require_ready(self.clock.as_ref()).await?;
            Ok(
                crate::field_attachment_intake_command::FieldIntakeProviderStatus {
                    scanner_enabled: true,
                    scanner_ready: true,
                    preview_ready: true,
                },
            )
        })
    }
}

pub async fn assemble_native_development_files_scan<C: Clock + Send + Sync + 'static>(
    databases: DevelopmentFilesScanConfiguration,
    providers: NativeFilesScanConfiguration,
    clock: Arc<C>,
) -> Result<NativeFilesScanWorker<C>, Error> {
    assemble_native_files_scan(databases, providers, clock, false).await
}

/// Runtime-owned Field worker: persisted Files lineage limits claims.
pub async fn assemble_native_field_files_scan<C: Clock + Send + Sync + 'static>(
    databases: DevelopmentFilesScanConfiguration,
    providers: NativeFilesScanConfiguration,
    clock: Arc<C>,
) -> Result<NativeFilesScanWorker<C>, Error> {
    assemble_native_files_scan(databases, providers, clock, true).await
}

/// Generic (non-Field) scan worker. It claims the project attachment pipeline
/// only; Field workers keep their explicit field-only partition.
pub async fn assemble_native_project_files_scan<C: Clock + Send + Sync + 'static>(
    databases: DevelopmentFilesScanConfiguration,
    providers: NativeFilesScanConfiguration,
    clock: Arc<C>,
) -> Result<NativeFilesScanWorker<C>, Error> {
    assemble_native_files_scan(databases, providers, clock, false).await
}

async fn assemble_native_files_scan<C: Clock + Send + Sync + 'static>(
    databases: DevelopmentFilesScanConfiguration,
    providers: NativeFilesScanConfiguration,
    clock: Arc<C>,
    field_only: bool,
) -> Result<NativeFilesScanWorker<C>, Error> {
    if providers.files_roots.is_empty()
        || providers.files_roots.len() > 64
        || !providers.temporary_root.is_absolute()
        || !providers.preview_binary.is_absolute()
        || providers.files_roots.values().any(|p| !p.is_absolute())
    {
        return Err(unavailable().into());
    }
    // This opens only explicit exact-lease databases and verifies schema/current
    // startup registry. It returns no authority usable across later compute.
    let target = assemble_development_files_scan(databases, clock.clone()).await?;
    let target = if field_only {
        target.field_only()
    } else {
        target
    };
    let result = async {
        let root = providers
            .files_roots
            .get(target.files_binding())
            .ok_or_else(unavailable)?;
        let storage = LocalSanitizationStore::open(root, 1)?;
        let scanner = ClamAvScanner::new(providers.scanner)?;
        let renderer = BoundedPreviewRenderer::new(
            &providers.preview_binary,
            &providers.temporary_root,
            providers.preview_tools,
        )
        .map_err(|_| unavailable())?;
        let profile = renderer
            .current_provider_profile()
            .await
            .map_err(|_| unavailable())?;
        let sanitizer = NativeAttachmentSanitizer::new(storage, scanner, renderer, profile);
        // Real local PING/VERSION/signature freshness and current executable
        // profile checks happen outside all Control/Holding transactions.
        sanitizer.require_ready(clock.as_ref()).await?;
        Ok::<_, Error>(sanitizer)
    }
    .await;
    match result {
        Ok(sanitizer) => Ok(NativeFilesScanWorker {
            transactions: target,
            sanitizer,
            clock,
            admission: Arc::new(Mutex::new(())),
            stopping: Arc::new(AtomicBool::new(false)),
            field_only,
        }),
        Err(error) => {
            target.close().await;
            Err(error)
        }
    }
}
struct IndependentState<C> {
    pool: DatabasePool,
    uow: PgUnitOfWork,
    scope: AttachmentScanScope,
    expected: (String, String),
    clock: Arc<C>,
    field_only: bool,
}
pub struct IndependentFilesScanTransactions<C> {
    state: Arc<IndependentState<C>>,
}
impl<C> Clone for IndependentFilesScanTransactions<C> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
        }
    }
}
impl<C: Clock + Send + Sync + 'static> IndependentFilesScanTransactions<C> {
    pub fn scope(&self) -> &AttachmentScanScope {
        &self.state.scope
    }
    pub async fn close(self) {
        self.state.pool.close().await;
    }
    async fn phase<T, F>(&self, action: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'c> Fn(&'c mut PgConnection) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let state = self.state.clone();
        let closure_state = state.clone();
        state
            .uow
            .run(TransactionOptions::default(), move |c| {
                let state = closure_state.clone();
                let action = action.clone();
                Box::pin(async move {
                    require_files_identity(c, &state.expected).await?;
                    let result = action(c).await?;
                    require_files_identity(c, &state.expected).await?;
                    Ok(result)
                })
            })
            .await
    }
}
impl<C: Clock + Send + Sync + 'static> AttachmentScanTransactions
    for IndependentFilesScanTransactions<C>
{
    type Error = Error;
    async fn claim_and_prepare(
        &self,
        source_filter: Option<&str>,
    ) -> Result<Option<PreparedAttachmentScan>, Error> {
        let filter = source_filter.map(RecordId::new).transpose()?;
        let scope = self.state.scope.clone();
        let clock = self.state.clock.clone();
        let field_only = self.state.field_only;
        self.phase(move |c| {
            let filter = filter.clone();
            let scope = scope.clone();
            let clock = clock.clone();
            Box::pin(async move {
                let claim = if field_only {
                    claim_field_attachment_scan(
                        c,
                        &scope,
                        filter.as_ref(),
                        clock.as_ref(),
                        &mut Identifiers,
                    )
                    .await?
                } else {
                    claim_non_field_attachment_scan(
                        c,
                        &scope,
                        filter.as_ref(),
                        clock.as_ref(),
                        &mut Identifiers,
                    )
                    .await?
                };
                let Some(claim) = claim else {
                    return Ok(None);
                };
                Ok(Some(
                    prepare_current_attachment_scan(c, claim, clock.as_ref()).await?,
                ))
            })
        })
        .await
    }
    async fn retain_current(
        &self,
        prepared: PreparedAttachmentScan,
        evidence: AttachmentScanEvidence,
    ) -> Result<AttachmentScanSettlement, Error> {
        if prepared.claim().scope() != &self.state.scope {
            return Err(unavailable().into());
        }
        let prepared = Arc::new(prepared);
        let evidence = Arc::new(evidence);
        let clock = self.state.clock.clone();
        self.phase(move |c| {
            let prepared = prepared.clone();
            let evidence = evidence.clone();
            let clock = clock.clone();
            Box::pin(async move {
                let receipt = retain_current_attachment_scan(
                    c,
                    &prepared,
                    &evidence,
                    clock.as_ref(),
                    &mut Identifiers,
                )
                .await?;
                sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                    .execute(&mut *c)
                    .await?;
                receipt.require_current(c, clock.as_ref()).await?;
                Ok(receipt.outcome())
            })
        })
        .await
    }
    async fn fail_current(
        &self,
        prepared: PreparedAttachmentScan,
        failure: AttachmentScanFailure,
    ) -> Result<AttachmentScanSettlement, Error> {
        if prepared.claim().scope() != &self.state.scope {
            return Err(unavailable().into());
        }
        let prepared = Arc::new(prepared);
        let failure = Arc::new(failure);
        let clock = self.state.clock.clone();
        self.phase(move |c| {
            let prepared = prepared.clone();
            let failure = failure.clone();
            let clock = clock.clone();
            Box::pin(async move {
                let receipt = fail_current_attachment_scan(
                    c,
                    &prepared,
                    &failure,
                    clock.as_ref(),
                    &mut Identifiers,
                )
                .await?;
                sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                    .execute(&mut *c)
                    .await?;
                receipt.require_current(c, clock.as_ref()).await?;
                Ok(receipt.outcome())
            })
        })
        .await
    }
}
struct Identifiers;
impl IdentifierSource for Identifiers {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}
async fn require_files_identity(
    c: &mut PgConnection,
    expected: &(String, String),
) -> Result<(), Error> {
    use sqlx::Row as _;
    let row = sqlx::query(
        "SELECT current_database()::text AS database,current_user::text AS role",
    )
    .fetch_one(&mut *c)
    .await?;
    let database: String = row.try_get("database")?;
    let role: String = row.try_get("role")?;
    if database != expected.0 || role != expected.1 {
        return Err(unavailable().into());
    }
    Ok(())
}
pub(crate) async fn assemble_independent_files_scan<C: Clock + Send + Sync + 'static>(
    binding: &IsolatedDatabaseBinding,
    scope: AttachmentScanScope,
    clock: Arc<C>,
    field_only: bool,
) -> Result<IndependentFilesScanTransactions<C>, Error> {
    let pool = binding
        .connect(PoolLimits {
            max_connections: 2,
            acquire_timeout: Duration::from_secs(5),
        })
        .await?;
    let expected = binding.expected_identity().clone();
    Ok(IndependentFilesScanTransactions {
        state: Arc::new(IndependentState {
            uow: PgUnitOfWork::new(pool.clone()),
            pool,
            scope,
            expected,
            clock,
            field_only,
        }),
    })
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_NATIVE_SCANNER_UNAVAILABLE",
        "The explicitly configured native Files scanner is unavailable.",
    )
}
fn busy() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_NATIVE_SCANNER_BUSY",
        "The native Files scanner is already processing an owned job.",
    )
}

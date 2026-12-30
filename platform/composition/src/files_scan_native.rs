//! Actual unmounted native Files worker. Operator mapping/provider paths are
//! trusted configuration; jobs select none of these roots, binaries or argv.
use crate::field_files_runtime_configuration::FieldFilesProviderTarget;
use crate::files_system_scan::{
    DevelopmentFilesScanConfiguration, DevelopmentFilesScanTransactions, IsolatedFilesProof,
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
use erpx_billing_server::public::{
    evidence_scan::EvidenceScanPort,
    evidence_scan_backend::{ClamScanBillingEvidenceScanPort, ClamdBillingEvidenceScanPort},
    evidence_transfer_backend::{
        BillingEvidenceScannerPort, ClamScanBillingEvidenceScanner, ClamdBillingEvidenceConfig,
        ClamdBillingEvidenceScanner,
    },
};
use erpx_platform_runtime_server::public::malware_scan::ClamScan;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, PoolLimits, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, IdentifierSource, RecordId,
};
use sqlx::{Connection, PgConnection};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use erpx_files_server::public::field_visit_upload::{
    FieldCleanupTransactions as _, LocalFieldQuarantineWriter, expire_field_drafts,
    next_field_cleanup_candidate, reconcile_field_upload_object,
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
    pub scanner: NativeFilesScannerConfig,
}

#[derive(Clone)]
pub enum NativeFilesScannerConfig {
    Clamd(ClamAvConfig),
    ClamScan(ClamScan),
}
impl NativeFilesScannerConfig {
    pub fn scanner(&self) -> Result<ClamAvScanner, BusinessError> {
        match self {
            Self::Clamd(config) => ClamAvScanner::new(config.clone()),
            Self::ClamScan(scanner) => Ok(ClamAvScanner::on_demand(scanner.clone())),
        }
    }
    fn billing_config(config: &ClamAvConfig) -> Result<ClamdBillingEvidenceConfig, BusinessError> {
        Ok(ClamdBillingEvidenceConfig::new(
            config.socket.clone(),
            config.database_directory.clone(),
            i64::try_from(config.maximum_definition_age.as_millis())
                .map_err(|_| unavailable())?,
            u64::try_from(config.command_timeout.as_millis()).map_err(|_| unavailable())?,
        )?)
    }
    pub fn billing_scanner(&self) -> Result<Arc<dyn BillingEvidenceScannerPort>, BusinessError> {
        match self {
            Self::Clamd(config) => Ok(Arc::new(ClamdBillingEvidenceScanner::new(
                Self::billing_config(config)?,
            ))),
            Self::ClamScan(scanner) => Ok(Arc::new(ClamScanBillingEvidenceScanner::new(
                scanner.clone(),
            ))),
        }
    }
    pub fn billing_scan_port(&self) -> Result<Arc<dyn EvidenceScanPort>, BusinessError> {
        match self {
            Self::Clamd(config) => Ok(Arc::new(ClamdBillingEvidenceScanPort::new(
                Self::billing_config(config)?,
            ))),
            Self::ClamScan(scanner) => Ok(Arc::new(ClamScanBillingEvidenceScanPort::new(
                scanner.clone(),
            ))),
        }
    }
}
impl NativeFilesScanConfiguration {
    pub fn clam_av_scanner(&self) -> Result<ClamAvScanner, BusinessError> {
        self.scanner.scanner()
    }
}
enum ScanTransactions<C> {
    Legacy(DevelopmentFilesScanTransactions<C>),
    Independent(IndependentFilesScanTransactions<C>),
}
impl<C> Clone for ScanTransactions<C> {
    fn clone(&self) -> Self {
        match self {
            Self::Legacy(transactions) => Self::Legacy(transactions.clone()),
            Self::Independent(transactions) => Self::Independent(transactions.clone()),
        }
    }
}
impl<C: Clock + Send + Sync + 'static> ScanTransactions<C> {
    fn scope(&self) -> &AttachmentScanScope {
        match self {
            Self::Legacy(transactions) => transactions.scope(),
            Self::Independent(transactions) => transactions.scope(),
        }
    }
    async fn close(self) {
        match self {
            Self::Legacy(transactions) => transactions.close().await,
            Self::Independent(transactions) => transactions.close().await,
        }
    }
}
/// Native operational assembly. The same bounded real provider is shared by all
/// submissions; current database authority is reacquired independently perphase.
pub struct NativeFilesScanWorker<C> {
    transactions: ScanTransactions<C>,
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
        match &self.transactions {
            ScanTransactions::Legacy(transactions) => {
                transactions.next_field_candidate().await
            }
            ScanTransactions::Independent(transactions) => {
                transactions.next_field_candidate().await
            }
        }
    }
    pub fn is_field_only(&self) -> bool {
        self.field_only
    }

    /// Select one pending project attachment scan for this worker scope.
    pub async fn next_project_candidate(&self) -> Result<Option<RecordId>, Error> {
        if self.field_only {
            return Err(unavailable().into());
        }
        match &self.transactions {
            ScanTransactions::Legacy(transactions) => {
                transactions.next_project_candidate().await
            }
            ScanTransactions::Independent(transactions) => {
                transactions.next_project_candidate().await
            }
        }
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
        match &self.transactions {
            ScanTransactions::Legacy(transactions) => {
                run_next_attachment_scan(
                    transactions,
                    &self.sanitizer,
                    self.clock.as_ref(),
                    source_filter.map(RecordId::as_str),
                )
                .await
            }
            ScanTransactions::Independent(transactions) => {
                run_next_attachment_scan(
                    transactions,
                    &self.sanitizer,
                    self.clock.as_ref(),
                    source_filter.map(RecordId::as_str),
                )
                .await
            }
        }
    }
    fn independent(
        transactions: IndependentFilesScanTransactions<C>,
        sanitizer: NativeAttachmentSanitizer,
        clock: Arc<C>,
        field_only: bool,
    ) -> Self {
        Self {
            transactions: ScanTransactions::Independent(transactions),
            sanitizer,
            clock,
            admission: Arc::new(Mutex::new(())),
            stopping: Arc::new(AtomicBool::new(false)),
            field_only,
        }
    }
    #[allow(dead_code)]
    pub(crate) fn cleanup_worker(
        &self,
        target: &FieldFilesProviderTarget,
    ) -> Result<crate::field_files_cleanup_worker::FieldFilesCleanupWorker<C>, BusinessError> {
        if !self.field_only {
            return Err(unavailable());
        }
        match &self.transactions {
            ScanTransactions::Legacy(transactions) => {
                crate::field_files_cleanup_worker::FieldFilesCleanupWorker::bound(
                    transactions.clone(),
                    target,
                    self.clock.clone(),
                )
            }
            ScanTransactions::Independent(_) => Err(unavailable()),
        }
    }
    #[allow(dead_code)]
    pub(crate) fn independent_cleanup_worker(
        &self,
        target: &FieldFilesProviderTarget,
    ) -> Result<IndependentFieldFilesCleanupWorker<C>, BusinessError> {
        let transactions = self.independent_cleanup_transactions()?;
        IndependentFieldFilesCleanupWorker::bound(transactions, target, self.clock.clone())
    }
    #[allow(dead_code)]
    pub(crate) fn independent_cleanup_transactions(
        &self,
    ) -> Result<IndependentFilesScanTransactions<C>, BusinessError> {
        if !self.field_only {
            return Err(unavailable());
        }
        match &self.transactions {
            ScanTransactions::Legacy(_) => Err(unavailable()),
            ScanTransactions::Independent(transactions) => Ok(transactions.clone()),
        }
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

#[allow(dead_code)]
pub(crate) async fn assemble_native_isolated_files_scan_with_pool<
    C: Clock + Send + Sync + 'static,
>(
    binding: &IsolatedDatabaseBinding,
    proof: IsolatedFilesProof,
    pool: DatabasePool,
    scope: AttachmentScanScope,
    providers: NativeFilesScanConfiguration,
    clock: Arc<C>,
    field_only: bool,
) -> Result<NativeFilesScanWorker<C>, Error> {
    assemble_native_isolated_files_scan_inner(
        binding,
        proof,
        Some(pool),
        scope,
        providers,
        clock,
        field_only,
    )
    .await
}
async fn assemble_native_isolated_files_scan_inner<C: Clock + Send + Sync + 'static>(
    binding: &IsolatedDatabaseBinding,
    proof: IsolatedFilesProof,
    pool: Option<DatabasePool>,
    scope: AttachmentScanScope,
    providers: NativeFilesScanConfiguration,
    clock: Arc<C>,
    field_only: bool,
) -> Result<NativeFilesScanWorker<C>, Error> {
    if !providers_valid(&providers) {
        return Err(unavailable().into());
    }
    let files_binding = proof.files_binding().to_owned();
    let transactions = match pool {
        Some(pool) => {
            assemble_independent_files_scan_with_proof_and_pool(
                binding,
                proof,
                pool,
                scope,
                clock.clone(),
                field_only,
            )
            .await?
        }
        None => {
            assemble_independent_files_scan_with_proof(
                binding,
                proof,
                scope,
                clock.clone(),
                field_only,
            )
            .await?
        }
    };
    match native_sanitizer(providers, &files_binding, clock.as_ref()).await {
        Ok(sanitizer) => Ok(NativeFilesScanWorker::independent(
            transactions,
            sanitizer,
            clock,
            field_only,
        )),
        Err(error) => {
            transactions.close().await;
            Err(error)
        }
    }
}
fn providers_valid(providers: &NativeFilesScanConfiguration) -> bool {
    !providers.files_roots.is_empty()
        && providers.files_roots.len() <= 64
        && providers.temporary_root.is_absolute()
        && providers.preview_binary.is_absolute()
        && providers.files_roots.values().all(|p| p.is_absolute())
}
async fn native_sanitizer<C: Clock + Send + Sync + 'static>(
    providers: NativeFilesScanConfiguration,
    files_binding: &str,
    clock: &C,
) -> Result<NativeAttachmentSanitizer, Error> {
    let root = providers
        .files_roots
        .get(files_binding)
        .ok_or_else(unavailable)?;
    let storage = LocalSanitizationStore::open(root, 1)?;
    let scanner = providers.clam_av_scanner()?;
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
    sanitizer.require_ready(clock).await?;
    Ok(sanitizer)
}
async fn assemble_native_files_scan<C: Clock + Send + Sync + 'static>(
    databases: DevelopmentFilesScanConfiguration,
    providers: NativeFilesScanConfiguration,
    clock: Arc<C>,
    field_only: bool,
) -> Result<NativeFilesScanWorker<C>, Error> {
    if !providers_valid(&providers) {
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
    let files_binding = target.files_binding().to_owned();
    match native_sanitizer(providers, &files_binding, clock.as_ref()).await {
        Ok(sanitizer) => Ok(NativeFilesScanWorker {
            transactions: ScanTransactions::Legacy(target),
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
type FilesIdentityRow = (String, i64, String, String, String, String, Option<String>);
const FILES_IDENTITY_SQL: &str = "SELECT current_database(),d.oid::bigint,pg_postmaster_start_time()::text,current_user::text,session_user::text,pg_get_userbyid(d.datdba)::text,CASE WHEN octet_length(shobj_description(d.oid,'pg_database'))<=128 THEN shobj_description(d.oid,'pg_database') END FROM pg_catalog.pg_database d WHERE d.datname=current_database()";
struct IndependentState<C> {
    pool: DatabasePool,
    uow: PgUnitOfWork,
    scope: AttachmentScanScope,
    expected: (String, String),
    identity: FilesIdentityRow,
    proof: Option<IsolatedFilesProof>,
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
    pub fn proof(&self) -> Option<&IsolatedFilesProof> {
        self.state.proof.as_ref()
    }
    pub fn files_binding(&self) -> Option<&str> {
        self.state.proof.as_ref().map(|proof| proof.files_binding())
    }
    pub async fn close(self) {
        self.state.pool.close().await;
    }
    pub fn pool(&self) -> DatabasePool {
        self.state.pool.clone()
    }
    pub async fn next_field_candidate(&self) -> Result<Option<RecordId>, Error> {
        if !self.state.field_only {
            return Err(unavailable().into());
        }
        let company = self.state.scope.company_id.as_str().to_owned();
        let now = self.state.clock.now().get();
        self.phase(move |c| {
            let company = company.clone();
            Box::pin(async move {
                sqlx::query("INSERT INTO field_file_scan_cursor(company_id,after_created_at,after_job_id) VALUES($1,-9223372036854775808,'') ON CONFLICT(company_id) DO NOTHING").bind(&company).execute(&mut *c).await?;
                let (at, id): (i64, String) = sqlx::query_as("SELECT after_created_at,after_job_id FROM field_file_scan_cursor WHERE company_id=$1 FOR UPDATE").bind(&company).fetch_one(&mut *c).await?;
                let query = "SELECT j.created_at,j.id,j.attachment_id FROM attachment_scan_attempts j JOIN attachments a ON a.id=j.attachment_id WHERE a.company_id=$1 AND j.state IN ('pending','running') AND j.created_at<=$2 AND (j.claim_until IS NULL OR j.claim_until<$2) AND erpx_files_field_attachment_owned(j.attachment_id) AND (j.created_at,j.id)>($3,$4) ORDER BY j.created_at,j.id LIMIT 1";
                let mut candidate: Option<(i64, String, String)> = sqlx::query_as(query).bind(&company).bind(now).bind(at).bind(&id).fetch_optional(&mut *c).await?;
                if candidate.is_none() { candidate = sqlx::query_as(query).bind(&company).bind(now).bind(i64::MIN).bind("").fetch_optional(&mut *c).await?; }
                let Some((created, job, source)) = candidate else { return Ok(None) };
                sqlx::query("UPDATE field_file_scan_cursor SET after_created_at=$2,after_job_id=$3 WHERE company_id=$1").bind(&company).bind(created).bind(&job).execute(&mut *c).await?;
                Ok(RecordId::new(source).ok())
            })
        })
        .await
    }
    pub async fn next_project_candidate(&self) -> Result<Option<RecordId>, Error> {
        if self.state.field_only {
            return Err(unavailable().into());
        }
        let company = self.state.scope.company_id.as_str().to_owned();
        let now = self.state.clock.now().get();
        self.phase(move |c| {
            let company = company.clone();
            Box::pin(async move {
                sqlx::query("INSERT INTO field_file_scan_cursor(company_id,after_created_at,after_job_id) VALUES($1,-9223372036854775808,'') ON CONFLICT(company_id) DO NOTHING").bind(&company).execute(&mut *c).await?;
                let (at, id): (i64, String) = sqlx::query_as("SELECT after_created_at,after_job_id FROM field_file_scan_cursor WHERE company_id=$1 FOR UPDATE").bind(&company).fetch_one(&mut *c).await?;
                let query = "SELECT j.created_at,j.id,j.attachment_id FROM attachment_scan_attempts j JOIN attachments a ON a.id=j.attachment_id WHERE a.company_id=$1 AND NOT erpx_files_field_attachment_owned(j.attachment_id) AND j.state IN ('pending','running') AND j.created_at<=$2 AND (j.claim_until IS NULL OR j.claim_until<$2) AND (j.created_at,j.id)>($3,$4) ORDER BY j.created_at,j.id LIMIT 1";
                let mut candidate: Option<(i64, String, String)> = sqlx::query_as(query).bind(&company).bind(now).bind(at).bind(&id).fetch_optional(&mut *c).await?;
                if candidate.is_none() { candidate = sqlx::query_as(query).bind(&company).bind(now).bind(i64::MIN).bind("").fetch_optional(&mut *c).await?; }
                let Some((created, job, source)) = candidate else { return Ok(None) };
                sqlx::query("UPDATE field_file_scan_cursor SET after_created_at=$2,after_job_id=$3 WHERE company_id=$1").bind(&company).bind(created).bind(&job).execute(&mut *c).await?;
                Ok(RecordId::new(source).ok())
            })
        })
        .await
    }
    pub async fn run_field_cleanup_phase<T, F>(&self, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'a> Fn(
                &'a mut PgConnection,
                &'a AttachmentScanScope,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let scope = self.state.scope.clone();
        self.phase(move |connection| {
            let scope = scope.clone();
            let work = work.clone();
            Box::pin(async move {
                require_cleanup_company(connection, &scope.company_id).await?;
                work(connection, &scope).await
            })
        })
        .await
    }
    async fn field_cleanup_physical<T, F>(&self, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(
                &'a mut PgConnection,
                &'a CompanyId,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Send
            + 'static,
    {
        let state = self.state.clone();
        let mut connection = state.pool.raw().acquire().await?;
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
            .await?;
        require_files_identity(&mut tx, &state.expected, &state.identity).await?;
        sqlx::query("LOCK TABLE attachment_links, attachment_sets, attachment_storage_ledger, attachments, field_upload_object_cleanup_claims, field_upload_publication_pins, upload_intents IN SHARE MODE")
            .execute(&mut *tx)
            .await?;
        require_files_identity(&mut tx, &state.expected, &state.identity).await?;
        require_cleanup_company(&mut tx, &state.scope.company_id).await?;
        let value = work(&mut tx, &state.scope.company_id).await?;
        tx.commit().await?;
        require_files_identity(&mut connection, &state.expected, &state.identity).await?;
        Ok(value)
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
                    require_files_identity(c, &state.expected, &state.identity).await?;
                    let result = action(c).await?;
                    require_files_identity(c, &state.expected, &state.identity).await?;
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
                let prepared =
                    prepare_current_attachment_scan(c, claim, clock.as_ref()).await?;
                let owned: bool =
                    sqlx::query_scalar("SELECT erpx_files_field_attachment_owned($1)")
                        .bind(prepared.claim().source_id())
                        .fetch_one(&mut *c)
                        .await?;
                if owned != field_only {
                    return Err(unavailable().into());
                }
                Ok(Some(prepared))
            })
        })
        .await
    }
    async fn retain_current(
        &self,
        prepared: PreparedAttachmentScan,
        evidence: AttachmentScanEvidence,
    ) -> Result<AttachmentScanSettlement, Error> {
        if prepared.claim().scope() != &self.state.scope
            || !valid_prepared(&prepared)
            || !valid_evidence(&evidence)
        {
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
        if prepared.claim().scope() != &self.state.scope
            || !valid_prepared(&prepared)
            || !valid_code(failure.code())
        {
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
impl<C: Clock + Send + Sync + 'static>
    erpx_files_server::public::field_visit_upload::FieldCleanupTransactions
    for IndependentFilesScanTransactions<C>
{
    async fn metadata<T, F>(&self, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'a> Fn(
                &'a mut PgConnection,
                &'a CompanyId,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.run_field_cleanup_phase(move |c, scope| work(c, &scope.company_id))
            .await
    }
    async fn physical<T, F>(&self, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(
                &'a mut PgConnection,
                &'a CompanyId,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Send
            + 'static,
    {
        self.field_cleanup_physical(work).await
    }
}
struct Identifiers;
impl IdentifierSource for Identifiers {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}
fn identity_matches(
    expected: &(String, String),
    snapshot: &FilesIdentityRow,
    row: &FilesIdentityRow,
) -> bool {
    row == snapshot && row.0 == expected.0 && row.3 == expected.1 && row.4 == row.3
}
async fn require_files_identity(
    c: &mut PgConnection,
    expected: &(String, String),
    snapshot: &FilesIdentityRow,
) -> Result<(), Error> {
    let row: FilesIdentityRow = sqlx::query_as(FILES_IDENTITY_SQL)
        .fetch_one(&mut *c)
        .await?;
    if !identity_matches(expected, snapshot, &row) {
        return Err(unavailable().into());
    }
    Ok(())
}
async fn require_cleanup_company(
    c: &mut PgConnection,
    company: &CompanyId,
) -> Result<(), Error> {
    let current: Option<String> = sqlx::query_scalar("SELECT id FROM organization_nodes WHERE id=$1 AND company_id=$1 AND kind='company' AND status='active' FOR SHARE")
        .bind(company.as_str()).fetch_optional(&mut *c).await?;
    if current.is_none() {
        return Err(unavailable().into());
    }
    Ok(())
}
fn valid_prepared(prepared: &PreparedAttachmentScan) -> bool {
    let identity = prepared.identity();
    let original = prepared.original();
    !prepared.claim().source_id().is_empty()
        && !original.key().is_empty()
        && !original.checksum_sha256().is_empty()
        && !identity.checksum_sha256.is_empty()
        && !identity.source_sha256.is_empty()
        && original.checksum_sha256() == identity.checksum_sha256
        && original.bytes() == identity.bytes
}
fn valid_evidence(evidence: &AttachmentScanEvidence) -> bool {
    match evidence {
        AttachmentScanEvidence::Clean {
            engine,
            definition_updated_at,
            ..
        } => valid_engine(engine, *definition_updated_at),
        AttachmentScanEvidence::Infected {
            engine,
            signature,
            definition_updated_at,
        } => valid_engine(engine, *definition_updated_at) && valid_text(signature),
    }
}
fn valid_text(v: &str) -> bool {
    !v.is_empty() && v.len() <= 4096 && !v.contains(['\0', '\r', '\n'])
}
fn valid_engine(engine: &str, definition_updated_at: i64) -> bool {
    valid_text(engine) && definition_updated_at > 0
}
fn valid_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 160
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}
pub(crate) async fn assemble_independent_files_scan_with_proof<
    C: Clock + Send + Sync + 'static,
>(
    binding: &IsolatedDatabaseBinding,
    proof: IsolatedFilesProof,
    scope: AttachmentScanScope,
    clock: Arc<C>,
    field_only: bool,
) -> Result<IndependentFilesScanTransactions<C>, Error> {
    proof.require_matches(binding, &scope, proof.files_binding())?;
    assemble_independent_inner(binding, scope, clock, field_only, Some(proof), None).await
}
pub(crate) async fn assemble_independent_files_scan_with_proof_and_pool<
    C: Clock + Send + Sync + 'static,
>(
    binding: &IsolatedDatabaseBinding,
    proof: IsolatedFilesProof,
    pool: DatabasePool,
    scope: AttachmentScanScope,
    clock: Arc<C>,
    field_only: bool,
) -> Result<IndependentFilesScanTransactions<C>, Error> {
    proof.require_matches(binding, &scope, proof.files_binding())?;
    assemble_independent_inner(binding, scope, clock, field_only, Some(proof), Some(pool)).await
}
async fn assemble_independent_inner<C: Clock + Send + Sync + 'static>(
    binding: &IsolatedDatabaseBinding,
    scope: AttachmentScanScope,
    clock: Arc<C>,
    field_only: bool,
    proof: Option<IsolatedFilesProof>,
    pool: Option<DatabasePool>,
) -> Result<IndependentFilesScanTransactions<C>, Error> {
    let pool = match pool {
        Some(pool) => pool,
        None => {
            binding
                .connect(PoolLimits {
                    max_connections: 2,
                    acquire_timeout: Duration::from_secs(5),
                })
                .await?
        }
    };
    let expected = binding.expected_identity().clone();
    let verified: Result<FilesIdentityRow, Error> = async {
        crate::files_system_scan::require_pool_identity(&pool, binding.database()).await?;
        let mut connection = pool.raw().acquire().await?;
        let identity: FilesIdentityRow =
            sqlx::query_as(FILES_IDENTITY_SQL).fetch_one(&mut *connection).await?;
        drop(connection);
        if !identity_matches(&expected, &identity, &identity) {
            return Err(unavailable().into());
        }
        Ok(identity)
    }
    .await;
    match verified {
        Ok(identity) => Ok(IndependentFilesScanTransactions {
            state: Arc::new(IndependentState {
                uow: PgUnitOfWork::new(pool.clone()),
                pool,
                scope,
                expected,
                identity,
                proof,
                clock,
                field_only,
            }),
        }),
        Err(error) => {
            pool.close().await;
            Err(error)
        }
    }
}
pub struct IndependentFieldFilesCleanupWorker<C> {
    transactions: IndependentFilesScanTransactions<C>,
    writer: LocalFieldQuarantineWriter,
    clock: Arc<C>,
    files_binding: String,
    scope: AttachmentScanScope,
    cursor: Option<String>,
}
struct BoundIndependentCleanup<C> {
    inner: IndependentFilesScanTransactions<C>,
    files_binding: String,
    scope: AttachmentScanScope,
}
fn bound_matches<C: Clock + Send + Sync + 'static>(
    inner: &IndependentFilesScanTransactions<C>,
    files_binding: &str,
    scope: &AttachmentScanScope,
) -> Result<(), BusinessError> {
    if inner.scope() != scope || inner.files_binding() != Some(files_binding) {
        return Err(unavailable());
    }
    Ok(())
}
impl<C: Clock + Send + Sync + 'static>
    erpx_files_server::public::field_visit_upload::FieldCleanupTransactions
    for BoundIndependentCleanup<C>
{
    async fn metadata<T, F>(&self, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'a> Fn(
                &'a mut PgConnection,
                &'a CompanyId,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        bound_matches(&self.inner, &self.files_binding, &self.scope)?;
        let inner = self.inner.clone();
        let files_binding = self.files_binding.clone();
        let scope = self.scope.clone();
        self.inner
            .metadata(move |c, company| {
                let work = work.clone();
                let inner = inner.clone();
                let files_binding = files_binding.clone();
                let scope = scope.clone();
                Box::pin(async move {
                    bound_matches(&inner, &files_binding, &scope)?;
                    if &scope.company_id != company {
                        return Err(unavailable().into());
                    }
                    work(c, company).await
                })
            })
            .await
    }
    async fn physical<T, F>(&self, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(
                &'a mut PgConnection,
                &'a CompanyId,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Send
            + 'static,
    {
        bound_matches(&self.inner, &self.files_binding, &self.scope)?;
        let inner = self.inner.clone();
        let files_binding = self.files_binding.clone();
        let scope = self.scope.clone();
        self.inner
            .physical(move |c, company| {
                let inner = inner;
                let files_binding = files_binding;
                let scope = scope;
                Box::pin(async move {
                    bound_matches(&inner, &files_binding, &scope)?;
                    if &scope.company_id != company {
                        return Err(unavailable().into());
                    }
                    work(c, company).await
                })
            })
            .await
    }
}
impl<C: Clock + Send + Sync + 'static> IndependentFieldFilesCleanupWorker<C> {
    pub(crate) fn bound(
        transactions: IndependentFilesScanTransactions<C>,
        target: &FieldFilesProviderTarget,
        clock: Arc<C>,
    ) -> Result<Self, BusinessError> {
        let proof = transactions.proof().ok_or_else(unavailable)?;
        let scope = transactions.scope().clone();
        if proof.files_binding() != target.files_binding
            || proof.holding_id() != &target.holding_id
            || proof.company_id() != &target.company_id
            || scope.holding_id != target.holding_id
            || scope.company_id != target.company_id
        {
            return Err(unavailable());
        }
        let root = target.files_root_for(proof.files_binding())?.clone();
        let writer = LocalFieldQuarantineWriter::open(&root, 2).map_err(|_| unavailable())?;
        let files_binding = proof.files_binding().to_owned();
        Ok(Self {
            transactions,
            writer,
            clock,
            files_binding,
            scope,
            cursor: None,
        })
    }
    pub fn writer(&self) -> &LocalFieldQuarantineWriter {
        &self.writer
    }
    fn require_current(&self) -> Result<(), BusinessError> {
        bound_matches(&self.transactions, &self.files_binding, &self.scope)
    }
    pub async fn run_once(&mut self) -> Result<(), Error> {
        self.require_current()?;
        let clock = self.clock.clone();
        self.transactions
            .run_field_cleanup_phase(move |c, scope| {
                let clock = clock.clone();
                Box::pin(
                    async move { expire_field_drafts(c, &scope.company_id, clock.as_ref()).await },
                )
            })
            .await?;
        let after = self.cursor.clone();
        let now = self.clock.now().get();
        let candidate = self
            .transactions
            .run_field_cleanup_phase(move |c, scope| {
                let after = after.clone();
                Box::pin(async move {
                    next_field_cleanup_candidate(c, &scope.company_id, after.as_deref(), now).await
                })
            })
            .await?;
        if let Some(id) = candidate {
            self.require_current()?;
            self.cursor = Some(id.clone());
            let scoped = BoundIndependentCleanup {
                inner: self.transactions.clone(),
                files_binding: self.files_binding.clone(),
                scope: self.scope.clone(),
            };
            reconcile_field_upload_object(&self.writer, &scoped, &id, self.clock.clone()).await?;
        } else {
            self.cursor = None;
        }
        Ok(())
    }
}
pub(crate) async fn run_independent_field_files_workers<C: Clock + Send + Sync + 'static>(
    workers: Vec<NativeFilesScanWorker<C>>,
    mut cleanup: Vec<IndependentFieldFilesCleanupWorker<C>>,
    shutdown: impl std::future::Future<Output = ()> + Send,
) {
    tokio::pin!(shutdown);
    'worker: loop {
        let mut worked = false;
        for worker in &workers {
            let candidate = tokio::select! {
                _ = &mut shutdown => break 'worker,
                result = async {
                    if worker.is_field_only() {
                        worker.next_field_candidate().await
                    } else {
                        worker.next_project_candidate().await
                    }
                } => match result {
                    Ok(Some(value)) => value,
                    Ok(None) => continue,
                    Err(_) => { eprintln!("files scan candidate unavailable"); continue; },
                },
            };
            let next = worker.run_next(Some(&candidate));
            tokio::pin!(next);
            let result = tokio::select! {
                _ = &mut shutdown => {
                    for owned in &workers { owned.request_shutdown(); }
                    let _ = next.await;
                    break 'worker;
                },
                result = &mut next => result,
            };
            match result {
                Ok(AttachmentScanRunOutcome::NoWork) => {}
                Ok(AttachmentScanRunOutcome::Settled(_)) => worked = true,
                Ok(AttachmentScanRunOutcome::Interrupted) => {}
                Err(_) => eprintln!("field files scan iteration unavailable"),
            }
        }
        for cleaner in &mut cleanup {
            tokio::select! {
                biased;
                _=&mut shutdown=>break 'worker,
                _=std::future::ready(())=>{},
            }
            if cleaner.run_once().await.is_err() {
                eprintln!("field files cleanup turn unavailable");
            }
        }
        tokio::select! {
            _ = &mut shutdown => break,
            _ = tokio::time::sleep(Duration::from_millis(if worked { 10 } else { 1000 })) => {},
        }
    }
    for cleaner in cleanup {
        cleaner.writer().stop();
        cleaner.writer().drain().await;
    }
    for worker in &workers {
        worker.request_shutdown();
    }
    for worker in workers {
        worker.close().await;
    }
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
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    fn identity_row(database: &str, role: &str) -> FilesIdentityRow {
        (
            database.to_owned(),
            42,
            "postmaster".to_owned(),
            role.to_owned(),
            role.to_owned(),
            role.to_owned(),
            None,
        )
    }
    fn providers() -> NativeFilesScanConfiguration {
        let root = PathBuf::from("/tmp/erpx-native-scan-root");
        NativeFilesScanConfiguration {
            files_roots: BTreeMap::from([("H001_FILES".to_owned(), root.clone())]),
            temporary_root: root.clone(),
            preview_binary: PathBuf::from("/usr/bin/true"),
            preview_tools: PreviewToolConfiguration::new(
                Path::new("/usr/bin/true"),
                Path::new("/usr/bin/true"),
            )
            .unwrap(),
            scanner: NativeFilesScannerConfig::Clamd(ClamAvConfig {
                socket: root.join("clamd.sock"),
                database_directory: root.join("clamdb"),
                maximum_definition_age: Duration::from_millis(86_400_000),
                command_timeout: Duration::from_millis(1000),
                scan_timeout: Duration::from_millis(5000),
                concurrent_scans: 1,
            }),
        }
    }
    #[test]
    fn identity_requires_snapshot_and_durable_expected() {
        let expected = (
            "erpx_dev_files".to_owned(),
            "erpx_dev_files_app".to_owned(),
        );
        let snapshot = identity_row("erpx_dev_files", "erpx_dev_files_app");
        assert!(identity_matches(&expected, &snapshot, &snapshot.clone()));
        let mut drifted = snapshot.clone();
        drifted.1 += 1;
        assert!(!identity_matches(&expected, &snapshot, &drifted));
        let mut session_drift = snapshot.clone();
        session_drift.4 = "other".to_owned();
        assert!(!identity_matches(&expected, &snapshot, &session_drift));
        assert!(!identity_matches(
            &expected,
            &session_drift,
            &session_drift.clone()
        ));
        let wrong = (
            "erpx_dev_other".to_owned(),
            "erpx_dev_files_app".to_owned(),
        );
        assert!(!identity_matches(&wrong, &snapshot, &snapshot));
    }
    #[test]
    fn valid_code_and_text_reject_unbounded_or_controlled_values() {
        assert!(valid_code("CLAMD_SCAN_1"));
        assert!(!valid_code(""));
        assert!(!valid_code("clamd"));
        assert!(!valid_code("CLAM-D"));
        assert!(!valid_code(&"A".repeat(161)));
        assert!(valid_text("signature"));
        assert!(!valid_text(""));
        assert!(!valid_text("sig\nnature"));
        assert!(!valid_text(&"a".repeat(4097)));
        assert!(valid_engine("clamav", 1));
        assert!(!valid_engine("clamav", 0));
    }
    #[test]
    fn providers_require_bounded_absolute_roots() {
        assert!(providers_valid(&providers()));
        let mut empty = providers();
        empty.files_roots.clear();
        assert!(!providers_valid(&empty));
        let mut relative_root = providers();
        relative_root
            .files_roots
            .insert("OTHER".to_owned(), PathBuf::from("relative/root"));
        assert!(!providers_valid(&relative_root));
        let mut relative_temp = providers();
        relative_temp.temporary_root = PathBuf::from("relative/tmp");
        assert!(!providers_valid(&relative_temp));
        let mut relative_preview = providers();
        relative_preview.preview_binary = PathBuf::from("relative/preview");
        assert!(!providers_valid(&relative_preview));
        let mut many = providers();
        for i in 0..64 {
            many.files_roots
                .insert(format!("BINDING_{i}"), PathBuf::from(format!("/tmp/root-{i}")));
        }
        assert!(!providers_valid(&many));
    }
}

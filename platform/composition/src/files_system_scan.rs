//! Unmounted Files/system assembly. Trusted reviewed binding-key configuration
//! selects physical leased development databases; request labels/pools do not.
//! No Person, saved parent or created_by permission is invented for scanning.
use crate::runtime_database::{
    ISOLATED_FILES_DATABASE, ISOLATED_FILES_ROLE, IsolatedDatabaseBinding, RuntimeDatabase,
    require_trusted_files_database,
};
use erpx_files_server::public::attachment_scan::{
    AttachmentScanEvidence, AttachmentScanFailure, AttachmentScanScope, AttachmentScanSettlement,
    AttachmentScanTransactions, PreparedAttachmentScan, claim_field_attachment_scan,
    claim_non_field_attachment_scan, fail_current_attachment_scan,
    prepare_current_attachment_scan, retain_current_attachment_scan,
};
use erpx_identity_access_server::public::{
    RequestAudience,
    account_holding_bindings::{
        ConfiguredAccountHolding, ConfiguredHoldingRegistry, lock_holding_binding_sources,
    },
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgRequestLease, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    PoolLimits, TransactionOptions, load_migrations, verify_current_migration_inventory,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, FailureKind, HoldingId, IdentifierSource, RecordId,
};
use sqlx::{Connection, PgConnection};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
    time::Duration,
};
type Error = PgTransactionError<BusinessError>;
type DatabaseIdentityRow = (String, i64, String, String, String, String, Option<String>);

/// Explicit trusted operator configuration, not an HTTP/Actor DTO. The same
/// registry is used at startup and in every short phase. No ambient .env load,
/// database creation, migration, pool+label adoption or production fallback.
#[derive(Clone)]
pub struct DevelopmentFilesScanConfiguration {
    control: RuntimeDatabase,
    holding: RuntimeDatabase,
    registry: Arc<ConfiguredHoldingRegistry>,
    scope: AttachmentScanScope,
    audience: RequestAudience,
    write_binding: String,
    files_binding: String,
}
impl DevelopmentFilesScanConfiguration {
    /// Trusted scope data for duplicate configuration checks; not authority.
    pub fn scope(&self) -> &AttachmentScanScope {
        &self.scope
    }
    /// Disposable development constructor retained for the existing Files
    /// scan tests and fixtures.
    pub fn new(
        control: erpx_platform_runtime_server::public::postgres::LeasedDevelopmentDatabase,
        reviewed_write_databases: BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::LeasedDevelopmentDatabase,
        >,
        registry: Arc<ConfiguredHoldingRegistry>,
        scope: AttachmentScanScope,
    ) -> Result<Self, BusinessError> {
        Self::from_runtime(
            RuntimeDatabase::Leased(control),
            reviewed_write_databases
                .into_iter()
                .map(|(binding, database)| (binding, RuntimeDatabase::Leased(database)))
                .collect(),
            registry,
            scope,
        )
    }
    pub(crate) fn from_runtime(
        control: RuntimeDatabase,
        mut reviewed_write_databases: BTreeMap<String, RuntimeDatabase>,
        registry: Arc<ConfiguredHoldingRegistry>,
        scope: AttachmentScanScope,
    ) -> Result<Self, BusinessError> {
        let expected = registry
            .configured()
            .map(|h| h.write_binding.clone())
            .collect::<BTreeSet<_>>();
        if reviewed_write_databases
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>()
            != expected
        {
            return Err(unavailable());
        }
        let audience = registry.audience_for_holding(&scope.holding_id)?;
        let registration = registry.expected_for_audience(&audience)?;
        let write_binding = registration.write_binding.clone();
        let files_binding = registration.files_binding.clone();
        let holding = reviewed_write_databases
            .remove(&write_binding)
            .ok_or_else(unavailable)?;
        Ok(Self {
            control,
            holding,
            registry,
            scope,
            audience,
            write_binding,
            files_binding,
        })
    }
}

#[derive(Clone, Eq, PartialEq)]
enum ExpectedIdentity {
    Durable((String, String)),
    Leased { database: String, lease: String },
}
impl ExpectedIdentity {
    fn check(
        &self,
        name: &str,
        role: &str,
        session_role: &str,
        owner: &str,
        lease: Option<&str>,
    ) -> Result<(), BusinessError> {
        let ok = match self {
            Self::Durable((database, username)) => {
                name == database.as_str() && role == username.as_str() && session_role == role
            }
            Self::Leased { database, lease: want } => {
                name == database.as_str()
                    && role == "erpx_test_admin"
                    && session_role == "erpx_test_admin"
                    && owner == "erpx_test_admin"
                    && lease == Some(want.as_str())
            }
        };
        if ok {
            Ok(())
        } else {
            Err(unavailable())
        }
    }
}
fn expected_identity(database: &RuntimeDatabase) -> ExpectedIdentity {
    match database {
        RuntimeDatabase::Leased(leased) => ExpectedIdentity::Leased {
            database: leased.database_name().to_owned(),
            lease: match leased.lease_slot() {
                Some(slot) => format!("erpx-rust-test:{}:{slot}", leased.lease_token()),
                None => format!("erpx-rust-test:{}", leased.lease_token()),
            },
        },
        RuntimeDatabase::Durable { identity, .. } => {
            ExpectedIdentity::Durable(identity.clone())
        }
    }
}
#[derive(Clone, Eq, PartialEq)]
struct DatabaseIdentity {
    name: String,
    oid: i64,
    postmaster: String,
    role: String,
    session_role: String,
    owner: String,
    lease: Option<String>,
    expected: ExpectedIdentity,
}
impl DatabaseIdentity {
    async fn read(
        c: &mut PgConnection,
        expected: &ExpectedIdentity,
    ) -> Result<Self, Error> {
        let (name,oid,postmaster,role,session_role,owner,lease):DatabaseIdentityRow=sqlx::query_as("SELECT current_database(),d.oid::bigint,pg_postmaster_start_time()::text,current_user::text,session_user::text,pg_get_userbyid(d.datdba)::text,CASE WHEN octet_length(shobj_description(d.oid,'pg_database'))<=128 THEN shobj_description(d.oid,'pg_database') END FROM pg_catalog.pg_database d WHERE d.datname=current_database()").fetch_one(c).await?;
        expected.check(&name, &role, &session_role, &owner, lease.as_deref())?;
        Ok(Self {
            name,
            oid,
            postmaster,
            role,
            session_role,
            owner,
            lease,
            expected: expected.clone(),
        })
    }
    async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if &Self::read(c, &self.expected).await? != self {
            return Err(unavailable().into());
        }
        Ok(())
    }
}

struct State<C> {
    control_pool: DatabasePool,
    holding_pool: DatabasePool,
    control: PgRequestLease,
    holding: PgUnitOfWork,
    control_identity: DatabaseIdentity,
    holding_identity: DatabaseIdentity,
    registry: Arc<ConfiguredHoldingRegistry>,
    scope: AttachmentScanScope,
    audience: RequestAudience,
    write_binding: String,
    files_binding: String,
    control_schema: String,
    holding_schema: String,
    clock: Arc<C>,
}
/// Only actual leased/schema/registry assembly constructs this value. It owns
/// no current authority between phases and exposes no raw pool or credential.
pub struct DevelopmentFilesScanTransactions<C> {
    state: Arc<State<C>>,
    field_only: bool,
}
impl<C> Clone for DevelopmentFilesScanTransactions<C> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            field_only: self.field_only,
        }
    }
}
impl<C: Clock + Send + Sync + 'static> DevelopmentFilesScanTransactions<C> {
    pub fn field_only(mut self) -> Self {
        self.field_only = true;
        self
    }
    /// Persist a bounded fairness cursor before attempting an untrusted source.
    /// This returns data only; the subsequent claim reacquires every witness.
    pub async fn next_field_candidate(&self) -> Result<Option<RecordId>, Error> {
        if !self.field_only {
            return Err(unavailable().into());
        }
        let company = self.state.scope.company_id.as_str().to_owned();
        let now = self.state.clock.now().get();
        self.phase(move |c| {
            let company=company.clone();
            Box::pin(async move {
                sqlx::query("INSERT INTO field_file_scan_cursor(company_id,after_created_at,after_job_id) VALUES($1,-9223372036854775808,'') ON CONFLICT(company_id) DO NOTHING").bind(&company).execute(&mut *c).await?;
                let (at,id):(i64,String)=sqlx::query_as("SELECT after_created_at,after_job_id FROM field_file_scan_cursor WHERE company_id=$1 FOR UPDATE").bind(&company).fetch_one(&mut *c).await?;
                let query="SELECT j.created_at,j.id,j.attachment_id FROM attachment_scan_attempts j JOIN attachments a ON a.id=j.attachment_id WHERE a.company_id=$1 AND j.state IN ('pending','running') AND j.created_at<=$2 AND (j.claim_until IS NULL OR j.claim_until<$2) AND erpx_files_field_attachment_owned(j.attachment_id) AND (j.created_at,j.id)>($3,$4) ORDER BY j.created_at,j.id LIMIT 1";
                let mut candidate:Option<(i64,String,String)>=sqlx::query_as(query).bind(&company).bind(now).bind(at).bind(&id).fetch_optional(&mut *c).await?;
                if candidate.is_none() { candidate=sqlx::query_as(query).bind(&company).bind(now).bind(i64::MIN).bind("").fetch_optional(&mut *c).await?; }
                let Some((created,job,source))=candidate else{return Ok(None)};
                sqlx::query("UPDATE field_file_scan_cursor SET after_created_at=$2,after_job_id=$3 WHERE company_id=$1").bind(&company).bind(created).bind(&job).execute(&mut *c).await?;
                Ok(RecordId::new(source).ok())
            })
        }).await
    }

    /// Select one pending generic (non-Field) attachment scan owned by the
    /// project attachment pipeline. Claims still reacquire every witness.
    pub async fn next_project_candidate(&self) -> Result<Option<RecordId>, Error> {
        if self.field_only {
            return Err(unavailable().into());
        }
        let company = self.state.scope.company_id.as_str().to_owned();
        let now = self.state.clock.now().get();
        self.phase(move |c| {
            let company = company.clone();
            Box::pin(async move {
                sqlx::query("INSERT INTO field_file_scan_cursor(company_id,after_created_at,after_job_id) VALUES($1,-9223372036854775808,'') ON CONFLICT(company_id) DO NOTHING").bind(&company).execute(&mut *c).await?;
                let (at,id):(i64,String)=sqlx::query_as("SELECT after_created_at,after_job_id FROM field_file_scan_cursor WHERE company_id=$1 FOR UPDATE").bind(&company).fetch_one(&mut *c).await?;
                let query="SELECT j.created_at,j.id,j.attachment_id FROM attachment_scan_attempts j JOIN attachments a ON a.id=j.attachment_id WHERE a.company_id=$1 AND NOT erpx_files_field_attachment_owned(j.attachment_id) AND j.state IN ('pending','running') AND j.created_at<=$2 AND (j.claim_until IS NULL OR j.claim_until<$2) AND (j.created_at,j.id)>($3,$4) ORDER BY j.created_at,j.id LIMIT 1";
                let mut candidate:Option<(i64,String,String)>=sqlx::query_as(query).bind(&company).bind(now).bind(at).bind(&id).fetch_optional(&mut *c).await?;
                if candidate.is_none() { candidate=sqlx::query_as(query).bind(&company).bind(now).bind(i64::MIN).bind("").fetch_optional(&mut *c).await?; }
                let Some((created,job,source))=candidate else{return Ok(None)};
                sqlx::query("UPDATE field_file_scan_cursor SET after_created_at=$2,after_job_id=$3 WHERE company_id=$1").bind(&company).bind(created).bind(&job).execute(&mut *c).await?;
                Ok(RecordId::new(source).ok())
            })
        })
        .await
    }

    /// Run one database-only cleanup phase against the current leased Holding.
    /// The callback may be retried on a serialization failure or deadlock and
    /// must therefore never perform filesystem or other external effects. The
    /// scope is trusted configuration, not a source or Company authorization:
    /// the Files owner must still validate its complete persisted lineage.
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
                require_field_cleanup_company(connection, &scope.company_id).await?;
                work(connection, &scope).await
            })
        })
        .await
    }

    /// Holds the verified Control binding and all reference tables through one
    /// non-replayed filesystem operation. READ COMMITTED gives the callback a
    /// fresh snapshot after any wait for conflicting writers has completed.
    async fn field_cleanup_physical<T, F>(&self, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(
                &'a mut PgConnection,
                &'a erpx_platform_shared_server::public::CompanyId,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Send
            + 'static,
    {
        let state = self.state.clone();
        self.state.control.run(move |control| Box::pin(async move {
            lock_holding_binding_sources(control).await?;
            state.control_identity.require_current(control).await?;
            let binding = state.registry.read_current(control, &state.audience).await?;
            let expected = state.registry.expected_for_audience(&state.audience)?;
            if !current_files_binding_matches(
                binding.holding_id(),
                binding.write_binding(),
                &state.scope.holding_id,
                &expected,
                &state.files_binding,
            ) {
                return Err(unavailable().into());
            }
            let mut connection = state.holding_pool.raw().acquire().await?;
            let mut tx = connection.begin_with("BEGIN ISOLATION LEVEL READ COMMITTED").await?;
            state.holding_identity.require_current(&mut tx).await?;
            // Deterministic order; SHARE conflicts with all INSERT/UPDATE/DELETE.
            sqlx::query("LOCK TABLE attachment_links, attachment_sets, attachment_storage_ledger, attachments, field_upload_object_cleanup_claims, field_upload_publication_pins, upload_intents IN SHARE MODE")
                .execute(&mut *tx).await?;
            state.holding_identity.require_current(&mut tx).await?;
            require_field_cleanup_company(&mut tx, &state.scope.company_id).await?;
            let result = work(&mut tx, &state.scope.company_id).await?;
            tx.commit().await?;
            binding.require_current(control).await?;
            Ok(result)
        })).await
    }

    pub fn files_binding(&self) -> &str {
        &self.state.files_binding
    }
    pub fn scope(&self) -> &AttachmentScanScope {
        &self.state.scope
    }
    /// Startup observations only; no returned digest is a source/read grant.
    pub fn schema_observations(&self) -> (&str, &str) {
        (&self.state.control_schema, &self.state.holding_schema)
    }
    pub async fn close(self) {
        self.state.holding_pool.close().await;
        self.state.control_pool.close().await;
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
        self.state
            .control
            .run(move |control| {
                Box::pin(async move {
                    lock_holding_binding_sources(control).await?;
                    state.control_identity.require_current(control).await?;
                    let binding = state
                        .registry
                        .read_current(control, &state.audience)
                        .await?;
                    let expected = state
                        .registry
                        .expected_for_audience(&state.audience)?;
                    if !current_files_binding_matches(
                        binding.holding_id(),
                        binding.write_binding(),
                        &state.scope.holding_id,
                        &expected,
                        &state.files_binding,
                    ) {
                        return Err(unavailable().into());
                    }
                    let identity = state.holding_identity.clone();
                    let result = state
                        .holding
                        .run(TransactionOptions::default(), move |connection| {
                            let identity = identity.clone();
                            let action = action.clone();
                            Box::pin(async move {
                                identity.require_current(connection).await?;
                                let result = action(connection).await?;
                                identity.require_current(connection).await?;
                                Ok(result)
                            })
                        })
                        .await?;
                    // The outer Control callback NEVER replays after a Holding commit.
                    // Its original binding SHARE locks remain held through this point.
                    binding.require_current(control).await?;
                    Ok(result)
                })
            })
            .await
    }
}

pub async fn assemble_development_files_scan<C: Clock + Send + Sync + 'static>(
    configuration: DevelopmentFilesScanConfiguration,
    clock: Arc<C>,
) -> Result<DevelopmentFilesScanTransactions<C>, Error> {
    let limits = PoolLimits {
        max_connections: 2,
        acquire_timeout: Duration::from_secs(5),
    };
    let control = configuration.control.connect(limits).await?;
    let holding = match configuration.holding.connect(limits).await {
        Ok(pool) => pool,
        Err(error) => {
            control.close().await;
            return Err(error.into());
        }
    };
    let result = async {
        let mut control_connection = control.raw().acquire().await?;
        let mut holding_connection = holding.raw().acquire().await?;
        let control_expected = expected_identity(&configuration.control);
        let holding_expected = expected_identity(&configuration.holding);
        let control_identity =
            DatabaseIdentity::read(&mut control_connection, &control_expected).await?;
        let holding_identity =
            DatabaseIdentity::read(&mut holding_connection, &holding_expected).await?;
        if control_identity.name == holding_identity.name
            || control_identity.oid == holding_identity.oid
        {
            return Err(unavailable().into());
        }
        drop(control_connection);
        drop(holding_connection);
        let root = Path::new("/nonexistent/erpx-migration-root-absent");
        let control_files = load_migrations(&root, MigrationTrack::Control).await?;
        let holding_files = load_migrations(&root, MigrationTrack::HoldingWrite).await?;
        let control_schema =
            verify_current_migration_inventory(&control, MigrationTrack::Control, &control_files)
                .await?;
        let holding_schema = verify_current_migration_inventory(
            &holding,
            MigrationTrack::HoldingWrite,
            &holding_files,
        )
        .await?;
        let registry = configuration.registry.clone();
        PgRequestLease::new(control.clone())
            .run(move |c| {
                Box::pin(async move {
                    lock_holding_binding_sources(c).await?;
                    registry.verify_startup(c).await
                })
            })
            .await?;
        Ok::<_, Error>((
            control_identity,
            holding_identity,
            control_schema.sha256().to_owned(),
            holding_schema.sha256().to_owned(),
        ))
    }
    .await;
    match result {
        Ok((control_identity, holding_identity, control_schema, holding_schema)) => {
            Ok(DevelopmentFilesScanTransactions {
                field_only: false,
                state: Arc::new(State {
                    control: PgRequestLease::new(control.clone()),
                    holding: PgUnitOfWork::new(holding.clone()),
                    control_pool: control,
                    holding_pool: holding,
                    control_identity,
                    holding_identity,
                    registry: configuration.registry,
                    scope: configuration.scope,
                    audience: configuration.audience,
                    write_binding: configuration.write_binding,
                    files_binding: configuration.files_binding,
                    control_schema,
                    holding_schema,
                    clock,
                }),
            })
        }
        Err(error) => {
            holding.close().await;
            control.close().await;
            Err(error)
        }
    }
}

#[derive(Clone)]
pub struct IsolatedFilesProof {
    database: String,
    role: String,
    holding_id: HoldingId,
    company_id: erpx_platform_shared_server::public::CompanyId,
    files_binding: String,
    schema_sha256: String,
}
impl IsolatedFilesProof {
    pub fn database(&self) -> &str {
        &self.database
    }
    pub fn role(&self) -> &str {
        &self.role
    }
    pub fn holding_id(&self) -> &HoldingId {
        &self.holding_id
    }
    pub fn company_id(&self) -> &erpx_platform_shared_server::public::CompanyId {
        &self.company_id
    }
    pub fn files_binding(&self) -> &str {
        &self.files_binding
    }
    pub fn schema_sha256(&self) -> &str {
        &self.schema_sha256
    }
    pub(crate) fn require_matches(
        &self,
        binding: &IsolatedDatabaseBinding,
        scope: &AttachmentScanScope,
        files_binding: &str,
    ) -> Result<(), BusinessError> {
        let expected = binding.expected_identity();
        if self.database != expected.0
            || self.role != expected.1
            || self.database != ISOLATED_FILES_DATABASE
            || self.role != ISOLATED_FILES_ROLE
            || self.holding_id != scope.holding_id
            || self.company_id != scope.company_id
            || self.files_binding != files_binding
            || self.files_binding.is_empty()
            || self.schema_sha256.len() != 64
            || !self
                .schema_sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        {
            return Err(pilot_unavailable());
        }
        Ok(())
    }
}
fn pilot_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ISOLATED_FILES_PILOT_UNAVAILABLE",
        "The isolated Files pilot binding is unavailable.",
    )
}
fn isolated_files_identity_ok(
    binding: &IsolatedDatabaseBinding,
    owners: &[&RuntimeDatabase],
) -> Result<(), BusinessError> {
    require_trusted_files_database(Some(binding), owners)
        .map_err(|_| pilot_unavailable())?;
    Ok(())
}
pub(crate) fn validate_isolated_files(
    binding: &IsolatedDatabaseBinding,
    owners: &[&RuntimeDatabase],
    registry: &ConfiguredHoldingRegistry,
    scope: &AttachmentScanScope,
) -> Result<String, BusinessError> {
    isolated_files_identity_ok(binding, owners)?;
    if scope.holding_id.as_str().is_empty() || scope.company_id.as_str().is_empty() {
        return Err(pilot_unavailable());
    }
    let audience = registry.audience_for_holding(&scope.holding_id)?;
    let registration = registry.expected_for_audience(&audience)?;
    if registration.holding_id != scope.holding_id || registration.files_binding.is_empty() {
        return Err(pilot_unavailable());
    }
    Ok(registration.files_binding.clone())
}
pub(crate) async fn verify_isolated_files_schema(
    binding: &IsolatedDatabaseBinding,
    owners: &[&RuntimeDatabase],
) -> Result<String, BusinessError> {
    isolated_files_identity_ok(binding, owners)?;
    let pool = binding
        .connect(PoolLimits {
            max_connections: 2,
            acquire_timeout: Duration::from_secs(5),
        })
        .await
        .map_err(|_| pilot_unavailable())?;
    let result = async {
        let expected = ExpectedIdentity::Durable(binding.expected_identity().clone());
        let mut connection = pool.raw().acquire().await.map_err(|_| pilot_unavailable())?;
        let identity = DatabaseIdentity::read(&mut connection, &expected)
            .await
            .map_err(|_| pilot_unavailable())?;
        let distinct = !owners.iter().any(|owner| {
            owner
                .database_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(&identity.name))
        });
        drop(connection);
        if distinct {
            let root = Path::new("/nonexistent/erpx-migration-root-absent");
            let files = load_migrations(&root, MigrationTrack::HoldingWrite)
                .await
                .map_err(|_| pilot_unavailable())?;
            let inventory =
                verify_current_migration_inventory(&pool, MigrationTrack::HoldingWrite, &files)
                    .await
                    .map_err(|_| pilot_unavailable())?;
            Ok::<String, BusinessError>(inventory.sha256().to_owned())
        } else {
            Err(pilot_unavailable())
        }
    }
    .await;
    pool.close().await;
    result
}
#[allow(dead_code)]
pub(crate) async fn verify_isolated_files(
    binding: &IsolatedDatabaseBinding,
    owners: &[&RuntimeDatabase],
    registry: &ConfiguredHoldingRegistry,
    scope: &AttachmentScanScope,
) -> Result<IsolatedFilesProof, BusinessError> {
    let files_binding = validate_isolated_files(binding, owners, registry, scope)?;
    let schema_sha256 = verify_isolated_files_schema(binding, owners).await?;
    let expected = binding.expected_identity();
    Ok(IsolatedFilesProof {
        database: expected.0.clone(),
        role: expected.1.clone(),
        holding_id: scope.holding_id.clone(),
        company_id: scope.company_id.clone(),
        files_binding,
        schema_sha256,
    })
}
pub(crate) async fn require_pool_identity(
    pool: &DatabasePool,
    database: &RuntimeDatabase,
) -> Result<(), Error> {
    let expected = expected_identity(database);
    let mut connection = pool.raw().acquire().await?;
    let identity = DatabaseIdentity::read(&mut connection, &expected).await?;
    drop(connection);
    if Some(identity.name.as_str()) != database.database_name() {
        return Err(unavailable().into());
    }
    Ok(())
}

impl<C: Clock + Send + Sync + 'static>
    erpx_files_server::public::field_visit_upload::FieldCleanupTransactions
    for DevelopmentFilesScanTransactions<C>
{
    async fn metadata<T, F>(&self, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'a> Fn(
                &'a mut PgConnection,
                &'a erpx_platform_shared_server::public::CompanyId,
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
                &'a erpx_platform_shared_server::public::CompanyId,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Send
            + 'static,
    {
        self.field_cleanup_physical(work).await
    }
}

impl<C: Clock + Send + Sync + 'static> AttachmentScanTransactions
    for DevelopmentFilesScanTransactions<C>
{
    type Error = Error;
    async fn claim_and_prepare(
        &self,
        source_filter: Option<&str>,
    ) -> Result<Option<PreparedAttachmentScan>, Error> {
        let filter = source_filter.map(RecordId::new).transpose()?;
        let scope = self.state.scope.clone();
        let clock = self.state.clock.clone();
        let field_only = self.field_only;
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
                let owned: bool = sqlx::query_scalar(
                    "SELECT erpx_files_field_attachment_owned($1)",
                )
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
struct Identifiers;
impl IdentifierSource for Identifiers {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}
async fn require_field_cleanup_company(
    c: &mut PgConnection,
    company: &erpx_platform_shared_server::public::CompanyId,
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
fn current_files_binding_matches(
    binding_holding: &HoldingId,
    binding_write: &str,
    scope_holding: &HoldingId,
    expected: &ConfiguredAccountHolding,
    files_binding: &str,
) -> bool {
    binding_holding == scope_holding
        && binding_holding == &expected.holding_id
        && binding_write == expected.write_binding
        && expected.files_binding == files_binding
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_CURRENT_SYSTEM_BINDING_REQUIRED",
        "The configured current Files system binding is unavailable.",
    )
}
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../tests/support/files/scan-facts.rs"]
mod facts;

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../tests/support/runtime/private-session-api.rs"]
mod acct;

#[cfg(test)]
mod tests {
    use super::*;
    const T: &str = "0123456789abcdef0123456789abcdef";
    const O: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    use super::{acct, facts};
    use erpx_files_server::public::attachment_scan::AttachmentScanTransactions;
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};
    async fn lease_scoped(
        pool: &DatabasePool,
        slot: &str,
    ) -> erpx_platform_runtime_server::public::postgres::LeasedDevelopmentDatabase {
        let d = acct::scoped(pool, slot).await;
        erpx_platform_runtime_server::public::postgres::LeasedDevelopmentDatabase::parse_scoped(
            d["url"].as_str().unwrap(),
            d["leaseToken"].as_str().unwrap(),
            slot,
        )
        .unwrap()
    }
    async fn scan_config(
        s: &acct::account::System,
        company: &str,
    ) -> DevelopmentFilesScanConfiguration {
        DevelopmentFilesScanConfiguration::new(
            lease_scoped(&s.control, "control_db").await,
            BTreeMap::from([
                ("HOLDING_H001_DB".into(), lease_scoped(&s.holdings[0], "h001_db").await),
                ("HOLDING_H002_DB".into(), lease_scoped(&s.holdings[1], "h002_db").await),
            ]),
            acct::account::fixture::account::holding_registry(),
            AttachmentScanScope {
                holding_id: HoldingId::new("h001").unwrap(),
                company_id: CompanyId::new(company).unwrap(),
            },
        )
        .unwrap()
    }
    fn scan_clock() -> Arc<facts::TestClock> {
        Arc::new(facts::TestClock::new(1000))
    }
    async fn scan_state(s: &acct::account::System, id: &str) -> (String, String, i64, i64) {
        sqlx::query_as("SELECT a.source_state,j.state,(SELECT count(*)FROM attachment_scan_attempts WHERE attachment_id=a.id),(SELECT count(*)FROM attachment_events WHERE attachment_id=a.id AND action LIKE 'scan.%')FROM attachments a JOIN attachment_scan_attempts j ON j.attachment_id=a.id WHERE a.id=$1 ORDER BY j.attempt LIMIT 1").bind(id).fetch_one(s.holdings[0].raw()).await.unwrap()
    }
    fn leased(token: &str, slot: Option<&str>) -> RuntimeDatabase {
        let url = format!("postgres://erpx_test_admin:pw@127.0.0.1:5432/erpx_dev_rust_{token}");
        let db = match slot {
            Some(slot) => {
                erpx_platform_runtime_server::public::postgres::LeasedDevelopmentDatabase::parse_scoped(
                    &url, token, slot,
                )
                .unwrap()
            }
            None => {
                erpx_platform_runtime_server::public::postgres::LeasedDevelopmentDatabase::parse(
                    &url, token,
                )
                .unwrap()
            }
        };
        RuntimeDatabase::Leased(db)
    }
    fn ok(x: &ExpectedIdentity, n: &str, r: &str, s: &str, w: &str, l: Option<&str>) {
        assert!(x.check(n, r, s, w, l).is_ok());
    }
    fn bad(x: &ExpectedIdentity, n: &str, r: &str, s: &str, w: &str, l: Option<&str>) {
        assert!(x.check(n, r, s, w, l).is_err());
    }
    #[test]
    fn scoped_lease_passes_exact_slot_and_rejects_swap() {
        for (slot, other) in [("control_db", "h001_db"), ("h001_db", "control_db")] {
            let want = expected_identity(&leased(T, Some(slot)));
            let name = format!("erpx_dev_rust_{T}");
            let exact = format!("erpx-rust-test:{T}:{slot}");
            ok(&want, &name, "erpx_test_admin", "erpx_test_admin", "erpx_test_admin", Some(&exact));
            let swap = format!("erpx-rust-test:{T}:{other}");
            bad(&want, &name, "erpx_test_admin", "erpx_test_admin", "erpx_test_admin", Some(&swap));
            let plain = format!("erpx-rust-test:{T}");
            bad(&want, &name, "erpx_test_admin", "erpx_test_admin", "erpx_test_admin", Some(&plain));
            let wrong = format!("erpx-rust-test:{O}:{slot}");
            bad(&want, &name, "erpx_test_admin", "erpx_test_admin", "erpx_test_admin", Some(&wrong));
            let other_name = format!("erpx_dev_rust_{O}");
            bad(&want, &other_name, "erpx_test_admin", "erpx_test_admin", "erpx_test_admin", Some(&exact));
            bad(&want, &name, "erpx_test_admin", "erpx_test_admin", "erpx_test_admin", None);
            bad(&want, &name, "erpx_test_admin", "erpx_test_admin", "erpx_other", Some(&exact));
            bad(&want, &name, "erpx_test_admin", "erpx_other", "erpx_test_admin", Some(&exact));
        }
    }
    #[test]
    fn unscoped_lease_stays_exact_without_slot() {
        let want = expected_identity(&leased(T, None));
        let name = format!("erpx_dev_rust_{T}");
        let exact = format!("erpx-rust-test:{T}");
        ok(&want, &name, "erpx_test_admin", "erpx_test_admin", "erpx_test_admin", Some(&exact));
        let scoped = format!("erpx-rust-test:{T}:control_db");
        bad(&want, &name, "erpx_test_admin", "erpx_test_admin", "erpx_test_admin", Some(&scoped));
        bad(&want, &name, "erpx_other", "erpx_other", "erpx_test_admin", Some(&exact));
        bad(&want, &name, "erpx_test_admin", "erpx_test_admin", "erpx_test_admin", None);
    }
    #[test]
    fn durable_identity_unchanged() {
        let db = RuntimeDatabase::Durable {
            configuration: erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
                "postgres://erpx_dev_control_app:pw@127.0.0.1:5432/erpx_dev_control",
            )
            .unwrap(),
            identity: ("erpx_dev_control".to_owned(), "erpx_dev_control_app".to_owned()),
        };
        let want = expected_identity(&db);
        ok(&want, "erpx_dev_control", "erpx_dev_control_app", "erpx_dev_control_app", "erpx_dev_control_app", None);
        bad(&want, "erpx_dev_h001_write", "erpx_dev_control_app", "erpx_dev_control_app", "erpx_dev_control_app", None);
        bad(&want, "erpx_dev_control", "erpx_other", "erpx_other", "erpx_dev_control_app", None);
        bad(&want, "erpx_dev_control", "erpx_dev_control_app", "erpx_other", "erpx_dev_control_app", None);
    }
    #[test]
    fn malformed_provider_evidence_fails_closed() {
        assert!(valid_evidence(&AttachmentScanEvidence::Clean {
            engine: "ClamAV 1.4.3".to_owned(),
            definition_updated_at: 1,
            preview: None,
        }));
        assert!(!valid_evidence(&AttachmentScanEvidence::Clean {
            engine: String::new(),
            definition_updated_at: 1,
            preview: None,
        }));
        assert!(!valid_evidence(&AttachmentScanEvidence::Clean {
            engine: "ClamAV 1.4.3".to_owned(),
            definition_updated_at: 0,
            preview: None,
        }));
        assert!(valid_evidence(&AttachmentScanEvidence::Clean {
            engine: "x".repeat(161),
            definition_updated_at: 1,
            preview: None,
        }));
        assert!(!valid_evidence(&AttachmentScanEvidence::Clean {
            engine: "x".repeat(4097),
            definition_updated_at: 1,
            preview: None,
        }));
        assert!(!valid_evidence(&AttachmentScanEvidence::Clean {
            engine: "ClamAV\n1.4.3".to_owned(),
            definition_updated_at: 1,
            preview: None,
        }));
        assert!(valid_evidence(&AttachmentScanEvidence::Infected {
            engine: "ClamAV 1.4.3".to_owned(),
            signature: "Eicar-Test-Signature".to_owned(),
            definition_updated_at: 1,
        }));
        assert!(!valid_evidence(&AttachmentScanEvidence::Infected {
            engine: "ClamAV 1.4.3".to_owned(),
            signature: String::new(),
            definition_updated_at: 1,
        }));
        assert!(!valid_evidence(&AttachmentScanEvidence::Infected {
            engine: "ClamAV 1.4.3".to_owned(),
            signature: "Eicar-Test-Signature".to_owned(),
            definition_updated_at: -1,
        }));
        assert!(valid_evidence(&AttachmentScanEvidence::Infected {
            engine: "ClamAV 1.4.3".to_owned(),
            signature: "x".repeat(513),
            definition_updated_at: 1,
        }));
        assert!(!valid_evidence(&AttachmentScanEvidence::Infected {
            engine: "ClamAV 1.4.3".to_owned(),
            signature: "x".repeat(4097),
            definition_updated_at: 1,
        }));
        assert!(!valid_evidence(&AttachmentScanEvidence::Infected {
            engine: "ClamAV 1.4.3".to_owned(),
            signature: "sig\r".to_owned(),
            definition_updated_at: 1,
        }));
    }
    #[test]
    fn malformed_failure_code_fails_closed() {
        assert!(valid_code("CLAMD_SCAN_RESPONSE"));
        assert!(valid_code("ATTACHMENT_SCAN_DEADLINE"));
        assert!(!valid_code(""));
        assert!(!valid_code("clamd_scan_response"));
        assert!(!valid_code("CLAMD SCAN"));
        assert!(!valid_code("CLAMD-SCAN"));
        assert!(!valid_code(&"A".repeat(161)));
    }
    fn pilot_owner(database: &str, role: &str) -> RuntimeDatabase {
        RuntimeDatabase::Durable {
            configuration: erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
                &format!("postgres://{role}:pw@127.0.0.1:5432/{database}"),
            )
            .unwrap(),
            identity: (database.to_owned(), role.to_owned()),
        }
    }
    fn pilot_binding() -> IsolatedDatabaseBinding {
        IsolatedDatabaseBinding::new(
            pilot_owner(ISOLATED_FILES_DATABASE, ISOLATED_FILES_ROLE),
            ISOLATED_FILES_DATABASE,
            ISOLATED_FILES_ROLE,
        )
        .unwrap()
    }
    fn pilot_scope(holding: &str, company: &str) -> AttachmentScanScope {
        AttachmentScanScope {
            holding_id: HoldingId::new(holding).unwrap(),
            company_id: CompanyId::new(company).unwrap(),
        }
    }
    #[test]
    fn isolated_pilot_exact_distinct_tenant_passes() {
        let binding = pilot_binding();
        let control = pilot_owner("erpx_dev_control", "erpx_dev_control_app");
        let holding = pilot_owner("erpx_dev_h001_write", "erpx_dev_h001_write_app");
        let registry = acct::account::fixture::account::holding_registry();
        assert_eq!(
            validate_isolated_files(
                &binding,
                &[&control, &holding],
                &registry,
                &pilot_scope("h001", "company-owned"),
            ),
            Ok("HOLDING_H001_FILES".to_owned())
        );
        assert_eq!(
            validate_isolated_files(
                &binding,
                &[&control, &holding],
                &registry,
                &pilot_scope("h002", "company-owned"),
            ),
            Ok("HOLDING_H002_FILES".to_owned())
        );
    }
    #[test]
    fn isolated_pilot_rejects_owner_collision_and_unknown_tenant() {
        let binding = pilot_binding();
        let same_database = pilot_owner(ISOLATED_FILES_DATABASE, ISOLATED_FILES_ROLE);
        let same_role = pilot_owner("erpx_dev_other", ISOLATED_FILES_ROLE);
        let registry = acct::account::fixture::account::holding_registry();
        let scope = pilot_scope("h001", "company-owned");
        assert!(validate_isolated_files(&binding, &[&same_database], &registry, &scope).is_err());
        assert!(validate_isolated_files(&binding, &[&same_role], &registry, &scope).is_err());
        assert!(validate_isolated_files(
            &binding,
            &[],
            &registry,
            &pilot_scope("h999", "company-owned"),
        )
        .is_err());
    }
    #[test]
    fn isolated_pilot_proof_requires_exact_match() {
        let binding = pilot_binding();
        let scope = pilot_scope("h001", "company-owned");
        let proof = IsolatedFilesProof {
            database: ISOLATED_FILES_DATABASE.to_owned(),
            role: ISOLATED_FILES_ROLE.to_owned(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company-owned").unwrap(),
            files_binding: "HOLDING_H001_FILES".to_owned(),
            schema_sha256: "a".repeat(64),
        };
        assert!(proof
            .require_matches(&binding, &scope, "HOLDING_H001_FILES")
            .is_ok());
        assert!(proof
            .require_matches(&binding, &scope, "HOLDING_H002_FILES")
            .is_err());
        assert!(proof
            .require_matches(
                &binding,
                &pilot_scope("h001", "company-other"),
                "HOLDING_H001_FILES",
            )
            .is_err());
        assert!(proof
            .require_matches(
                &binding,
                &pilot_scope("h002", "company-owned"),
                "HOLDING_H001_FILES",
            )
            .is_err());
        let tampered = IsolatedFilesProof {
            database: "erpx_dev_other".to_owned(),
            schema_sha256: String::new(),
            ..IsolatedFilesProof {
                database: ISOLATED_FILES_DATABASE.to_owned(),
                role: ISOLATED_FILES_ROLE.to_owned(),
                holding_id: HoldingId::new("h001").unwrap(),
                company_id: CompanyId::new("company-owned").unwrap(),
                files_binding: "HOLDING_H001_FILES".to_owned(),
                schema_sha256: "a".repeat(64),
            }
        };
        assert!(tampered
            .require_matches(&binding, &scope, "HOLDING_H001_FILES")
            .is_err());
    }
    #[test]
    fn files_tenant_witness_rejects_any_mismatch() {
        let expected = ConfiguredAccountHolding {
            holding_id: HoldingId::new("h001").unwrap(),
            slug: "acme".into(),
            write_binding: "HOLDING_H001_DB".into(),
            read_binding: "HOLDING_H001_READ_DB".into(),
            files_binding: "HOLDING_H001_FILES".into(),
        };
        let scope = HoldingId::new("h001").unwrap();
        let other_scope = HoldingId::new("h002").unwrap();
        assert!(current_files_binding_matches(
            &expected.holding_id,
            &expected.write_binding,
            &scope,
            &expected,
            &expected.files_binding,
        ));
        assert!(!current_files_binding_matches(
            &expected.holding_id,
            &expected.write_binding,
            &scope,
            &expected,
            "HOLDING_H002_FILES",
        ));
        assert!(!current_files_binding_matches(
            &expected.holding_id,
            "HOLDING_H002_DB",
            &scope,
            &expected,
            &expected.files_binding,
        ));
        assert!(!current_files_binding_matches(
            &expected.holding_id,
            &expected.write_binding,
            &other_scope,
            &expected,
            &expected.files_binding,
        ));
        assert!(!current_files_binding_matches(
            &other_scope,
            &expected.write_binding,
            &scope,
            &expected,
            &expected.files_binding,
        ));
    }
    #[tokio::test]
    async fn generic_candidate_cursor_survives_worker_restart_and_skips_bad_sources_without_verdicts() {
        acct::account::with_system(|s| async move {
            let first = facts::seed_source_with_receipt(
                &s.holdings[0],
                "gcursor-a",
                facts::TestOrigin::Managed,
                "text/csv",
                facts::bytes(),
                false,
            )
            .await;
            let second = facts::seed_source_with_receipt(
                &s.holdings[0],
                "gcursor-b",
                facts::TestOrigin::Managed,
                "text/csv",
                facts::bytes(),
                false,
            )
            .await;
            let valid = facts::seed_source_with_receipt(
                &s.holdings[0],
                "gcursor-c",
                facts::TestOrigin::Managed,
                "text/csv",
                facts::bytes(),
                true,
            )
            .await;
            let field = facts::seed_source(
                &s.holdings[0],
                "gcursor-f",
                facts::TestOrigin::ManagedField,
                "text/csv",
                facts::bytes(),
            )
            .await;
            let worker =
                assemble_development_files_scan(scan_config(&s, "company-owned").await, scan_clock())
                    .await
                    .unwrap();
            assert!(worker.next_field_candidate().await.is_err());
            assert_eq!(worker.next_project_candidate().await.unwrap().unwrap(), first);
            assert!(
                worker
                    .claim_and_prepare(Some(first.as_str()))
                    .await
                    .is_err()
            );
            assert_eq!(worker.next_project_candidate().await.unwrap().unwrap(), second);
            assert!(
                worker
                    .claim_and_prepare(Some(second.as_str()))
                    .await
                    .is_err()
            );
            worker.close().await;
            let worker =
                assemble_development_files_scan(scan_config(&s, "company-owned").await, scan_clock())
                    .await
                    .unwrap();
            assert_eq!(worker.next_project_candidate().await.unwrap().unwrap(), valid);
            assert!(
                worker
                    .claim_and_prepare(Some(valid.as_str()))
                    .await
                    .unwrap()
                    .is_some()
            );
            let field_worker = assemble_development_files_scan(
                scan_config(&s, "company-owned").await,
                scan_clock(),
            )
            .await
            .unwrap()
            .field_only();
            assert!(field_worker.next_project_candidate().await.is_err());
            assert_eq!(field_worker.next_field_candidate().await.unwrap().unwrap(), field);
            assert!(
                field_worker
                    .claim_and_prepare(Some(field.as_str()))
                    .await
                    .unwrap()
                    .is_some()
            );
            for bad in [&first, &second] {
                assert_eq!(
                    scan_state(&s, bad.as_str()).await,
                    ("quarantined".into(), "pending".into(), 1, 0)
                );
            }
            assert_eq!(
                scan_state(&s, valid.as_str()).await,
                ("scanning".into(), "running".into(), 1, 0)
            );
            assert_eq!(
                scan_state(&s, field.as_str()).await,
                ("scanning".into(), "running".into(), 1, 0)
            );
            worker.close().await;
            field_worker.close().await;
        })
        .await;
    }
}

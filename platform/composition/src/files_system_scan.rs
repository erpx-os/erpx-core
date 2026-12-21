//! Unmounted Files/system assembly. Trusted reviewed binding-key configuration
//! selects physical leased development databases; request labels/pools do not.
//! No Person, saved parent or created_by permission is invented for scanning.
use crate::runtime_database::RuntimeDatabase;
use erpx_files_server::public::attachment_scan::{
    AttachmentScanEvidence, AttachmentScanFailure, AttachmentScanScope, AttachmentScanSettlement,
    AttachmentScanTransactions, PreparedAttachmentScan, claim_attachment_scan,
    claim_field_attachment_scan, fail_current_attachment_scan, prepare_current_attachment_scan,
    retain_current_attachment_scan,
};
use erpx_identity_access_server::public::{
    RequestAudience,
    account_holding_bindings::{ConfiguredHoldingRegistry, lock_holding_binding_sources},
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgRequestLease, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    PoolLimits, TransactionOptions, load_migrations, verify_current_migration_inventory,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, IdentifierSource, RecordId};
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
                let row: Option<String> = sqlx::query_scalar(
                    "SELECT j.attachment_id FROM attachment_scan_attempts j \
                     JOIN attachments a ON a.id=j.attachment_id \
                     WHERE a.company_id=$1 AND a.owner_type='project' \
                     AND j.state IN ('pending','running') AND j.created_at<=$2 \
                     AND (j.claim_until IS NULL OR j.claim_until<$2) \
                     ORDER BY j.created_at,j.id LIMIT 1",
                )
                .bind(&company)
                .bind(now)
                .fetch_optional(&mut *c)
                .await?;
                Ok(row.and_then(|id| RecordId::new(id).ok()))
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
            if binding.holding_id() != &state.scope.holding_id || binding.write_binding() != state.write_binding {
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
                    if binding.holding_id() != &state.scope.holding_id
                        || binding.write_binding() != state.write_binding
                    {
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
                    claim_attachment_scan(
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
                prepare_current_attachment_scan(c, claim, clock.as_ref())
                    .await
                    .map(Some)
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

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_CURRENT_SYSTEM_BINDING_REQUIRED",
        "The configured current Files system binding is unavailable.",
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    const T: &str = "0123456789abcdef0123456789abcdef";
    const O: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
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
}

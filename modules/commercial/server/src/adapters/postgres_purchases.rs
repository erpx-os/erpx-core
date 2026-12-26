use crate::{
    application::purchases::{
        CapabilityAccess, CompanyPurchaseAdmissionPort, CompanyPurchaseFacts,
        CompanyPurchaseReadPort, PurchaseRequest, validate_purchase_request,
    },
    domain::company_access::{CompanyCapabilityAdmission, CompanyPurchaseAdmission},
    domain::packages::{CommercialCatalogue, CompanyPackageGrant, CompanyPackageHistoryRight},
    domain::purchase_wire_revision::purchase_wire_revision,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Existing writer/settlement lock-order fence, not a purchase or Identity proof.
/// Acquire alongside other owner source locks before the first Holding snapshot.
pub async fn lock_commercial_authority_sources(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCIAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    sqlx::query(
        "LOCK TABLE company_package_grants,company_package_history_rights IN ROW EXCLUSIVE MODE",
    )
    .execute(connection)
    .await?;
    Ok(())
}

/// Require the conflict coverage of the existing ROW EXCLUSIVE fence on both
/// tables without acquiring or upgrading a lock. SHARE UPDATE EXCLUSIVE also
/// conflicts with every mode blocked by ROW EXCLUSIVE. A plain SHARE lock does
/// not conflict with another SHARE lock and is therefore insufficient here.
/// This does not prove lock timing, purchase, or personal authority.
pub async fn require_commercial_authority_sources_held(
    connection: &mut PgConnection,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCIAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    let held:bool=sqlx::query_scalar("SELECT count(DISTINCT relation)=2 FROM pg_locks WHERE pid=pg_backend_pid() AND locktype='relation' AND relation IN ('company_package_grants'::regclass,'company_package_history_rights'::regclass) AND granted AND mode IN ('RowExclusiveLock','ShareUpdateExclusiveLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock')").fetch_one(connection).await?;
    if !held {
        return Err(PersistenceError::new("COMMERCIAL_AUTHORITY_LOCKS_REQUIRED").into());
    }
    Ok(())
}

/// Current Commercial evidence only. It supplies no personal, record or release
/// authority. All inspection/retention remains in the caller's owner transaction.
pub struct PgCompanyPurchaseReader<'c> {
    holding_id: HoldingId,
    company_id: CompanyId,
    connection: &'c mut PgConnection,
    catalogue: &'c CommercialCatalogue,
}

#[derive(Clone)]
pub struct PurchaseWitness {
    holding_id: HoldingId,
    company_id: CompanyId,
    request: PurchaseRequest,
    transaction: (String, i32, String),
    revision: String,
    token: String,
}
impl PurchaseWitness {
    pub fn as_str(&self) -> &str {
        &self.token
    }
}
pub struct PurchaseInspection {
    pub access: Vec<CapabilityAccess>,
    pub revision: String,
    pub witness: PurchaseWitness,
}

/// Presentation revision and native proof derived from the same guarded facts.
/// The proof is transaction-bound; the wire value itself grants no authority.
pub struct PurchasePresentationInspection {
    inspection: PurchaseInspection,
    wire_revision: String,
}
impl PurchasePresentationInspection {
    pub fn inspection(&self) -> &PurchaseInspection {
        &self.inspection
    }
    pub fn wire_revision(&self) -> &str {
        &self.wire_revision
    }
}
impl PurchaseInspection {
    /// A source witness also exists for an observed denial. Call this before
    /// owner effects and after retention; the witness alone never grants work.
    pub fn require_allowed(&self) -> Result<&PurchaseWitness, BusinessError> {
        if let Some(denied) = self.access.iter().find(|access| !access.allowed_by_mode) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                denied.decision.code.as_code(),
                "The Company purchase does not permit this capability purpose.",
            ));
        }
        Ok(&self.witness)
    }

    /// Project a read-only admission response. The transaction witness is
    /// deliberately omitted because a response cannot be revalidated later.
    pub fn admission(
        &self,
        company: &CompanyId,
        observed_at: TimestampMillis,
    ) -> CompanyPurchaseAdmission {
        CompanyPurchaseAdmission {
            company_id: company.as_str().to_owned(),
            revision: self.revision.clone(),
            observed_at: observed_at.get(),
            access: self
                .access
                .iter()
                .map(|access| CompanyCapabilityAdmission {
                    capability: access.capability.clone(),
                    purpose: access.purpose,
                    decision: access.decision,
                    allowed_by_mode: access.allowed_by_mode,
                })
                .collect(),
        }
    }
}

impl<'c> PgCompanyPurchaseReader<'c> {
    pub fn new(
        holding_id: HoldingId,
        company_id: CompanyId,
        connection: &'c mut PgConnection,
        catalogue: &'c CommercialCatalogue,
    ) -> Self {
        Self {
            holding_id,
            company_id,
            connection,
            catalogue,
        }
    }
    pub async fn inspect(
        &mut self,
        request: &PurchaseRequest,
        now: TimestampMillis,
    ) -> Result<PurchaseInspection, Error> {
        validate_purchase_request(request)?;
        let transaction = self.transaction().await?;
        let company = self.company_id.clone();
        let facts = self.read(&company).await?;
        let revision = self.revision(&facts, now)?;
        let access = request
            .capabilities
            .iter()
            .map(|capability| {
                let decision = self.catalogue.purchased_capability(
                    &facts.grants,
                    self.company_id.as_str(),
                    capability,
                    request.purpose,
                    now.get(),
                    &facts.history,
                );
                CapabilityAccess {
                    capability: capability.clone(),
                    purpose: request.purpose,
                    decision,
                    allowed_by_mode: request.mode.permits(decision),
                }
            })
            .collect();
        let token = token(
            &self.holding_id,
            &self.company_id,
            request,
            &transaction,
            &revision,
        )?;
        Ok(PurchaseInspection {
            access,
            revision: revision.clone(),
            witness: PurchaseWitness {
                holding_id: self.holding_id.clone(),
                company_id: self.company_id.clone(),
                request: request.clone(),
                transaction,
                revision,
                token,
            },
        })
    }
    pub async fn revalidate(
        &mut self,
        witness: &PurchaseWitness,
        now: TimestampMillis,
    ) -> Result<PurchaseInspection, Error> {
        if witness.holding_id != self.holding_id
            || witness.company_id != self.company_id
            || witness.transaction != self.transaction().await?
        {
            return Err(changed().into());
        }
        let current = self.inspect(&witness.request, now).await?;
        if current.revision != witness.revision || current.witness.token != witness.token {
            return Err(changed().into());
        }
        Ok(current)
    }
    async fn transaction(&mut self) -> Result<(String, i32, String), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("COMMERCIAL_OWNER_TRANSACTION_REQUIRED").into());
        }
        let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?;
        if isolation != "serializable" {
            return Err(PersistenceError::new("COMMERCIAL_SERIALIZABLE_REQUIRED").into());
        }
        let row=sqlx::query("SELECT current_database() AS db,pg_backend_pid() AS pid,pg_current_xact_id()::text AS tx").fetch_one(&mut *self.connection).await?;
        Ok((row.try_get("db")?, row.try_get("pid")?, row.try_get("tx")?))
    }
    fn revision(
        &self,
        facts: &CompanyPurchaseFacts,
        now: TimestampMillis,
    ) -> Result<String, Error> {
        // Clock ticks alone do not invalidate evidence. Started/expiry/retention
        // boundaries do, even when no grant writer changed a row.
        let phases = facts
            .grants
            .iter()
            .map(|g| {
                if g.starts_at > now.get() {
                    "future"
                } else if g.ends_at.is_some_and(|end| end <= now.get()) {
                    "expired"
                } else {
                    "current"
                }
            })
            .collect::<Vec<_>>();
        let retained = facts
            .history
            .iter()
            .map(|h| h.retained_at <= now.get())
            .collect::<Vec<_>>();
        let bytes = serde_json::to_vec(&(
            "commercial-native/v1",
            self.company_id.as_str(),
            self.catalogue.definitions(),
            facts,
            phases,
            retained,
        ))
        .map_err(|_| PersistenceError::new("COMMERCIAL_REVISION_ENCODING"))?;
        Ok(hex::encode(Sha256::digest(bytes)))
    }
}

impl CompanyPurchaseReadPort for PgCompanyPurchaseReader<'_> {
    type Error = Error;
    async fn read(&mut self, company: &CompanyId) -> Result<CompanyPurchaseFacts, Error> {
        if company != &self.company_id {
            return Err(changed().into());
        }
        self.transaction().await?;
        lock_commercial_authority_sources(self.connection).await?;
        let company_key = format!("commercial.package:company:{}", company.as_str());
        let acquired: bool =
            sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1,0))")
                .bind(&company_key)
                .fetch_one(&mut *self.connection)
                .await?;
        if !acquired {
            // The caller's snapshot predates the writer that currently owns
            // the Company fence. Waiting would retain that pre-insert snapshot
            // and silently return empty facts after the writer commits, so the
            // read fails closed as a retryable serialization failure instead.
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(&company_key)
                .execute(&mut *self.connection)
                .await?;
            return Err(PersistenceError::serialization_failure(
                "COMMERCIAL_PURCHASE_SNAPSHOT_STALE",
            )
            .into());
        }
        // Tuple locks preserve40001 if a revocation committed after an earlier
        // owner snapshot while this transaction awaited its Company fence.
        let rows=sqlx::query("SELECT company_id,package_id,package_version::bigint AS package_version,state,starts_at,ends_at,version::bigint AS version,reason,evidence FROM company_package_grants WHERE company_id=$1 ORDER BY package_id FOR SHARE").bind(company.as_str()).fetch_all(&mut *self.connection).await?;
        let grants = rows
            .into_iter()
            .map(|r| {
                Ok(CompanyPackageGrant {
                    company_id: r.try_get("company_id")?,
                    package_id: r.try_get("package_id")?,
                    package_version: r.try_get("package_version")?,
                    state: r.try_get("state")?,
                    starts_at: r.try_get("starts_at")?,
                    ends_at: r.try_get("ends_at")?,
                    version: r.try_get("version")?,
                    reason: r.try_get("reason")?,
                    evidence: r.try_get("evidence")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        let rows=sqlx::query("SELECT company_id,package_id,package_version::bigint AS package_version,source_grant_version::bigint AS source_grant_version,source_event_id,retained_at FROM company_package_history_rights WHERE company_id=$1 ORDER BY package_id,package_version FOR SHARE").bind(company.as_str()).fetch_all(&mut *self.connection).await?;
        let history = rows
            .into_iter()
            .map(|r| {
                Ok(CompanyPackageHistoryRight {
                    company_id: r.try_get("company_id")?,
                    package_id: r.try_get("package_id")?,
                    package_version: r.try_get("package_version")?,
                    source_grant_version: r.try_get("source_grant_version")?,
                    source_event_id: r.try_get("source_event_id")?,
                    retained_at: r.try_get("retained_at")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        Ok(CompanyPurchaseFacts { grants, history })
    }
}

impl CompanyPurchaseAdmissionPort for PgCompanyPurchaseReader<'_> {
    type Error = Error;

    async fn inspect_admission(
        &mut self,
        request: &PurchaseRequest,
        now: TimestampMillis,
    ) -> Result<CompanyPurchaseAdmission, Error> {
        let inspection = self.inspect(request, now).await?;
        Ok(inspection.admission(&self.company_id, now))
    }
}

fn token(
    holding: &HoldingId,
    company: &CompanyId,
    request: &PurchaseRequest,
    transaction: &(String, i32, String),
    revision: &str,
) -> Result<String, Error> {
    let bytes = serde_json::to_vec(&(
        holding.as_str(),
        company.as_str(),
        &request.capabilities,
        request.purpose,
        request.mode,
        transaction,
        revision,
    ))
    .map_err(|_| PersistenceError::new("COMMERCIAL_WITNESS_ENCODING"))?;
    Ok(hex::encode(Sha256::digest(bytes)))
}
fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "COMMERCIAL_PURCHASE_CHANGED",
        "The current purchase source or transaction changed.",
    )
}

/// Writer-capable Commercial fence. The coordinator must acquire it before
/// the first snapshot and in a globally reviewed lock order. It grants neither
/// purchase nor actor authority.
pub struct PurchaseWriteLockPreparation<'a> {
    connection: &'a mut PgConnection,
}
pub struct PurchaseWriteSourceLocks {
    transaction: (String, i32, String, String),
}

pub async fn lock_purchase_write_sources(
    connection: &mut PgConnection,
) -> Result<PurchaseWriteLockPreparation<'_>, Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCIAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    sqlx::query("LOCK TABLE company_package_grants,company_package_history_rights IN SHARE ROW EXCLUSIVE MODE NOWAIT")
        .execute(&mut *connection).await.map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(PurchaseWriteLockPreparation { connection })
}
impl PurchaseWriteLockPreparation<'_> {
    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }
    /// Bind after all remaining pre-snapshot utility locks have been acquired.
    pub async fn bind(self) -> Result<PurchaseWriteSourceLocks, Error> {
        bind_purchase_write_sources(self.connection).await
    }
}
/// Bind an already-held writer-capable fence without acquiring or upgrading it.
/// The trusted outer coordinator must have taken it before the first snapshot
/// and must prevent release/reacquisition within the retained unit; lock
/// presence alone cannot prove either condition. This grants no authority.
pub async fn bind_purchase_write_sources(
    connection: &mut PgConnection,
) -> Result<PurchaseWriteSourceLocks, Error> {
    Ok(PurchaseWriteSourceLocks {
        transaction: purchase_write_unit(connection).await?,
    })
}
impl PurchaseWriteSourceLocks {
    pub async fn require_current(&self, connection: &mut PgConnection) -> Result<(), Error> {
        if purchase_write_unit(connection).await? != self.transaction {
            return Err(changed().into());
        }
        Ok(())
    }
}
async fn purchase_write_unit(c: &mut PgConnection) -> Result<(String, i32, String, String), Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("COMMERCIAL_SERIALIZABLE_REQUIRED").into());
    }
    let held: bool = sqlx::query_scalar("SELECT count(DISTINCT relation)=2 FROM pg_locks WHERE pid=pg_backend_pid() AND locktype='relation' AND granted AND mode IN ('ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock') AND relation IN ('company_package_grants'::regclass,'company_package_history_rights'::regclass)").fetch_one(&mut *c).await?;
    if !held {
        return Err(PersistenceError::new("COMMERCIAL_WRITE_LOCKS_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}

/// A trusted caller starts this utility-only lock preparation before any
/// Holding snapshot. PostgreSQL does not expose proof that a prior snapshot
/// was absent; composition must enforce this ordering.
pub struct PurchaseReadLockPreparation<'a> {
    connection: &'a mut PgConnection,
}
pub struct PurchaseReadSourceLocks {
    transaction: (String, i32, String),
}
impl PurchaseReadLockPreparation<'_> {
    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }
    /// Bind only after every other source lock has been acquired.
    pub async fn bind(self) -> Result<PurchaseReadSourceLocks, Error> {
        bind_purchase_read_sources(self.connection).await
    }
}
/// Bind an already-acquired SHARE-or-stronger fence in a trusted preparation.
/// Like `lock_purchase_read_sources`, the caller must acquire the fence before
/// any snapshot; PostgreSQL cannot attest that ordering after the fact.
pub async fn bind_purchase_read_sources(
    connection: &mut PgConnection,
) -> Result<PurchaseReadSourceLocks, Error> {
    let transaction = read_only_transaction(connection).await?;
    require_purchase_read_locks(connection).await?;
    Ok(PurchaseReadSourceLocks { transaction })
}
/// Read-only purchase fence. It never upgrades to a writer lock or takes the
/// Company advisory. NOWAIT lets the enclosing unit release earlier IAM/owner
/// locks and retry instead of waiting in an opposing lock order.
pub async fn lock_purchase_read_sources(
    connection: &mut PgConnection,
) -> Result<PurchaseReadLockPreparation<'_>, Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCIAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    sqlx::query(
        "LOCK TABLE company_package_grants,company_package_history_rights IN SHARE MODE NOWAIT",
    )
    .execute(&mut *connection)
    .await
    .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(PurchaseReadLockPreparation { connection })
}
pub(crate) async fn read_only_transaction(
    c: &mut PgConnection,
) -> Result<(String, i32, String), Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("COMMERCIAL_SERIALIZABLE_REQUIRED").into());
    }
    Ok(
        sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text")
            .fetch_one(c)
            .await?,
    )
}
pub(crate) async fn require_purchase_read_locks(c: &mut PgConnection) -> Result<(), Error> {
    let held:bool=sqlx::query_scalar("SELECT count(DISTINCT relation)=2 FROM pg_locks WHERE pid=pg_backend_pid() AND locktype='relation' AND granted AND mode IN ('ShareLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock') AND relation IN ('company_package_grants'::regclass,'company_package_history_rights'::regclass)").fetch_one(c).await?;
    if !held {
        return Err(PersistenceError::new("COMMERCIAL_PURCHASE_READ_LOCKS_REQUIRED").into());
    }
    Ok(())
}
/// Separate admission reader for a read-only guarded Company unit. The
/// existing general reader remains unchanged and is not made safe by this API.
pub struct PgReadOnlyCompanyPurchaseReader<'c, 'g> {
    inner: PgCompanyPurchaseReader<'c>,
    locks: &'g PurchaseReadSourceLocks,
}
impl<'c, 'g> PgReadOnlyCompanyPurchaseReader<'c, 'g> {
    pub fn new(
        holding: HoldingId,
        company: CompanyId,
        connection: &'c mut PgConnection,
        catalogue: &'c CommercialCatalogue,
        locks: &'g PurchaseReadSourceLocks,
    ) -> Self {
        Self {
            inner: PgCompanyPurchaseReader::new(holding, company, connection, catalogue),
            locks,
        }
    }
    async fn facts(&mut self) -> Result<CompanyPurchaseFacts, Error> {
        if read_only_transaction(self.inner.connection).await? != self.locks.transaction {
            return Err(changed().into());
        }
        require_purchase_read_locks(self.inner.connection).await?;
        let company = self.inner.company_id.as_str();
        let rows=sqlx::query("SELECT company_id,package_id,package_version::bigint AS package_version,state,starts_at,ends_at,version::bigint AS version,reason,evidence FROM company_package_grants WHERE company_id=$1 ORDER BY package_id FOR SHARE").bind(company).fetch_all(&mut *self.inner.connection).await?;
        let grants = rows
            .into_iter()
            .map(|r| {
                Ok(CompanyPackageGrant {
                    company_id: r.try_get("company_id")?,
                    package_id: r.try_get("package_id")?,
                    package_version: r.try_get("package_version")?,
                    state: r.try_get("state")?,
                    starts_at: r.try_get("starts_at")?,
                    ends_at: r.try_get("ends_at")?,
                    version: r.try_get("version")?,
                    reason: r.try_get("reason")?,
                    evidence: r.try_get("evidence")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        let rows=sqlx::query("SELECT company_id,package_id,package_version::bigint AS package_version,source_grant_version::bigint AS source_grant_version,source_event_id,retained_at FROM company_package_history_rights WHERE company_id=$1 ORDER BY package_id,package_version FOR SHARE").bind(company).fetch_all(&mut *self.inner.connection).await?;
        let history = rows
            .into_iter()
            .map(|r| {
                Ok(CompanyPackageHistoryRight {
                    company_id: r.try_get("company_id")?,
                    package_id: r.try_get("package_id")?,
                    package_version: r.try_get("package_version")?,
                    source_grant_version: r.try_get("source_grant_version")?,
                    source_event_id: r.try_get("source_event_id")?,
                    retained_at: r.try_get("retained_at")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        Ok(CompanyPurchaseFacts { grants, history })
    }
    fn inspect_facts(
        &self,
        request: &PurchaseRequest,
        now: TimestampMillis,
        facts: &CompanyPurchaseFacts,
    ) -> Result<PurchaseInspection, Error> {
        let revision = self.inner.revision(facts, now)?;
        let access = request
            .capabilities
            .iter()
            .map(|capability| {
                let decision = self.inner.catalogue.purchased_capability(
                    &facts.grants,
                    self.inner.company_id.as_str(),
                    capability,
                    request.purpose,
                    now.get(),
                    &facts.history,
                );
                CapabilityAccess {
                    capability: capability.clone(),
                    purpose: request.purpose,
                    decision,
                    allowed_by_mode: request.mode.permits(decision),
                }
            })
            .collect();
        let token = token(
            &self.inner.holding_id,
            &self.inner.company_id,
            request,
            &self.locks.transaction,
            &revision,
        )?;
        Ok(PurchaseInspection {
            access,
            revision: revision.clone(),
            witness: PurchaseWitness {
                holding_id: self.inner.holding_id.clone(),
                company_id: self.inner.company_id.clone(),
                request: request.clone(),
                transaction: self.locks.transaction.clone(),
                revision,
                token,
            },
        })
    }
    pub async fn inspect(
        &mut self,
        request: &PurchaseRequest,
        now: TimestampMillis,
    ) -> Result<PurchaseInspection, Error> {
        validate_purchase_request(request)?;
        let facts = self.facts().await?;
        self.inspect_facts(request, now, &facts)
    }
    /// Disabled mode has no purchase presentation snapshot. Its callers must
    /// follow the trusted disabled contract instead of manufacturing a hash.
    pub async fn inspect_presentation(
        &mut self,
        request: &PurchaseRequest,
        now: TimestampMillis,
    ) -> Result<PurchasePresentationInspection, Error> {
        validate_purchase_request(request)?;
        if request.mode == crate::domain::packages::PackageEnforcementMode::Disabled {
            return Err(BusinessError::invalid(
                "COMMERCIAL_PRESENTATION_MODE_INVALID",
                "Disabled purchase mode has no presentation revision.",
            )
            .into());
        }
        let facts = self.facts().await?;
        let inspection = self.inspect_facts(request, now, &facts)?;
        let wire_revision = purchase_wire_revision(
            self.inner.company_id.as_str(),
            &facts.grants,
            &facts.history,
            now,
        )?;
        Ok(PurchasePresentationInspection {
            inspection,
            wire_revision,
        })
    }
    /// Revalidate both the native token and presentation phase/source in the
    /// same unit; an observed denial remains a denial, not an authorization.
    pub async fn revalidate_presentation(
        &mut self,
        previous: &PurchasePresentationInspection,
        now: TimestampMillis,
    ) -> Result<PurchasePresentationInspection, Error> {
        let witness = &previous.inspection.witness;
        if witness.holding_id != self.inner.holding_id
            || witness.company_id != self.inner.company_id
            || witness.transaction != self.locks.transaction
        {
            return Err(changed().into());
        }
        let current = self.inspect_presentation(&witness.request, now).await?;
        if current.inspection.revision != witness.revision
            || current.inspection.witness.token != witness.token
            || current.wire_revision != previous.wire_revision
        {
            return Err(changed().into());
        }
        Ok(current)
    }
    pub async fn revalidate(
        &mut self,
        witness: &PurchaseWitness,
        now: TimestampMillis,
    ) -> Result<PurchaseInspection, Error> {
        if witness.holding_id != self.inner.holding_id
            || witness.company_id != self.inner.company_id
            || witness.transaction != self.locks.transaction
        {
            return Err(changed().into());
        }
        let current = self.inspect(&witness.request, now).await?;
        if current.revision != witness.revision || current.witness.token != witness.token {
            return Err(changed().into());
        }
        Ok(current)
    }
}

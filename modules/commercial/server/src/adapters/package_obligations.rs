use crate::domain::owner_read::{SETTLEMENT_SOURCES, statement};
use crate::domain::package_obligations::{
    MAX_SAFE_INTEGER, PackageObligationInput, PackageObligationObservation,
    package_obligation_modules, suffixed, validate_observation,
};
use crate::domain::packages::CommercialCatalogue;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, UserId,
};
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageSettlementActor {
    pub company_id: CompanyId,
    pub holding_id: HoldingId,
    pub user_id: UserId,
    pub assignment_id: AssignmentId,
}

pub struct PackageSettlementSourceLock {
    company_id: String,
    actor: Option<PackageSettlementActor>,
    live: AtomicBool,
}

impl PackageSettlementSourceLock {
    pub fn company_id(&self) -> &str {
        &self.company_id
    }

    pub fn actor(&self) -> Option<&PackageSettlementActor> {
        self.actor.as_ref()
    }

    pub fn is_live(&self) -> bool {
        self.live.load(Ordering::SeqCst)
    }

    fn invalidate(&self) {
        self.live.store(false, Ordering::SeqCst);
    }
}

pub struct SettlementSource<'a> {
    pub company_id: &'a str,
    pub actor: Option<&'a PackageSettlementActor>,
}

pub trait PackageObligationSourceLock: Send + Sync {
    fn lock_sources<'a>(
        &'a self,
        lock: &'a PackageSettlementSourceLock,
        connection: &'a mut PgConnection,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;
}

pub trait PackageObligationReader: Send + Sync {
    fn read_obligations<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        input: &'a PackageObligationInput,
        module_id: &'a str,
    ) -> Pin<
        Box<dyn Future<Output = Result<PackageObligationObservation, Error>> + Send + 'a>,
    >;
}

#[derive(Clone, Debug)]
pub struct PackageObligationReport {
    pub total: i64,
    pub observations: Vec<PackageObligationObservation>,
}

pub fn settlement_sources_required() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "PACKAGE_SETTLEMENT_SOURCES_REQUIRED",
        "PACKAGE_SETTLEMENT_SOURCES_REQUIRED",
    )
    .into()
}

pub fn settlement_actor_company_required() -> Error {
    BusinessError::invalid(
        "PACKAGE_SETTLEMENT_ACTOR_COMPANY_REQUIRED",
        "PACKAGE_SETTLEMENT_ACTOR_COMPANY_REQUIRED",
    )
    .into()
}

pub fn settlement_source_lock_required() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "PACKAGE_SETTLEMENT_SOURCE_LOCK_REQUIRED",
        "PACKAGE_SETTLEMENT_SOURCE_LOCK_REQUIRED",
    )
    .into()
}

pub fn native_service_package_required() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "NATIVE_SERVICE_PACKAGE_REQUIRED",
        "NATIVE_SERVICE_PACKAGE_REQUIRED",
    )
    .into()
}

pub fn package_grant_required() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "PACKAGE_GRANT_REQUIRED",
        "PACKAGE_GRANT_REQUIRED",
    )
    .into()
}

pub fn package_obligation_reader_required(module_id: &str) -> Error {
    suffixed(
        "PACKAGE_OBLIGATION_READER_REQUIRED",
        module_id,
        FailureKind::Conflict,
    )
    .into()
}

pub fn invalid_package_obligation_total() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "INVALID_PACKAGE_OBLIGATION_TOTAL",
        "INVALID_PACKAGE_OBLIGATION_TOTAL",
    )
    .into()
}

pub fn package_settlement_source(
    lock: &PackageSettlementSourceLock,
) -> Result<SettlementSource<'_>, Error> {
    if !lock.is_live() {
        return Err(settlement_source_lock_required());
    }
    Ok(SettlementSource {
        company_id: lock.company_id(),
        actor: lock.actor(),
    })
}

pub fn settlement_lock_sql() -> Result<&'static str, Error> {
    statement(SETTLEMENT_SOURCES).ok_or_else(|| {
        PersistenceError::new("COMMERCIAL_SETTLEMENT_SOURCES_UNAVAILABLE").into()
    })
}

async fn require_serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCIAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("COMMERCIAL_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub fn validate_settlement_request(
    company_id: &str,
    source_count: usize,
    actor: Option<&PackageSettlementActor>,
) -> Result<(), Error> {
    if company_id.is_empty() || source_count == 0 {
        return Err(settlement_sources_required());
    }
    if actor.is_some_and(|actor| actor.company_id.as_str() != company_id) {
        return Err(settlement_actor_company_required());
    }
    Ok(())
}

pub fn total_from_observations(
    input: &PackageObligationInput,
    module_ids: &[&str],
    observations: &[PackageObligationObservation],
) -> Result<i64, Error> {
    let mut total: i64 = 0;
    for (index, module_id) in module_ids.iter().enumerate() {
        let observation = observations
            .get(index)
            .ok_or_else(|| package_obligation_reader_required(module_id))?;
        validate_observation(input, module_id, observation).map_err(Error::from)?;
        total = total
            .checked_add(observation.outstanding)
            .filter(|sum| *sum <= MAX_SAFE_INTEGER)
            .ok_or_else(invalid_package_obligation_total)?;
    }
    Ok(total)
}

pub async fn with_package_settlement_sources<'a, F, Fut, T>(
    connection: &'a mut PgConnection,
    company_id: &str,
    sources: &[&dyn PackageObligationSourceLock],
    actor: Option<&PackageSettlementActor>,
    run: F,
) -> Result<T, Error>
where
    F: FnOnce(&'a mut PgConnection) -> Fut,
    Fut: Future<Output = Result<T, Error>> + Send + 'a,
{
    validate_settlement_request(company_id, sources.len(), actor)?;
    require_serializable(connection).await?;
    sqlx::query(sqlx::AssertSqlSafe(settlement_lock_sql()?))
        .execute(&mut *connection)
        .await?;
    let lock = PackageSettlementSourceLock {
        company_id: company_id.to_owned(),
        actor: actor.cloned(),
        live: AtomicBool::new(true),
    };
    let locked = async {
        for source in sources {
            source.lock_sources(&lock, connection).await?;
        }
        Ok::<(), Error>(())
    }
    .await;
    lock.invalidate();
    locked?;
    run(connection).await
}

pub async fn read_package_obligations(
    connection: &mut PgConnection,
    catalogue: &CommercialCatalogue,
    input: &PackageObligationInput,
    readers: &BTreeMap<&str, &dyn PackageObligationReader>,
) -> Result<PackageObligationReport, Error> {
    let modules = package_obligation_modules(
        catalogue,
        &input.package_id,
        input.package_version,
    )
    .map_err(Error::from)?;
    let mut observations = Vec::with_capacity(modules.len());
    let mut total: i64 = 0;
    for module_id in modules {
        let reader = readers
            .get(module_id)
            .ok_or_else(|| package_obligation_reader_required(module_id))?;
        let observation = reader.read_obligations(connection, input, module_id).await?;
        validate_observation(input, module_id, &observation).map_err(Error::from)?;
        total = total
            .checked_add(observation.outstanding)
            .filter(|sum| *sum <= MAX_SAFE_INTEGER)
            .ok_or_else(invalid_package_obligation_total)?;
        observations.push(observation);
    }
    Ok(PackageObligationReport {
        total,
        observations,
    })
}

pub async fn owner_package_obligations(
    connection: &mut PgConnection,
    catalogue: &CommercialCatalogue,
    company_id: &str,
    package_id: &str,
    now: i64,
    readers: &BTreeMap<&str, &dyn PackageObligationReader>,
) -> Result<i64, Error> {
    if matches!(package_id, "service" | "service-parts-assets") {
        return Err(native_service_package_required());
    }
    if !connection.is_in_transaction() {
        return Err(settlement_source_lock_required());
    }
    let version: Option<i64> = sqlx::query_scalar(
        "SELECT package_version::bigint FROM company_package_grants WHERE company_id=$1 AND package_id=$2",
    )
    .bind(company_id)
    .bind(package_id)
    .fetch_optional(&mut *connection)
    .await?;
    let package_version = version.ok_or_else(package_grant_required)?;
    let input = PackageObligationInput {
        company_id: company_id.to_owned(),
        package_id: package_id.to_owned(),
        package_version,
        now,
    };
    Ok(read_package_obligations(connection, catalogue, &input, readers)
        .await?
        .total)
}

#[allow(dead_code)]
fn assert_row_shape(row: &sqlx::postgres::PgRow) -> Result<(), Error> {
    let _: i64 = row.try_get("package_version").map_err(Error::from)?;
    Ok(())
}

//! PostgreSQL executor for the PMS production feature-availability
//! decisions (`adapters/feature-availability.ts` + the retained
//! `createFeatureAvailability` application order).
//!
//! The pure cores in `super::feature_availability` plan and decide;
//! this module executes their statements and performs their lazy
//! reads on the caller's already-open connection, in retained
//! order:
//!
//! * `productionFeatureGuard` statements (`lock FOR SHARE` on the
//!   rollout row, then the `command_assertions` INSERT whose
//!   `CHECK (ok = 1)` makes a false condition fail the unit) run
//!   sequentially via [`PgFeatureAvailability::execute_statements`];
//!   the lock/INSERT pair requires an open transaction, exactly as
//!   the scheduled-legal lock precedent refuses outside one.
//! * `engineering(companyId)` is the retained
//!   `isolatedEngineeringVerification` read: the sealed-attestation
//!   predicate rendered for the `?` company expression, `FALSE`
//!   short-circuits to `false`, otherwise one `SELECT 1 WHERE …`
//!   probe on this connection.
//! * `enabled(companyId, modules?)` / `active(companyId, moduleId)`
//!   execute the registered dynamic plans
//!   (`PMS_RD_ROLLOUT_ENABLED[_MODULES]` / `PMS_RD_ROLLOUT_ACTIVE`)
//!   verbatim through `plan_dynamic_read` — only the `?` markers are
//!   renumbered to `$n`, as in `pms_work`.
//! * The composed asserts sequence the reads exactly as TS: route
//!   (env/method → engineering → destination gate → enabled) and
//!   module (oasis → env → engineering-if-applies → active), using
//!   the pure cores for every decision.
//!
//! Decision failures map through
//! [`feature_availability_business_error`] (403 → `Forbidden`,
//! 503 → `Unavailable`, code/message preserved); database failures
//! stay `Persistence`. Nothing here opens or commits a transaction.
use crate::adapters::feature_availability::{
    FeatureAvailabilityError, ProductionFeatureStatement, ProductionRouteGate,
    assert_production_feature_route_with, assert_production_module_enabled_with_oasis,
    enabled_production_modules_with, engineering_applies, is_release_module,
    oasis_demo_staging_enabled, production_feature_guard, production_feature_guard_with,
    production_route_gate,
};
use crate::adapters::native_read_dynamic::{
    PMS_RD_ROLLOUT_ACTIVE, PMS_RD_ROLLOUT_ENABLED, PMS_RD_ROLLOUT_ENABLED_MODULES,
    plan_dynamic_read,
};
use erpx_platform_administration_server::public::engineering_verification::engineering_verification_predicate;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

/// Executor error surface: business refusals stay business
/// (decision codes preserved), database failures stay persistence.
pub type PgFeatureAvailabilityError = PgTransactionError<BusinessError>;

type Error = PgFeatureAvailabilityError;

/// Map a pure `FeatureAvailabilityError` decision onto the crate's
/// business-error surface: 403 → `Forbidden`, 503 → `Unavailable`,
/// code and message preserved 1:1.
pub fn feature_availability_business_error(error: &FeatureAvailabilityError) -> BusinessError {
    let kind = if error.status == 503 {
        FailureKind::Unavailable
    } else {
        FailureKind::Forbidden
    };
    BusinessError::new(kind, error.code, error.message)
}

fn decision<T>(result: Result<T, FeatureAvailabilityError>) -> Result<T, Error> {
    result.map_err(|error| Error::from(feature_availability_business_error(&error)))
}

fn unavailable() -> Error {
    Error::from(feature_availability_business_error(
        &FeatureAvailabilityError::UNAVAILABLE,
    ))
}

/// Convert a planned statement's `?` markers to Postgres `$n`
/// binds, in placeholder order (the `pms_work` precedent). Planned
/// statements here contain no literal `?` beyond their markers.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", index + 1));
            out.push_str(chunk);
        }
    }
    out
}

fn bind<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &'q [Value],
) -> Result<sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>, Error> {
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Null => query.bind(None::<&str>),
            _ => return Err(unavailable()),
        };
    }
    Ok(query)
}

fn text_values(values: &[&str]) -> Vec<Value> {
    values
        .iter()
        .map(|value| Value::String((*value).to_owned()))
        .collect()
}

/// Owner-side feature-availability repository bound to the caller's
/// connection (the TS `FeatureAvailabilityRepository` port:
/// `engineering` / `enabled` / `active`, plus the production guard
/// executor). The caller owns the unit: guard execution requires an
/// open transaction; reads run on the connection as-is.
pub struct PgFeatureAvailability<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgFeatureAvailability<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    fn require_transaction(&self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("PMS_FEATURE_GUARD_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    /// Execute planned guard statements in order on this
    /// connection. An empty plan (outside production) is a no-op
    /// and needs no transaction; any lock/INSERT pair requires one.
    pub async fn execute_statements(
        &mut self,
        statements: &[ProductionFeatureStatement],
    ) -> Result<(), Error> {
        if statements.is_empty() {
            return Ok(());
        }
        self.require_transaction()?;
        for statement in statements {
            bind(
                sqlx::query(AssertSqlSafe(positional(&statement.sql))),
                &statement.values,
            )?
            .execute(&mut *self.connection)
            .await?;
        }
        Ok(())
    }

    /// `productionFeatureGuard(key, companyId, moduleId)` planned
    /// and executed (lock, then assertion INSERT) in TS order.
    pub async fn execute_production_feature_guard(
        &mut self,
        key: &str,
        company_id: &str,
        module_id: &str,
    ) -> Result<(), Error> {
        execute_production_feature_guard(self.connection, key, company_id, module_id).await
    }

    /// Explicit-plan core of the guard executor (production flag,
    /// engineering predicate and artifact supplied, as in the pure
    /// `production_feature_guard_with`).
    pub async fn execute_production_feature_guard_with(
        &mut self,
        key: &str,
        company_id: &str,
        module_id: &str,
        production: bool,
        engineering: &str,
        artifact: &str,
    ) -> Result<(), Error> {
        let statements = decision(production_feature_guard_with(
            key,
            company_id,
            module_id,
            production,
            engineering,
            artifact,
        ))?;
        self.execute_statements(&statements).await
    }

    /// Retained `isolatedEngineeringVerification(connection,
    /// companyId)`: `FALSE` predicate is `false` with no read,
    /// otherwise the single guarded probe decides.
    pub async fn engineering(&mut self, company_id: &str) -> Result<bool, Error> {
        isolated_engineering_verification(self.connection, company_id).await
    }

    /// Retained `enabled(companyId, modules?)` read: the registered
    /// rollout-enabled plan verbatim, module-id rows in plan order.
    /// `modules: Some(..)` selects the closed-list variant exactly
    /// as TS (callers pass the route gate's non-empty module list).
    pub async fn enabled(
        &mut self,
        company_id: &str,
        modules: Option<&[&str]>,
    ) -> Result<Vec<String>, Error> {
        rollout_enabled_modules(self.connection, company_id, modules).await
    }

    /// Retained `active(companyId, moduleId)` read: the registered
    /// rollout-active plan verbatim, present-row decides.
    pub async fn active(&mut self, company_id: &str, module_id: &str) -> Result<bool, Error> {
        rollout_active(self.connection, company_id, module_id).await
    }

    /// `assertProductionFeatureRoute` with the TS read order:
    /// env/method early return (no reads), engineering, destination
    /// gate, enabled-modules read only when the gate needs it.
    /// `environment`/`deployment` mirror `NODE_ENV` /
    /// `ERPX_ENVIRONMENT`.
    pub async fn assert_production_feature_route(
        &mut self,
        company_id: &str,
        destination: &str,
        method: &str,
        environment: Option<&str>,
        deployment: Option<&str>,
    ) -> Result<(), Error> {
        if environment != Some("production") || matches!(method, "GET" | "HEAD" | "OPTIONS") {
            return Ok(());
        }
        let engineering = self.engineering(company_id).await?;
        match decision(production_route_gate(
            environment,
            deployment,
            method,
            destination,
            engineering,
        ))? {
            ProductionRouteGate::Allowed => Ok(()),
            ProductionRouteGate::NeedsEnabledModules(modules) => {
                let enabled = self.enabled(company_id, Some(&modules)).await?;
                decision(assert_production_feature_route_with(
                    environment,
                    deployment,
                    method,
                    destination,
                    engineering,
                    !enabled.is_empty(),
                ))
            }
        }
    }

    /// `assertProductionModuleEnabled` adapter order: oasis sales
    /// branch first (active read only), then env, then engineering
    /// only when it applies, then release scope, then active.
    pub async fn assert_production_module_enabled(
        &mut self,
        company_id: &str,
        module_id: &str,
        environment: Option<&str>,
        oasis_enabled: bool,
    ) -> Result<(), Error> {
        if module_id == "sales" && oasis_enabled {
            let active = self.active(company_id, module_id).await?;
            return decision(assert_production_module_enabled_with_oasis(
                environment,
                module_id,
                true,
                false,
                active,
            ));
        }
        if environment != Some("production") {
            return Ok(());
        }
        let engineering = if engineering_applies(module_id) {
            self.engineering(company_id).await?
        } else {
            false
        };
        if engineering_applies(module_id) && engineering {
            return Ok(());
        }
        if !is_release_module(module_id) {
            return decision(assert_production_module_enabled_with_oasis(
                environment,
                module_id,
                oasis_enabled,
                engineering,
                false,
            ));
        }
        let active = self.active(company_id, module_id).await?;
        decision(assert_production_module_enabled_with_oasis(
            environment,
            module_id,
            oasis_enabled,
            engineering,
            active,
        ))
    }

    /// `enabledProductionModules`: engineering companies see every
    /// registry module (no enabled read); otherwise the enabled
    /// rollout ids through the pure release filter/dedup core.
    pub async fn enabled_production_modules(
        &mut self,
        company_id: &str,
    ) -> Result<Vec<String>, Error> {
        if self.engineering(company_id).await? {
            return Ok(enabled_production_modules_with(true, &[]));
        }
        let rows = self.enabled(company_id, None).await?;
        let ids: Vec<&str> = rows.iter().map(String::as_str).collect();
        Ok(enabled_production_modules_with(false, &ids))
    }
}

/// Plan (`production_feature_guard`, process env) and execute the
/// production feature guard on `connection` in TS order. The
/// connection must be in a transaction whenever the plan is
/// non-empty (outside production the plan is empty: no-op).
pub async fn execute_production_feature_guard(
    connection: &mut PgConnection,
    key: &str,
    company_id: &str,
    module_id: &str,
) -> Result<(), Error> {
    let statements = decision(production_feature_guard(key, company_id, module_id))?;
    PgFeatureAvailability::new(connection)
        .execute_statements(&statements)
        .await
}

/// Retained `isolatedEngineeringVerification(connection, companyId)`.
pub async fn isolated_engineering_verification(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<bool, Error> {
    let predicate = engineering_verification_predicate("?");
    if predicate == "FALSE" {
        return Ok(false);
    }
    let sql = format!("SELECT 1 WHERE {predicate}");
    Ok(bind(
        sqlx::query(AssertSqlSafe(positional(&sql))),
        &text_values(&[company_id]),
    )?
    .fetch_optional(&mut *connection)
    .await?
    .is_some())
}

/// Retained `enabled(companyId, modules?)` repository read over the
/// registered `PMS_RD_ROLLOUT_ENABLED[_MODULES]` plans.
pub async fn rollout_enabled_modules(
    connection: &mut PgConnection,
    company_id: &str,
    modules: Option<&[&str]>,
) -> Result<Vec<String>, Error> {
    let mut values = vec![Value::String(company_id.to_owned())];
    let kind = match modules {
        Some(modules) => {
            values.extend(text_values(modules));
            PMS_RD_ROLLOUT_ENABLED_MODULES
        }
        None => PMS_RD_ROLLOUT_ENABLED,
    };
    let plan = plan_dynamic_read(kind, &values).ok_or_else(unavailable)?;
    let rows = bind(
        sqlx::query(AssertSqlSafe(positional(&plan.sql))),
        &plan.values,
    )?
    .fetch_all(&mut *connection)
    .await?;
    let mut ids = Vec::with_capacity(rows.len());
    for row in &rows {
        ids.push(row.try_get::<String, _>("module_id")?);
    }
    Ok(ids)
}

/// Retained `active(companyId, moduleId)` repository read over the
/// registered `PMS_RD_ROLLOUT_ACTIVE` plan.
pub async fn rollout_active(
    connection: &mut PgConnection,
    company_id: &str,
    module_id: &str,
) -> Result<bool, Error> {
    let values = text_values(&[company_id, module_id]);
    let plan = plan_dynamic_read(PMS_RD_ROLLOUT_ACTIVE, &values).ok_or_else(unavailable)?;
    Ok(bind(
        sqlx::query(AssertSqlSafe(positional(&plan.sql))),
        &plan.values,
    )?
    .fetch_optional(&mut *connection)
    .await?
    .is_some())
}

/// Process-env `assertProductionFeatureRoute` (NODE_ENV /
/// ERPX_ENVIRONMENT read at call time, as retained).
pub async fn assert_production_feature_route_pg(
    connection: &mut PgConnection,
    company_id: &str,
    destination: &str,
    method: &str,
) -> Result<(), Error> {
    let environment = std::env::var("NODE_ENV").ok();
    let deployment = std::env::var("ERPX_ENVIRONMENT").ok();
    PgFeatureAvailability::new(connection)
        .assert_production_feature_route(
            company_id,
            destination,
            method,
            environment.as_deref(),
            deployment.as_deref(),
        )
        .await
}

/// Process-env `assertProductionModuleEnabled` including the Oasis
/// sales-demo branch (oasis env read at call time, as retained).
pub async fn assert_production_module_enabled_pg(
    connection: &mut PgConnection,
    company_id: &str,
    module_id: &str,
) -> Result<(), Error> {
    let environment = std::env::var("NODE_ENV").ok();
    PgFeatureAvailability::new(connection)
        .assert_production_module_enabled(
            company_id,
            module_id,
            environment.as_deref(),
            oasis_demo_staging_enabled(),
        )
        .await
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::feature_availability::FeatureAvailabilityError as PureError;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    #[test]
    fn positional_numbers_every_placeholder_in_order() {
        assert_eq!(
            positional("SELECT 1 FROM x WHERE a=? AND b IN (?,?,?) AND c=?"),
            "SELECT 1 FROM x WHERE a=$1 AND b IN ($2,$3,$4) AND c=$5"
        );
        assert_eq!(positional("SELECT 1"), "SELECT 1");
        assert_eq!(positional("?"), "$1");
    }

    #[test]
    fn decision_errors_map_status_code_message_one_to_one() {
        for error in [
            PureError::OUTSIDE_RELEASE_SCOPES,
            PureError::ADVANCED_FINANCE,
            PureError::STATUTORY_PAYROLL,
            PureError::OUTSIDE_PILOT_COMMAND,
            PureError::NOT_ACTIVATED,
            PureError::SALES_DEMO_PILOT,
        ] {
            let mapped = feature_availability_business_error(&error);
            assert_eq!(mapped.kind, FailureKind::Forbidden, "{}", error.code);
            assert_eq!(mapped.code, error.code);
            assert_eq!(mapped.message, error.message);
            assert_eq!(error.status, 403);
        }
        let unavailable = feature_availability_business_error(&PureError::UNAVAILABLE);
        assert_eq!(unavailable.kind, FailureKind::Unavailable);
        assert_eq!(unavailable.code, "PMS_NATIVE_READ_UNAVAILABLE");
        assert_eq!(PureError::UNAVAILABLE.status, 503);
    }

    const COMPANY: &str = "company";

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        // Unbuilt artifact in this checkout: only `pilot` rollouts are
        // active (available needs an accepted release; legal needs
        // its scope acceptance), so pms=pilot is the enabled row.
        sqlx::raw_sql(
            "INSERT INTO company_feature_rollouts(company_id,module_id,rollout_state,version,reason,changed_by,changed_at) VALUES \
             ('company','pms','pilot',1,'fixture','fixture',0),\
             ('company','finance','available',1,'fixture','fixture',0),\
             ('company','legal','pilot',1,'fixture','fixture',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn guard_execution_and_lazy_reads_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let mut availability = PgFeatureAvailability::new(&mut transaction);

            // Lazy reads: unbuilt plans admit only pilot rows.
            assert!(availability.active(COMPANY, "pms").await.unwrap());
            assert!(!availability.active(COMPANY, "finance").await.unwrap());
            assert!(!availability.active(COMPANY, "legal").await.unwrap());
            assert!(!availability.active("other-company", "pms").await.unwrap());
            assert_eq!(
                availability.enabled(COMPANY, None).await.unwrap(),
                ["pms"]
            );
            assert_eq!(
                availability
                    .enabled(COMPANY, Some(&["pms", "finance"]))
                    .await
                    .unwrap(),
                ["pms"]
            );
            assert!(availability
                .enabled("other-company", None)
                .await
                .unwrap()
                .is_empty());
            // No sealed engineering env in the test process.
            assert!(!availability.engineering(COMPANY).await.unwrap());
            assert_eq!(
                availability.enabled_production_modules(COMPANY).await.unwrap(),
                ["pms"]
            );

            // Module assert with explicit production env: active row
            // admits, missing row refuses NOT_ACTIVATED (403 business).
            availability
                .assert_production_module_enabled(COMPANY, "pms", Some("production"), false)
                .await
                .unwrap();
            let error = availability
                .assert_production_module_enabled(COMPANY, "finance", Some("production"), false)
                .await
                .unwrap_err();
            match error {
                Error::Business(business) => {
                    assert_eq!(business.code, "FEATURE_COMING_SOON");
                    assert_eq!(business.kind, FailureKind::Forbidden);
                }
                other => panic!("expected business refusal, got {other:?}"),
            }
            // Non-production short-circuits before any read.
            availability
                .assert_production_module_enabled(COMPANY, "finance", None, false)
                .await
                .unwrap();
            // Route assert: enabled gate admits pos via pms? No —
            // pos destination needs the pos module; finance needs
            // finance (inactive unbuilt) and refuses; pms admits.
            availability
                .assert_production_feature_route(
                    COMPANY,
                    "pms",
                    "POST",
                    Some("production"),
                    None,
                )
                .await
                .unwrap();
            let error = availability
                .assert_production_feature_route(
                    COMPANY,
                    "finance",
                    "POST",
                    Some("production"),
                    None,
                )
                .await
                .unwrap_err();
            match error {
                Error::Business(business) => assert_eq!(business.code, "FEATURE_COMING_SOON"),
                other => panic!("expected business refusal, got {other:?}"),
            }

            // Guard execution, unbuilt shape: lock FOR SHARE then the
            // assertion INSERT records ok=1 for the pilot module.
            availability
                .execute_production_feature_guard_with(
                    "cmd-guard-1",
                    COMPANY,
                    "pms",
                    true,
                    "FALSE",
                    "unbuilt",
                )
                .await
                .unwrap();
            let recorded: Option<i64> = sqlx::query_scalar(
                "SELECT ok FROM command_assertions WHERE command_id='cmd-guard-1' AND step='feature-rollout'",
            )
            .fetch_optional(&mut *availability.connection)
            .await
            .unwrap();
            assert_eq!(recorded, Some(1));

            // Non-production plan is empty: executes nothing.
            availability
                .execute_production_feature_guard_with(
                    "cmd-guard-2",
                    COMPANY,
                    "pms",
                    false,
                    "FALSE",
                    "unbuilt",
                )
                .await
                .unwrap();
            let absent: Option<i64> = sqlx::query_scalar(
                "SELECT ok FROM command_assertions WHERE command_id='cmd-guard-2'",
            )
            .fetch_optional(&mut *availability.connection)
            .await
            .unwrap();
            assert_eq!(absent, None);

            transaction.rollback().await.unwrap();

            // Deny path in a fresh unit: the available-only module
            // makes the assertion ok=0, tripping CHECK (ok = 1) —
            // the retained fail-the-unit guard semantics.
            let mut transaction = connection.begin().await.unwrap();
            let mut availability = PgFeatureAvailability::new(&mut transaction);
            let denied = availability
                .execute_production_feature_guard_with(
                    "cmd-guard-3",
                    COMPANY,
                    "finance",
                    true,
                    "FALSE",
                    "unbuilt",
                )
                .await;
            assert!(denied.is_err(), "inactive guard must fail the unit");
            transaction.rollback().await.unwrap();

            // Outside a transaction the lock/INSERT pair refuses
            // before any statement runs.
            let mut availability = PgFeatureAvailability::new(&mut connection);
            let refused = availability
                .execute_production_feature_guard_with(
                    "cmd-guard-4",
                    COMPANY,
                    "pms",
                    true,
                    "FALSE",
                    "unbuilt",
                )
                .await;
            match refused {
                Err(Error::Persistence(error)) => {
                    assert_eq!(error.code, "PMS_FEATURE_GUARD_TRANSACTION_REQUIRED");
                }
                other => panic!("expected transaction-required persistence, got {other:?}"),
            }
        })
        .await;
    }
}

//! sqlx execution of the Work-owned daily-plan statements behind
//! [`DailyPlanStore`](super::daily_plan::DailyPlanStore).
//!
//! Both statements are verbatim copies of the mounted owner-write kinds
//! `wp_daily_plan_read` / `wp_daily_plan_write`
//! (`adapters/owner_write_postgres.rs`), including the
//! replay-before-upsert receipt probe (`work-owner-write:wp_daily_plan_write:
//! wp-daily-plan:{key}`) and the stale-version conflict mapping
//! (`DAILY_PLAN_VERSION_CONFLICT`). The receipt/audit/outbox ledger stays
//! with the mounted owner-write executor; composition may bind that
//! executor behind the same trait instead of this direct store.

use super::daily_plan::{DailyPlanActor, DailyPlanFuture, DailyPlanStore, DailyPlanWrite, PlanRow};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

/// `wp_daily_plan_read` verbatim (binds: company, user, date).
pub const SQL_DAILY_PLAN_READ: &str = "SELECT items_json,version FROM staff_daily_plans WHERE company_id=$1 AND user_id=$2 AND plan_date=$3";

/// `wp_daily_plan_write` verbatim (binds: company, user, date, items_json,
/// version, last_command_id, updated_at, expected_version).
pub const SQL_DAILY_PLAN_WRITE: &str = "INSERT INTO staff_daily_plans(company_id,user_id,plan_date,items_json,version,last_command_id,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,user_id,plan_date) DO UPDATE SET items_json=excluded.items_json,version=excluded.version,last_command_id=excluded.last_command_id,updated_at=excluded.updated_at WHERE staff_daily_plans.version=$8";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_WORK_UNAVAILABLE",
        "The native Work service is unavailable.",
    )
}

fn version_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DAILY_PLAN_VERSION_CONFLICT",
        "The daily plan changed. Reload it before saving.",
    )
}

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct PgDailyPlanStore {
    pool: DatabasePool,
}

impl PgDailyPlanStore {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl DailyPlanStore for PgDailyPlanStore {
    fn read<'a>(
        &'a self,
        actor: &'a DailyPlanActor,
        date: &'a str,
    ) -> DailyPlanFuture<'a, Option<PlanRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let (company, user, date) = (
            actor.company_id.clone(),
            actor.user_id.clone(),
            date.to_owned(),
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, user, date) = (company.clone(), user.clone(), date.clone());
                Box::pin(async move {
                    let row = sqlx::query(SQL_DAILY_PLAN_READ)
                        .bind(company.as_str())
                        .bind(user.as_str())
                        .bind(date.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    match row {
                        Some(row) => {
                            let business = |_| PgTransactionError::Business(unavailable());
                            Ok(Some(PlanRow {
                                items_json: row
                                    .try_get::<String, _>("items_json")
                                    .map_err(business)?,
                                version: row.try_get::<i64, _>("version").map_err(business)?,
                            }))
                        }
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn write<'a>(&'a self, write: &'a DailyPlanWrite<'a>) -> DailyPlanFuture<'a, ()> {
        let DailyPlanWrite {
            actor,
            date,
            items_json,
            version,
            key,
            now_ms,
            expected_version,
        } = write;
        let (version, now_ms, expected_version) = (*version, *now_ms, *expected_version);
        let unit = PgUnitOfWork::new(self.pool.clone());
        let (company, user, date, items_json, key) = (
            actor.company_id.clone(),
            actor.user_id.clone(),
            (*date).to_owned(),
            (*items_json).to_owned(),
            (*key).to_owned(),
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, user, date, items_json, key) = (
                    company.clone(),
                    user.clone(),
                    date.clone(),
                    items_json.clone(),
                    key.clone(),
                );
                Box::pin(async move {
                    let receipt_id =
                        format!("work-owner-write:wp_daily_plan_write:wp-daily-plan:{key}");
                    let replay = sqlx::query("SELECT 1 FROM command_receipts WHERE command_id=$1")
                        .bind(&receipt_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    if replay.is_some() {
                        return Ok(());
                    }
                    let outcome = sqlx::query(SQL_DAILY_PLAN_WRITE)
                        .bind(company.as_str())
                        .bind(user.as_str())
                        .bind(date.as_str())
                        .bind(items_json.as_str())
                        .bind(version)
                        .bind(key.as_str())
                        .bind(now_ms)
                        .bind(expected_version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    if outcome.rows_affected() == 0 {
                        return Err(PgTransactionError::Business(version_conflict()));
                    }
                    Ok(())
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

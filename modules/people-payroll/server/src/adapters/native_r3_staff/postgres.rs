//! sqlx execution of the staff levels read behind the hr-settings
//! `levels` topic.
//!
//! The projection is the retained `readListLevelsEffect` row shape
//! (`id, company_id, code, name, rank, level_number, active, version` over
//! `staff_levels`). The companion People-owned departments read
//! (`rd_staff_settings_levels`) and the `staffPeople` roster already have
//! native execution (`staff_facts.rs` / retained plans); writes are the
//! Operations native staff-settings command.

use super::application::{StaffFuture, StaffLevelsRead};
use super::domain::{invalid, unavailable, valid_id};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::Row;

/// Staff levels for one company (binds: company), retained projection/order.
pub const SQL_STAFF_LEVELS: &str = "SELECT to_jsonb(l) row_json FROM (SELECT id,company_id,code,name,rank,level_number,active,version FROM staff_levels WHERE company_id=$1 ORDER BY rank,id) l";

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct PgStaffLevelsRead {
    pool: DatabasePool,
}

impl PgStaffLevelsRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl StaffLevelsRead for PgStaffLevelsRead {
    fn levels<'a>(&'a self, company_id: &'a str) -> StaffFuture<'a, Vec<Value>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad = !valid_id(company_id);
        let company = company_id.to_owned();
        Box::pin(async move {
            if bad {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Use one bounded Company identity.",
                ));
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                Box::pin(async move {
                    let rows = sqlx::query(SQL_STAFF_LEVELS)
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    rows.iter()
                        .map(|row| {
                            row.try_get::<Option<Value>, _>("row_json")
                                .map_err(|_| unavailable())
                                .map(|value| value.unwrap_or(Value::Null))
                        })
                        .collect::<Result<Vec<Value>, BusinessError>>()
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_keeps_the_retained_projection() {
        assert!(SQL_STAFF_LEVELS.contains("FROM staff_levels WHERE company_id=$1"));
        assert!(SQL_STAFF_LEVELS.contains("ORDER BY rank,id"));
        assert!(!SQL_STAFF_LEVELS.contains('?'));
    }
}

//! sqlx execution of the People-owned people rows behind the people-access
//! data assembly.
//!
//! The statement is the retained native read plan
//! `people_payroll_rd_people_access_people` (`adapters/native_read_sql.rs`)
//! with `?` renumbered to `$1`, wrapped in `to_jsonb(...)` so the raw row
//! objects are preserved. IAM overview, organization nodes, identities and
//! hierarchy snapshots are cross-owner reads and stay composition ports.

use super::application::{AccessFuture, PeopleAccessPeopleRead};
use super::domain::{invalid, unavailable, valid_id};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::Row;

/// Retained `rd_people_access_people` plan (binds: company).
pub const SQL_PEOPLE_ACCESS_PEOPLE: &str = "SELECT to_jsonb(p) row_json FROM (SELECT p.id,p.user_id,p.legal_name,p.email,p.status,e.branch_id,e.department_id FROM hr_people p LEFT JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status IN ('active','onboarding','suspended') WHERE p.company_id=$1 AND p.merged_into_id IS NULL) p";

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct PgPeopleAccessPeopleRead {
    pool: DatabasePool,
}

impl PgPeopleAccessPeopleRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PeopleAccessPeopleRead for PgPeopleAccessPeopleRead {
    fn people<'a>(&'a self, company_id: &'a str) -> AccessFuture<'a, Vec<Value>> {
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
                    let rows = sqlx::query(SQL_PEOPLE_ACCESS_PEOPLE)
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
    fn statement_keeps_the_retained_scope() {
        assert!(SQL_PEOPLE_ACCESS_PEOPLE.contains("p.company_id=$1"));
        assert!(SQL_PEOPLE_ACCESS_PEOPLE.contains("p.merged_into_id IS NULL"));
        assert!(SQL_PEOPLE_ACCESS_PEOPLE.contains("hr_people"));
        assert!(!SQL_PEOPLE_ACCESS_PEOPLE.contains('?'));
    }
}

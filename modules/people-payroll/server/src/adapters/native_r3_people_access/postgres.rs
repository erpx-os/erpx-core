//! sqlx execution of the company rows behind the people-access data
//! assembly.
//!
//! The people statement is the retained native read plan
//! `people_payroll_rd_people_access_people` (`adapters/native_read_sql.rs`);
//! the identity/hierarchy statements are the retained pinned read plans
//! `pc_people_access_identities` / `pc_people_access_hierarchies`
//! (`adapters/control_read_plan.rs` in identity-access), executed directly
//! here as pinned statements. Each binds company with `?` renumbered to
//! `$1`, wrapped in `to_jsonb(...)` so the raw row objects are preserved.
//! IAM overview and organization nodes stay composition ports.

use super::application::{
    AccessFuture, PeopleAccessHierarchiesRead, PeopleAccessIdentitiesRead, PeopleAccessPeopleRead,
};
use super::domain::{invalid, unavailable, valid_id};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::Row;

/// Retained `rd_people_access_people` plan (binds: company).
pub const SQL_PEOPLE_ACCESS_PEOPLE: &str = "SELECT to_jsonb(p) row_json FROM (SELECT p.id,p.user_id,p.legal_name,p.email,p.status,e.branch_id,e.department_id FROM hr_people p LEFT JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status IN ('active','onboarding','suspended') WHERE p.company_id=$1 AND p.merged_into_id IS NULL) p";

/// Retained pinned `pc_people_access_identities` plan (binds: company),
/// `?` renumbered to `$1` and wrapped in `to_jsonb(...)`.
pub const SQL_PEOPLE_ACCESS_IDENTITIES: &str = "SELECT to_jsonb(t) row_json FROM (SELECT i.*,c.provider,c.health,c.status connection_status,c.last_sync_at FROM iam_identities i JOIN iam_connections c ON c.id=i.connection_id AND c.company_id=i.company_id WHERE i.company_id=$1) t";

/// Retained pinned `pc_people_access_hierarchies` plan (binds: company),
/// `?` renumbered to `$1` and wrapped in `to_jsonb(...)`.
pub const SQL_PEOPLE_ACCESS_HIERARCHIES: &str = "SELECT to_jsonb(t) row_json FROM (SELECT h.* FROM iam_directory_hierarchies h JOIN iam_connections c ON c.id=h.connection_id WHERE c.company_id=$1) t";

fn fetch_company_rows<'a>(
    pool: DatabasePool,
    sql: &'static str,
    company_id: &'a str,
) -> AccessFuture<'a, Vec<Value>> {
    let unit = PgUnitOfWork::new(pool);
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
                let rows = sqlx::query(sql)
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
        fetch_company_rows(self.pool.clone(), SQL_PEOPLE_ACCESS_PEOPLE, company_id)
    }
}

/// Directory identities for one company (pinned identities plan).
pub struct PgPeopleAccessIdentitiesRead {
    pool: DatabasePool,
}

impl PgPeopleAccessIdentitiesRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PeopleAccessIdentitiesRead for PgPeopleAccessIdentitiesRead {
    fn identities<'a>(&'a self, company_id: &'a str) -> AccessFuture<'a, Vec<Value>> {
        fetch_company_rows(self.pool.clone(), SQL_PEOPLE_ACCESS_IDENTITIES, company_id)
    }
}

/// Directory hierarchy snapshots for one company (pinned hierarchies plan).
pub struct PgPeopleAccessHierarchiesRead {
    pool: DatabasePool,
}

impl PgPeopleAccessHierarchiesRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PeopleAccessHierarchiesRead for PgPeopleAccessHierarchiesRead {
    fn hierarchies<'a>(&'a self, company_id: &'a str) -> AccessFuture<'a, Vec<Value>> {
        fetch_company_rows(self.pool.clone(), SQL_PEOPLE_ACCESS_HIERARCHIES, company_id)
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

    #[test]
    fn pinned_statements_keep_the_retained_scope() {
        assert!(SQL_PEOPLE_ACCESS_IDENTITIES.contains("i.company_id=$1"));
        assert!(SQL_PEOPLE_ACCESS_IDENTITIES.contains("iam_identities"));
        assert!(SQL_PEOPLE_ACCESS_IDENTITIES.contains("connection_status"));
        assert!(!SQL_PEOPLE_ACCESS_IDENTITIES.contains('?'));
        assert!(SQL_PEOPLE_ACCESS_HIERARCHIES.contains("c.company_id=$1"));
        assert!(SQL_PEOPLE_ACCESS_HIERARCHIES.contains("iam_directory_hierarchies"));
        assert!(!SQL_PEOPLE_ACCESS_HIERARCHIES.contains('?'));
    }
}

//! Native successor of the owner-local `SELECT e.* FROM operations_exceptions`
//! read head. The statement is executed here with sqlx on an owner Holding
//! pool; no SQL is planned for, or returned to, TypeScript. The route is
//! merged into the lane-28 router that composition already mounts, so no
//! shared composition change is required.

use super::domain::{MAX_COMPANY_BYTES, validate_company};
use crate::domain::field_exceptions::Exception;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

type Error = PgTransactionError<BusinessError>;

/// Byte-equivalent successor of the retired owner statement. Only the Postgres
/// bind markers and the deterministic `ORDER BY` differ; the scope, source
/// exclusion, projection and bound differ in no other byte.
pub const EXCEPTION_CANDIDATES_SQL: &str = concat!(
    "SELECT id,company_id,branch_id,department_id,area,source_kind,source_id,source_version,",
    "source_reference_json,policy_id,policy_snapshot_json,title,issue,priority,status,owner_id,",
    "escalation_owner_id,resolution,created_by,resolved_by,reviewed_by,version,created_at,",
    "updated_at,due_at FROM operations_exceptions WHERE company_id=$1 ",
    "AND ($2::text IS NULL OR branch_id=$2) AND ($3::text IS NULL OR department_id=$3) ",
    "AND source_kind<>'field_service_order' ORDER BY updated_at DESC,id LIMIT 200",
);

fn invalid_scope() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_LANE28_SCOPE_INVALID",
        "Use one bounded Operations scope.",
    )
}

fn optional(value: &str) -> Result<Option<&str>, BusinessError> {
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > MAX_COMPANY_BYTES
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_' || byte == b'.' || byte == b':')
    {
        return Err(invalid_scope());
    }
    Ok(Some(value))
}

/// Owner scope validation before any pool work. Company is mandatory; branch
/// and department are optional bounded identifiers.
pub fn validate_scope(company: &str, branch: &str, department: &str) -> Result<(), BusinessError> {
    validate_company(company)?;
    optional(branch)?;
    optional(department)?;
    Ok(())
}

fn unavailable_business() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_LANE28_READ_UNAVAILABLE",
        "The native Operations exception read service is unavailable.",
    )
}

fn unavailable() -> Error {
    unavailable_business().into()
}

/// sqlx-backed owner reader. It is the only layer that prepares and executes
/// `EXCEPTION_CANDIDATES_SQL`; the TS transport sends only scope values.
pub struct PgExceptionCandidateRead {
    pool: DatabasePool,
}

impl PgExceptionCandidateRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl super::application::ExceptionCandidateRead for PgExceptionCandidateRead {
    fn candidates<'a>(
        &'a self,
        company: &'a str,
        branch: &'a str,
        department: &'a str,
    ) -> super::application::ExceptionCandidateFuture<'a, Vec<Exception>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let branch = branch.to_owned();
        let department = department.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let branch = branch.clone();
                let department = department.clone();
                Box::pin(async move {
                    let rows = sqlx::query(EXCEPTION_CANDIDATES_SQL)
                        .bind(company.as_str())
                        .bind(optional(&branch)?)
                        .bind(optional(&department)?)
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    rows.into_iter()
                        .map(|row| {
                            Ok(Exception {
                                id: row.try_get("id").map_err(|_| unavailable())?,
                                company_id: row.try_get("company_id").map_err(|_| unavailable())?,
                                branch_id: row.try_get("branch_id").map_err(|_| unavailable())?,
                                department_id: row.try_get("department_id").map_err(|_| unavailable())?,
                                area: row.try_get("area").map_err(|_| unavailable())?,
                                source_kind: row.try_get("source_kind").map_err(|_| unavailable())?,
                                source_id: row.try_get("source_id").map_err(|_| unavailable())?,
                                source_version: row.try_get("source_version").map_err(|_| unavailable())?,
                                source_reference_json: row.try_get("source_reference_json").map_err(|_| unavailable())?,
                                policy_id: row.try_get("policy_id").map_err(|_| unavailable())?,
                                policy_snapshot_json: row.try_get("policy_snapshot_json").map_err(|_| unavailable())?,
                                title: row.try_get("title").map_err(|_| unavailable())?,
                                issue: row.try_get("issue").map_err(|_| unavailable())?,
                                priority: row.try_get("priority").map_err(|_| unavailable())?,
                                status: row.try_get("status").map_err(|_| unavailable())?,
                                owner_id: row.try_get("owner_id").map_err(|_| unavailable())?,
                                escalation_owner_id: row.try_get("escalation_owner_id").map_err(|_| unavailable())?,
                                resolution: row.try_get("resolution").map_err(|_| unavailable())?,
                                created_by: row.try_get("created_by").map_err(|_| unavailable())?,
                                resolved_by: row.try_get("resolved_by").map_err(|_| unavailable())?,
                                reviewed_by: row.try_get("reviewed_by").map_err(|_| unavailable())?,
                                version: row.try_get("version").map_err(|_| unavailable())?,
                                created_at: row.try_get("created_at").map_err(|_| unavailable())?,
                                updated_at: row.try_get("updated_at").map_err(|_| unavailable())?,
                                due_at: row.try_get("due_at").map_err(|_| unavailable())?,
                            })
                        })
                        .collect::<Result<Vec<_>, Error>>()
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable_business(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_is_bounded_and_reads_only_owner_exceptions() {
        assert!(EXCEPTION_CANDIDATES_SQL.starts_with("SELECT id,company_id"));
        assert!(EXCEPTION_CANDIDATES_SQL.contains("FROM operations_exceptions"));
        assert!(EXCEPTION_CANDIDATES_SQL.contains("AND ($2::text IS NULL OR branch_id=$2)"));
        assert!(EXCEPTION_CANDIDATES_SQL.contains("AND ($3::text IS NULL OR department_id=$3)"));
        assert!(EXCEPTION_CANDIDATES_SQL.contains("source_kind<>'field_service_order'"));
        assert!(EXCEPTION_CANDIDATES_SQL.ends_with("ORDER BY updated_at DESC,id LIMIT 200"));
        assert!(EXCEPTION_CANDIDATES_SQL.contains("$1"));
        assert!(EXCEPTION_CANDIDATES_SQL.contains("$2::text"));
        assert!(EXCEPTION_CANDIDATES_SQL.contains("$3::text"));
        assert!(!EXCEPTION_CANDIDATES_SQL.contains("$4"));
        assert!(!EXCEPTION_CANDIDATES_SQL.contains("FOR UPDATE"));
        assert!(!EXCEPTION_CANDIDATES_SQL.contains("INSERT INTO"));
        assert!(!EXCEPTION_CANDIDATES_SQL.contains("DELETE FROM"));
    }

    #[test]
    fn scope_validation_is_bounded_before_sql() {
        assert!(validate_scope("company", "", "").is_ok());
        assert!(validate_scope("company", "branch:1", "department.1").is_ok());
        assert!(validate_scope("", "", "").is_err());
        assert!(validate_scope("bad company!", "", "").is_err());
        assert!(validate_scope("company", "bad branch!", "").is_err());
        assert!(validate_scope("company", "", &"x".repeat(MAX_COMPANY_BYTES + 1)).is_err());
    }
}

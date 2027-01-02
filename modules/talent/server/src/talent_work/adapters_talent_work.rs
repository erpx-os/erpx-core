//! PostgreSQL adapter for the Talent work-queue read.
//!
//! Executes the registered `talent_rd_work_applications` owner plan
//! ([`RD_WORK_APPLICATIONS`]) on the caller's already-open
//! serializable Holding transaction — the same statement the retired
//! TypeScript `talentWorkOwned` ran through
//! `nativeTalentReadAll("talent_rd_work_applications", …)`. No SQL is
//! duplicated here: the plan is resolved from the owner registry and
//! only its `?` markers are converted to Postgres positional binds.
//! The caller owns the transaction; this adapter never commits and
//! never reads another owner's tables beyond the assignment/IAM
//! witness the registered plan itself joins.

use crate::native_talent_read_sql::adapters_native_talent_read_sql::{RD_WORK_APPLICATIONS, read_statement};
use crate::talent_work::application_talent_work::{TalentWorkFuture, TalentWorkRead};
use crate::requisition::domain_requisition::TalentActor;
use crate::talent_work::domain_talent_work::{TalentWorkRow, source_invalid};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Convert the registered plan's `?` markers to Postgres `$n` binds,
/// in placeholder order. No registered statement contains a literal
/// `?` beyond these markers.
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

fn owner_eligible(row: &sqlx::postgres::PgRow) -> Result<bool, sqlx::Error> {
    if let Ok(value) = row.try_get::<i32, _>("owner_eligible") {
        return Ok(value != 0);
    }
    if let Ok(value) = row.try_get::<i64, _>("owner_eligible") {
        return Ok(value != 0);
    }
    row.try_get::<bool, _>("owner_eligible")
}

fn map_row(row: sqlx::postgres::PgRow) -> Result<TalentWorkRow, Error> {
    let mapped = (|| -> Result<TalentWorkRow, sqlx::Error> {
        let candidate_status: String = row.try_get("candidate_status")?;
        let candidate_name: String = row.try_get("candidate_name")?;
        Ok(TalentWorkRow {
            id: row.try_get("id")?,
            candidate_name: crate::candidate::domain_candidate::redacted_name(
                &candidate_status,
                &candidate_name,
            ),
            job_title: row.try_get("job_title")?,
            status: row.try_get("status")?,
            owner_id: row.try_get("owner_id")?,
            owner_eligible: owner_eligible(&row)?,
            updated_at: row.try_get("updated_at")?,
        })
    })();
    match mapped {
        Ok(row) => row.validate_source().map_err(Error::from).map(|()| row),
        Err(error) => Err(error.into()),
    }
}

pub struct PgTalentWork<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgTalentWork<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("TALENT_WORK_TRANSACTION_REQUIRED").into());
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("TALENT_WORK_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    async fn rows(&mut self, actor: &TalentActor) -> Result<Vec<TalentWorkRow>, Error> {
        self.ready().await?;
        let statement =
            read_statement(RD_WORK_APPLICATIONS).ok_or_else(|| Error::from(source_invalid()))?;
        if statement.bind_count != 5 {
            return Err(source_invalid().into());
        }
        let branch = actor.branch_id.as_ref().map(|value| value.as_str());
        let department = actor.department_id.as_ref().map(|value| value.as_str());
        let rows = sqlx::query(AssertSqlSafe(positional(statement.sql)))
            .bind(actor.company_id.as_str())
            .bind(branch)
            .bind(branch)
            .bind(department)
            .bind(department)
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter().map(map_row).collect()
    }
}

impl TalentWorkRead for PgTalentWork<'_> {
    fn work_rows<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> TalentWorkFuture<'a, Vec<TalentWorkRow>> {
        Box::pin(async move {
            match self.rows(actor).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_talent_read_sql::adapters_native_talent_read_sql::RD_WORK_APPLICATIONS;

    #[test]
    fn resolver_pins_the_registered_work_plan() {
        let statement = read_statement(RD_WORK_APPLICATIONS).expect("registered work plan");
        assert_eq!(statement.kind, "talent_rd_work_applications");
        assert_eq!(statement.bind_count, 5);
        assert_eq!(statement.sql.matches('?').count(), 5);
        assert!(
            statement
                .sql
                .contains("a.status NOT IN ('accepted','rejected','withdrawn')")
        );
        assert!(statement.sql.contains("owner_eligible"));
        assert!(statement.sql.contains("candidate_name"));
        assert!(statement.sql.contains("c.status candidate_status"));
        assert!(statement
            .sql
            .contains("JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id"));
        assert!(statement.sql.contains("ORDER BY a.updated_at DESC"));
        for forbidden in [
            "INSERT",
            "UPDATE ",
            "DELETE",
            "RETURNING",
            ";",
            "FOR UPDATE",
        ] {
            assert!(
                !statement.sql.contains(forbidden),
                "work read must not mutate"
            );
        }
    }

    #[test]
    fn positional_conversion_numbers_every_placeholder_in_order() {
        let statement = read_statement(RD_WORK_APPLICATIONS).expect("registered work plan");
        let sql = positional(statement.sql);
        assert!(!sql.contains('?'));
        for marker in ["$1", "$2", "$3", "$4", "$5"] {
            assert!(sql.contains(marker), "missing {marker} in {sql}");
        }
        assert!(!sql.contains("$6"));
        assert_eq!(
            positional("SELECT ?::text IS NULL OR x=?"),
            "SELECT $1::text IS NULL OR x=$2"
        );
        assert_eq!(positional("SELECT 1"), "SELECT 1");
    }
}

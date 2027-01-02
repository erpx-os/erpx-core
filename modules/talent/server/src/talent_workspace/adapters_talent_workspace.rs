//! PostgreSQL adapter for the Talent workspace read.
//!
//! Executes the registered workspace list plans
//! ([`RD_WORKSPACE_REQUISITIONS`], [`RD_WORKSPACE_CANDIDATES`],
//! [`RD_WORKSPACE_APPLICATIONS`]) and the recruiter-reference plan
//! ([`RD_RECRUITER_REFERENCES`]) on the caller's already-open
//! serializable Holding transaction — the same statements the
//! retained TypeScript `nativeTalentWorkspace` ran through
//! `nativeTalentReadAll(…)`. No SQL is duplicated here: each plan is
//! resolved from the owner registry and only its `?` markers are
//! converted to Postgres positional binds. The caller owns the
//! transaction; this adapter never commits and never reads another
//! owner's tables beyond the assignment/IAM witness the registered
//! plans themselves join.

use crate::native_talent_read_sql::adapters_native_talent_read_sql::{
    RD_RECRUITER_REFERENCES, RD_WORKSPACE_APPLICATIONS, RD_WORKSPACE_CANDIDATES,
    RD_WORKSPACE_REQUISITIONS, read_statement,
};
use crate::talent_workspace::application_talent_workspace::{TalentWorkspaceFuture, TalentWorkspaceRead};
use crate::requisition::domain_requisition::{RequisitionRow, TalentActor};
use crate::talent_workspace::domain_talent_workspace::{
    WorkspaceApplicationRow, WorkspaceCandidateRow, WorkspacePersonRow, source_invalid,
};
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

fn map_requisition(row: sqlx::postgres::PgRow) -> Result<RequisitionRow, Error> {
    let mapped = (|| -> Result<RequisitionRow, sqlx::Error> {
        Ok(RequisitionRow {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            job_title: row.try_get("job_title")?,
            openings: row.try_get("openings")?,
            target_start_date: row.try_get("target_start_date")?,
            description: row.try_get("description")?,
            status: row.try_get("status")?,
            created_by: row.try_get("created_by")?,
            reviewed_by: row.try_get("reviewed_by")?,
            version: row.try_get("version")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    })();
    match mapped {
        Ok(row) => row
            .validate_source()
            .map_err(|_| Error::from(source_invalid()))
            .map(|()| row),
        Err(error) => Err(error.into()),
    }
}

fn map_candidate(row: sqlx::postgres::PgRow) -> Result<WorkspaceCandidateRow, Error> {
    let mapped = (|| -> Result<WorkspaceCandidateRow, sqlx::Error> {
        Ok(WorkspaceCandidateRow {
            id: row.try_get("id")?,
            legal_name: row.try_get("legal_name")?,
            email: row.try_get("email")?,
            phone: row.try_get("phone")?,
            retention_until: row.try_get("retention_until")?,
            status: row.try_get("status")?,
            version: row.try_get("version")?,
            updated_at: row.try_get("updated_at")?,
        })
    })();
    match mapped {
        Ok(row) => row.validate_source().map_err(Error::from).map(|()| row),
        Err(error) => Err(error.into()),
    }
}

fn map_application(row: sqlx::postgres::PgRow) -> Result<WorkspaceApplicationRow, Error> {
    let mapped = (|| -> Result<WorkspaceApplicationRow, sqlx::Error> {
        Ok(WorkspaceApplicationRow {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            requisition_id: row.try_get("requisition_id")?,
            requisition_version: row.try_get("requisition_version")?,
            candidate_id: row.try_get("candidate_id")?,
            status: row.try_get("status")?,
            owner_id: row.try_get("owner_id")?,
            created_by: row.try_get("created_by")?,
            version: row.try_get("version")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            job_title: row.try_get("job_title")?,
            candidate_name: row.try_get("candidate_name")?,
            candidate_status: row.try_get("candidate_status")?,
            owner_eligible: owner_eligible(&row)?,
            interview_starts_at: row.try_get("interview_starts_at")?,
            interview_ends_at: row.try_get("interview_ends_at")?,
        })
    })();
    match mapped {
        Ok(row) => row.validate_source().map_err(Error::from).map(|()| row),
        Err(error) => Err(error.into()),
    }
}

fn map_person(row: sqlx::postgres::PgRow) -> Result<WorkspacePersonRow, Error> {
    let mapped = (|| -> Result<WorkspacePersonRow, sqlx::Error> {
        Ok(WorkspacePersonRow {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
        })
    })();
    match mapped {
        Ok(row) => row.validate_source().map_err(Error::from).map(|()| row),
        Err(error) => Err(error.into()),
    }
}

pub struct PgTalentWorkspace<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgTalentWorkspace<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("TALENT_WORKSPACE_TRANSACTION_REQUIRED").into());
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("TALENT_WORKSPACE_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    async fn requisitions(&mut self, actor: &TalentActor) -> Result<Vec<RequisitionRow>, Error> {
        self.ready().await?;
        let statement = read_statement(RD_WORKSPACE_REQUISITIONS)
            .ok_or_else(|| Error::from(source_invalid()))?;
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
        rows.into_iter().map(map_requisition).collect()
    }

    async fn candidates(
        &mut self,
        actor: &TalentActor,
    ) -> Result<Vec<WorkspaceCandidateRow>, Error> {
        self.ready().await?;
        let statement =
            read_statement(RD_WORKSPACE_CANDIDATES).ok_or_else(|| Error::from(source_invalid()))?;
        if statement.bind_count != 1 {
            return Err(source_invalid().into());
        }
        let rows = sqlx::query(AssertSqlSafe(positional(statement.sql)))
            .bind(actor.company_id.as_str())
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter().map(map_candidate).collect()
    }

    async fn applications(
        &mut self,
        actor: &TalentActor,
    ) -> Result<Vec<WorkspaceApplicationRow>, Error> {
        self.ready().await?;
        let statement = read_statement(RD_WORKSPACE_APPLICATIONS)
            .ok_or_else(|| Error::from(source_invalid()))?;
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
        rows.into_iter().map(map_application).collect()
    }

    async fn people(
        &mut self,
        actor: &TalentActor,
        now_ms: i64,
    ) -> Result<Vec<WorkspacePersonRow>, Error> {
        self.ready().await?;
        let statement =
            read_statement(RD_RECRUITER_REFERENCES).ok_or_else(|| Error::from(source_invalid()))?;
        if statement.bind_count != 3 {
            return Err(source_invalid().into());
        }
        let rows = sqlx::query(AssertSqlSafe(positional(statement.sql)))
            .bind(actor.company_id.as_str())
            .bind(now_ms)
            .bind(now_ms)
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter().map(map_person).collect()
    }
}

impl TalentWorkspaceRead for PgTalentWorkspace<'_> {
    fn requisitions<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> TalentWorkspaceFuture<'a, Vec<RequisitionRow>> {
        Box::pin(async move {
            match self.requisitions(actor).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid()),
            }
        })
    }

    fn candidates<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> TalentWorkspaceFuture<'a, Vec<WorkspaceCandidateRow>> {
        Box::pin(async move {
            match self.candidates(actor).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid()),
            }
        })
    }

    fn applications<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> TalentWorkspaceFuture<'a, Vec<WorkspaceApplicationRow>> {
        Box::pin(async move {
            match self.applications(actor).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid()),
            }
        })
    }

    fn people<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        now_ms: i64,
    ) -> TalentWorkspaceFuture<'a, Vec<WorkspacePersonRow>> {
        Box::pin(async move {
            match self.people(actor, now_ms).await {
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

    #[test]
    fn resolver_pins_the_registered_workspace_plans() {
        let requisitions =
            read_statement(RD_WORKSPACE_REQUISITIONS).expect("registered requisitions plan");
        assert_eq!(requisitions.kind, "talent_rd_workspace_requisitions");
        assert_eq!(requisitions.bind_count, 5);
        assert_eq!(requisitions.sql.matches('?').count(), 5);
        assert!(requisitions.sql.contains("FROM talent_requisitions"));
        assert!(requisitions.sql.contains("ORDER BY updated_at DESC"));

        let candidates =
            read_statement(RD_WORKSPACE_CANDIDATES).expect("registered candidates plan");
        assert_eq!(candidates.kind, "talent_rd_workspace_candidates");
        assert_eq!(candidates.bind_count, 1);
        assert_eq!(candidates.sql.matches('?').count(), 1);
        assert!(candidates.sql.contains("SELECT id,legal_name,email,phone"));
        assert!(candidates.sql.contains("FROM talent_candidates"));

        let applications =
            read_statement(RD_WORKSPACE_APPLICATIONS).expect("registered applications plan");
        assert_eq!(applications.kind, "talent_rd_workspace_applications");
        assert_eq!(applications.bind_count, 5);
        assert_eq!(applications.sql.matches('?').count(), 5);
        assert!(applications.sql.contains("candidate_name"));
        assert!(applications.sql.contains("c.status candidate_status"));
        assert!(applications
            .sql
            .contains("JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id"));
        assert!(applications.sql.contains("owner_eligible"));
        assert!(applications.sql.contains("ORDER BY a.updated_at DESC"));
        // No status filter: terminal rows belong to the workspace read.
        assert!(!applications.sql.contains("NOT IN"));

        let people = read_statement(RD_RECRUITER_REFERENCES).expect("registered people plan");
        assert_eq!(people.kind, "talent_rd_recruiter_references");
        assert_eq!(people.bind_count, 3);
        assert_eq!(people.sql.matches('?').count(), 3);
        assert!(people.sql.contains("x.user_id id"));

        for statement in [requisitions, candidates, applications, people] {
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
                    "{} must not mutate",
                    statement.kind
                );
            }
        }
    }

    #[test]
    fn positional_conversion_numbers_every_placeholder_in_order() {
        for (kind, binds) in [
            (RD_WORKSPACE_REQUISITIONS, 5),
            (RD_WORKSPACE_CANDIDATES, 1),
            (RD_WORKSPACE_APPLICATIONS, 5),
            (RD_RECRUITER_REFERENCES, 3),
        ] {
            let statement = read_statement(kind).expect("registered workspace plan");
            let sql = positional(statement.sql);
            assert!(!sql.contains('?'), "{kind}");
            for index in 1..=binds {
                assert!(
                    sql.contains(&format!("${index}")),
                    "{kind} missing ${index}"
                );
            }
            assert!(!sql.contains(&format!("${}", binds + 1)), "{kind}");
        }
        assert_eq!(
            positional("SELECT ?::text IS NULL OR x=?"),
            "SELECT $1::text IS NULL OR x=$2"
        );
        assert_eq!(positional("SELECT 1"), "SELECT 1");
    }
}

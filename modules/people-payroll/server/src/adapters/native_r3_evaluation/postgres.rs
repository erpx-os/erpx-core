//! sqlx execution of the People-owned evaluation reads.
//!
//! Each statement is the retained native read plan (`rd_evaluation_*` in
//! `adapters/native_read_sql.rs`) with `?` renumbered to `$n`, wrapped in
//! `to_jsonb(...)` so the raw row objects the TypeScript handler returned
//! are preserved. Workspace employees/wages/positions/levels, attachment
//! files, purchase controls, AI jobs and every write stay composition
//! ports (see `mod.rs`).

use super::application::{EvaluationFuture, EvaluationRead};
use super::domain::{EvaluationActor, invalid, unavailable, valid_id};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::Row;

/// Retained `rd_evaluation_definitions` plan (binds: company).
pub const SQL_EVALUATION_DEFINITIONS: &str = "SELECT to_jsonb(d) row_json FROM (SELECT id,kind,version,payload_json,updated_at FROM hr_evaluation_definitions WHERE company_id=$1 ORDER BY kind,id) d";
/// Retained `rd_evaluation_assessments` plan (binds: company, cycle, date).
pub const SQL_EVALUATION_ASSESSMENTS: &str = "SELECT to_jsonb(a) row_json FROM (SELECT * FROM hr_evaluation_assessments WHERE company_id=$1 AND cycle_id=$2 AND period_start<=$3 ORDER BY period_start,id) a";
/// Single assessment row (binds: id, company), same table/projection as the
/// assessments plan.
pub const SQL_EVALUATION_ASSESSMENT_ROW: &str = "SELECT to_jsonb(a) row_json FROM (SELECT * FROM hr_evaluation_assessments WHERE id=$1 AND company_id=$2) a";
/// Retained `rd_evaluation_detail_evidence` plan (binds: assessment, company).
pub const SQL_EVALUATION_DETAIL_EVIDENCE: &str = "SELECT to_jsonb(e) row_json FROM (SELECT id,source_type,source_id,description,observed_on,created_by,created_at FROM hr_evaluation_evidence WHERE assessment_id=$1 AND company_id=$2 ORDER BY created_at,id) e";
/// Retained `rd_evaluation_detail_history` plan (binds: assessment, company).
pub const SQL_EVALUATION_DETAIL_HISTORY: &str = "SELECT to_jsonb(h) row_json FROM (SELECT version,status,content_json,actor_id,reason,created_at,period_start,period_end,role_id,role_version FROM hr_evaluation_assessment_history WHERE id=$1 AND company_id=$2 ORDER BY version DESC) h";
/// Retained `rd_evaluation_detail_salary` plan (binds: assessment, company).
pub const SQL_EVALUATION_DETAIL_SALARY: &str = "SELECT to_jsonb(d) row_json FROM (SELECT d.id,d.compensation_id,d.version,d.status,d.reason,d.review_reason,d.created_by,d.approved_by,d.previous_json,d.proposed_json,c.effective_from,c.base_amount_minor,c.hourly_rate_minor,c.daily_rate_minor FROM hr_evaluation_compensation_drafts d JOIN hr_compensation_revisions c ON c.id=d.compensation_id WHERE d.assessment_id=$1 AND d.company_id=$2 ORDER BY d.created_at DESC) d";
/// Retained `rd_evaluation_evidence_by_id` plan (binds: id, company).
pub const SQL_EVALUATION_EVIDENCE_BY_ID: &str = "SELECT to_jsonb(e) row_json FROM (SELECT * FROM hr_evaluation_evidence WHERE id=$1 AND company_id=$2) e";

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn actor_ok(actor: &EvaluationActor) -> bool {
    valid_id(&actor.company_id) && valid_id(&actor.user_id) && valid_id(&actor.assignment_id)
}

fn rows_json(rows: Vec<sqlx::postgres::PgRow>) -> Result<Vec<Value>, BusinessError> {
    rows.iter()
        .map(|row| {
            row.try_get::<Option<Value>, _>("row_json")
                .map_err(|_| unavailable())
                .map(|value| value.unwrap_or(Value::Null))
        })
        .collect()
}

fn first_json(row: Option<sqlx::postgres::PgRow>) -> Result<Option<Value>, BusinessError> {
    match row {
        Some(row) => row
            .try_get::<Option<Value>, _>("row_json")
            .map_err(|_| unavailable()),
        None => Ok(None),
    }
}

pub struct PgEvaluationRead {
    pool: DatabasePool,
}

impl PgEvaluationRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl EvaluationRead for PgEvaluationRead {
    fn definitions<'a>(&'a self, company_id: &'a str) -> EvaluationFuture<'a, Vec<Value>> {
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
                    let rows = sqlx::query(SQL_EVALUATION_DEFINITIONS)
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    rows_json(rows).map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn assessments<'a>(
        &'a self,
        company_id: &'a str,
        cycle_id: &'a str,
        date: &'a str,
    ) -> EvaluationFuture<'a, Vec<Value>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad =
            !valid_id(company_id) || !valid_id(cycle_id) || date.is_empty() || date.len() > 32;
        let (company, cycle, date) = (company_id.to_owned(), cycle_id.to_owned(), date.to_owned());
        Box::pin(async move {
            if bad {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Use one bounded evaluation cycle.",
                ));
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, cycle, date) = (company.clone(), cycle.clone(), date.clone());
                Box::pin(async move {
                    let rows = sqlx::query(SQL_EVALUATION_ASSESSMENTS)
                        .bind(company.as_str())
                        .bind(cycle.as_str())
                        .bind(date.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    rows_json(rows).map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn detail<'a>(
        &'a self,
        actor: &'a EvaluationActor,
        assessment_id: &'a str,
    ) -> EvaluationFuture<'a, Option<Value>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad = !actor_ok(actor) || !valid_id(assessment_id);
        let (company, id) = (actor.company_id.clone(), assessment_id.to_owned());
        Box::pin(async move {
            if bad {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Use one bounded assessment identity.",
                ));
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, id) = (company.clone(), id.clone());
                Box::pin(async move {
                    let assessment = first_json(
                        sqlx::query(SQL_EVALUATION_ASSESSMENT_ROW)
                            .bind(id.as_str())
                            .bind(company.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    let Some(assessment) = assessment else {
                        return Ok(None);
                    };
                    let evidence = rows_json(
                        sqlx::query(SQL_EVALUATION_DETAIL_EVIDENCE)
                            .bind(id.as_str())
                            .bind(company.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    let history = rows_json(
                        sqlx::query(SQL_EVALUATION_DETAIL_HISTORY)
                            .bind(id.as_str())
                            .bind(company.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    let salary = rows_json(
                        sqlx::query(SQL_EVALUATION_DETAIL_SALARY)
                            .bind(id.as_str())
                            .bind(company.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    Ok(Some(json!({
                        "assessment": assessment,
                        "evidence": evidence,
                        "history": history,
                        "salary": salary,
                    })))
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn evidence<'a>(
        &'a self,
        actor: &'a EvaluationActor,
        evidence_id: &'a str,
    ) -> EvaluationFuture<'a, Option<Value>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad = !actor_ok(actor) || !valid_id(evidence_id);
        let (company, id) = (actor.company_id.clone(), evidence_id.to_owned());
        Box::pin(async move {
            if bad {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Use one bounded evidence identity.",
                ));
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, id) = (company.clone(), id.clone());
                Box::pin(async move {
                    let row = sqlx::query(SQL_EVALUATION_EVIDENCE_BY_ID)
                        .bind(id.as_str())
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    first_json(row).map_err(PgTransactionError::Business)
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
    fn statements_keep_the_retained_scopes() {
        assert!(SQL_EVALUATION_DEFINITIONS.contains("hr_evaluation_definitions"));
        assert!(SQL_EVALUATION_ASSESSMENTS.contains("period_start<=$3"));
        assert!(SQL_EVALUATION_ASSESSMENT_ROW.contains("hr_evaluation_assessments"));
        assert!(SQL_EVALUATION_DETAIL_EVIDENCE.contains("hr_evaluation_evidence"));
        assert!(SQL_EVALUATION_DETAIL_HISTORY.contains("hr_evaluation_assessment_history"));
        assert!(SQL_EVALUATION_DETAIL_SALARY.contains("hr_evaluation_compensation_drafts"));
        assert!(SQL_EVALUATION_EVIDENCE_BY_ID.contains("company_id=$2"));
        for sql in [
            SQL_EVALUATION_DEFINITIONS,
            SQL_EVALUATION_ASSESSMENTS,
            SQL_EVALUATION_ASSESSMENT_ROW,
            SQL_EVALUATION_DETAIL_EVIDENCE,
            SQL_EVALUATION_DETAIL_HISTORY,
            SQL_EVALUATION_DETAIL_SALARY,
            SQL_EVALUATION_EVIDENCE_BY_ID,
        ] {
            assert!(!sql.contains('?'));
        }
    }
}

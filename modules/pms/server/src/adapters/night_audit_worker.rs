//! Durable PMS day-close job adapter.
//!
//! The retained `drainPms` worker reads up to four pending/running `pms_jobs`,
//! runs the worker-only `night.step` in its own serializable unit with the job's
//! stored authority evidence, and records a blocked job with its error code.
//! Composition owns the Account re-resolution, the clock, the loop and the
//! shutdown signal; this adapter owns only the bounded job turn.
use crate::adapters::night_audit_postgres::PgPmsNightAuditRepository;
use crate::application::night_audit::{
    PmsNightPostingPort, pms_night_audit_step_on_repository, pms_night_audit_step_with_posting,
};
use crate::domain::night_audit::{
    PmsNightAuditActor, PmsNightAuditCommand, PmsNightAuditOperation, PmsNightAuditResult,
};
use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
#[cfg(test)]
use erpx_platform_shared_server::public::FailureKind;
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Retained `readPmsJobs` bound: one drain turn reads at most four jobs.
pub const MAX_NIGHT_JOBS: i64 = 4;

/// One pending/running day-close job. `authority_json` is retained evidence of
/// the selected authority identity, never a permission or a session proof:
/// composition re-resolves the current Account before rebuilding the actor.
#[derive(Clone, Debug)]
pub struct PmsNightAuditJob {
    pub id: String,
    pub property_id: String,
    pub authority_json: String,
}

/// Read the bounded day-close jobs for one optional property or job id.
pub async fn read_night_audit_jobs(
    c: &mut PgConnection,
    property_id: Option<&str>,
    job_id: Option<&str>,
) -> Result<Vec<PmsNightAuditJob>, Error> {
    let rows = sqlx::query(
        "SELECT id,property_id,actor_json FROM pms_jobs \
         WHERE state IN ('pending','running') \
         AND ($1::text IS NULL OR property_id=$1) \
         AND ($2::text IS NULL OR id=$2) \
         ORDER BY updated_at LIMIT $3",
    )
    .bind(property_id)
    .bind(job_id)
    .bind(MAX_NIGHT_JOBS)
    .fetch_all(&mut *c)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(PmsNightAuditJob {
                id: row.try_get("id")?,
                property_id: row.try_get("property_id")?,
                authority_json: row.try_get("actor_json")?,
            })
        })
        .collect()
}

const READ_FOR_COMPANY_SQL: &str = "SELECT j.id,j.property_id,j.actor_json FROM pms_jobs j \
     JOIN pms_properties p ON p.id=j.property_id \
     WHERE j.state IN ('pending','running') AND p.company_id=$1 \
     AND ($2::text IS NULL OR j.property_id=$2) \
     AND ($3::text IS NULL OR j.id=$3) \
     ORDER BY j.updated_at LIMIT $4";

pub async fn read_night_audit_jobs_for_company(
    c: &mut PgConnection,
    company_id: &str,
    property_id: Option<&str>,
    job_id: Option<&str>,
) -> Result<Vec<PmsNightAuditJob>, Error> {
    let rows = sqlx::query(READ_FOR_COMPANY_SQL)
        .bind(company_id)
        .bind(property_id)
        .bind(job_id)
        .bind(MAX_NIGHT_JOBS)
        .fetch_all(&mut *c)
        .await?;
    rows.iter()
        .map(|row| {
            Ok(PmsNightAuditJob {
                id: row.try_get("id")?,
                property_id: row.try_get("property_id")?,
                authority_json: row.try_get("actor_json")?,
            })
        })
        .collect()
}

/// Retained `updatePmsJobs2`/`updatePmsRecords` failure recording: the job and
/// its night record are marked blocked with the same error code. Returns
/// whether the job row was still eligible (not already completed).
pub async fn mark_night_audit_job_blocked(
    c: &mut PgConnection,
    job_id: &str,
    code: &str,
    now: i64,
) -> Result<bool, Error> {
    let job = sqlx::query(
        "UPDATE pms_jobs SET state='blocked',error_code=$1,updated_at=$2 \
         WHERE id=$3 AND state<>'completed'",
    )
    .bind(code)
    .bind(now)
    .bind(job_id)
    .execute(&mut *c)
    .await?
    .rows_affected();
    sqlx::query(
        "UPDATE pms_records SET \
         data_json=jsonb_set(jsonb_set(data_json::jsonb,'{state}','\"blocked\"'),\
         '{message}',to_jsonb($1::text))::text,\
         version=version+1,updated_at=$2 \
         WHERE id=$3 AND data_json::jsonb->>'state'<>'completed'",
    )
    .bind(code)
    .bind(now)
    .bind(job_id)
    .execute(&mut *c)
    .await?;
    Ok(job == 1)
}

const BLOCK_JOB_FOR_COMPANY_SQL: &str = "UPDATE pms_jobs j SET state='blocked',error_code=$1,updated_at=$2 \
     FROM pms_properties p \
     WHERE j.id=$3 AND j.state<>'completed' AND p.id=j.property_id AND p.company_id=$4";

const BLOCK_RECORD_FOR_COMPANY_SQL: &str = "UPDATE pms_records r SET \
     data_json=jsonb_set(jsonb_set(r.data_json::jsonb,'{state}','\"blocked\"'),\
     '{message}',to_jsonb($1::text))::text,\
     version=r.version+1,updated_at=$2 \
     FROM pms_properties p \
     WHERE r.id=$3 AND r.data_json::jsonb->>'state'<>'completed' \
     AND p.id=r.property_id AND p.company_id=$4";

pub async fn mark_night_audit_job_blocked_for_company(
    c: &mut PgConnection,
    company_id: &str,
    job_id: &str,
    code: &str,
    now: i64,
) -> Result<bool, Error> {
    let job = sqlx::query(BLOCK_JOB_FOR_COMPANY_SQL)
        .bind(code)
        .bind(now)
        .bind(job_id)
        .bind(company_id)
        .execute(&mut *c)
        .await?
        .rows_affected();
    sqlx::query(BLOCK_RECORD_FOR_COMPANY_SQL)
        .bind(code)
        .bind(now)
        .bind(job_id)
        .bind(company_id)
        .execute(&mut *c)
        .await?;
    Ok(job == 1)
}

/// Outcome of one bounded day-close job turn.
#[derive(Clone, Debug)]
pub enum PmsNightAuditSettlement {
    Completed(PmsNightAuditResult),
    /// The job and its night record were marked blocked with this error code.
    Blocked {
        code: String,
    },
    /// The retained `PMS_CONFLICT` sweep, or retryable contention: leave the
    /// job pending for the next drain turn.
    Retry,
}

fn step_command(job: &PmsNightAuditJob) -> PmsNightAuditCommand {
    PmsNightAuditCommand {
        operation: PmsNightAuditOperation::Step,
        property_id: job.property_id.clone(),
        expected_version: None,
        night_id: Some(job.id.clone()),
        worker: true,
    }
}

async fn record_blocked(
    unit: &PgUnitOfWork,
    company_id: &str,
    job_id: &str,
    code: String,
    now: i64,
) -> Result<(), Error> {
    let company_id = company_id.to_owned();
    let job_id = job_id.to_owned();
    unit.run(TransactionOptions::default(), move |c| {
        let company_id = company_id.clone();
        let job_id = job_id.clone();
        let code = code.clone();
        Box::pin(async move {
            mark_night_audit_job_blocked_for_company(c, &company_id, &job_id, &code, now).await?;
            Ok(())
        })
    })
    .await
}

/// Run one retained day-close job turn in its own serializable unit.
pub async fn run_night_audit_job(
    unit: &PgUnitOfWork,
    job: &PmsNightAuditJob,
    actor: &PmsNightAuditActor,
    key: &CommandKey,
    now: i64,
) -> Result<PmsNightAuditSettlement, Error> {
    let company_id = actor.board.company_id.clone();
    let actor = actor.clone();
    let key = key.clone();
    let command = step_command(job);
    let result = unit
        .run(TransactionOptions::default(), move |c| {
            let actor = actor.clone();
            let key = key.clone();
            let command = command.clone();
            Box::pin(async move {
                let mut repository = PgPmsNightAuditRepository::new(c);
                pms_night_audit_step_on_repository(&actor, &key, &command, &mut repository, now)
                    .await
            })
        })
        .await;
    settle(unit, &company_id, &job.id, now, result).await
}

pub async fn run_night_audit_job_with_posting<P>(
    unit: &PgUnitOfWork,
    job: &PmsNightAuditJob,
    actor: &PmsNightAuditActor,
    posting: &mut P,
    key: &CommandKey,
    now: i64,
) -> Result<PmsNightAuditSettlement, Error>
where
    P: PmsNightPostingPort,
    Error: From<P::Error>,
{
    let company_id = actor.board.company_id.clone();
    let actor = actor.clone();
    let key = key.clone();
    let command = step_command(job);
    let result = unit
        .run_with_context(TransactionOptions::default(), posting, move |c, posting| {
            let actor = actor.clone();
            let key = key.clone();
            let command = command.clone();
            Box::pin(async move {
                let mut repository = PgPmsNightAuditRepository::new(c);
                pms_night_audit_step_with_posting(
                    &actor,
                    &key,
                    &command,
                    &mut repository,
                    posting,
                    now,
                )
                .await
            })
        })
        .await;
    settle(unit, &company_id, &job.id, now, result).await
}

pub trait PmsNightRevalidator: Send + Sync {
    fn revalidate<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, PmsNightAuditActor, BusinessError>;
}

pub async fn run_night_audit_job_with_revalidation<R>(
    unit: &PgUnitOfWork,
    job: &PmsNightAuditJob,
    actor: &PmsNightAuditActor,
    revalidator: &R,
    key: &CommandKey,
    now: i64,
) -> Result<PmsNightAuditSettlement, Error>
where
    R: PmsNightRevalidator,
{
    let company_id = actor.board.company_id.clone();
    let key = key.clone();
    let command = step_command(job);
    let mut revalidator = revalidator;
    let result = unit
        .run_with_context(
            TransactionOptions::default(),
            &mut revalidator,
            move |c, revalidator| {
                let key = key.clone();
                let command = command.clone();
                Box::pin(async move {
                    let actor = revalidator.revalidate(c).await?;
                let mut repository = PgPmsNightAuditRepository::new(c);
                pms_night_audit_step_on_repository(&actor, &key, &command, &mut repository, now)
                    .await
            })
        })
        .await;
    settle(unit, &company_id, &job.id, now, result).await
}

fn permanent_guard(code: &str) -> bool {
    matches!(
        code,
        "PMS_GUEST_PAYMENT_PORT_REQUIRED" | "PMS_NIGHT_POSTING_PORT_REQUIRED"
    )
}

fn transient(error: &BusinessError) -> bool {
    !permanent_guard(error.code)
        && matches!(error.code, "PMS_UNAVAILABLE" | "IAM_AUTHORITY_UNAVAILABLE")
}

fn scope_denied(code: &str) -> bool {
    matches!(
        code,
        "PMS_NOT_FOUND"
            | "PERMISSION_REQUIRED"
            | "MODULE_FORBIDDEN"
            | "PMS_BRANCH_REQUIRED"
            | "WORK_CONTEXT_CHANGED"
            | "PMS_COMMAND_CONTEXT_INVALID"
    )
}

async fn settle(
    unit: &PgUnitOfWork,
    company_id: &str,
    job_id: &str,
    now: i64,
    result: Result<PmsNightAuditResult, Error>,
) -> Result<PmsNightAuditSettlement, Error> {
    match result {
        Ok(result) => Ok(PmsNightAuditSettlement::Completed(result)),
        Err(PgTransactionError::Business(error)) if error.code == "PMS_CONFLICT" => {
            Ok(PmsNightAuditSettlement::Retry)
        }
        Err(PgTransactionError::Business(error)) if transient(&error) => {
            Ok(PmsNightAuditSettlement::Retry)
        }
        Err(PgTransactionError::Business(error)) if scope_denied(error.code) => {
            Ok(PmsNightAuditSettlement::Blocked {
                code: error.code.to_owned(),
            })
        }
        Err(PgTransactionError::Business(error)) => {
            record_blocked(unit, company_id, job_id, error.code.to_owned(), now).await?;
            Ok(PmsNightAuditSettlement::Blocked {
                code: error.code.to_owned(),
            })
        }
        Err(PgTransactionError::Persistence(error)) if error.retryable() => {
            Ok(PmsNightAuditSettlement::Retry)
        }
        Err(PgTransactionError::Persistence(_)) => {
            record_blocked(unit, company_id, job_id, "PMS_JOB_FAILED".to_owned(), now).await?;
            Ok(PmsNightAuditSettlement::Blocked {
                code: "PMS_JOB_FAILED".to_owned(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_read_filters_by_property_company_before_limit() {
        let join = READ_FOR_COMPANY_SQL.find("JOIN pms_properties").unwrap();
        let company = READ_FOR_COMPANY_SQL.find("p.company_id=$1").unwrap();
        let limit = READ_FOR_COMPANY_SQL.find("LIMIT $4").unwrap();
        assert!(join < company && company < limit);
    }

    #[test]
    fn scoped_block_mutations_filter_by_property_company() {
        for sql in [BLOCK_JOB_FOR_COMPANY_SQL, BLOCK_RECORD_FOR_COMPANY_SQL] {
            assert!(sql.contains("FROM pms_properties p"));
            assert!(sql.contains("p.company_id=$4"));
        }
    }

    #[test]
    fn step_command_targets_the_job_night_as_worker_step() {
        let job = PmsNightAuditJob {
            id: "night-1".into(),
            property_id: "property-1".into(),
            authority_json: "{}".into(),
        };
        let command = step_command(&job);
        assert_eq!(command.operation(), PmsNightAuditOperation::Step);
        assert!(command.worker);
        assert_eq!(command.property_id, "property-1");
        assert_eq!(command.night_id.as_deref(), Some("night-1"));
    }

    #[test]
    fn production_job_uses_repository_posting_not_unbound() {
        let source = include_str!("night_audit_worker.rs");
        let start = source.find("pub async fn run_night_audit_job(").unwrap();
        let end = source
            .find("pub async fn run_night_audit_job_with_posting")
            .unwrap();
        let production = &source[start..end];
        assert!(production.contains("pms_night_audit_step_on_repository"));
        assert!(production.contains("PgPmsNightAuditRepository::new(c)"));
        assert!(!production.contains("PmsNightPostingUnbound"));
        assert!(!production.contains("run_night_audit_job_with_posting"));
    }

    #[test]
    fn foreign_scope_codes_are_denied_without_blocking() {
        for code in [
            "PMS_NOT_FOUND",
            "PERMISSION_REQUIRED",
            "MODULE_FORBIDDEN",
            "PMS_BRANCH_REQUIRED",
            "WORK_CONTEXT_CHANGED",
            "PMS_COMMAND_CONTEXT_INVALID",
        ] {
            assert!(scope_denied(code), "{code}");
        }
    }

    #[test]
    fn legitimate_blocked_business_codes_still_block() {
        for code in [
            "PMS_SETUP_REQUIRED",
            "PMS_GUEST_PAYMENT_PORT_REQUIRED",
            "PMS_NIGHT_POSTING_PORT_REQUIRED",
            "PMS_RECORD_NOT_FOUND",
            "PMS_JOB_FAILED",
            "IDEMPOTENCY_CONFLICT",
        ] {
            assert!(!scope_denied(code), "{code}");
        }
        assert!(!scope_denied("PMS_CONFLICT"));
    }

    #[test]
    fn denied_settlement_is_returned_before_any_block_recording() {
        let source = include_str!("night_audit_worker.rs");
        let denied = source.find("if scope_denied(error.code)").unwrap();
        let recorded = source.find("record_blocked(unit, company_id").unwrap();
        assert!(denied < recorded);
        let arm = &source[denied..recorded];
        assert!(arm.contains("PmsNightAuditSettlement::Blocked"));
        assert!(!arm.contains("record_blocked"));
    }

    #[test]
    fn transient_business_errors_are_retryable_without_a_block_code() {
        assert!(transient(&BusinessError::new(
            FailureKind::Unavailable,
            "PMS_UNAVAILABLE",
            "unavailable",
        )));
        assert!(transient(&BusinessError::new(
            FailureKind::Forbidden,
            "PMS_UNAVAILABLE",
            "unavailable",
        )));
        assert!(transient(&BusinessError::new(
            FailureKind::Unavailable,
            "IAM_AUTHORITY_UNAVAILABLE",
            "unavailable",
        )));
        assert!(!transient(&BusinessError::new(
            FailureKind::Forbidden,
            "PMS_NIGHT_AUTHORITY_INVALID",
            "invalid",
        )));
        assert!(!transient(&BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "denied",
        )));
        assert!(!scope_denied("PMS_NIGHT_AUTHORITY_INVALID"));
        assert!(!scope_denied("PMS_UNAVAILABLE"));
    }

    #[test]
    fn transient_settlement_retries_before_any_block_recording() {
        let source = include_str!("night_audit_worker.rs");
        let retry = source.find("if transient(&error)").unwrap();
        let recorded = source.find("record_blocked(unit, company_id").unwrap();
        assert!(retry < recorded);
        let arm = &source[retry..recorded];
        assert!(arm.contains("PmsNightAuditSettlement::Retry"));
        assert!(!arm.contains("record_blocked"));
    }

    #[test]
    fn revalidation_runs_on_the_run_connection_before_the_repository_step() {
        let source = include_str!("night_audit_worker.rs");
        let start = source
            .find("pub async fn run_night_audit_job_with_revalidation")
            .unwrap();
        let end = source.find("fn transient(error:").unwrap();
        let run = &source[start..end];
        let revalidated = run.find("revalidator.revalidate(c)").unwrap();
        let repository = run.find("PgPmsNightAuditRepository::new(c)").unwrap();
        let step = run.find("pms_night_audit_step_on_repository").unwrap();
        assert!(revalidated < repository && repository < step);
    }

    #[test]
    fn permanent_port_guards_are_not_transient_or_scope_denied() {
        for code in [
            "PMS_GUEST_PAYMENT_PORT_REQUIRED",
            "PMS_NIGHT_POSTING_PORT_REQUIRED",
        ] {
            assert!(permanent_guard(code), "{code}");
            assert!(!scope_denied(code), "{code}");
            for kind in [FailureKind::Unavailable, FailureKind::Forbidden] {
                assert!(
                    !transient(&BusinessError::new(kind, code, "required")),
                    "{code}"
                );
            }
        }
    }

    #[test]
    fn unavailable_kind_alone_is_not_transient() {
        for code in [
            "PMS_GUEST_CREDIT_REQUIRES_FINANCE",
            "PMS_NIGHT_POSTING_INVALID",
            "PMS_NIGHT_AUDIT_RECORD_INVALID",
        ] {
            assert!(
                !transient(&BusinessError::new(
                    FailureKind::Unavailable,
                    code,
                    "unavailable",
                )),
                "{code}"
            );
            assert!(!permanent_guard(code), "{code}");
            assert!(!scope_denied(code), "{code}");
        }
        assert!(!permanent_guard("PMS_UNAVAILABLE"));
        assert!(!permanent_guard("IAM_AUTHORITY_UNAVAILABLE"));
    }
}

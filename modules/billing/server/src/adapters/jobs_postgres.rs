use crate::application::BillingFuture;
use crate::application::jobs::{BillingJobFacts, BillingJobRepository};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

pub const TRY_LOCK_SQL: &str = "SELECT pg_try_advisory_lock(hashtextextended($1,0))";
pub const UNLOCK_SQL: &str = "SELECT pg_advisory_unlock(hashtextextended($1,0))";
pub const CLAIM_SQL: &str = "WITH claimed AS (SELECT j.id FROM billing_jobs j \
     WHERE j.holding_id=$1 AND j.state='pending' AND j.next_at<=$2 \
     ORDER BY j.created_at,j.id FOR UPDATE SKIP LOCKED LIMIT $3), \
     updated AS (UPDATE billing_jobs j SET attempts=j.attempts FROM claimed c WHERE j.id=c.id \
     RETURNING j.id,j.holding_id,j.invoice_id,j.kind,j.progress_json,j.attempts,j.created_at) \
     SELECT u.id,u.holding_id,u.invoice_id,u.kind,u.progress_json,u.attempts FROM updated u \
     ORDER BY u.created_at,u.id";
pub const RETAIN_PROGRESS_SQL: &str = "UPDATE billing_jobs SET progress_json=$1 \
     WHERE id=$2 AND holding_id=$3 AND attempts=$4 AND state='pending'";
pub const COMPLETE_JOB_SQL: &str = "UPDATE billing_jobs SET state='done',last_error=NULL \
     WHERE id=$1 AND holding_id=$2 AND attempts=$3 AND state='pending'";
pub const RESCHEDULE_JOB_SQL: &str = "UPDATE billing_jobs SET attempts=attempts+1,state=$1,next_at=$2,last_error=$3 \
     WHERE id=$4 AND holding_id=$5 AND attempts=$6 AND state='pending'";

#[derive(Clone, Debug, Eq, PartialEq)]
struct ClaimedJob {
    job_id: String,
    holding_id: String,
    attempts: i64,
}

fn stale() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "BILLING_JOB_LEASE_STALE",
        "Billing job lease is stale.",
    )
    .into()
}

fn lock_required() -> Error {
    PersistenceError::new("BILLING_JOB_TENANT_LOCK_REQUIRED").into()
}

fn tenant_key(holding_id: &str) -> String {
    format!("billing:{holding_id}")
}

fn valid_lock_key(key: &str) -> bool {
    key.strip_prefix("billing:")
        .is_some_and(|holding| !holding.is_empty())
}

fn find_claim<'a>(claimed: &'a [ClaimedJob], job_id: &str) -> Option<&'a ClaimedJob> {
    claimed.iter().find(|claim| claim.job_id == job_id)
}

fn register(claimed: &mut Vec<ClaimedJob>, claim: ClaimedJob) {
    if find_claim(claimed, &claim.job_id).is_none() {
        claimed.push(claim);
    }
}

fn applied(rows: u64) -> Result<(), Error> {
    if rows == 1 {
        Ok(())
    } else {
        Err(stale())
    }
}

pub struct PgBillingJobRepository {
    pool: DatabasePool,
    connection: Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
    locked_key: Option<String>,
    claimed: Vec<ClaimedJob>,
}

impl PgBillingJobRepository {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            connection: None,
            locked_key: None,
            claimed: Vec::new(),
        }
    }

    fn connection(&mut self) -> Result<&mut PgConnection, Error> {
        self.connection
            .as_mut()
            .map(|connection| &mut **connection)
            .ok_or_else(lock_required)
    }

    fn claim(&self, job_id: &str) -> Result<ClaimedJob, Error> {
        find_claim(&self.claimed, job_id).cloned().ok_or_else(stale)
    }

    fn release_claim(&mut self, job_id: &str) {
        self.claimed.retain(|claim| claim.job_id != job_id);
    }
}

impl Drop for PgBillingJobRepository {
    fn drop(&mut self) {
        if self.locked_key.is_some() {
            if let Some(connection) = self.connection.as_mut() {
                connection.close_on_drop();
            }
        }
    }
}

impl BillingJobRepository for PgBillingJobRepository {
    type Error = Error;

    fn try_lock<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            if !valid_lock_key(key) {
                return Err(PersistenceError::new("BILLING_JOB_LOCK_KEY_INVALID").into());
            }
            if self.locked_key.as_deref() == Some(key) {
                return Ok(true);
            }
            if self.locked_key.is_some() {
                return Ok(false);
            }
            let mut connection = self.pool.raw().acquire().await?;
            let locked: bool = sqlx::query_scalar::<_, bool>(TRY_LOCK_SQL)
                .bind(key)
                .fetch_one(&mut *connection)
                .await?;
            if locked {
                self.connection = Some(connection);
                self.locked_key = Some(key.to_owned());
            }
            Ok(locked)
        })
    }

    fn unlock<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if self.locked_key.as_deref() != Some(key) {
                return Err(PersistenceError::new("BILLING_JOB_LOCK_NOT_HELD").into());
            }
            self.locked_key = None;
            self.claimed.clear();
            let Some(mut connection) = self.connection.take() else {
                return Err(lock_required());
            };
            let result = sqlx::query(UNLOCK_SQL)
                .bind(key)
                .execute(&mut *connection)
                .await;
            match result {
                Ok(_) => Ok(()),
                Err(error) => {
                    connection.close_on_drop();
                    Err(error.into())
                }
            }
        })
    }

    fn pending_jobs<'a>(
        &'a mut self,
        holding_id: &'a str,
        now: TimestampMillis,
        limit: u32,
    ) -> BillingFuture<'a, Vec<BillingJobFacts>, Self::Error> {
        Box::pin(async move {
            if self.locked_key.as_deref() != Some(tenant_key(holding_id).as_str()) {
                return Err(lock_required());
            }
            let limit = i32::try_from(limit)
                .map_err(|_| PersistenceError::new("BILLING_JOB_LIMIT_INVALID"))?;
            let rows = sqlx::query(CLAIM_SQL)
                .bind(holding_id)
                .bind(now.get())
                .bind(limit)
                .fetch_all(&mut *self.connection()?)
                .await?;
            let mut jobs = Vec::with_capacity(rows.len());
            for row in &rows {
                let job = BillingJobFacts {
                    id: row.try_get("id")?,
                    holding_id: row.try_get("holding_id")?,
                    invoice_id: row.try_get("invoice_id")?,
                    kind: row.try_get("kind")?,
                    progress_json: row.try_get("progress_json")?,
                    attempts: i64::from(row.try_get::<i32, _>("attempts")?),
                };
                register(
                    &mut self.claimed,
                    ClaimedJob {
                        job_id: job.id.clone(),
                        holding_id: job.holding_id.clone(),
                        attempts: job.attempts,
                    },
                );
                jobs.push(job);
            }
            Ok(jobs)
        })
    }

    fn retain_progress<'a>(
        &'a mut self,
        job_id: &'a str,
        progress_json: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let claim = self.claim(job_id)?;
            let rows = sqlx::query(RETAIN_PROGRESS_SQL)
                .bind(progress_json)
                .bind(job_id)
                .bind(&claim.holding_id)
                .bind(claim.attempts)
                .execute(&mut *self.connection()?)
                .await?
                .rows_affected();
            applied(rows)
        })
    }

    fn complete_job<'a>(
        &'a mut self,
        job_id: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let claim = self.claim(job_id)?;
            let rows = sqlx::query(COMPLETE_JOB_SQL)
                .bind(job_id)
                .bind(&claim.holding_id)
                .bind(claim.attempts)
                .execute(&mut *self.connection()?)
                .await?
                .rows_affected();
            applied(rows)?;
            self.release_claim(job_id);
            Ok(())
        })
    }

    fn reschedule_job<'a>(
        &'a mut self,
        job_id: &'a str,
        state: &'a str,
        next_at: TimestampMillis,
        code: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if state != "pending" && state != "attention" {
                return Err(PersistenceError::new("BILLING_JOB_STATE_INVALID").into());
            }
            let claim = self.claim(job_id)?;
            let rows = sqlx::query(RESCHEDULE_JOB_SQL)
                .bind(state)
                .bind(next_at.get())
                .bind(code)
                .bind(job_id)
                .bind(&claim.holding_id)
                .bind(claim.attempts)
                .execute(&mut *self.connection()?)
                .await?
                .rows_affected();
            applied(rows)?;
            self.release_claim(job_id);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_repository<R: BillingJobRepository<Error = Error>>() {}

    #[test]
    fn signature_matches_composition_port() {
        assert_repository::<PgBillingJobRepository>();
    }

    #[test]
    fn tenant_lock_key_is_holding_scoped() {
        assert_eq!(tenant_key("h001"), "billing:h001");
        assert!(valid_lock_key("billing:h001"));
        assert!(!valid_lock_key("billing:"));
        assert!(!valid_lock_key("h001"));
    }

    #[test]
    fn claim_lookup_is_exact_and_deduped() {
        let mut claimed = Vec::new();
        register(
            &mut claimed,
            ClaimedJob {
                job_id: "job-1".into(),
                holding_id: "h001".into(),
                attempts: 2,
            },
        );
        register(
            &mut claimed,
            ClaimedJob {
                job_id: "job-1".into(),
                holding_id: "h001".into(),
                attempts: 9,
            },
        );
        register(
            &mut claimed,
            ClaimedJob {
                job_id: "job-2".into(),
                holding_id: "h001".into(),
                attempts: 0,
            },
        );
        assert_eq!(claimed.len(), 2);
        assert_eq!(find_claim(&claimed, "job-1").unwrap().attempts, 2);
        assert_eq!(find_claim(&claimed, "job-1").unwrap().holding_id, "h001");
        assert!(find_claim(&claimed, "job-9").is_none());
    }

    #[test]
    fn lock_sql_is_non_blocking_session_lock() {
        assert!(TRY_LOCK_SQL.contains("pg_try_advisory_lock(hashtextextended($1,0))"));
        assert!(!TRY_LOCK_SQL.contains("xact"));
        assert!(UNLOCK_SQL.contains("pg_advisory_unlock(hashtextextended($1,0))"));
    }

    #[test]
    fn claim_sql_scopes_holding_state_and_due_at_atomically() {
        assert!(CLAIM_SQL.contains("j.holding_id=$1"));
        assert!(CLAIM_SQL.contains("j.state='pending'"));
        assert!(CLAIM_SQL.contains("j.next_at<=$2"));
        assert!(CLAIM_SQL.contains("ORDER BY j.created_at,j.id FOR UPDATE SKIP LOCKED LIMIT $3"));
        assert!(CLAIM_SQL.contains("updated AS (UPDATE billing_jobs j SET attempts=j.attempts FROM claimed c WHERE j.id=c.id"));
        assert!(CLAIM_SQL.contains("RETURNING j.id,j.holding_id,j.invoice_id,j.kind,j.progress_json,j.attempts,j.created_at"));
        assert!(CLAIM_SQL.contains("SELECT u.id,u.holding_id,u.invoice_id,u.kind,u.progress_json,u.attempts FROM updated u ORDER BY u.created_at,u.id"));
    }

    #[test]
    fn write_sql_fences_holding_exact_attempt_and_pending_state() {
        assert!(RETAIN_PROGRESS_SQL.contains("holding_id=$3 AND attempts=$4 AND state='pending'"));
        assert!(COMPLETE_JOB_SQL.contains("state='done',last_error=NULL"));
        assert!(COMPLETE_JOB_SQL.contains("holding_id=$2 AND attempts=$3 AND state='pending'"));
        assert!(RESCHEDULE_JOB_SQL.contains("attempts=attempts+1,state=$1,next_at=$2,last_error=$3"));
        assert!(RESCHEDULE_JOB_SQL.contains("holding_id=$5 AND attempts=$6 AND state='pending'"));
    }

    #[test]
    fn applied_rejects_stale_lease_writes() {
        assert!(applied(1).is_ok());
        assert!(applied(0).is_err());
        assert!(applied(2).is_err());
    }

    #[tokio::test]
    #[ignore = "requires isolated ERPX_BILLING_JOBS_TEST_DATABASE_URL"]
    async fn unlock_failure_discards_locked_connection() {
        let url = std::env::var("ERPX_BILLING_JOBS_TEST_DATABASE_URL")
            .ok()
            .filter(|url| !url.is_empty())
            .expect("ERPX_BILLING_JOBS_TEST_DATABASE_URL must be set for explicit run");
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config = DatabaseConfig::from_url(&url).unwrap();
        let pool = connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: std::time::Duration::from_secs(5),
            },
        )
        .unwrap();
        let key = "billing:unlock-regression";
        let mut repo = PgBillingJobRepository::new(pool.clone());
        assert!(repo.try_lock(key).await.unwrap());
        let pid: i32 = sqlx::query_scalar::<_, i32>("SELECT pg_backend_pid()")
            .fetch_one(&mut **repo.connection.as_mut().unwrap())
            .await
            .unwrap();
        let mut killer = pool.raw().acquire().await.unwrap();
        let killer_pid: i32 = sqlx::query_scalar::<_, i32>("SELECT pg_backend_pid()")
            .fetch_one(&mut *killer)
            .await
            .unwrap();
        assert_ne!(killer_pid, pid);
        let current_pid: i32 = sqlx::query_scalar::<_, i32>("SELECT pg_backend_pid()")
            .fetch_one(&mut **repo.connection.as_mut().unwrap())
            .await
            .unwrap();
        assert_eq!(current_pid, pid);
        let terminated: bool = sqlx::query_scalar::<_, bool>(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE pid=$1 AND datname=current_database() AND backend_type='client backend' AND pid<>pg_backend_pid()",
        )
        .bind(pid)
        .fetch_one(&mut *killer)
        .await
        .unwrap();
        assert!(terminated);
        drop(killer);
        for _ in 0..50 {
            let alive = sqlx::query_scalar::<_, i32>("SELECT 1")
                .fetch_one(&mut **repo.connection.as_mut().unwrap())
                .await;
            if alive.is_err() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(repo.unlock(key).await.is_err());
        assert!(repo.connection.is_none());
        assert!(repo.locked_key.is_none());
        assert!(repo.claimed.is_empty());
        let mut next = PgBillingJobRepository::new(pool);
        let mut locked = false;
        for _ in 0..50 {
            if next.try_lock(key).await.unwrap() {
                locked = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(locked);
        next.unlock(key).await.unwrap();
    }
}

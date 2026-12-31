//! Durable PostgreSQL outbox queue on the caller's connection.
//!
//! Every mutation writes the native-runtime transaction setting in the same
//! statement as the queue update. The static owner predicate is supplied by the
//! worker composition and must never contain request, user or provider input.
use crate::domain::jobs::{
    DEFAULT_LEASE_MILLIS, OutboxJob, OutboxRetrySchedule, retry_schedule, truncate_error_code,
};
use sqlx::{AssertSqlSafe, PgConnection, Row};

fn invalid(code: &'static str) -> sqlx::Error {
    sqlx::Error::Protocol(code.into())
}

fn validate(owned: &str, token: &str, now: i64) -> Result<(), sqlx::Error> {
    if owned.trim().is_empty() || token.is_empty() || token.len() > 180 {
        return Err(invalid("INVALID_NATIVE_JOB_CLAIM"));
    }
    if !(0..=9_007_199_254_740_991).contains(&now) {
        return Err(invalid("INVALID_NATIVE_JOB_CLOCK"));
    }
    Ok(())
}

fn job(row: &sqlx::postgres::PgRow) -> Result<OutboxJob, sqlx::Error> {
    Ok(OutboxJob {
        id: row.try_get("id")?,
        event_type: row.try_get("event_type")?,
        aggregate_type: row.try_get("aggregate_type")?,
        aggregate_id: row.try_get("aggregate_id")?,
        aggregate_version: row.try_get("aggregate_version")?,
        payload_json: row.try_get("payload_json")?,
        attempts: row.try_get("attempts")?,
        lease_token: row.try_get("lease_token")?,
    })
}

macro_rules! lease_live {
    () => {
        "claim_until IS NOT NULL AND claim_until>=$1"
    };
}
const RENEW_SQL: &str = concat!(
    "WITH runtime_owner AS MATERIALIZED (SELECT set_config('erpx.outbox_runtime','native-rust',true)) \
     UPDATE outbox_events SET claim_until=$4 FROM runtime_owner \
     WHERE id=$2 AND lease_token=$3 AND processed_at IS NULL AND dead_letter_at IS NULL AND ",
    lease_live!()
);
const COMPLETE_SQL: &str = concat!(
    "WITH runtime_owner AS MATERIALIZED (SELECT set_config('erpx.outbox_runtime','native-rust',true)) \
     UPDATE outbox_events SET processed_at=$1,published_at=$1,claim_until=NULL,\
     lease_token=NULL,last_error=NULL FROM runtime_owner \
     WHERE id=$2 AND lease_token=$3 AND processed_at IS NULL AND dead_letter_at IS NULL AND ",
    lease_live!()
);
const FAIL_SQL: &str = concat!(
    "WITH runtime_owner AS MATERIALIZED (SELECT set_config('erpx.outbox_runtime','native-rust',true)) \
     UPDATE outbox_events SET claim_until=NULL,lease_token=NULL,next_attempt_at=$2,\
     last_error=$3,dead_letter_at=$4 FROM runtime_owner \
     WHERE id=$5 AND lease_token=$6 AND processed_at IS NULL AND dead_letter_at IS NULL AND ",
    lease_live!()
);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaimedJob {
    pub job: OutboxJob,
    pub prior_lease_present: bool,
    pub prior_claim_until: Option<i64>,
    pub prior_attempts: i64,
}

impl ClaimedJob {
    pub fn orphaned(&self, now: i64) -> bool {
        self.prior_lease_present
            && self
                .prior_claim_until
                .is_some_and(|claim_until| claim_until < now)
    }
}

fn claim_sql(owned: &str) -> String {
    format!(
        "WITH runtime_owner AS MATERIALIZED (SELECT set_config('erpx.outbox_runtime','native-rust',true)), \
         picked AS MATERIALIZED (SELECT e.id,(e.lease_token IS NOT NULL) AS prior_lease_present,\
           e.claim_until AS prior_claim_until,e.attempts AS prior_attempts \
           FROM outbox_events e \
           WHERE e.processed_at IS NULL AND e.dead_letter_at IS NULL \
             AND e.next_attempt_at<=$3 AND (e.claim_until IS NULL OR e.claim_until<$3) \
             AND ({owned}) \
           ORDER BY e.created_at,e.id FOR UPDATE OF e SKIP LOCKED LIMIT 1) \
         UPDATE outbox_events o SET lease_token=$1,claim_until=$2,attempts=o.attempts+1 \
         FROM runtime_owner,picked p \
         WHERE o.id=p.id \
         RETURNING o.id,o.event_type,o.aggregate_type,o.aggregate_id,o.aggregate_version,\
         o.payload_json,o.attempts,o.lease_token,\
         p.prior_lease_present,p.prior_claim_until,p.prior_attempts"
    )
}

fn claimed(row: &sqlx::postgres::PgRow) -> Result<ClaimedJob, sqlx::Error> {
    Ok(ClaimedJob {
        job: job(row)?,
        prior_lease_present: row.try_get("prior_lease_present")?,
        prior_claim_until: row.try_get("prior_claim_until")?,
        prior_attempts: row.try_get("prior_attempts")?,
    })
}

pub async fn claim_with_prior(
    connection: &mut PgConnection,
    owned: &str,
    token: &str,
    now: i64,
) -> Result<Option<ClaimedJob>, sqlx::Error> {
    validate(owned, token, now)?;
    let row = sqlx::query(AssertSqlSafe(claim_sql(owned)))
        .bind(token)
        .bind(now.saturating_add(DEFAULT_LEASE_MILLIS))
        .bind(now)
        .fetch_optional(connection)
        .await?;
    row.as_ref().map(claimed).transpose()
}

/// Claim one ready event owned by the supplied static predicate. An expired or
/// absent lease is eligible; a live lease is never stolen or renewed.
pub async fn claim(
    connection: &mut PgConnection,
    owned: &str,
    token: &str,
    now: i64,
) -> Result<Option<OutboxJob>, sqlx::Error> {
    Ok(claim_with_prior(connection, owned, token, now)
        .await?
        .map(|claimed| claimed.job))
}

fn validate_guard(guard: &str, now: i64) -> Result<(), sqlx::Error> {
    if guard.trim().is_empty()
        || guard.len() > 16 * 1024
        || !(0..=9_007_199_254_740_991).contains(&now)
    {
        return Err(invalid("INVALID_NATIVE_JOB_CLAIM"));
    }
    Ok(())
}

fn exists_sql(guard: &str) -> String {
    format!(
        "SELECT EXISTS(SELECT 1 FROM outbox_events e \
         WHERE e.processed_at IS NULL AND e.dead_letter_at IS NULL \
           AND e.next_attempt_at<=$1 AND (e.claim_until IS NULL OR e.claim_until<$1) \
           AND ({guard}))"
    )
}

pub async fn due_exists(
    connection: &mut PgConnection,
    guard: &str,
    now: i64,
) -> Result<bool, sqlx::Error> {
    validate_guard(guard, now)?;
    let found: bool = sqlx::query_scalar(AssertSqlSafe(exists_sql(guard)))
        .bind(now)
        .fetch_one(connection)
        .await?;
    Ok(found)
}

/// Extend the exact live lease. A stale token, completed event or dead letter
/// returns `false`; the caller must stop work rather than retry the update.
pub async fn renew(
    connection: &mut PgConnection,
    id: &str,
    lease_token: &str,
    now: i64,
) -> Result<bool, sqlx::Error> {
    if id.is_empty() || lease_token.is_empty() || now < 0 {
        return Err(invalid("INVALID_NATIVE_JOB_LEASE"));
    }
    Ok(sqlx::query(RENEW_SQL)
    .bind(now)
    .bind(id)
    .bind(lease_token)
    .bind(now.saturating_add(DEFAULT_LEASE_MILLIS))
    .execute(connection)
    .await?
    .rows_affected()
        == 1)
}

/// The exact terminal outcome of an acknowledgement attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeaseCompletion {
    /// This call moved the exact leased event to processed/published.
    Applied,
    /// The event is already terminal. A crash after the durable effect commit
    /// and before this acknowledgement is recovered as success, never replayed.
    AlreadyCompleted,
    /// A live event belongs to another token or the row no longer exists.
    LeaseLost,
}

/// Acknowledge the exact leased event after its durable effect committed.
///
/// Completion is idempotent: an event already marked processed is returned as
/// `AlreadyCompleted` instead of looking like a stolen lease. Any other
/// zero-row result remains `LeaseLost` and must not be treated as success.
pub async fn complete_lease(
    connection: &mut PgConnection,
    id: &str,
    lease_token: &str,
    now: i64,
) -> Result<LeaseCompletion, sqlx::Error> {
    if id.is_empty() || lease_token.is_empty() || now < 0 {
        return Err(invalid("INVALID_NATIVE_JOB_LEASE"));
    }
    let applied = sqlx::query(COMPLETE_SQL)
    .bind(now)
    .bind(id)
    .bind(lease_token)
    .execute(&mut *connection)
    .await?
    .rows_affected()
        == 1;
    if applied {
        return Ok(LeaseCompletion::Applied);
    }
    let completed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM outbox_events WHERE id=$1 AND processed_at IS NOT NULL)",
    )
    .bind(id)
    .fetch_one(&mut *connection)
    .await?;
    Ok(if completed {
        LeaseCompletion::AlreadyCompleted
    } else {
        LeaseCompletion::LeaseLost
    })
}

/// Acknowledge the exact leased event after its durable effect committed.
///
/// Retained TypeScript ignored the affected-row count of this statement. This
/// boolean therefore reports both a fresh acknowledgement and an already
/// terminal event as success; `complete_lease` exposes the reason.
pub async fn complete(
    connection: &mut PgConnection,
    id: &str,
    lease_token: &str,
    now: i64,
) -> Result<bool, sqlx::Error> {
    Ok(matches!(
        complete_lease(connection, id, lease_token, now).await?,
        LeaseCompletion::Applied | LeaseCompletion::AlreadyCompleted
    ))
}

/// Release a failed attempt with bounded exponential backoff and dead-letter
/// the sixth failure attempt. The caller-supplied code is truncated exactly
/// like the retained worker's UTF-16 slice.
pub async fn fail(
    connection: &mut PgConnection,
    id: &str,
    lease_token: &str,
    attempts: i64,
    now: i64,
    code: &str,
) -> Result<bool, sqlx::Error> {
    if id.is_empty() || lease_token.is_empty() || now < 0 || attempts < 0 {
        return Err(invalid("INVALID_NATIVE_JOB_LEASE"));
    }
    let OutboxRetrySchedule {
        next_attempt_at,
        dead_letter_at,
    } = retry_schedule(attempts, now);
    Ok(sqlx::query(FAIL_SQL)
    .bind(now)
    .bind(next_attempt_at)
    .bind(truncate_error_code(code))
    .bind(dead_letter_at)
    .bind(id)
    .bind(lease_token)
    .execute(connection)
    .await?
    .rows_affected()
        == 1)
}

/// Requeue exactly one dead-lettered event under a static owner predicate.
///
/// The caller must write its audit/receipt in the same unit. A different
/// `dead_letter_at`, a processed event or an event outside the predicate is
/// never requeued.
pub async fn requeue_dead_letter(
    connection: &mut PgConnection,
    owned: &str,
    id: &str,
    dead_letter_at: i64,
    now: i64,
) -> Result<bool, sqlx::Error> {
    if owned.trim().is_empty()
        || owned.len() > 16 * 1024
        || id.is_empty()
        || id.len() > 180
        || !(0..=9_007_199_254_740_991).contains(&dead_letter_at)
        || !(0..=9_007_199_254_740_991).contains(&now)
    {
        return Err(invalid("INVALID_NATIVE_JOB_REQUEUE"));
    }
    Ok(sqlx::query(AssertSqlSafe(format!(
        "WITH runtime_owner AS MATERIALIZED (SELECT set_config('erpx.outbox_runtime','native-rust',true)) \
         UPDATE outbox_events e SET dead_letter_at=NULL,next_attempt_at=$1,attempts=0,\
         claim_until=NULL,lease_token=NULL,last_error=NULL FROM runtime_owner \
         WHERE e.id=$2 AND e.dead_letter_at=$3 AND e.processed_at IS NULL AND ({owned})"
    )))
    .bind(now)
    .bind(id)
    .bind(dead_letter_at)
    .execute(connection)
    .await?
    .rows_affected()
        == 1)
}

/// Requeue one exact dead-lettered event and write one Runtime operator audit
/// row in the caller's current transaction.
///
/// `owned` remains a static SQL predicate. The caller commits or rolls back the
/// whole unit; this function never opens or commits a transaction.
pub struct DeadLetterRequeue<'a> {
    pub owned: &'static str,
    pub id: &'a str,
    pub dead_letter_at: i64,
    pub now: i64,
    pub reason: &'a str,
    pub audit_id: &'a str,
    pub holding_id: &'a str,
}

pub async fn requeue_dead_letter_with_audit(
    connection: &mut PgConnection,
    request: DeadLetterRequeue<'_>,
) -> Result<bool, sqlx::Error> {
    let DeadLetterRequeue {
        owned,
        id,
        dead_letter_at,
        now,
        reason,
        audit_id,
        holding_id,
    } = request;
    let reason = reason.trim();
    if owned.trim().is_empty()
        || owned.len() > 16 * 1024
        || id.is_empty()
        || id.len() > 180
        || audit_id.is_empty()
        || audit_id.len() > 180
        || holding_id.trim().is_empty()
        || holding_id.len() > 128
        || reason.chars().count() < 3
        || reason.chars().count() > 2000
        || !(0..=9_007_199_254_740_991).contains(&dead_letter_at)
        || !(0..=9_007_199_254_740_991).contains(&now)
        || dead_letter_at > now
    {
        return Err(invalid("INVALID_NATIVE_JOB_REQUEUE"));
    }
    let row = sqlx::query(AssertSqlSafe(format!(
        "SELECT e.aggregate_version,e.attempts,e.last_error,e.payload_json::jsonb->>'companyId' company \
         FROM outbox_events e WHERE e.id=$1 AND e.dead_letter_at=$2 AND e.processed_at IS NULL \
           AND e.published_at IS NULL AND e.lease_token IS NULL AND e.claim_until IS NULL \
           AND ({owned}) FOR UPDATE OF e"
    )))
    .bind(id)
    .bind(dead_letter_at)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(false);
    };
    let version: i64 = row.try_get("aggregate_version")?;
    let attempts: i64 = row.try_get("attempts")?;
    let previous_error: Option<String> = row.try_get("last_error")?;
    let company: Option<String> = row.try_get("companyId").ok().flatten();
    if !requeue_dead_letter(connection, owned, id, dead_letter_at, now).await? {
        return Ok(false);
    }
    let purpose = serde_json::json!({
        "reason": reason,
        "previousAttempts": attempts,
        "previousError": previous_error,
        "deadLetterAt": dead_letter_at,
    })
    .to_string();
    let authority = serde_json::json!({
        "kind": "runtime_service",
        "runtime": "native-rust",
        "worker": "outbox-requeue",
        "holdingId": holding_id,
        "companyId": company,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$1,'runtime:outbox-requeue','runtime:outbox-requeue','runtime.job.retry','runtime_job',$2,$3,$4,$5,$6)",
    )
    .bind(audit_id)
    .bind(id)
    .bind(version)
    .bind(purpose)
    .bind(now)
    .bind(authority)
    .execute(&mut *connection)
    .await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEASE_LIVE: &str = lease_live!();

    #[test]
    fn stale_lease_acknowledgements_require_a_live_lease() {
        assert_eq!(LEASE_LIVE, "claim_until IS NOT NULL AND claim_until>=$1");
        for statement in [RENEW_SQL, COMPLETE_SQL, FAIL_SQL] {
            assert!(statement.contains(LEASE_LIVE), "{statement}");
            assert!(statement.contains("dead_letter_at IS NULL"), "{statement}");
        }
        assert!(COMPLETE_SQL.contains("processed_at IS NULL"));
        for needle in ["claim_until=$4", "id=$2", "lease_token=$3"] {
            assert!(RENEW_SQL.contains(needle), "{needle} in {RENEW_SQL}");
        }
        for needle in [
            "processed_at=$1,published_at=$1",
            "id=$2",
            "lease_token=$3",
        ] {
            assert!(COMPLETE_SQL.contains(needle), "{needle} in {COMPLETE_SQL}");
        }
        for needle in [
            "next_attempt_at=$2",
            "last_error=$3",
            "dead_letter_at=$4",
            "id=$5",
            "lease_token=$6",
        ] {
            assert!(FAIL_SQL.contains(needle), "{needle} in {FAIL_SQL}");
        }
    }

    #[test]
    fn guard_sql_reuses_claim_due_predicates_on_the_same_alias_only() {
        let sql = exists_sql("(e.event_type LIKE 'task.%')");
        assert!(sql.starts_with("SELECT EXISTS(SELECT 1 FROM outbox_events e "));
        for needle in [
            "e.processed_at IS NULL",
            "e.dead_letter_at IS NULL",
            "e.next_attempt_at<=$1",
            "(e.claim_until IS NULL OR e.claim_until<$1)",
            "(e.event_type LIKE 'task.%')",
        ] {
            assert!(sql.contains(needle), "{needle} in {sql}");
        }
        for forbidden in [
            "UPDATE",
            "FOR UPDATE",
            "SKIP LOCKED",
            "set_config",
            "ORDER BY",
        ] {
            assert!(!sql.contains(forbidden), "{forbidden} in {sql}");
        }
    }

    #[test]
    fn guard_validation_rejects_empty_oversized_and_bad_clock() {
        assert!(validate_guard("e.event_type LIKE 'task.%'", 0).is_ok());
        assert!(validate_guard(" ", 0).is_err());
        assert!(validate_guard(&"x".repeat(16 * 1024 + 1), 0).is_err());
        assert!(validate_guard("TRUE", -1).is_err());
        assert!(validate_guard("TRUE", 9_007_199_254_740_992).is_err());
    }

    #[test]
    fn orphaned_requires_a_prior_token_with_an_expired_claim() {
        fn claimed_job(prior_lease_present: bool, prior_claim_until: Option<i64>) -> ClaimedJob {
            ClaimedJob {
                job: OutboxJob {
                    id: "event-1".into(),
                    event_type: "owned".into(),
                    aggregate_type: "synthetic".into(),
                    aggregate_id: "aggregate".into(),
                    aggregate_version: 1,
                    payload_json: "{}".into(),
                    attempts: 6,
                    lease_token: "token-2".into(),
                },
                prior_lease_present,
                prior_claim_until,
                prior_attempts: 5,
            }
        }
        assert!(claimed_job(true, Some(999)).orphaned(1_000));
        assert!(!claimed_job(true, Some(1_000)).orphaned(1_000));
        assert!(!claimed_job(true, Some(1_001)).orphaned(1_000));
        assert!(!claimed_job(true, None).orphaned(1_000));
        assert!(!claimed_job(false, Some(999)).orphaned(1_000));
        assert!(!claimed_job(false, None).orphaned(1_000));
    }

    #[test]
    fn claim_sql_carries_prior_facts_with_one_skip_locked_pick() {
        let sql = claim_sql("e.event_type='owned'");
        assert_eq!(sql.matches("FOR UPDATE OF e SKIP LOCKED").count(), 1);
        assert_eq!(sql.matches("ORDER BY e.created_at,e.id").count(), 1);
        assert_eq!(sql.matches("attempts=o.attempts+1").count(), 1);
        assert_eq!(sql.matches("LIMIT 1").count(), 1);
        assert!(sql.starts_with(
            "WITH runtime_owner AS MATERIALIZED (SELECT set_config('erpx.outbox_runtime','native-rust',true)), picked AS MATERIALIZED (SELECT e.id,"
        ));
        for needle in [
            "picked AS MATERIALIZED (SELECT e.id,(e.lease_token IS NOT NULL) AS prior_lease_present",
            "prior_attempts FROM outbox_events e WHERE e.processed_at IS NULL",
            "LIMIT 1) UPDATE outbox_events o SET lease_token=$1,claim_until=$2,attempts=o.attempts+1 FROM runtime_owner,picked p WHERE o.id=p.id RETURNING o.id",
            "e.processed_at IS NULL AND e.dead_letter_at IS NULL",
            "e.next_attempt_at<=$3 AND (e.claim_until IS NULL OR e.claim_until<$3)",
            "AND (e.event_type='owned')",
            "p.prior_lease_present,p.prior_claim_until,p.prior_attempts",
            "set_config('erpx.outbox_runtime','native-rust',true)",
            "lease_token=$1,claim_until=$2",
        ] {
            assert!(sql.contains(needle), "{needle} in {sql}");
        }
        assert!(!sql.contains("$4"));
    }
}

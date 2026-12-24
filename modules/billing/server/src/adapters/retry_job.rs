//! PostgreSQL adapter for the native Billing job retry command.
//!
//! The caller owns the serializable Control unit. This module locks the
//! Holding account and command key, replays an exact receipt, requeues one
//! Holding-owned job or pending Stripe inbox event, and writes the
//! account-version bump, audit and receipt in the same transaction.

use crate::domain::actor::BillingActor;
use crate::domain::command::{
    CommandReceipt, account_required, receipt_replay, request_invalid, result_json, valid_hash,
};
use crate::domain::retry_job::{RetryJob, ValidatedRetryJob};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId, TimestampMillis};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const REQUEUE_JOB_SQL: &str = "UPDATE billing_jobs SET state='pending',next_at=$2,last_error=NULL \
    WHERE id=$1 AND holding_id=$3 AND state IN ('pending','attention')";
const RETRY_INBOX_SQL: &str = "UPDATE stripe_inbox SET next_at=$2,last_error=NULL WHERE id=$1 AND state='pending' \
    AND payload_json::jsonb #>> '{data,object,customer}'=(\
      SELECT customer_id FROM billing_accounts WHERE holding_id=$3\
    ) RETURNING id";

fn retryable(state: &str) -> bool {
    matches!(state, "pending" | "attention")
}

fn command_lock_key(key: &str) -> String {
    format!("billing-command:{key}")
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "JOB_MISSING", "Job not found.")
}

fn reconciliation_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MANUAL_RECONCILIATION_REQUIRED",
        "Reconcile the ambiguous Stripe operation before retrying. Do not create another invoice.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_RETRY_UNAVAILABLE",
        "The Billing retry is unavailable.",
    )
}

pub async fn execute_retry_job(
    connection: &mut PgConnection,
    actor: &BillingActor,
    target: &HoldingId,
    command: &RetryJob,
    now: TimestampMillis,
) -> Result<CommandReceipt, Error> {
    actor.require_target_command(target, now)?;
    let command = command.validate()?;
    let identity = serde_json::to_string(&serde_json::json!([
        actor.user_id.as_str(),
        target.as_str(),
        "retry",
        command.job_id,
        command.reason,
    ]))
    .map_err(|_| unavailable())?;
    run(connection, actor, target, &command, now, &identity).await
}

async fn run(
    connection: &mut PgConnection,
    actor: &BillingActor,
    target: &HoldingId,
    command: &ValidatedRetryJob,
    now: TimestampMillis,
    identity: &str,
) -> Result<CommandReceipt, Error> {
    let request_hash: String =
        sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
            .bind(identity)
            .fetch_one(&mut *connection)
            .await?;
    if !valid_hash(&request_hash) {
        return Err(unavailable().into());
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(command_lock_key(command.key.as_str()))
        .execute(&mut *connection)
        .await?;
    let receipt =
        sqlx::query("SELECT digest,result_json FROM billing_receipts WHERE id=$1 FOR UPDATE")
            .bind(command.key.as_str())
            .fetch_optional(&mut *connection)
            .await?;
    if let Some(receipt) = receipt {
        let digest: String = receipt.try_get("digest")?;
        let result_json: String = receipt.try_get("result_json")?;
        let replay = CommandReceipt {
            digest,
            result_json,
        };
        if receipt_replay(Some(replay.clone()), &request_hash)?.is_some() {
            return Ok(replay);
        }
    }
    let account =
        sqlx::query("SELECT version FROM billing_accounts WHERE holding_id=$1 FOR UPDATE")
            .bind(target.as_str())
            .fetch_optional(&mut *connection)
            .await?;
    if account.is_none() {
        return Err(account_required().into());
    }
    let job = sqlx::query(
        "SELECT id,state,last_error FROM billing_jobs WHERE id=$1 AND holding_id=$2 FOR UPDATE",
    )
    .bind(&command.job_id)
    .bind(target.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    let mut job_id: Option<String> = None;
    if let Some(job) = job {
        let state: String = job.try_get("state")?;
        if !retryable(&state) {
            return Err(missing().into());
        }
        let last_error: Option<String> = job.try_get("last_error")?;
        if last_error.as_deref() == Some("IDEMPOTENCY_WINDOW_EXPIRED") {
            return Err(reconciliation_required().into());
        }
        job_id = Some(job.try_get("id")?);
    } else {
        let updated = sqlx::query(RETRY_INBOX_SQL)
            .bind(&command.job_id)
            .bind(now.get())
            .bind(target.as_str())
            .fetch_optional(&mut *connection)
            .await?;
        if updated.is_none() {
            return Err(missing().into());
        }
    }
    if let Some(job_id) = job_id {
        let requeued = sqlx::query(REQUEUE_JOB_SQL)
            .bind(&job_id)
            .bind(now.get())
            .bind(target.as_str())
            .execute(&mut *connection)
            .await?;
        if requeued.rows_affected() != 1 {
            return Err(missing().into());
        }
    }
    sqlx::query("UPDATE billing_accounts SET version=version+1 WHERE holding_id=$1")
        .bind(target.as_str())
        .execute(&mut *connection)
        .await?;
    let details = serde_json::json!({
        "jobId": command.job_id,
        "reason": command.reason,
        "action": "retry",
    })
    .to_string();
    sqlx::query(
        "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
         VALUES($1,$2,$3,'retry',$4,$5,$6)",
    )
    .bind(format!("billing-retry-{}", command.key.as_str()))
    .bind(target.as_str())
    .bind(actor.user_id.as_str())
    .bind(&command.reason)
    .bind(&details)
    .bind(now.get())
    .execute(&mut *connection)
    .await?;
    let result = result_json().to_owned();
    sqlx::query(
        "INSERT INTO billing_receipts(id,digest,result_json,created_at) VALUES($1,$2,$3,$4)",
    )
    .bind(command.key.as_str())
    .bind(&request_hash)
    .bind(&result)
    .bind(now.get())
    .execute(&mut *connection)
    .await?;
    Ok(CommandReceipt {
        digest: request_hash,
        result_json: result,
    })
}

pub fn retry_job_command_key(
    key: &str,
) -> Result<erpx_platform_shared_server::public::CommandKey, BusinessError> {
    erpx_platform_shared_server::public::CommandKey::new(key).map_err(|_| request_invalid())
}

pub fn retry_job_command(
    key: erpx_platform_shared_server::public::CommandKey,
    reason: String,
    job_id: erpx_platform_shared_server::public::RecordId,
) -> RetryJob {
    RetryJob {
        key,
        reason,
        job_id,
    }
}

pub fn retry_job_id(value: &str) -> Result<erpx_platform_shared_server::public::RecordId, BusinessError> {
    erpx_platform_shared_server::public::RecordId::new(value).map_err(|_| request_invalid())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retryable_states_are_pending_and_attention_only() {
        assert!(retryable("pending"));
        assert!(retryable("attention"));
        assert!(!retryable("done"));
        assert!(!retryable("running"));
        assert!(!retryable(""));
    }

    #[test]
    fn requeue_sql_is_holding_and_state_fenced() {
        assert!(REQUEUE_JOB_SQL.contains("UPDATE billing_jobs SET state='pending',next_at=$2,last_error=NULL WHERE id=$1"));
        assert!(REQUEUE_JOB_SQL.contains("holding_id=$3 AND state IN ('pending','attention')"));
        assert!(RETRY_INBOX_SQL.contains("UPDATE stripe_inbox SET next_at=$2,last_error=NULL WHERE id=$1 AND state='pending'"));
        assert!(!REQUEUE_JOB_SQL.contains("attempts"));
        assert!(!RETRY_INBOX_SQL.contains("attempts"));
    }

    #[test]
    fn command_lock_key_uses_billing_command_namespace() {
        assert_eq!(command_lock_key("billing:retry:1"), "billing-command:billing:retry:1");
        assert_ne!(command_lock_key("billing:acme"), "billing:acme");
    }
}

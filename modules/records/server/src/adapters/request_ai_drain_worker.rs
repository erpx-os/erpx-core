//! Native Records `request.ai.prepare` drain job unit.
//!
//! This is the native counterpart of the retained jobs-runtime call
//! `drainRequestAi(write, env)` in
//! `platform/runtime/server/src/adapters/runtime/jobs.ts` (and the workflow
//! `job-projector`). The owner port [`drain_request_ai`] deliberately leaves
//! the transaction boundary to its caller; this adapter is that caller. It
//! opens one serializable Holding unit, drives the port once and commits on
//! success. A persistence or input failure is returned without a commit, so
//! dropping the transaction rolls the unit back for the durable runner.
//!
//! No pool, clock, provider, retry or follow-up pass is created here: the
//! composition root supplies the Holding writer connection, the clock reading
//! and the AI provider, and decides retry from
//! [`crate::application::request_ai_drain::should_retry`].

use crate::adapters::request_ai_drain_postgres::PgRequestAiDrainStore;
use crate::application::request_ai_drain::{DrainOutcome, RequestAiProvider, drain_request_ai};
use crate::domain::request_ai_drain as domain;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection};

fn job_args(request_id: Option<&str>, now: i64) -> Result<Option<String>, BusinessError> {
    let filter = domain::validate_request_filter(request_id)?;
    domain::validate_now(now)?;
    Ok(filter)
}

fn require_bare(connection: &PgConnection) -> Result<(), BusinessError> {
    if connection.is_in_transaction() {
        return Err(domain::transaction_required());
    }
    Ok(())
}

fn normalize(error: BusinessError) -> BusinessError {
    if error.code == "REQUEST_AI_DRAIN_RETRY_REQUIRED" {
        domain::drain_unavailable()
    } else {
        error
    }
}

/// Run one native drain job unit on a caller-provided Holding writer
/// connection.
///
/// `connection` is borrowed for the unit only; the caller keeps ownership and
/// may reuse it for the next job. `now` is the caller clock in milliseconds and
/// `request_id` optionally narrows the drain to one request. The provider is
/// called at most once per claimed proposal while the lease is held.
///
/// The unit is committed only when [`drain_request_ai`] succeeds. Any error
/// returns with the transaction uncommitted, which sqlx rolls back on drop.
pub async fn run_drain_job(
    connection: &mut PgConnection,
    now: i64,
    request_id: Option<&str>,
    provider: &impl RequestAiProvider,
) -> Result<DrainOutcome, BusinessError> {
    let filter = job_args(request_id, now)?;
    require_bare(connection)?;
    let mut tx = connection
        .begin()
        .await
        .map_err(|_| domain::drain_unavailable())?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .map_err(|_| domain::drain_unavailable())?;
    let outcome = {
        let mut store = PgRequestAiDrainStore::new(&mut tx);
        drain_request_ai(&mut store, filter.as_deref(), now, provider)
            .await
            .map_err(normalize)?
    };
    tx.commit().await.map_err(|_| domain::drain_unavailable())?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::request_ai_drain::should_retry;
    use erpx_platform_shared_server::public::FailureKind;

    #[test]
    fn invalid_subject_or_clock_is_rejected_before_any_unit() {
        let empty = job_args(Some(""), 1_000).unwrap_err();
        assert_eq!(empty.code, "REQUEST_AI_DRAIN_REQUEST_INVALID");
        assert!(!should_retry(&empty));
        let clock = job_args(None, -1).unwrap_err();
        assert_eq!(clock.code, "REQUEST_AI_DRAIN_NOW_INVALID");
        assert!(!should_retry(&clock));
        assert_eq!(job_args(None, 1_000).unwrap(), None);
        assert_eq!(
            job_args(Some("request-1"), 1_000).unwrap(),
            Some("request-1".to_owned())
        );
    }

    #[test]
    fn retryable_persistence_failure_keeps_retry_classification() {
        let retryable = BusinessError::new(
            FailureKind::Conflict,
            "REQUEST_AI_DRAIN_RETRY_REQUIRED",
            "retry",
        );
        let normalized = normalize(retryable);
        assert_eq!(normalized.code, "REQUEST_AI_DRAIN_UNAVAILABLE");
        assert!(should_retry(&normalized));
        let write = BusinessError::new(
            FailureKind::Unavailable,
            "REQUEST_AI_DRAIN_WRITE_FAILED",
            "write",
        );
        let kept = normalize(write);
        assert_eq!(kept.code, "REQUEST_AI_DRAIN_WRITE_FAILED");
        assert!(!should_retry(&kept));
    }
}

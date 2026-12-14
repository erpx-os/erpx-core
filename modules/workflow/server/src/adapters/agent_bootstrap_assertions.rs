//! Native Workflow-owned statement for the guided-intake agent bootstrap cleanup.
//!
//! Exact port of `clearAgentBootstrapAssertion(db, key, companyId)` in the
//! retained `modules/workflow/server/src/adapters/agent-bootstrap-assertions.ts`.
//! That owner forwards to Collaboration's `nativeClearCommandAssertions(db,
//! companyId, key)`, which resolves through the retained
//! `workflow_command_assertion_clear` notification kind to
//! `DELETE FROM command_assertions WHERE command_id=?`. The same owner statement
//! is already pinned as `REQUEST_AI_ASSERTION_CLEAR_SQL` in this crate; it is
//! reused here rather than duplicated.
//!
//! `company_id` is retained in the port for routing parity with the caller; it
//! is deliberately not in the SQL predicate. The statement runs on the caller's
//! `&mut PgConnection`; no pool, transaction, commit or retry is opened here.

use super::request_ai_effects::REQUEST_AI_ASSERTION_CLEAR_SQL;
use erpx_platform_runtime_server::public::postgres::PersistenceError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

/// Clear the staged bootstrap assertions for one guided-intake request key.
///
/// `company_id` is the retained notification scope; the bound `key` is the
/// `command_id` the retained owner deletes by.
pub async fn clear_agent_bootstrap_assertion(
    connection: &mut PgConnection,
    company_id: &str,
    key: &str,
) -> Result<(), BusinessError> {
    let _ = company_id;
    sqlx::query(REQUEST_AI_ASSERTION_CLEAR_SQL)
        .bind(key)
        .execute(&mut *connection)
        .await
        .map_err(clear_failed)?;
    Ok(())
}

/// Preserve serialization/deadlock classification for a caller retry while
/// keeping every other persistence failure sanitized.
fn clear_failed(error: sqlx::Error) -> BusinessError {
    let persistence = PersistenceError::from(error);
    if persistence.retryable() {
        BusinessError::new(
            FailureKind::Conflict,
            "AGENT_BOOTSTRAP_ASSERTION_RETRY_REQUIRED",
            "The guided-intake assertion cleanup must be retried.",
        )
    } else {
        BusinessError::new(
            FailureKind::Unavailable,
            "AGENT_BOOTSTRAP_ASSERTION_WRITE_FAILED",
            "The guided-intake assertion cleanup could not be written.",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner statement must stay byte-identical to the Collaboration
    /// `WORKFLOW_ASSERTION_CLEAR_SQL`, the wave3
    /// `COMMAND_ASSERTION_CLEAR_SQL` arm and the inline workflow clears,
    /// modulo the D1 `?` / Postgres `$1` placeholder dialect.
    #[test]
    fn bootstrap_clear_uses_the_retained_owner_statement() {
        assert_eq!(
            REQUEST_AI_ASSERTION_CLEAR_SQL,
            "DELETE FROM command_assertions WHERE command_id=$1"
        );
        assert_eq!(
            "DELETE FROM command_assertions WHERE command_id=?".replace('?', "$1"),
            REQUEST_AI_ASSERTION_CLEAR_SQL
        );
        assert_eq!(
            crate::domain::workflow_wave3::COMMAND_ASSERTION_CLEAR_SQL.replace('?', "$1"),
            REQUEST_AI_ASSERTION_CLEAR_SQL
        );
    }
}

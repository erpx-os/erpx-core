//! Owner-owned caller-unit lock statements for Agent.
//!
//! A lock kind is one fixed `SELECT ... FOR SHARE`, transaction advisory lock
//! or `LOCK TABLE` statement. The mounted `agent/lock-plan` route returns it for
//! the caller to execute on its already-open unit; no SQL is accepted from the
//! wire, no lock is opened on a server transaction and the caller keeps its
//! batch order and serializable unit.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Retired `lockSession` private-session control lock.
pub const AG_LOCK_PRIVATE_SESSION: &str = "ag_lock_private_session";
/// Retired `lockApprovedAssignment` approved assignment/version/catalog lock.
pub const AG_LOCK_APPROVED_ASSIGNMENT: &str = "ag_lock_approved_assignment";
/// Retired `lockAssignedPool` pool lock.
pub const AG_LOCK_ASSIGNED_POOL: &str = "ag_lock_assigned_pool";
/// Retired AI gateway Holding advisory lock.
pub const AG_LOCK_GATEWAY_HOLDING: &str = "ag_lock_gateway_holding";
/// Retired AI request budget Company advisory lock.
pub const AG_LOCK_REQUEST_BUDGET: &str = "ag_lock_request_budget";
/// Retired provider source snapshot table lock.
pub const AG_LOCK_PROVIDER_SOURCES: &str = "ag_lock_provider_sources";

const LOCKS: &[NativeLockStatement] = &[
    NativeLockStatement {
        kind: AG_LOCK_PRIVATE_SESSION,
        sql: "SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: AG_LOCK_APPROVED_ASSIGNMENT,
        sql: "SELECT x.id FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog c ON c.id=v.agent_id WHERE x.id=? FOR SHARE OF x,v,c",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: AG_LOCK_ASSIGNED_POOL,
        sql: "SELECT id FROM agent_pools WHERE id=? FOR SHARE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: AG_LOCK_GATEWAY_HOLDING,
        sql: "SELECT pg_advisory_xact_lock(hashtext(?))",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: AG_LOCK_REQUEST_BUDGET,
        sql: "SELECT pg_advisory_xact_lock(hashtextextended(?,0))",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: AG_LOCK_PROVIDER_SOURCES,
        sql: "LOCK TABLE ai_company_settings,ai_connections,ai_connection_revisions IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
];

/// Resolve one allow-listed lock kind to its exact statement.
pub fn lock_statement(kind: &str) -> Option<&'static NativeLockStatement> {
    LOCKS.iter().find(|lock| lock.kind == kind)
}

pub fn is_lock(kind: &str) -> bool {
    lock_statement(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_are_bounded_caller_unit_statements() {
        assert_eq!(LOCKS.len(), 6);
        for lock in LOCKS {
            assert!(lock.kind.starts_with("ag_lock_"));
            assert!(!lock.sql.is_empty());
            assert_eq!(lock.sql.matches('?').count(), lock.bind_count);
            assert_eq!(lock_statement(lock.kind).map(|item| item.kind), Some(lock.kind));
        }
        assert!(!is_lock("ag_lock_unknown"));
        assert_eq!(lock_statement("ag_lock_unknown"), None);
    }
}

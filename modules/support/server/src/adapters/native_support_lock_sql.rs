//! Fixed Support caller-unit lock plans.
//!
//! The axum `support/lock-plan` route resolves the allow-listed `kind` here and
//! returns the exact statement; the TypeScript bridge prepares it on the
//! caller's already-open unit. A lock therefore executes inside the caller's
//! transaction and in the caller's declared order, exactly as the retired
//! TypeScript literals did. No SQL, table name or lock mode is accepted from
//! the wire.

/// A planned owner lock. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal used and `bind_count` the number
/// of positional arguments the caller must send.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeSupportLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

pub const LOCK_TICKET_PORTAL_UNIT: &str = "support_lock_ticket_portal_unit";
pub const LOCK_TICKET_PORTAL_COMPANY: &str = "support_lock_ticket_portal_company";
pub const LOCK_TICKET_PORTAL_SOURCES: &str = "support_lock_ticket_portal_sources";
pub const LOCK_SUPPORT_PACKAGE_COMMAND: &str = "support_lock_support_package_command";
pub const LOCK_SUPPORT_PACKAGE_OBLIGATION: &str = "support_lock_support_package_obligation";
pub const LOCK_SUPPORT_PACKAGE_PORTAL: &str = "support_lock_support_package_portal";
pub const LOCK_PORTAL_PREVIEW_SOURCE: &str = "support_lock_portal_preview_source";
pub const LOCK_TICKET_SOURCE_ROW: &str = "support_lock_ticket_source_row";

const LOCKS: &[NativeSupportLockStatement] = &[
    NativeSupportLockStatement {
        kind: LOCK_TICKET_PORTAL_UNIT,
        sql: "LOCK TABLE command_receipts,command_assertions,audit_events,outbox_events IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeSupportLockStatement {
        kind: LOCK_TICKET_PORTAL_COMPANY,
        sql: "SELECT pg_advisory_xact_lock(hashtextextended(?,0))",
        bind_count: 1,
    },
    NativeSupportLockStatement {
        kind: LOCK_TICKET_PORTAL_SOURCES,
        sql: "LOCK TABLE support_tickets,support_ticket_events,support_ticket_portal_bindings,support_ticket_portal_events,support_ticket_portal_identities,support_ticket_portal_reads,support_ticket_portal_responses,support_ticket_portal_acknowledgements IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeSupportLockStatement {
        kind: LOCK_SUPPORT_PACKAGE_COMMAND,
        sql: "LOCK TABLE command_receipts,audit_events,outbox_events IN SHARE MODE",
        bind_count: 0,
    },
    NativeSupportLockStatement {
        kind: LOCK_SUPPORT_PACKAGE_OBLIGATION,
        sql: "LOCK TABLE support_tickets,support_incidents,support_sessions,support_capabilities,support_sla_alerts IN SHARE MODE",
        bind_count: 0,
    },
    NativeSupportLockStatement {
        kind: LOCK_SUPPORT_PACKAGE_PORTAL,
        sql: "LOCK TABLE support_ticket_portal_bindings,support_ticket_portal_events,support_ticket_portal_identities,support_ticket_portal_reads,support_ticket_portal_responses,support_ticket_portal_acknowledgements IN SHARE MODE",
        bind_count: 0,
    },
    NativeSupportLockStatement {
        kind: LOCK_PORTAL_PREVIEW_SOURCE,
        sql: "LOCK TABLE support_tickets IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeSupportLockStatement {
        kind: LOCK_TICKET_SOURCE_ROW,
        sql: "SELECT id FROM support_tickets WHERE id=? AND company_id=? FOR SHARE",
        bind_count: 2,
    },
];

/// Resolve an allow-listed owner lock kind. Any unregistered kind fails closed.
pub fn lock_statement(kind: &str) -> Option<&'static NativeSupportLockStatement> {
    LOCKS.iter().find(|lock| lock.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_registry_is_fixed_and_placeholder_checked() {
        assert_eq!(LOCKS.len(), 8);
        for lock in LOCKS {
            assert!(lock.kind.starts_with("support_lock_"));
            assert_eq!(lock.sql.matches('?').count(), lock.bind_count, "{}", lock.kind);
            assert!(
                lock.sql.starts_with("LOCK TABLE ")
                    || lock.sql.starts_with("SELECT pg_advisory_xact_lock(")
                    || lock.sql.ends_with(" FOR SHARE"),
                "owner lock must be a bounded lock statement: {}",
                lock.kind
            );
            assert!(!lock.sql.contains(';'));
            assert!(!lock.sql.contains("FOR UPDATE"));
        }
        assert!(lock_statement("support_lock_unknown").is_none());
        assert!(lock_statement("SELECT 1").is_none());
        assert_eq!(
            lock_statement(LOCK_TICKET_SOURCE_ROW).unwrap().bind_count,
            2
        );
    }
}

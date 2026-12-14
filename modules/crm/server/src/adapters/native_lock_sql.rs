//! Owner-owned caller-unit lock plans for CRM. The axum `lock-plan` route
//! returns the fixed statement; the caller executes it on its already-open
//! unit, so the lock and every scoped lease stay in the caller's transaction.
//! No SQL is accepted from the wire.

/// A fixed lock statement and its exact positional bind count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native successor of the CRM purchase source lock.
pub const CRM_LOCK_PURCHASE_SOURCES: &str = "crm_lock_purchase_sources";
/// Native successor of the Marketing CRM package-obligation source lock.
pub const CRM_LOCK_MARKETING_PACKAGE_OBLIGATIONS: &str =
    "crm_lock_marketing_package_obligations";
/// Native successor of the Sales CRM package-obligation source lock.
pub const CRM_LOCK_SALES_PACKAGE_OBLIGATIONS: &str = "crm_lock_sales_package_obligations";
/// Native successor of the identity workflow active-context row lock.
pub const CRM_LOCK_WORKFLOW_ACTIVE_CONTEXT: &str = "crm_lock_workflow_active_context";
/// Native successor of the identity assignment share lock.
pub const CRM_LOCK_ASSIGNMENT_SHARE: &str = "crm_lock_assignment_share";
/// Native successor of the deferred book-boundary statement `SET CONSTRAINTS finance_book_projection IMMEDIATE`.
pub const CRM_LOCK_FINANCE_BOOK_PROJECTION_IMMEDIATE: &str =
    "crm_lock_finance_book_projection_immediate";
/// Native successor of the deferred book-boundary statement `SET CONSTRAINTS finance_book_projection DEFERRED`.
pub const CRM_LOCK_FINANCE_BOOK_PROJECTION_DEFERRED: &str =
    "crm_lock_finance_book_projection_deferred";
/// Native successor of the deferred book-boundary statement `SET CONSTRAINTS ALL IMMEDIATE`.
pub const CRM_LOCK_FINANCE_ALL_CONSTRAINTS_IMMEDIATE: &str =
    "crm_lock_finance_all_constraints_immediate";

const LOCKS: &[NativeLockStatement] = &[
    NativeLockStatement {
        kind: CRM_LOCK_PURCHASE_SOURCES,
        sql: "LOCK TABLE crm_accounts,crm_contacts,crm_guest_links,crm_guest_sharing_events,crm_leads,crm_opportunities,crm_case_events,crm_lead_activities,crm_lead_activity_events IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: CRM_LOCK_MARKETING_PACKAGE_OBLIGATIONS,
        sql: "LOCK TABLE crm_accounts,crm_contacts,crm_guest_links,crm_leads,crm_opportunities,crm_case_events IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: CRM_LOCK_SALES_PACKAGE_OBLIGATIONS,
        sql: "LOCK TABLE crm_accounts,crm_contacts,crm_guest_links,crm_guest_sharing_events,crm_leads,crm_opportunities,crm_case_events,crm_lead_activities,crm_lead_activity_events IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: CRM_LOCK_WORKFLOW_ACTIVE_CONTEXT,
        sql: "SELECT session_id FROM active_work_contexts WHERE session_id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: CRM_LOCK_ASSIGNMENT_SHARE,
        sql: "SELECT id FROM assignments WHERE id=? FOR SHARE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: CRM_LOCK_FINANCE_BOOK_PROJECTION_IMMEDIATE,
        sql: "SET CONSTRAINTS finance_book_projection IMMEDIATE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: CRM_LOCK_FINANCE_BOOK_PROJECTION_DEFERRED,
        sql: "SET CONSTRAINTS finance_book_projection DEFERRED",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: CRM_LOCK_FINANCE_ALL_CONSTRAINTS_IMMEDIATE,
        sql: "SET CONSTRAINTS ALL IMMEDIATE",
        bind_count: 0,
    },
];

/// Resolve an owner lock kind. `None` for every unregistered discriminator.
pub fn lock_statement(kind: &str) -> Option<&'static NativeLockStatement> {
    LOCKS.iter().find(|lock| lock.kind == kind)
}

/// Whether a discriminator is an owner lock kind.
pub fn is_lock(kind: &str) -> bool {
    lock_statement(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_plans_are_fixed_bounded_statements() {
        let mut kinds = std::collections::BTreeSet::new();
        for lock in LOCKS {
            assert!(kinds.insert(lock.kind), "{}", lock.kind);
            assert!(
                lock.sql.starts_with("LOCK TABLE ")
                    || lock.sql.starts_with("SET CONSTRAINTS ")
                    || lock.sql.starts_with("SELECT "),
                "{}",
                lock.kind
            );
            assert_eq!(lock.sql.matches('?').count(), lock.bind_count, "{}", lock.kind);
            assert_eq!(lock_statement(lock.kind).map(|item| item.kind), Some(lock.kind));
            assert!(is_lock(lock.kind));
        }
        assert!(lock_statement("crm_lock_unknown").is_none());
    }

    #[test]
    fn bound_and_constraint_locks_pin_exact_statements() {
        let cases = [
            (
                CRM_LOCK_WORKFLOW_ACTIVE_CONTEXT,
                "SELECT session_id FROM active_work_contexts WHERE session_id=? AND company_id=? FOR UPDATE",
                2,
            ),
            (
                CRM_LOCK_ASSIGNMENT_SHARE,
                "SELECT id FROM assignments WHERE id=? FOR SHARE",
                1,
            ),
            (
                CRM_LOCK_FINANCE_BOOK_PROJECTION_IMMEDIATE,
                "SET CONSTRAINTS finance_book_projection IMMEDIATE",
                0,
            ),
            (
                CRM_LOCK_FINANCE_BOOK_PROJECTION_DEFERRED,
                "SET CONSTRAINTS finance_book_projection DEFERRED",
                0,
            ),
            (
                CRM_LOCK_FINANCE_ALL_CONSTRAINTS_IMMEDIATE,
                "SET CONSTRAINTS ALL IMMEDIATE",
                0,
            ),
        ];
        for (kind, sql, bind_count) in cases {
            let lock = lock_statement(kind).expect(kind);
            assert_eq!(lock.sql, sql, "{kind}");
            assert_eq!(lock.bind_count, bind_count, "{kind}");
        }
    }
}
